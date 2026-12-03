//! Banner: your own word in chunky pixel letters over a drifting heat map.
//! The heat flares up wherever the cursor is when following the mouse.

use std::mem::zeroed;
use std::ptr::null_mut;

use windows_sys::Win32::Foundation::{RECT, SIZE};
use windows_sys::Win32::Graphics::Gdi::*;

use super::*;

const N: usize = 128;

pub struct Banner {
    text: String,
    img: Img,
    /// Per pixel: 0 = background, 1 = letter outline, 2 = letter inside, 3 = shadow.
    mask: Vec<u8>,
    heat: Vec<f32>,
    pal: Vec<[u8; 3]>,
    rng: Rng,
    pointer: Option<(f32, f32)>,
    hot: (f32, f32, f32),
    glitch_left: f32,
    next_glitch: f32,
    last_t: f32,
}

impl Banner {
    pub fn new(text: &str, aspect: f32, detail: usize) -> Banner {
        let (w, h) = size(aspect, detail, 180, 320);
        let text: String = text.trim().chars().take(24).collect();
        let text = if text.is_empty() { "PHOSPHOR".to_string() } else { text };
        let mask = build_mask(&text, w, h);
        Banner {
            text,
            img: Img::new(w, h),
            mask,
            heat: noise_texture(N, 4.0, 4, 61),
            pal: palette(&[
                (0.0, [4.0, 30.0, 10.0]),
                (0.3, [30.0, 110.0, 30.0]),
                (0.5, [110.0, 170.0, 40.0]),
                (0.65, [230.0, 210.0, 50.0]),
                (0.8, [240.0, 110.0, 30.0]),
                (1.0, [210.0, 24.0, 24.0]),
            ]),
            rng: Rng(0x7777_1111),
            pointer: None,
            hot: (0.5, 0.5, 0.0),
            glitch_left: 0.0,
            next_glitch: 5.0,
            last_t: 0.0,
        }
    }
}

/// Renders the text small and without smoothing, then scales it up with
/// nearest-neighbour so every font pixel becomes a crisp block.
fn build_mask(text: &str, w: usize, h: usize) -> Vec<u8> {
    let small_h = 13i32;
    let wide: Vec<u16> = text.encode_utf16().collect();
    let (sw, sh, bits) = unsafe {
        let dc = CreateCompatibleDC(null_mut());
        let face: Vec<u16> = "Consolas".encode_utf16().chain(Some(0)).collect();
        let font = CreateFontW(
            -small_h,
            0,
            0,
            0,
            FW_BOLD as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            OUT_TT_PRECIS as u32,
            CLIP_DEFAULT_PRECIS as u32,
            NONANTIALIASED_QUALITY as u32,
            0,
            face.as_ptr(),
        );
        let old_font = SelectObject(dc, font);
        let mut sz: SIZE = zeroed();
        GetTextExtentPoint32W(dc, wide.as_ptr(), wide.len() as i32, &mut sz);
        let (sw, sh) = (sz.cx.max(1) + 2, sz.cy.max(1) + 2);
        let mut bmi: BITMAPINFO = zeroed();
        bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = sw;
        bmi.bmiHeader.biHeight = -sh;
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        let mut px = null_mut();
        let bmp = CreateDIBSection(dc, &bmi, DIB_RGB_COLORS, &mut px, null_mut(), 0);
        let old_bmp = SelectObject(dc, bmp);
        SetTextColor(dc, 0x00ff_ffff);
        SetBkColor(dc, 0);
        SetBkMode(dc, OPAQUE as _);
        let r = RECT {
            left: 1,
            top: 1,
            right: sw,
            bottom: sh,
        };
        ExtTextOutW(dc, 1, 1, ETO_OPAQUE, &r, wide.as_ptr(), wide.len() as u32, null_mut());
        GdiFlush();
        let raw = std::slice::from_raw_parts(px as *const u32, (sw * sh) as usize);
        let bits: Vec<bool> = raw.iter().map(|&p| (p >> 8) & 0xff > 100).collect();
        SelectObject(dc, old_bmp);
        SelectObject(dc, old_font);
        DeleteObject(bmp);
        DeleteObject(font);
        DeleteDC(dc);
        (sw as usize, sh as usize, bits)
    };
    // Trim empty rows/columns.
    let (mut x0, mut y0, mut x1, mut y1) = (sw, sh, 0, 0);
    for y in 0..sh {
        for x in 0..sw {
            if bits[y * sw + x] {
                x0 = x0.min(x);
                x1 = x1.max(x);
                y0 = y0.min(y);
                y1 = y1.max(y);
            }
        }
    }
    let mut mask = vec![0u8; w * h];
    if x0 > x1 {
        return mask;
    }
    let (tw, th) = (x1 - x0 + 1, y1 - y0 + 1);
    let block = ((w as f32 * 0.88) / tw as f32)
        .min((h as f32 * 0.42) / th as f32)
        .max(1.0);
    let (ow, oh) = (tw as f32 * block, th as f32 * block);
    let (ox, oy) = ((w as f32 - ow) * 0.5, (h as f32 - oh) * 0.5);
    let on = |x: i32, y: i32| -> bool {
        if x < 0 || y < 0 || x as usize >= tw || y as usize >= th {
            return false;
        }
        bits[(y as usize + y0) * sw + x as usize + x0]
    };
    let border = (block * 0.34).max(1.0);
    for y in 0..h {
        for x in 0..w {
            let fx = (x as f32 + 0.5 - ox) / block;
            let fy = (y as f32 + 0.5 - oy) / block;
            let (cx, cy) = (fx.floor() as i32, fy.floor() as i32);
            if on(cx, cy) {
                // Outline where the block touches the outside of the letter.
                let (lx, ly) = ((fx - cx as f32) * block, (fy - cy as f32) * block);
                let edge = (!on(cx - 1, cy) && lx < border)
                    || (!on(cx + 1, cy) && lx > block - border)
                    || (!on(cx, cy - 1) && ly < border)
                    || (!on(cx, cy + 1) && ly > block - border);
                mask[y * w + x] = if edge { 1 } else { 2 };
            } else {
                let (sx, sy) = ((fx - 0.45).floor() as i32, (fy - 0.45).floor() as i32);
                if on(sx, sy) {
                    mask[y * w + x] = 3;
                }
            }
        }
    }
    mask
}

