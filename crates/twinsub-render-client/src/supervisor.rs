use std::collections::VecDeque;
use std::io::BufReader;
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use thiserror::Error;
use uuid::Uuid;

use crate::fonts::{SystemFontIndex, extract_requested_fonts_from_ass};
use crate::png_export::unpremultiply_rgba_pixel;
use crate::protocol::{
    HostMessage, MAX_CANVAS_PIXELS, NUM_SHM_SLOTS, Rect, WorkerMessage, decode_worker_message,
    encode_host_message, read_frame, write_frame,
};
use crate::shm::SharedFrameBuffer;

const CRASH_WINDOW: Duration = Duration::from_secs(5);
const MAX_CRASHES_IN_WINDOW: usize = 3;

#[derive(Debug, Error)]
pub enum RenderClientError {
    #[error("Render worker binary not found; build `twinsub-render-worker` first.")]
    WorkerBinaryNotFound,
    #[error("Canvas dimensions {width}x{height} exceed pixel limit {MAX_CANVAS_PIXELS}")]
    CanvasTooLarge { width: u32, height: u32 },
    #[error("Render request generation {0} was superseded by a newer request")]
    Superseded(u64),
    #[error("Render worker crashed or disconnected: {0}")]
    WorkerCrashed(String),
    #[error("Render worker timed out after {0:?}")]
    Timeout(Duration),
    #[error("Render worker circuit breaker open (too many crashes in short window)")]
    CircuitBreakerOpen,
    #[error("Render worker returned error ({code}): {message}")]
    WorkerError { code: u32, message: String },
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Protocol error: {0}")]
    Protocol(#[from] crate::protocol::ProtocolError),
    #[error("PNG encoding error: {0}")]
    Png(String),
}

#[derive(Debug, Clone)]
pub struct WorkerConfig {
    pub worker_binary: Option<PathBuf>,
    pub watchdog_timeout: Duration,
    pub initial_slot_pixels: usize,
    pub allow_test_hooks: bool,
    pub initial_font_index: Option<SystemFontIndex>,
}

impl Default for WorkerConfig {
    fn default() -> Self {
        Self {
            worker_binary: None,
            watchdog_timeout: Duration::from_millis(2000),
            initial_slot_pixels: 1920 * 1080,
            allow_test_hooks: false,
            initial_font_index: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct RenderFrameRequest {
    pub width: u32,
    pub height: u32,
    pub timestamp_ms: i64,
    pub ass_utf8: Vec<u8>,
    pub refresh_fonts: bool,
    pub crop_rect: Option<Rect>,
}

#[derive(Debug, Clone)]
pub struct RenderedFrame {
    pub generation: u64,
    pub width: u32,
    pub height: u32,
    pub dirty_rect: Option<Rect>,
    pub changed: bool,
    pub render_time_us: u64,
    /// Premultiplied RGBA bytes (`width * height * 4`).
    pub rgba_premultiplied: Vec<u8>,
    pub missing_fonts: Vec<String>,
    pub warnings: Vec<String>,
    pub recovered_from_crash: bool,
}

#[derive(Debug, Clone)]
pub struct RenderedDirtyFrame {
    pub generation: u64,
    pub width: u32,
    pub height: u32,
    pub dirty_rect: Option<Rect>,
    pub changed: bool,
    pub render_time_us: u64,
    /// Unpremultiplied straight RGBA bytes covering ONLY `dirty_rect` (`dirty.width * dirty.height * 4`).
    pub dirty_straight_rgba: Vec<u8>,
    pub missing_fonts: Vec<String>,
    pub warnings: Vec<String>,
    pub recovered_from_crash: bool,
}

struct LiveWorker {
    child: Child,
    stdin: ChildStdin,
    rx: mpsc::Receiver<Result<WorkerMessage, String>>,
    shm: SharedFrameBuffer,
    libass_version: u32,
    font_provider: String,
    #[cfg(windows)]
    _job: Option<WindowsJobObject>,
}

#[cfg(windows)]
struct WindowsJobObject(windows_sys::Win32::Foundation::HANDLE);

// SAFETY: The Win32 Job Object handle is exclusively owned by this struct and only closed on Drop.
#[cfg(windows)]
unsafe impl Send for WindowsJobObject {}

#[cfg(windows)]
impl WindowsJobObject {
    fn attach_child(child: &Child) -> Option<Self> {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
            SetInformationJobObject,
        };

        unsafe {
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if job.is_null() {
                return None;
            }
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let ok = SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                &info as *const _ as *const _,
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            );
            if ok == 0 {
                let _ = CloseHandle(job);
                return None;
            }
            let proc_handle = child.as_raw_handle() as windows_sys::Win32::Foundation::HANDLE;
            if AssignProcessToJobObject(job, proc_handle) == 0 {
                let _ = CloseHandle(job);
                return None;
            }
            Some(Self(job))
        }
    }
}

#[cfg(windows)]
impl Drop for WindowsJobObject {
    fn drop(&mut self) {
        unsafe {
            let _ = windows_sys::Win32::Foundation::CloseHandle(self.0);
        }
    }
}

pub struct RenderWorkerSupervisor {
    config: WorkerConfig,
    worker: Option<LiveWorker>,
    latest_generation: Arc<AtomicU64>,
    next_slot: u8,
    crash_timestamps: VecDeque<Instant>,
    font_index: SystemFontIndex,
}

impl RenderWorkerSupervisor {
    pub fn new(mut config: WorkerConfig) -> Result<Self, RenderClientError> {
        let font_index = config
            .initial_font_index
            .take()
            .unwrap_or_else(SystemFontIndex::load_system);
        let mut sup = Self {
            config,
            worker: None,
            latest_generation: Arc::new(AtomicU64::new(0)),
            next_slot: 0,
            crash_timestamps: VecDeque::new(),
            font_index,
        };
        let initial_bytes = sup.config.initial_slot_pixels.max(64 * 64) * 4;
        sup.ensure_worker_with_capacity(initial_bytes)?;
        Ok(sup)
    }

