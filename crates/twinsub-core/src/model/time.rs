use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Centiseconds(pub u32);

impl Centiseconds {
    /// Convert milliseconds to ASS centiseconds with half-up rounding: `(ms + 5) / 10`.
    pub fn from_ms_rounded(ms: u64) -> Self {
        Self(((ms.saturating_add(5)) / 10) as u32)
    }

    pub fn to_ms(self) -> u64 {
        self.0 as u64 * 10
    }

    pub fn abs_diff(self, other: Self) -> u32 {
        self.0.abs_diff(other.0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimeRange {
    pub start: Centiseconds,
    pub end: Centiseconds,
    /// Original raw ASS timestamp string for byte-exact passthrough/preservation.
    pub raw_start: Option<String>,
    pub raw_end: Option<String>,
}

impl TimeRange {
    pub fn new(start: Centiseconds, end: Centiseconds) -> Self {
        Self {
            start,
            end,
            raw_start: None,
            raw_end: None,
        }
    }

    pub fn duration_cs(&self) -> u32 {
        self.end.0.saturating_sub(self.start.0)
    }

    pub fn overlap_cs(&self, other: &TimeRange) -> u32 {
        let s = self.start.0.max(other.start.0);
        let e = self.end.0.min(other.end.0);
        e.saturating_sub(s)
    }

    pub fn overlap_ratio(&self, other: &TimeRange) -> f32 {
        let min_dur = self.duration_cs().min(other.duration_cs());
        if min_dur == 0 {
            return 0.0;
        }
        self.overlap_cs(other) as f32 / min_dur as f32
    }

    pub fn start_str(&self) -> String {
        self.raw_start
            .clone()
            .unwrap_or_else(|| format_ass_time(self.start))
    }

    pub fn end_str(&self) -> String {
        self.raw_end
            .clone()
            .unwrap_or_else(|| format_ass_time(self.end))
    }

    pub fn contains(&self, t: Centiseconds) -> bool {
        t >= self.start && t < self.end
    }
}

/// Format centiseconds as ASS timestamp `H:MM:SS.cc`.
pub fn format_ass_time(cs: Centiseconds) -> String {
    let total_cs = cs.0;
    let c = total_cs % 100;
    let total_s = total_cs / 100;
    let s = total_s % 60;
    let total_m = total_s / 60;
    let m = total_m % 60;
    let h = total_m / 60;
    format!("{h}:{m:02}:{s:02}.{c:02}")
}

/// Parse ASS timestamp `H:MM:SS.cc` (tolerates 1-3 fractional digits and comma separator).
pub fn parse_ass_time(input: &str) -> Option<Centiseconds> {
    let s = input.trim();
    let mut parts = s.split(':');
    let h: u32 = parts.next()?.trim().parse().ok()?;
    let m: u32 = parts.next()?.trim().parse().ok()?;
    let sec_part = parts.next()?.trim();
    if parts.next().is_some() {
        return None;
    }

    let (sec_str, frac_str) = if let Some((a, b)) = sec_part.split_once('.') {
        (a, b)
    } else if let Some((a, b)) = sec_part.split_once(',') {
        (a, b)
    } else {
        (sec_part, "0")
    };

    let sec: u32 = sec_str.trim().parse().ok()?;
    let cs = parse_fraction_to_cs(frac_str.trim())?;
    let total = (((h * 60 + m) * 60) + sec) * 100 + cs;
    Some(Centiseconds(total))
}

fn parse_fraction_to_cs(frac: &str) -> Option<u32> {
    if frac.is_empty() {
        return Some(0);
    }
    if !frac.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    match frac.len() {
        1 => Some(frac.parse::<u32>().ok()? * 10),
        2 => Some(frac.parse::<u32>().ok()?),
        3 => {
            let ms = frac.parse::<u64>().ok()?;
            Some(((ms + 5) / 10) as u32)
        }
        _ => {
            let first3 = frac.get(..3)?;
            let ms = first3.parse::<u64>().ok()?;
            Some(((ms + 5) / 10) as u32)
        }
    }
}

/// Parse SRT/WebVTT timestamp to milliseconds.
/// Supports `HH:MM:SS,mmm`, `HH:MM:SS.mmm`, `MM:SS.mmm`, and 1–3 fractional digits.
pub fn parse_srt_time_ms(input: &str) -> Option<u64> {
    let s = input.trim();
    let parts: Vec<&str> = s.split(':').collect();
    let (h, m, sec_part) = match parts.len() {
        3 => (
            parts[0].trim().parse::<u64>().ok()?,
            parts[1].trim().parse::<u64>().ok()?,
            parts[2].trim(),
        ),
        2 => (
            0u64,
            parts[0].trim().parse::<u64>().ok()?,
            parts[1].trim(),
        ),
        _ => return None,
    };

    let (sec_str, frac_str) = if let Some((a, b)) = sec_part.split_once(',') {
        (a, b)
    } else if let Some((a, b)) = sec_part.split_once('.') {
        (a, b)
    } else {
        (sec_part, "0")
    };

    let sec: u64 = sec_str.trim().parse().ok()?;
    let frac = frac_str.trim();
    let ms: u64 = if frac.is_empty() {
        0
    } else if !frac.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    } else {
        match frac.len() {
            1 => frac.parse::<u64>().ok()? * 100,
            2 => frac.parse::<u64>().ok()? * 10,
            3 => frac.parse::<u64>().ok()?,
            _ => frac.get(..3)?.parse::<u64>().ok()?,
        }
    };

    Some((((h * 60 + m) * 60) + sec) * 1000 + ms)
}
