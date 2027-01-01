mod compositor;
mod libass_ffi;

use std::collections::hash_map::DefaultHasher;
use std::fs::File;
use std::hash::{Hash, Hasher};
use std::io::{self, BufReader};
use std::thread;
use std::time::{Duration, Instant};

use twinsub_render_client::protocol::{
    HostMessage, MAX_CANVAS_PIXELS, NUM_SHM_SLOTS, Rect, WorkerMessage, decode_host_message,
    encode_worker_message, read_frame, write_frame,
};
use twinsub_render_client::shm::SharedFrameBuffer;

use crate::compositor::{clear_rect, composite_ass_images};
use crate::libass_ffi::{
    AssLibrary, AssTrack, clear_warnings, platform_font_provider_name, take_warnings,
};

#[cfg(windows)]
fn harden_windows_dll_search() {
    use windows_sys::Win32::System::LibraryLoader::{
        LOAD_LIBRARY_SEARCH_SYSTEM32, SetDefaultDllDirectories,
    };
    unsafe {
        let _ = SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32);
    }
}

/// Isolate binary IPC stdout from C libraries by duplicating fd 1 into a private `File`
/// and redirecting fd 1 -> fd 2 (stderr).
#[cfg(windows)]
fn isolate_ipc_stdout() -> io::Result<File> {
    use std::os::windows::io::FromRawHandle;
    unsafe extern "C" {
        fn _dup(fd: i32) -> i32;
        fn _dup2(fd1: i32, fd2: i32) -> i32;
        fn _get_osfhandle(fd: i32) -> isize;
    }
    unsafe {
        let dup_fd = _dup(1);
        if dup_fd < 0 {
            return Err(io::Error::last_os_error());
        }
        let _ = _dup2(2, 1);
        let os_handle = _get_osfhandle(dup_fd);
        if os_handle == -1 {
            return Err(io::Error::last_os_error());
        }
        Ok(File::from_raw_handle(os_handle as *mut _))
    }
}

#[cfg(unix)]
fn isolate_ipc_stdout() -> io::Result<File> {
    use std::os::unix::io::FromRawFd;
    unsafe {
        let dup_fd = libc::dup(1);
        if dup_fd < 0 {
            return Err(io::Error::last_os_error());
        }
        let _ = libc::dup2(2, 1);
        Ok(File::from_raw_fd(dup_fd))
    }
}

fn hash_bytes(data: &[u8]) -> u64 {
    let mut h = DefaultHasher::new();
    data.hash(&mut h);
    h.finish()
}

fn send_msg(out: &mut File, msg: &WorkerMessage) -> Result<(), ()> {
    let encoded = encode_worker_message(msg).map_err(|_| ())?;
    write_frame(out, &encoded).map_err(|_| ())
}