impl Source for Banner {
    fn advance(&mut self, t: f64) -> Result<bool, String> {
        let t = t as f32;
        let dt = (t - self.last_t).clamp(0.0, 0.25);
        self.last_t = t;
        let (w, h) = (self.img.w, self.img.h);
        let (wf, hf) = (w as f32, h as f32);
        match self.pointer {
            Some((px, py)) => {
                let moved = ((px - self.hot.0).powi(2) + (py - self.hot.1).powi(2)).sqrt();
                self.hot.0 += (px - self.hot.0) * 0.25;
                self.hot.1 += (py - self.hot.1) * 0.25;
                self.hot.2 = (self.hot.2 + moved * 3.0).min(1.0) * 0.985 + 0.004;
            }
            None => self.hot.2 *= 0.95,
        }
        let (hx, hy, ha) = (self.hot.0 * wf, self.hot.1 * hf, self.hot.2.min(1.0));
        let hs = 1.0 / (hf * 0.25).powi(2);
        let scale_uv = 1.0 / hf * 0.55;
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                let (u, v) = (x as f32 * scale_uv, y as f32 * scale_uv);
                let a = sample_wrap(&self.heat, N, u + t * 0.03, v + t * 0.015);
                let b = sample_wrap(&self.heat, N, u * 1.7 - t * 0.02 + 0.3, v * 1.7 + t * 0.025);
                let mut heat = (a * 0.65 + b * 0.5 - 0.1).clamp(0.0, 1.0);
                if ha > 0.01 {
                    let d2 = (x as f32 - hx).powi(2) + (y as f32 - hy).powi(2);
                    heat = (heat + ha * 0.7 * (-d2 * hs).exp()).min(1.0);
                }
                let bgc = self.pal[(heat * 255.0) as usize];
                let c: Rgb = match self.mask[i] {
                    1 => [245.0, 245.0, 240.0],
                    2 => {
                        let scan = if y % 2 == 0 { 1.0 } else { 0.7 };
                        [26.0 * scan, 28.0 * scan, 26.0 * scan]
                    }
                    3 => scale([bgc[0] as f32, bgc[1] as f32, bgc[2] as f32], 0.25),
                    _ => [bgc[0] as f32, bgc[1] as f32, bgc[2] as f32],
                };
                put(&mut self.img.rgb, i, c);
            }
        }
        if self.glitch_left > 0.0 {
            self.glitch_left -= dt;
            glitch(&mut self.img, &mut self.rng, 1.0);
        } else if t >= self.next_glitch {
            self.glitch_left = self.rng.range(0.08, 0.25);
            self.next_glitch = t + self.rng.range(5.0, 12.0);
        }
        Ok(true)
    }
    fn image(&self) -> &Img {
        &self.img
    }
    fn next_due(&self) -> Option<f64> {
        None
    }
    fn animated(&self) -> bool {
        true
    }
    fn describe(&self) -> String {
        format!("Built-in · Banner \u{201c}{}\u{201d}", self.text)
    }
    fn set_pointer(&mut self, p: Option<(f32, f32)>) {
        self.pointer = p;
    }
    fn uses_pointer(&self) -> bool {
        true
    }
}
