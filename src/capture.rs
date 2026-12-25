//! Fast Win32 GDI screen capture + JPEG encoding + changed-frame diff calculation.

use std::io::Cursor;
use std::path::Path;
use std::time::Instant;

use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use image::{DynamicImage, ImageFormat, RgbImage, imageops::FilterType};
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct FrameResult {
    pub path: String,
    pub backend: String,
    pub grab_ms: f64,
    pub bytes: usize,
    pub physical_size: [i32; 2],
    pub image_size: [u32; 2],
    pub changed_ratio: f32,
}

#[derive(Default)]
pub struct ScreenCapturer {
    prev_thumb: Vec<u8>,
}

/// Downsample an RGB buffer into a tiny thumbnail for cheap diff checks (~43 KB vs ~6.2 MB).
fn make_thumb(rgb: &[u8]) -> Vec<u8> {
    let step = 3 * 48;
    let mut out = Vec::with_capacity(rgb.len() / step + 1);
    let mut i = 0usize;
    while i + 2 < rgb.len() {
        out.push(rgb[i]);
        out.push(rgb[i + 1]);
        out.push(rgb[i + 2]);
        i += step;
    }
    out
}

/// Fast diff ratio between consecutive RGB thumbnails.
#[must_use]
pub fn diff_ratio(prev: &[u8], curr: &[u8]) -> f32 {
    if prev.len() != curr.len() || prev.is_empty() {
        return 1.0;
    }
    let mut changed = 0usize;
    let mut total = 0usize;
    let mut i = 0usize;
    while i + 2 < curr.len() {
        let dr = u16::from(curr[i].abs_diff(prev[i]));
        let dg = u16::from(curr[i + 1].abs_diff(prev[i + 1]));
        let db = u16::from(curr[i + 2].abs_diff(prev[i + 2]));
        if (dr + dg + db) / 3 > 6 {
            changed += 1;
        }
        total += 1;
        i += 3;
    }
    if total == 0 {
        0.0
    } else {
        (changed as f32) / (total as f32)
    }
}

impl ScreenCapturer {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn capture_jpeg(
        &mut self,
        max_width: u32,
        quality: u8,
        save_path: &Path,
    ) -> Result<(FrameResult, String), String> {
        let t0 = Instant::now();
        let (pw, ph, rgb) = grab_primary_rgb()?;
        let grab_ms = (t0.elapsed().as_secs_f64() * 100_000.0).round() / 100.0;
        let thumb = make_thumb(&rgb);
        let changed = diff_ratio(&self.prev_thumb, &thumb);
        self.prev_thumb = thumb;

        let img_buf = RgbImage::from_raw(pw as u32, ph as u32, rgb)
            .ok_or_else(|| "Invalid RGB buffer dimensions".to_owned())?;
        let mut dyn_img = DynamicImage::ImageRgb8(img_buf);
        if max_width > 0 && dyn_img.width() > max_width {
            let new_h = ((u64::from(dyn_img.height()) * u64::from(max_width))
                / u64::from(dyn_img.width().max(1)))
            .max(1) as u32;
            dyn_img = dyn_img.resize_exact(max_width, new_h, FilterType::Triangle);
        }
        let image_size = [dyn_img.width(), dyn_img.height()];

        let mut jpg = Vec::with_capacity(64 * 1024);
        let encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpg, quality);
        dyn_img
            .write_with_encoder(encoder)
            .or_else(|_| {
                jpg.clear();
                dyn_img.write_to(&mut Cursor::new(&mut jpg), ImageFormat::Jpeg)
            })
            .map_err(|e| format!("JPEG encode failed: {e}"))?;

        if let Some(parent) = save_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(save_path, &jpg);

        let b64 = BASE64.encode(&jpg);
        let meta = FrameResult {
            path: save_path.display().to_string(),
            backend: "gdi-bitblt".to_owned(),
            grab_ms,
            bytes: jpg.len(),
            physical_size: [pw, ph],
            image_size,
            changed_ratio: (changed * 10_000.0).round() / 10_000.0,
        };
        Ok((meta, b64))
    }
}

#[cfg(windows)]
fn grab_primary_rgb() -> Result<(i32, i32, Vec<u8>), String> {
    use windows::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC,
        DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetDIBits, ReleaseDC, SRCCOPY, SelectObject,
    };
    use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};

    // SAFETY: Standard Win32 GDI BitBlt capture with balanced create/delete handles.
    unsafe {
        let w = GetSystemMetrics(SM_CXSCREEN).max(1);
        let h = GetSystemMetrics(SM_CYSCREEN).max(1);
        let hdc_screen = GetDC(None);
        if hdc_screen.is_invalid() {
            return Err("GetDC(None) failed".into());
        }
        let hdc_mem = CreateCompatibleDC(Some(hdc_screen));
        let hbmp = CreateCompatibleBitmap(hdc_screen, w, h);
        let old = SelectObject(hdc_mem, hbmp.into());

        let blit_ok = BitBlt(hdc_mem, 0, 0, w, h, Some(hdc_screen), 0, 0, SRCCOPY).is_ok();
        let mut bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h, // top-down DIB
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bgra = vec![0u8; (w as usize) * (h as usize) * 4];
        let lines = GetDIBits(
            hdc_mem,
            hbmp,
            0,
            h as u32,
            Some(bgra.as_mut_ptr().cast()),
            &mut bi,
            DIB_RGB_COLORS,
        );

        SelectObject(hdc_mem, old);
        let _ = DeleteObject(hbmp.into());
        let _ = DeleteDC(hdc_mem);
        ReleaseDC(None, hdc_screen);

        if !blit_ok || lines == 0 {
            return Err("BitBlt/GetDIBits failed".into());
        }

        let mut rgb = Vec::with_capacity((w as usize) * (h as usize) * 3);
        for px in bgra.as_chunks::<4>().0 {
            rgb.push(px[2]);
            rgb.push(px[1]);
            rgb.push(px[0]);
        }
        Ok((w, h, rgb))
    }
}

#[cfg(not(windows))]
fn grab_primary_rgb() -> Result<(i32, i32, Vec<u8>), String> {
    Err("Screen capture is only supported on Windows".into())
}