fn main() {
    #[cfg(windows)]
    harden_windows_dll_search();

    let mut ipc_out = match isolate_ipc_stdout() {
        Ok(f) => f,
        Err(_) => std::process::exit(2),
    };
    let mut ipc_in = BufReader::new(io::stdin());

    let allow_test_hooks = std::env::var("TWINSUB_WORKER_ALLOW_TEST_HOOKS").as_deref() == Ok("1");

    let ass_lib = match AssLibrary::new() {
        Some(l) => l,
        None => {
            let _ = send_msg(
                &mut ipc_out,
                &WorkerMessage::Error {
                    generation: 0,
                    code: 1001,
                    message: "ass_library_init failed".to_string(),
                },
            );
            std::process::exit(3);
        }
    };
    let mut renderer = match ass_lib.create_renderer() {
        Some(r) => r,
        None => {
            let _ = send_msg(
                &mut ipc_out,
                &WorkerMessage::Error {
                    generation: 0,
                    code: 1002,
                    message: "ass_renderer_init failed".to_string(),
                },
            );
            std::process::exit(3);
        }
    };
    renderer.set_fonts_autodetect(false);

    let mut shm: Option<SharedFrameBuffer> = None;
    let mut cached_track: Option<(u64, AssTrack)> = None;
    let mut prev_dirty: [Option<Rect>; NUM_SHM_SLOTS as usize] = [None; NUM_SHM_SLOTS as usize];
    let mut prev_dims: [(u32, u32); NUM_SHM_SLOTS as usize] = [(0, 0); NUM_SHM_SLOTS as usize];
    let mut last_size: (u32, u32) = (0, 0);

    loop {
        let payload = match read_frame(&mut ipc_in) {
            Ok(p) => p,
            Err(_) => break, // EOF or parent closed -> clean exit
        };
        let msg = match decode_host_message(&payload) {
            Ok(m) => m,
            Err(e) => {
                let _ = send_msg(
                    &mut ipc_out,
                    &WorkerMessage::Error {
                        generation: 0,
                        code: 2001,
                        message: format!("Malformed host frame: {e}"),
                    },
                );
                break;
            }
        };

        match msg {
            HostMessage::Init {
                shm_name,
                slot_capacity_bytes,
                num_slots,
            } => {
                match SharedFrameBuffer::open(&shm_name, slot_capacity_bytes as usize, num_slots) {
                    Ok(buf) => {
                        shm = Some(buf);
                        prev_dirty = [None; NUM_SHM_SLOTS as usize];
                        prev_dims = [(0, 0); NUM_SHM_SLOTS as usize];
                        if send_msg(
                            &mut ipc_out,
                            &WorkerMessage::Ready {
                                libass_version: ass_lib.version(),
                                font_provider: platform_font_provider_name().to_string(),
                            },
                        )
                        .is_err()
                        {
                            break;
                        }
                    }
                    Err(e) => {
                        let _ = send_msg(
                            &mut ipc_out,
                            &WorkerMessage::Error {
                                generation: 0,
                                code: 1003,
                                message: format!("Failed opening shared memory '{shm_name}': {e}"),
                            },
                        );
                        break;
                    }
                }
            }
            HostMessage::Render {
                generation,
                slot_index,
                width,
                height,
                timestamp_ms,
                refresh_fonts,
                crop_rect,
                ass_utf8,
            } => {
                let t0 = Instant::now();
                let pixels = (width as usize).saturating_mul(height as usize);
                if width == 0 || height == 0 || pixels > MAX_CANVAS_PIXELS {
                    let _ = send_msg(
                        &mut ipc_out,
                        &WorkerMessage::Error {
                            generation,
                            code: 3001,
                            message: format!("Invalid canvas size {width}x{height}"),
                        },
                    );
                    continue;
                }

                let Some(buf) = shm.as_mut() else {
                    let _ = send_msg(
                        &mut ipc_out,
                        &WorkerMessage::Error {
                            generation,
                            code: 3002,
                            message: "Shared memory not initialized".to_string(),
                        },
                    );
                    continue;
                };

                let slot_i = slot_index as usize;
                if slot_i >= NUM_SHM_SLOTS as usize || slot_i >= buf.num_slots() {
                    let _ = send_msg(
                        &mut ipc_out,
                        &WorkerMessage::Error {
                            generation,
                            code: 3003,
                            message: format!("Invalid slot index {slot_index}"),
                        },
                    );
                    continue;
                }

                clear_warnings();
                if refresh_fonts {
                    renderer.set_fonts_autodetect(true);
                }
                if last_size != (width, height) {
                    renderer.set_size(width, height);
                    last_size = (width, height);
                }

                let ass_hash = hash_bytes(&ass_utf8);
                let track_matches = cached_track
                    .as_ref()
                    .is_some_and(|(h, _)| *h == ass_hash);
                if !track_matches {
                    match ass_lib.read_memory(&ass_utf8) {
                        Some(track) => {
                            cached_track = Some((ass_hash, track));
                        }
                        None => {
                            let _ = send_msg(
                                &mut ipc_out,
                                &WorkerMessage::Error {
                                    generation,
                                    code: 3004,
                                    message: "ass_read_memory failed".to_string(),
                                },
                            );
                            continue;
                        }
                    }
                }

                let track = &cached_track.as_ref().unwrap().1;
                let (img_ptr, changed) = renderer.render_frame(track, timestamp_ms);

                let byte_len = pixels * 4;
                let slot_slice = match buf.slot_slice_mut(slot_index, byte_len) {
                    Ok(s) => s,
                    Err(e) => {
                        let _ = send_msg(
                            &mut ipc_out,
                            &WorkerMessage::Error {
                                generation,
                                code: 3005,
                                message: format!("SHM slot access error: {e}"),
                            },
                        );
                        continue;
                    }
                };

                // If slot resolution changed, clear old dirty rect using previous dims (or whole slot).
                let old_dirty = if prev_dims[slot_i] != (width, height) {
                    if let Some(old) = prev_dirty[slot_i] {
                        let _ = old;
                        slot_slice.fill(0);
                    } else {
                        slot_slice.fill(0);
                    }
                    None
                } else {
                    prev_dirty[slot_i]
                };

                let new_dirty = composite_ass_images(
                    img_ptr,
                    slot_slice,
                    width,
                    height,
                    old_dirty,
                    crop_rect,
                );
                // If previous image vanished completely and we changed dims, already cleared above.
                if new_dirty.is_none() && old_dirty.is_some() {
                    clear_rect(slot_slice, width, height, old_dirty.unwrap());
                }

                prev_dirty[slot_i] = new_dirty;
                prev_dims[slot_i] = (width, height);

                let render_time_us = t0.elapsed().as_micros() as u64;
                let warnings = take_warnings();

                if send_msg(
                    &mut ipc_out,
                    &WorkerMessage::Rendered {
                        generation,
                        slot_index,
                        width,
                        height,
                        dirty_rect: new_dirty,
                        changed,
                        render_time_us,
                        warnings,
                    },
                )
                .is_err()
                {
                    break;
                }
            }
            HostMessage::TestSimulateHang { sleep_ms } => {
                if allow_test_hooks {
                    thread::sleep(Duration::from_millis(sleep_ms as u64));
                }
                let _ = send_msg(
                    &mut ipc_out,
                    &WorkerMessage::Ready {
                        libass_version: ass_lib.version(),
                        font_provider: platform_font_provider_name().to_string(),
                    },
                );
            }
            HostMessage::Shutdown => break,
        }
    }
}
