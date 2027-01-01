pub mod fonts;
pub mod png_export;
pub mod protocol;
pub mod shm;
pub mod supervisor;

pub use fonts::{SystemFontIndex, extract_requested_fonts_from_ass};
pub use png_export::{BackdropMode, composite_over_backdrop, encode_rgba_to_png, unpremultiply_rgba_pixel};
pub use protocol::{
    HostMessage, MAX_CANVAS_PIXELS, MAX_FRAME_BYTES, NUM_SHM_SLOTS, PROTOCOL_MAGIC,
    PROTOCOL_VERSION, Rect, WorkerMessage,
};
pub use shm::SharedFrameBuffer;
pub use supervisor::{
    RenderClientError, RenderFrameRequest, RenderWorkerSupervisor, RenderedDirtyFrame,
    RenderedFrame, WorkerConfig,
};
