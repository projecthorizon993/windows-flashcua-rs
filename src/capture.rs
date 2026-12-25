//! Screen capture metadata & fast changed-frame diff calculation.

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[expect(dead_code, reason = "used once DXGI capture loop is wired")]
pub struct FrameMeta {
    pub backend: String,
    pub physical_size: [i32; 2],
    pub image_size: [u32; 2],
    pub changed_ratio: f32,
}

/// Fast downsampled diff ratio between consecutive RGB frames.
#[must_use]
#[expect(dead_code, reason = "used once DXGI capture loop is wired")]
pub fn diff_ratio(prev: &[u8], curr: &[u8]) -> f32 {
    if prev.len() != curr.len() || prev.is_empty() {
        return 1.0;
    }
    let step = 3 * 16;
    let mut changed = 0usize;
    let mut total = 0usize;
    let mut i = 0usize;
    while i + 2 < curr.len() {
        let dr = curr[i].abs_diff(prev[i]) as u16;
        let dg = curr[i + 1].abs_diff(prev[i + 1]) as u16;
        let db = curr[i + 2].abs_diff(prev[i + 2]) as u16;
        if (dr + dg + db) / 3 > 6 {
            changed += 1;
        }
        total += 1;
        i += step;
    }
    if total == 0 {
        0.0
    } else {
        (changed as f32) / (total as f32)
    }
}
