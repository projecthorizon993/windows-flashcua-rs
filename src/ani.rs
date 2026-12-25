//! Lightweight RIFF/ACON `.ani` and PNG-in-`.cur` cursor frame parser.

use std::io;
use std::path::Path;

use image::{DynamicImage, imageops::FilterType};

#[derive(Debug, Clone)]
#[expect(dead_code, reason = "fields will be consumed by the overlay renderer")]
pub struct CursorFrame {
    pub rgba: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub duration_ms: u32,
}

#[derive(Debug, Clone)]
pub struct AnimatedCursor {
    pub frames: Vec<CursorFrame>,
    pub hotspot_x: u16,
    pub hotspot_y: u16,
}

fn read_u16(buf: &[u8], off: usize) -> Option<u16> {
    buf.get(off..off + 2)
        .map(|b| u16::from_le_bytes([b[0], b[1]]))
}

fn read_u32(buf: &[u8], off: usize) -> Option<u32> {
    buf.get(off..off + 4)
        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

pub fn extract_cur_image(cur: &[u8], target_size: u32) -> Option<(DynamicImage, u16, u16)> {
    if cur.len() < 22 {
        return None;
    }
    let img_type = read_u16(cur, 2)?;
    let count = usize::from(read_u16(cur, 4)?);
    if !matches!(img_type, 1 | 2) || count == 0 {
        return None;
    }

    let mut best: Option<(u16, u16, &[u8], u32)> = None;
    for i in 0..count {
        let off = 6 + i * 16;
        if off + 16 > cur.len() {
            break;
        }
        let w = if cur[off] == 0 {
            256
        } else {
            u32::from(cur[off])
        };
        let h = if cur[off + 1] == 0 {
            256
        } else {
            u32::from(cur[off + 1])
        };
        let hx = if img_type == 2 {
            read_u16(cur, off + 4).unwrap_or(0)
        } else {
            0
        };
        let hy = if img_type == 2 {
            read_u16(cur, off + 6).unwrap_or(0)
        } else {
            0
        };
        let sz = read_u32(cur, off + 8)? as usize;
        let img_off = read_u32(cur, off + 12)? as usize;
        let Some(slice) = cur.get(img_off..img_off.saturating_add(sz)) else {
            continue;
        };
        let dim = w.max(h);
        let penalty = if dim >= target_size { 0 } else { 100 };
        let score = dim.abs_diff(target_size) + penalty;
        if best.is_none_or(|(_, _, _, best_score)| score < best_score) {
            best = Some((hx, hy, slice, score));
        }
    }

    let (hx, hy, payload, _) = best?;
    let img = if payload.starts_with(b"\x89PNG\r\n\x1a\n") {
        image::load_from_memory_with_format(payload, image::ImageFormat::Png).ok()?
    } else {
        image::load_from_memory(cur).ok()?
    };
    Some((img, hx, hy))
}

pub fn load_ani(path: &Path, target_size: u32) -> io::Result<AnimatedCursor> {
    let data = std::fs::read(path)?;
    if data.get(0..4) != Some(b"RIFF") || data.get(8..12) != Some(b"ACON") {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Not a RIFF/ACON .ani file",
        ));
    }

    let mut pos = 12usize;
    let mut default_jif = 6u32;
    let mut rates: Vec<u32> = Vec::new();
    let mut seq: Vec<usize> = Vec::new();
    let mut icons: Vec<&[u8]> = Vec::new();

    while pos + 8 <= data.len() {
        let cid = &data[pos..pos + 4];
        let sz = read_u32(&data, pos + 4).unwrap_or(0) as usize;
        let start = pos + 8;
        let end = start.saturating_add(sz).min(data.len());
        let payload = &data[start..end];
        pos = end + (sz & 1);

        match cid {
            b"anih" if payload.len() >= 32 => {
                if let Some(rate) = read_u32(payload, 28)
                    && rate > 0
                {
                    default_jif = rate;
                }
            }
            b"rate" => {
                rates = payload
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|c| u32::from_le_bytes(*c))
                    .collect();
            }
            b"seq " => {
                seq = payload
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|c| u32::from_le_bytes(*c) as usize)
                    .collect();
            }
            b"LIST" if payload.get(0..4) == Some(b"fram") => {
                let mut lp = 4usize;
                while lp + 8 <= payload.len() {
                    let scid = &payload[lp..lp + 4];
                    let ssz = read_u32(payload, lp + 4).unwrap_or(0) as usize;
                    let s_start = lp + 8;
                    let s_end = s_start.saturating_add(ssz).min(payload.len());
                    if scid == b"icon" {
                        icons.push(&payload[s_start..s_end]);
                    }
                    lp = s_end + (ssz & 1);
                }
            }
            _ => {}
        }
    }

    let order: Vec<usize> = if seq.is_empty() {
        (0..icons.len()).collect()
    } else {
        seq
    };

    let mut frames = Vec::with_capacity(order.len());
    let mut hx0 = 0u16;
    let mut hy0 = 0u16;

    for (step_idx, frame_idx) in order.into_iter().enumerate() {
        let Some(raw_icon) = icons.get(frame_idx) else {
            continue;
        };
        let Some((mut img, hx, hy)) = extract_cur_image(raw_icon, target_size) else {
            continue;
        };
        if frames.is_empty() {
            hx0 = hx;
            hy0 = hy;
        }
        if img.width().max(img.height()) != target_size {
            img = img.resize(target_size, target_size, FilterType::Lanczos3);
        }
        let rgba = img.to_rgba8();
        let (width, height) = rgba.dimensions();
        let jif = rates.get(step_idx).copied().unwrap_or(default_jif);
        let duration_ms = (jif.saturating_mul(1000) / 60).max(16);
        frames.push(CursorFrame {
            rgba: rgba.into_raw(),
            width,
            height,
            duration_ms,
        });
    }

    Ok(AnimatedCursor {
        frames,
        hotspot_x: hx0,
        hotspot_y: hy0,
    })
}