    pub fn worker_pid(&self) -> Option<u32> {
        self.worker.as_ref().map(|w| w.child.id())
    }

    pub fn libass_version(&self) -> Option<u32> {
        self.worker.as_ref().map(|w| w.libass_version)
    }

    pub fn font_provider(&self) -> Option<&str> {
        self.worker.as_ref().map(|w| w.font_provider.as_str())
    }

    pub fn font_index(&self) -> &SystemFontIndex {
        &self.font_index
    }

    pub fn set_font_index(&mut self, index: SystemFontIndex) {
        self.font_index = index;
    }

    pub fn refresh_font_index(&mut self) {
        self.font_index.refresh();
    }

    /// Issue a new monotonically increasing generation token and mark it as latest.
    pub fn reserve_generation(&self) -> u64 {
        self.latest_generation.fetch_add(1, Ordering::SeqCst) + 1
    }

    /// Mark an externally known generation as the newest (superseding older queued calls).
    pub fn publish_latest_generation(&self, generation: u64) {
        self.latest_generation.fetch_max(generation, Ordering::SeqCst);
    }

    pub fn generation_counter(&self) -> Arc<AtomicU64> {
        Arc::clone(&self.latest_generation)
    }

    /// Convenience helper reserving the latest generation automatically.
    pub fn render_frame(
        &mut self,
        req: &RenderFrameRequest,
    ) -> Result<RenderedFrame, RenderClientError> {
        let generation = self.reserve_generation();
        self.render_frame_for_generation(generation, req)
    }

