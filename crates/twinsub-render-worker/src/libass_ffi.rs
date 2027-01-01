use std::ffi::{CStr, c_char, c_int, c_void};
use std::ptr::NonNull;
use std::sync::{Mutex, OnceLock};

pub const ASS_FONTPROVIDER_AUTODETECT: c_int = 1;
pub const MAX_WARNINGS_PER_FRAME: usize = 16;

#[repr(C)]
pub struct AssLibraryRaw {
    _private: [u8; 0],
}

#[repr(C)]
pub struct AssRendererRaw {
    _private: [u8; 0],
}

#[repr(C)]
pub struct AssTrackRaw {
    _private: [u8; 0],
}

#[repr(C)]
pub struct AssImage {
    pub w: c_int,
    pub h: c_int,
    pub stride: c_int,
    pub bitmap: *mut u8,
    /// `0xRRGGBBAA` where `AA` is inverted transparency (`0x00` opaque .. `0xFF` transparent).
    pub color: u32,
    pub dst_x: c_int,
    pub dst_y: c_int,
    pub next: *mut AssImage,
    pub kind: c_int,
}

type TwinsubLogCb = Option<extern "C" fn(level: c_int, msg: *const c_char, len: usize, user_data: *mut c_void)>;

unsafe extern "C" {
    fn ass_library_init() -> *mut AssLibraryRaw;
    fn ass_library_version() -> c_int;
    fn ass_library_done(priv_: *mut AssLibraryRaw);
    fn ass_renderer_init(priv_: *mut AssLibraryRaw) -> *mut AssRendererRaw;
    fn ass_renderer_done(priv_: *mut AssRendererRaw);
    fn ass_set_frame_size(priv_: *mut AssRendererRaw, w: c_int, h: c_int);
    fn ass_set_storage_size(priv_: *mut AssRendererRaw, w: c_int, h: c_int);
    fn ass_set_fonts(
        priv_: *mut AssRendererRaw,
        default_font: *const c_char,
        default_family: *const c_char,
        dfp: c_int,
        config: *const c_char,
        update: c_int,
    );
    fn ass_read_memory(
        library: *mut AssLibraryRaw,
        buf: *mut c_char,
        bufsize: usize,
        codepage: *const c_char,
    ) -> *mut AssTrackRaw;
    fn ass_free_track(track: *mut AssTrackRaw);
    fn ass_render_frame(
        priv_: *mut AssRendererRaw,
        track: *mut AssTrackRaw,
        now: i64,
        detect_change: *mut c_int,
    ) -> *mut AssImage;

    fn twinsub_ass_set_log_cb(lib: *mut AssLibraryRaw, cb: TwinsubLogCb, user_data: *mut c_void);
}

static FRAME_WARNINGS: OnceLock<Mutex<Vec<String>>> = OnceLock::new();

fn warning_buf() -> &'static Mutex<Vec<String>> {
    FRAME_WARNINGS.get_or_init(|| Mutex::new(Vec::new()))
}

pub fn clear_warnings() {
    if let Ok(mut guard) = warning_buf().lock() {
        guard.clear();
    }
}

pub fn take_warnings() -> Vec<String> {
    if let Ok(mut guard) = warning_buf().lock() {
        std::mem::take(&mut *guard)
    } else {
        Vec::new()
    }
}

extern "C" fn rust_log_trampoline(
    level: c_int,
    msg: *const c_char,
    len: usize,
    _user_data: *mut c_void,
) {
    // Capture fatal/error/warn (level <= 4) and font selection fallback hints.
    if msg.is_null() || len == 0 {
        return;
    }
    let slice = unsafe { std::slice::from_raw_parts(msg as *const u8, len.min(511)) };
    let text = String::from_utf8_lossy(slice).trim().to_string();
    if text.is_empty() {
        return;
    }
    let interesting = level <= 4
        || text.contains("fontselect")
        || text.contains("not found")
        || text.contains("fallback");
    if !interesting {
        return;
    }
    if let Ok(mut guard) = warning_buf().lock() {
        if guard.len() < MAX_WARNINGS_PER_FRAME {
            guard.push(text);
        }
    }
}

pub struct AssLibrary {
    ptr: NonNull<AssLibraryRaw>,
}

impl AssLibrary {
    pub fn new() -> Option<Self> {
        let raw = unsafe { ass_library_init() };
        let ptr = NonNull::new(raw)?;
        unsafe {
            twinsub_ass_set_log_cb(ptr.as_ptr(), Some(rust_log_trampoline), std::ptr::null_mut());
        }
        Some(Self { ptr })
    }

    pub fn version(&self) -> u32 {
        unsafe { ass_library_version() as u32 }
    }

    pub fn create_renderer(&self) -> Option<AssRenderer> {
        let raw = unsafe { ass_renderer_init(self.ptr.as_ptr()) };
        let ptr = NonNull::new(raw)?;
        Some(AssRenderer { ptr })
    }

    pub fn read_memory(&self, data: &[u8]) -> Option<AssTrack> {
        let mut owned = data.to_vec();
        let raw = unsafe {
            ass_read_memory(
                self.ptr.as_ptr(),
                owned.as_mut_ptr() as *mut c_char,
                owned.len(),
                std::ptr::null(),
            )
        };
        let ptr = NonNull::new(raw)?;
        Some(AssTrack { ptr })
    }
}

impl Drop for AssLibrary {
    fn drop(&mut self) {
        unsafe {
            twinsub_ass_set_log_cb(self.ptr.as_ptr(), None, std::ptr::null_mut());
            ass_library_done(self.ptr.as_ptr());
        }
    }
}

pub struct AssRenderer {
    ptr: NonNull<AssRendererRaw>,
}

impl AssRenderer {
    pub fn set_size(&mut self, width: u32, height: u32) {
        unsafe {
            ass_set_frame_size(self.ptr.as_ptr(), width as c_int, height as c_int);
            ass_set_storage_size(self.ptr.as_ptr(), width as c_int, height as c_int);
        }
    }

    pub fn set_fonts_autodetect(&mut self, force_update: bool) {
        let fallback_family = CStr::from_bytes_with_nul(b"sans-serif\0").unwrap();
        unsafe {
            ass_set_fonts(
                self.ptr.as_ptr(),
                std::ptr::null(),
                fallback_family.as_ptr(),
                ASS_FONTPROVIDER_AUTODETECT,
                std::ptr::null(),
                i32::from(force_update),
            );
        }
    }

    /// Render frame at `timestamp_ms`. Returns `(first_image_ptr, detect_change)`.
    pub fn render_frame(&mut self, track: &AssTrack, timestamp_ms: i64) -> (*const AssImage, bool) {
        let mut changed: c_int = 0;
        let head = unsafe {
            ass_render_frame(
                self.ptr.as_ptr(),
                track.ptr.as_ptr(),
                timestamp_ms,
                &mut changed,
            )
        };
        (head as *const AssImage, changed != 0)
    }
}

impl Drop for AssRenderer {
    fn drop(&mut self) {
        unsafe {
            ass_renderer_done(self.ptr.as_ptr());
        }
    }
}

pub struct AssTrack {
    ptr: NonNull<AssTrackRaw>,
}

impl Drop for AssTrack {
    fn drop(&mut self) {
        unsafe {
            ass_free_track(self.ptr.as_ptr());
        }
    }
}

pub fn platform_font_provider_name() -> &'static str {
    if cfg!(windows) {
        "directwrite"
    } else if cfg!(target_os = "macos") {
        "coretext"
    } else {
        "fontconfig"
    }
}
