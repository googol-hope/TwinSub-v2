use std::io::{self, Read, Write};

use serde::{Deserialize, Serialize};
use thiserror::Error;

pub const PROTOCOL_MAGIC: [u8; 4] = *b"TSRW";
pub const PROTOCOL_VERSION: u16 = 1;
pub const MAX_FRAME_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_CANVAS_PIXELS: usize = 8_388_608; // 8 MP (e.g. 4K UHD 3840x2160 = 8,294,400)
pub const NUM_SHM_SLOTS: u8 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl Rect {
    pub fn is_empty(self) -> bool {
        self.width == 0 || self.height == 0
    }

    pub fn union(self, other: Self) -> Self {
        if self.is_empty() {
            return other;
        }
        if other.is_empty() {
            return self;
        }
        let x0 = self.x.min(other.x);
        let y0 = self.y.min(other.y);
        let x1 = self.x.saturating_add(self.width).max(other.x.saturating_add(other.width));
        let y1 = self.y.saturating_add(self.height).max(other.y.saturating_add(other.height));
        Self {
            x: x0,
            y: y0,
            width: x1 - x0,
            height: y1 - y0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostMessage {
    Init {
        shm_name: String,
        slot_capacity_bytes: u32,
        num_slots: u8,
    },
    Render {
        generation: u64,
        slot_index: u8,
        width: u32,
        height: u32,
        timestamp_ms: i64,
        refresh_fonts: bool,
        crop_rect: Option<Rect>,
        ass_utf8: Vec<u8>,
    },
    Shutdown,
    /// Only honored when the worker is started with `TWINSUB_WORKER_ALLOW_TEST_HOOKS=1`.
    TestSimulateHang {
        sleep_ms: u32,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkerMessage {
    Ready {
        libass_version: u32,
        font_provider: String,
    },
    Rendered {
        generation: u64,
        slot_index: u8,
        width: u32,
        height: u32,
        dirty_rect: Option<Rect>,
        changed: bool,
        render_time_us: u64,
        warnings: Vec<String>,
    },
    Error {
        generation: u64,
        code: u32,
        message: String,
    },
}

#[derive(Debug, Error)]
pub enum ProtocolError {
    #[error("I/O error: {0}")]
    Io(#[from] io::Error),
    #[error("Frame length {0} exceeds maximum {MAX_FRAME_BYTES}")]
    FrameTooLarge(usize),
    #[error("Malformed IPC frame: {0}")]
    Malformed(String),
}

const HOST_INIT: u8 = 1;
const HOST_RENDER: u8 = 2;
const HOST_SHUTDOWN: u8 = 3;
const HOST_TEST_HANG: u8 = 250;

const WORKER_READY: u8 = 1;
const WORKER_RENDERED: u8 = 2;
const WORKER_ERROR: u8 = 3;

fn put_u8(buf: &mut Vec<u8>, v: u8) {
    buf.push(v);
}
fn put_u16(buf: &mut Vec<u8>, v: u16) {
    buf.extend_from_slice(&v.to_le_bytes());
}
fn put_u32(buf: &mut Vec<u8>, v: u32) {
    buf.extend_from_slice(&v.to_le_bytes());
}
fn put_u64(buf: &mut Vec<u8>, v: u64) {
    buf.extend_from_slice(&v.to_le_bytes());
}
fn put_i64(buf: &mut Vec<u8>, v: i64) {
    buf.extend_from_slice(&v.to_le_bytes());
}
fn put_bytes(buf: &mut Vec<u8>, data: &[u8]) -> Result<(), ProtocolError> {
    let len = u32::try_from(data.len()).map_err(|_| ProtocolError::FrameTooLarge(data.len()))?;
    put_u32(buf, len);
    buf.extend_from_slice(data);
    Ok(())
}
fn put_str(buf: &mut Vec<u8>, s: &str) -> Result<(), ProtocolError> {
    put_bytes(buf, s.as_bytes())
}
fn put_opt_rect(buf: &mut Vec<u8>, r: Option<Rect>) {
    match r {
        Some(rect) => {
            put_u8(buf, 1);
            put_u32(buf, rect.x);
            put_u32(buf, rect.y);
            put_u32(buf, rect.width);
            put_u32(buf, rect.height);
        }
        None => put_u8(buf, 0),
    }
}

struct Cursor<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }
    fn take(&mut self, n: usize) -> Result<&'a [u8], ProtocolError> {
        let end = self
            .pos
            .checked_add(n)
            .ok_or_else(|| ProtocolError::Malformed("integer overflow".into()))?;
        if end > self.data.len() {
            return Err(ProtocolError::Malformed("unexpected end of frame".into()));
        }
        let s = &self.data[self.pos..end];
        self.pos = end;
        Ok(s)
    }
    fn u8(&mut self) -> Result<u8, ProtocolError> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> Result<u16, ProtocolError> {
        let b = self.take(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }
    fn u32(&mut self) -> Result<u32, ProtocolError> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn u64(&mut self) -> Result<u64, ProtocolError> {
        let b = self.take(8)?;
        Ok(u64::from_le_bytes(b.try_into().unwrap()))
    }
    fn i64(&mut self) -> Result<i64, ProtocolError> {
        let b = self.take(8)?;
        Ok(i64::from_le_bytes(b.try_into().unwrap()))
    }
    fn bytes(&mut self) -> Result<Vec<u8>, ProtocolError> {
        let len = self.u32()? as usize;
        if len > MAX_FRAME_BYTES {
            return Err(ProtocolError::FrameTooLarge(len));
        }
        Ok(self.take(len)?.to_vec())
    }
    fn string(&mut self) -> Result<String, ProtocolError> {
        let raw = self.bytes()?;
        String::from_utf8(raw).map_err(|e| ProtocolError::Malformed(format!("invalid UTF-8: {e}")))
    }
    fn opt_rect(&mut self) -> Result<Option<Rect>, ProtocolError> {
        match self.u8()? {
            0 => Ok(None),
            1 => Ok(Some(Rect {
                x: self.u32()?,
                y: self.u32()?,
                width: self.u32()?,
                height: self.u32()?,
            })),
            v => Err(ProtocolError::Malformed(format!("invalid opt_rect tag: {v}"))),
        }
    }
}

pub fn encode_host_message(msg: &HostMessage) -> Result<Vec<u8>, ProtocolError> {
    let mut buf = Vec::with_capacity(64);
    buf.extend_from_slice(&PROTOCOL_MAGIC);
    put_u16(&mut buf, PROTOCOL_VERSION);
    match msg {
        HostMessage::Init {
            shm_name,
            slot_capacity_bytes,
            num_slots,
        } => {
            put_u8(&mut buf, HOST_INIT);
            put_str(&mut buf, shm_name)?;
            put_u32(&mut buf, *slot_capacity_bytes);
            put_u8(&mut buf, *num_slots);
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
            put_u8(&mut buf, HOST_RENDER);
            put_u64(&mut buf, *generation);
            put_u8(&mut buf, *slot_index);
            put_u32(&mut buf, *width);
            put_u32(&mut buf, *height);
            put_i64(&mut buf, *timestamp_ms);
            put_u8(&mut buf, u8::from(*refresh_fonts));
            put_opt_rect(&mut buf, *crop_rect);
            put_bytes(&mut buf, ass_utf8)?;
        }
        HostMessage::Shutdown => {
            put_u8(&mut buf, HOST_SHUTDOWN);
        }
        HostMessage::TestSimulateHang { sleep_ms } => {
            put_u8(&mut buf, HOST_TEST_HANG);
            put_u32(&mut buf, *sleep_ms);
        }
    }
    if buf.len() > MAX_FRAME_BYTES {
        return Err(ProtocolError::FrameTooLarge(buf.len()));
    }
    Ok(buf)
}

pub fn decode_host_message(payload: &[u8]) -> Result<HostMessage, ProtocolError> {
    let mut c = Cursor::new(payload);
    let magic = c.take(4)?;
    if magic != PROTOCOL_MAGIC {
        return Err(ProtocolError::Malformed("bad protocol magic".into()));
    }
    let ver = c.u16()?;
    if ver != PROTOCOL_VERSION {
        return Err(ProtocolError::Malformed(format!("unsupported version {ver}")));
    }
    let tag = c.u8()?;
    match tag {
        HOST_INIT => Ok(HostMessage::Init {
            shm_name: c.string()?,
            slot_capacity_bytes: c.u32()?,
            num_slots: c.u8()?,
        }),
        HOST_RENDER => Ok(HostMessage::Render {
            generation: c.u64()?,
            slot_index: c.u8()?,
            width: c.u32()?,
            height: c.u32()?,
            timestamp_ms: c.i64()?,
            refresh_fonts: c.u8()? != 0,
            crop_rect: c.opt_rect()?,
            ass_utf8: c.bytes()?,
        }),
        HOST_SHUTDOWN => Ok(HostMessage::Shutdown),
        HOST_TEST_HANG => Ok(HostMessage::TestSimulateHang { sleep_ms: c.u32()? }),
        other => Err(ProtocolError::Malformed(format!("unknown host tag {other}"))),
    }
}

pub fn encode_worker_message(msg: &WorkerMessage) -> Result<Vec<u8>, ProtocolError> {
    let mut buf = Vec::with_capacity(64);
    buf.extend_from_slice(&PROTOCOL_MAGIC);
    put_u16(&mut buf, PROTOCOL_VERSION);
    match msg {
        WorkerMessage::Ready {
            libass_version,
            font_provider,
        } => {
            put_u8(&mut buf, WORKER_READY);
            put_u32(&mut buf, *libass_version);
            put_str(&mut buf, font_provider)?;
        }
        WorkerMessage::Rendered {
            generation,
            slot_index,
            width,
            height,
            dirty_rect,
            changed,
            render_time_us,
            warnings,
        } => {
            put_u8(&mut buf, WORKER_RENDERED);
            put_u64(&mut buf, *generation);
            put_u8(&mut buf, *slot_index);
            put_u32(&mut buf, *width);
            put_u32(&mut buf, *height);
            put_opt_rect(&mut buf, *dirty_rect);
            put_u8(&mut buf, u8::from(*changed));
            put_u64(&mut buf, *render_time_us);
            let wc = warnings.len().min(64);
            put_u16(&mut buf, wc as u16);
            for w in warnings.iter().take(wc) {
                put_str(&mut buf, w)?;
            }
        }
        WorkerMessage::Error {
            generation,
            code,
            message,
        } => {
            put_u8(&mut buf, WORKER_ERROR);
            put_u64(&mut buf, *generation);
            put_u32(&mut buf, *code);
            put_str(&mut buf, message)?;
        }
    }
    if buf.len() > MAX_FRAME_BYTES {
        return Err(ProtocolError::FrameTooLarge(buf.len()));
    }
    Ok(buf)
}

pub fn decode_worker_message(payload: &[u8]) -> Result<WorkerMessage, ProtocolError> {
    let mut c = Cursor::new(payload);
    let magic = c.take(4)?;
    if magic != PROTOCOL_MAGIC {
        return Err(ProtocolError::Malformed("bad protocol magic".into()));
    }
    let ver = c.u16()?;
    if ver != PROTOCOL_VERSION {
        return Err(ProtocolError::Malformed(format!("unsupported version {ver}")));
    }
    let tag = c.u8()?;
    match tag {
        WORKER_READY => Ok(WorkerMessage::Ready {
            libass_version: c.u32()?,
            font_provider: c.string()?,
        }),
        WORKER_RENDERED => {
            let generation = c.u64()?;
            let slot_index = c.u8()?;
            let width = c.u32()?;
            let height = c.u32()?;
            let dirty_rect = c.opt_rect()?;
            let changed = c.u8()? != 0;
            let render_time_us = c.u64()?;
            let count = c.u16()? as usize;
            if count > 64 {
                return Err(ProtocolError::Malformed("too many warnings".into()));
            }
            let mut warnings = Vec::with_capacity(count);
            for _ in 0..count {
                warnings.push(c.string()?);
            }
            Ok(WorkerMessage::Rendered {
                generation,
                slot_index,
                width,
                height,
                dirty_rect,
                changed,
                render_time_us,
                warnings,
            })
        }
        WORKER_ERROR => Ok(WorkerMessage::Error {
            generation: c.u64()?,
            code: c.u32()?,
            message: c.string()?,
        }),
        other => Err(ProtocolError::Malformed(format!("unknown worker tag {other}"))),
    }
}

pub fn write_frame<W: Write>(writer: &mut W, payload: &[u8]) -> Result<(), ProtocolError> {
    if payload.len() > MAX_FRAME_BYTES {
        return Err(ProtocolError::FrameTooLarge(payload.len()));
    }
    let len = payload.len() as u32;
    writer.write_all(&len.to_le_bytes())?;
    writer.write_all(payload)?;
    writer.flush()?;
    Ok(())
}

pub fn read_frame<R: Read>(reader: &mut R) -> Result<Vec<u8>, ProtocolError> {
    let mut len_buf = [0u8; 4];
    reader.read_exact(&mut len_buf)?;
    let len = u32::from_le_bytes(len_buf) as usize;
    if len == 0 || len > MAX_FRAME_BYTES {
        return Err(ProtocolError::FrameTooLarge(len));
    }
    let mut buf = vec![0u8; len];
    reader.read_exact(&mut buf)?;
    Ok(buf)
}