    /// Render a frame only if `generation` has not been superseded by a newer generation.
    /// Automatically recovers once from worker crash or watchdog timeout (subject to circuit breaker).
    pub fn render_frame_for_generation(
        &mut self,
        generation: u64,
        req: &RenderFrameRequest,
    ) -> Result<RenderedFrame, RenderClientError> {
        self.render_frame_with_extractor(generation, req, |slice, meta| RenderedFrame {
            generation: meta.generation,
            width: meta.width,
            height: meta.height,
            dirty_rect: meta.dirty_rect,
            changed: meta.changed,
            render_time_us: meta.render_time_us,
            rgba_premultiplied: slice.to_vec(),
            missing_fonts: meta.missing_fonts,
            warnings: meta.warnings,
            recovered_from_crash: meta.recovered_from_crash,
        })
    }

    /// Render a frame and extract ONLY `dirty_rect` directly from shared memory as straight RGBA,
    /// avoiding a full-frame heap allocation and copy on every preview frame.
    pub fn render_frame_dirty_straight_rgba(
        &mut self,
        generation: u64,
        req: &RenderFrameRequest,
    ) -> Result<RenderedDirtyFrame, RenderClientError> {
        self.render_frame_with_extractor(generation, req, |slice, meta| {
            let dirty_straight_rgba = extract_dirty_straight_rgba(slice, meta.width, meta.height, meta.dirty_rect);
            RenderedDirtyFrame {
                generation: meta.generation,
                width: meta.width,
                height: meta.height,
                dirty_rect: meta.dirty_rect,
                changed: meta.changed,
                render_time_us: meta.render_time_us,
                dirty_straight_rgba,
                missing_fonts: meta.missing_fonts,
                warnings: meta.warnings,
                recovered_from_crash: meta.recovered_from_crash,
            }
        })
    }

    fn render_frame_with_extractor<T>(
        &mut self,
        generation: u64,
        req: &RenderFrameRequest,
        extract: impl FnOnce(&[u8], FrameExtractMeta) -> T,
    ) -> Result<T, RenderClientError> {
        if generation < self.latest_generation.load(Ordering::SeqCst) {
            return Err(RenderClientError::Superseded(generation));
        }

        let pixels = (req.width as usize).saturating_mul(req.height as usize);
        if req.width == 0 || req.height == 0 || pixels > MAX_CANVAS_PIXELS {
            return Err(RenderClientError::CanvasTooLarge {
                width: req.width,
                height: req.height,
            });
        }

        if req.refresh_fonts {
            self.font_index.refresh();
        }

        let ass_str = std::str::from_utf8(&req.ass_utf8).unwrap_or("");
        let requested_fonts = extract_requested_fonts_from_ass(ass_str);
        let missing_fonts = self.font_index.find_missing_fonts(&requested_fonts);

        let required_bytes = pixels * 4;
        let mut recovered = false;

        for attempt in 0..2 {
            if generation < self.latest_generation.load(Ordering::SeqCst) {
                return Err(RenderClientError::Superseded(generation));
            }

            if let Err(e) = self.ensure_worker_with_capacity(required_bytes) {
                return Err(e);
            }

            let slot_index = self.next_slot;
            self.next_slot = (self.next_slot + 1) % NUM_SHM_SLOTS;

            let msg = HostMessage::Render {
                generation,
                slot_index,
                width: req.width,
                height: req.height,
                timestamp_ms: req.timestamp_ms,
                refresh_fonts: req.refresh_fonts,
                crop_rect: req.crop_rect,
                ass_utf8: req.ass_utf8.clone(),
            };

            match self.send_and_wait(&msg, self.config.watchdog_timeout) {
                Ok(WorkerMessage::Rendered {
                    generation: resp_gen,
                    slot_index: resp_slot,
                    width,
                    height,
                    dirty_rect,
                    changed,
                    render_time_us,
                    warnings,
                }) => {
                    let worker = self.worker.as_ref().unwrap();
                    let byte_len = width as usize * height as usize * 4;
                    let slice = worker.shm.slot_slice(resp_slot, byte_len)?;
                    return Ok(extract(
                        slice,
                        FrameExtractMeta {
                            generation: resp_gen,
                            width,
                            height,
                            dirty_rect,
                            changed,
                            render_time_us,
                            missing_fonts,
                            warnings,
                            recovered_from_crash: recovered,
                        },
                    ));
                }
                Ok(WorkerMessage::Error {
                    generation: _,
                    code,
                    message,
                }) => {
                    return Err(RenderClientError::WorkerError { code, message });
                }
                Ok(WorkerMessage::Ready { .. }) => {
                    self.kill_and_record_crash();
                    if attempt == 0 {
                        recovered = true;
                        continue;
                    }
                    return Err(RenderClientError::WorkerCrashed(
                        "unexpected Ready response during render".into(),
                    ));
                }
                Err(err) => {
                    self.kill_and_record_crash();
                    if attempt == 0 && !self.is_circuit_open() {
                        recovered = true;
                        continue;
                    }
                    return Err(err);
                }
            }
        }

        Err(RenderClientError::CircuitBreakerOpen)
    }

    /// Test helper: trigger a simulated hang in the worker process (requires `allow_test_hooks`).
    pub fn simulate_hang_for_test(&mut self, sleep_ms: u32) -> Result<(), RenderClientError> {
        if self.is_circuit_open() {
            return Err(RenderClientError::CircuitBreakerOpen);
        }
        let initial_bytes = self.config.initial_slot_pixels.max(64 * 64) * 4;
        self.ensure_worker_with_capacity(initial_bytes)?;
        let msg = HostMessage::TestSimulateHang { sleep_ms };
        match self.send_and_wait(&msg, self.config.watchdog_timeout) {
            Ok(_) => Ok(()),
            Err(e) => {
                self.kill_and_record_crash();
                if self.is_circuit_open() {
                    Err(RenderClientError::CircuitBreakerOpen)
                } else {
                    Err(e)
                }
            }
        }
    }

    fn is_circuit_open(&mut self) -> bool {
        let now = Instant::now();
        while let Some(&ts) = self.crash_timestamps.front() {
            if now.duration_since(ts) > CRASH_WINDOW {
                self.crash_timestamps.pop_front();
            } else {
                break;
            }
        }
        self.crash_timestamps.len() >= MAX_CRASHES_IN_WINDOW
    }

    fn kill_and_record_crash(&mut self) {
        if let Some(mut w) = self.worker.take() {
            let _ = w.child.kill();
            let _ = w.child.wait();
        }
        self.crash_timestamps.push_back(Instant::now());
        let now = Instant::now();
        while let Some(&ts) = self.crash_timestamps.front() {
            if now.duration_since(ts) > CRASH_WINDOW {
                self.crash_timestamps.pop_front();
            } else {
                break;
            }
        }
    }

    fn send_and_wait(
        &mut self,
        msg: &HostMessage,
        timeout: Duration,
    ) -> Result<WorkerMessage, RenderClientError> {
        let encoded = encode_host_message(msg)?;
        let worker = self
            .worker
            .as_mut()
            .ok_or_else(|| RenderClientError::WorkerCrashed("worker not running".into()))?;
        if let Err(e) = write_frame(&mut worker.stdin, &encoded) {
            return Err(RenderClientError::WorkerCrashed(format!(
                "failed writing IPC frame: {e}"
            )));
        }
        match worker.rx.recv_timeout(timeout) {
            Ok(Ok(wmsg)) => Ok(wmsg),
            Ok(Err(reason)) => Err(RenderClientError::WorkerCrashed(reason)),
            Err(mpsc::RecvTimeoutError::Timeout) => Err(RenderClientError::Timeout(timeout)),
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                Err(RenderClientError::WorkerCrashed("IPC stdout disconnected".into()))
            }
        }
    }

    fn ensure_worker_with_capacity(
        &mut self,
        required_bytes: usize,
    ) -> Result<(), RenderClientError> {
        if self.is_circuit_open() {
            return Err(RenderClientError::CircuitBreakerOpen);
        }

        if let Some(w) = self.worker.as_mut() {
            let still_alive = matches!(w.child.try_wait(), Ok(None));
            if still_alive && w.shm.slot_capacity_bytes() >= required_bytes {
                return Ok(());
            }
            // Need restart (dead or larger SHM capacity needed).
            let _ = w.child.kill();
            let _ = w.child.wait();
            if !still_alive {
                self.crash_timestamps.push_back(Instant::now());
                if self.is_circuit_open() {
                    self.worker = None;
                    return Err(RenderClientError::CircuitBreakerOpen);
                }
            }
            self.worker = None;
        }

        let bin = resolve_worker_binary(self.config.worker_binary.as_deref())?;
        let slot_capacity_bytes = required_bytes
            .max(self.config.initial_slot_pixels * 4)
            .min(MAX_CANVAS_PIXELS * 4);

        #[cfg(windows)]
        let shm_name = format!("Local\\twinsub_shm_{}", Uuid::new_v4().simple());
        #[cfg(unix)]
        let shm_name = format!("/tsw_{}", &Uuid::new_v4().simple().to_string()[..16]);

        let shm = SharedFrameBuffer::create(&shm_name, slot_capacity_bytes, NUM_SHM_SLOTS)?;

        let mut cmd = Command::new(&bin);
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        if self.config.allow_test_hooks {
            cmd.env("TWINSUB_WORKER_ALLOW_TEST_HOOKS", "1");
        }
        let mut child = cmd.spawn().map_err(|e| {
            RenderClientError::WorkerCrashed(format!("failed spawning '{}': {e}", bin.display()))
        })?;

        #[cfg(windows)]
        let _job = WindowsJobObject::attach_child(&child);

        let mut stdin = child
            .stdin
            .take()
            .ok_or_else(|| RenderClientError::WorkerCrashed("missing child stdin".into()))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| RenderClientError::WorkerCrashed("missing child stdout".into()))?;

        let (tx, rx) = mpsc::channel();
        thread::Builder::new()
            .name("twinsub-worker-ipc-rx".into())
            .spawn(move || {
                let mut reader = BufReader::new(stdout);
                loop {
                    match read_frame(&mut reader) {
                        Ok(payload) => match decode_worker_message(&payload) {
                            Ok(msg) => {
                                if tx.send(Ok(msg)).is_err() {
                                    break;
                                }
                            }
                            Err(e) => {
                                let _ = tx.send(Err(format!("bad worker frame: {e}")));
                                break;
                            }
                        },
                        Err(e) => {
                            let _ = tx.send(Err(format!("worker stream closed: {e}")));
                            break;
                        }
                    }
                }
            })?;

        let init = HostMessage::Init {
            shm_name,
            slot_capacity_bytes: slot_capacity_bytes as u32,
            num_slots: NUM_SHM_SLOTS,
        };
        let encoded = encode_host_message(&init)?;
        write_frame(&mut stdin, &encoded).map_err(|e| {
            let _ = child.kill();
            let _ = child.wait();
            RenderClientError::WorkerCrashed(format!("Init write failed: {e}"))
        })?;

        let ready = match rx.recv_timeout(self.config.watchdog_timeout.max(Duration::from_secs(3))) {
            Ok(Ok(WorkerMessage::Ready {
                libass_version,
                font_provider,
            })) => (libass_version, font_provider),
            Ok(Ok(WorkerMessage::Error { code, message, .. })) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(RenderClientError::WorkerError { code, message });
            }
            Ok(Ok(_)) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(RenderClientError::WorkerCrashed("expected Ready on Init".into()));
            }
            Ok(Err(reason)) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(RenderClientError::WorkerCrashed(reason));
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(RenderClientError::Timeout(self.config.watchdog_timeout));
            }
        };

        self.worker = Some(LiveWorker {
            child,
            stdin,
            rx,
            shm,
            libass_version: ready.0,
            font_provider: ready.1,
            #[cfg(windows)]
            _job,
        });
        Ok(())
    }
}

impl Drop for RenderWorkerSupervisor {
    fn drop(&mut self) {
        if let Some(mut w) = self.worker.take() {
            if let Ok(encoded) = encode_host_message(&HostMessage::Shutdown) {
                let _ = write_frame(&mut w.stdin, &encoded);
            }
            drop(w.stdin);
            let deadline = Instant::now() + Duration::from_millis(300);
            loop {
                match w.child.try_wait() {
                    Ok(Some(_)) => return,
                    Ok(None) if Instant::now() < deadline => {
                        thread::sleep(Duration::from_millis(15));
                    }
                    _ => {
                        let _ = w.child.kill();
                        let _ = w.child.wait();
                        return;
                    }
                }
            }
        }
    }
}

struct FrameExtractMeta {
    generation: u64,
    width: u32,
    height: u32,
    dirty_rect: Option<Rect>,
    changed: bool,
    render_time_us: u64,
    missing_fonts: Vec<String>,
    warnings: Vec<String>,
    recovered_from_crash: bool,
}

fn extract_dirty_straight_rgba(
    premul_rgba: &[u8],
    full_w: u32,
    full_h: u32,
    dirty: Option<Rect>,
) -> Vec<u8> {
    let Some(rect) = dirty.filter(|r| !r.is_empty()) else {
        return Vec::new();
    };
    let rw = rect.width as usize;
    let rh = rect.height as usize;
    let x0 = rect.x as usize;
    let y0 = rect.y as usize;
    let fw = full_w as usize;
    let fh = full_h as usize;
    let full_stride = fw * 4;

    let mut out = Vec::with_capacity(rw.saturating_mul(rh).saturating_mul(4));
    for dy in 0..rh {
        let y = y0.saturating_add(dy);
        if y >= fh || x0 >= fw {
            out.resize(out.len() + rw * 4, 0);
            continue;
        }
        let valid_w = rw.min(fw - x0);
        let row_start = y * full_stride + x0 * 4;
        let row_end = row_start + valid_w * 4;
        if row_end <= premul_rgba.len() {
            for px in premul_rgba[row_start..row_end].chunks_exact(4) {
                out.extend_from_slice(&unpremultiply_rgba_pixel(px[0], px[1], px[2], px[3]));
            }
            if valid_w < rw {
                out.resize(out.len() + (rw - valid_w) * 4, 0);
            }
        } else {
            out.resize(out.len() + rw * 4, 0);
        }
    }
    out
}

fn resolve_worker_binary(explicit: Option<&std::path::Path>) -> Result<PathBuf, RenderClientError> {
    if let Some(p) = explicit {
        if p.is_file() {
            return Ok(p.to_path_buf());
        }
    }
    if let Ok(env_path) = std::env::var("TWINSUB_RENDER_WORKER_PATH") {
        let p = PathBuf::from(env_path);
        if p.is_file() {
            return Ok(p);
        }
    }

    let exe_name = if cfg!(windows) {
        "twinsub-render-worker.exe"
    } else {
        "twinsub-render-worker"
    };

    if let Ok(curr) = std::env::current_exe() {
        if let Some(dir) = curr.parent() {
            let direct = dir.join(exe_name);
            if direct.is_file() {
                return Ok(direct);
            }
            // Handle `target/<profile>/build/.../out/<test_exe>` layout.
            // Must check `is_file()` so we never match a build directory named `twinsub-render-worker/`.
            for anc in dir.ancestors().take(6) {
                let cand = anc.join(exe_name);
                if cand.is_file() {
                    return Ok(cand);
                }
            }
        }
    }

    Err(RenderClientError::WorkerBinaryNotFound)
}
