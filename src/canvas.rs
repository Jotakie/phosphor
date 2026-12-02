//! Software compositor. Each glyph is rasterized once (with GDI) into a list
//! of covered pixels; every frame we just stamp those into a 32-bit buffer.
//! The cost stays the same no matter how many colors are on screen.
//!
//! Glow is a bloom computed on the small cell grid, blurred, then upsampled
//! once, so it costs about the same as one full-screen pass.

use std::mem::zeroed;
use std::ptr::null_mut;

use windows_sys::Win32::Foundation::SIZE;
use windows_sys::Win32::Graphics::Gdi::*;

use crate::pipeline::{glyph_table, Cells};
use crate::settings::Profile;
use crate::win::wide;

/// Where the character grid sits on the canvas.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    pub w: usize,
    pub h: usize,
    pub pitch_x: usize,
    pub pitch_y: usize,
    pub cols: usize,
    pub rows: usize,
    pub off_x: i32,
    pub off_y: i32,
}

/// One covered pixel of a glyph: offset inside the cell and coverage (1..=256).
#[derive(Clone, Copy)]
struct GlyphPx {
    dx: u16,
    dy: u16,
    a: u16,
}

struct Atlas {
    gw: usize,
    gh: usize,
    glyphs: Vec<Vec<GlyphPx>>,
    /// Average ink coverage per glyph, 0..256 (drives the bloom).
    coverage: Vec<u32>,
    /// All glyph masks back to back (gw*gh bytes each), for the GPU atlas.
    dense: Vec<u8>,
}

pub struct Canvas {
    pub w: usize,
    pub h: usize,
    /// Pixels, 0x00RRGGBB, top-down.
    pub buf: Vec<u32>,
    pub layout: Layout,
    atlas: Atlas,
    // bloom scratch
    light: Vec<[f32; 3]>,
    light_tmp: Vec<[f32; 3]>,
    lines: Vec<u32>,
    blend_line: Vec<u32>,
    xmap: Vec<(u16, u16, u16)>,
}

/// Rasterize every glyph of the profile's font.
fn rasterize(p: &Profile, chars: &[char]) -> Atlas {
    unsafe {
        let dc = CreateCompatibleDC(null_mut());
        let face = wide(&p.font);
        let font = CreateFontW(
            -(p.font_size as i32),
            0,
            0,
            0,
            if p.bold { FW_BOLD as i32 } else { FW_NORMAL as i32 },
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            OUT_TT_PRECIS as u32,
            CLIP_DEFAULT_PRECIS as u32,
            ANTIALIASED_QUALITY as u32,
            (FIXED_PITCH | FF_MODERN) as u32,
            face.as_ptr(),
        );
        let old_font = SelectObject(dc, font);

        let mut tm: TEXTMETRICW = zeroed();
        GetTextMetricsW(dc, &mut tm);
        let mut sz: SIZE = zeroed();
        let m = wide("M");
        GetTextExtentPoint32W(dc, m.as_ptr(), 1, &mut sz);
        let gw = (sz.cx.max(1)) as usize;
        let gh = (tm.tmHeight.max(1)) as usize;

        let mut bmi: BITMAPINFO = zeroed();
        bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = gw as i32;
        bmi.bmiHeader.biHeight = -(gh as i32);
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB;
        let mut bits: *mut core::ffi::c_void = null_mut();
        let bmp = CreateDIBSection(dc, &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        let old_bmp = SelectObject(dc, bmp);
        SetTextColor(dc, 0x00ff_ffff);
        SetBkColor(dc, 0);
        SetBkMode(dc, OPAQUE as _);

        let mut glyphs = vec![Vec::new(); chars.len()];
        let mut coverage = vec![0u32; chars.len()];
        let mut dense = vec![0u8; chars.len() * gw * gh];
        if !bits.is_null() {
            let px = std::slice::from_raw_parts(bits as *const u32, gw * gh);
            for (g, ch) in chars.iter().enumerate().skip(1) {
                PatBlt(dc, 0, 0, gw as i32, gh as i32, BLACKNESS);
                let mut u = [0u16; 2];
                let s = ch.encode_utf16(&mut u);
                TextOutW(dc, 0, 0, s.as_ptr(), s.len() as i32);
                GdiFlush();
                let mut total = 0u32;
                for (i, &v) in px.iter().enumerate() {
                    let a = (v >> 8) & 0xff; // green channel = coverage
                    dense[g * gw * gh + i] = a as u8;
                    if a > 0 {
                        total += a;
                        glyphs[g].push(GlyphPx {
                            dx: (i % gw) as u16,
                            dy: (i / gw) as u16,
                            a: a as u16 + 1,
                        });
                    }
                }
                coverage[g] = (total / (gw * gh) as u32).min(255) + 1;
            }
        }

        SelectObject(dc, old_bmp);
        SelectObject(dc, old_font);
        DeleteObject(bmp);
        DeleteObject(font);
        DeleteDC(dc);
        Atlas {
            gw,
            gh,
            glyphs,
            coverage,
            dense,
        }
    }
}

impl Canvas {
    pub fn new(p: &Profile, w: usize, h: usize) -> Canvas {
        let chars = glyph_table(p);
        let atlas = rasterize(p, &chars);
        let pitch_x = (atlas.gw as i32 + p.letter_spacing).max(2) as usize;
        let pitch_y = (atlas.gh as i32 + p.line_spacing).max(2) as usize;
        let cols = (w / pitch_x).max(1);
        let rows = (h / pitch_y).max(1);
        let layout = Layout {
            w,
            h,
            pitch_x,
            pitch_y,
            cols,
            rows,
            off_x: (w as i32 - (cols * pitch_x) as i32) / 2,
            off_y: (h as i32 - (rows * pitch_y) as i32) / 2,
        };
        Canvas {
            w,
            h,
            // Allocated on first CPU compose; the GPU path never needs it.
            buf: Vec::new(),
            layout,
            atlas,
            light: Vec::new(),
            light_tmp: Vec::new(),
            lines: Vec::new(),
            blend_line: Vec::new(),
            xmap: Vec::new(),
        }
    }

    /// Glyph cell size in pixels.
    pub fn glyph_size(&self) -> (usize, usize) {
        (self.atlas.gw, self.atlas.gh)
    }

    /// Average ink coverage per glyph (1..=256).
    pub fn coverage(&self) -> &[u32] {
        &self.atlas.coverage
    }

    /// Number of glyphs and their masks (gw*gh bytes each, glyph 0 is blank).
    pub fn glyph_masks(&self) -> (usize, &[u8]) {
        (self.atlas.glyphs.len(), &self.atlas.dense)
    }

    pub fn compose(&mut self, cells: &Cells, p: &Profile, t: f32) {
        let lay = self.layout;
        if self.buf.len() != self.w * self.h {
            self.buf = vec![0; self.w * self.h];
        }
        self.buf.fill(p.background.to_u32());

        // Per-row horizontal offset for the wave effect.
        let wave: Vec<i32> = (0..lay.rows)
            .map(|r| {
                if p.wave > 0.0 {
                    (p.wave * lay.pitch_x as f32 * (r as f32 * 0.35 + t * p.wave_speed * 2.0).sin()) as i32
                } else {
                    0
                }
            })
            .collect();

        if p.backdrop > 0.0 {
            self.draw_backdrop(cells, &wave);
        }
        if p.glow > 0.0 {
            self.draw_bloom(cells, p.glow);
        }
        self.draw_glyphs(cells, &wave);
        if p.scanlines > 0.0 {
            let f = (256.0 - p.scanlines * 210.0) as u16;
            for y in (2..self.h).step_by(3) {
                for b in bytes_mut(&mut self.buf[y * self.w..(y + 1) * self.w]) {
                    *b = ((*b as u16 * f) >> 8) as u8;
                }
            }
        }
    }

    fn draw_backdrop(&mut self, cells: &Cells, wave: &[i32]) {
        let lay = self.layout;
        let (w, h) = (self.w as i32, self.h as i32);
        for r in 0..lay.rows {
            let y0 = lay.off_y + (r * lay.pitch_y) as i32;
            for c in 0..lay.cols {
                let x0 = lay.off_x + (c * lay.pitch_x) as i32 + wave[r];
                let color = cells.back[r * lay.cols + c];
                let (xa, xb) = (x0.max(0), (x0 + lay.pitch_x as i32).min(w));
                if xa >= xb {
                    continue;
                }
                for y in y0.max(0)..(y0 + lay.pitch_y as i32).min(h) {
                    let row = y as usize * self.w;
                    self.buf[row + xa as usize..row + xb as usize].fill(color);
                }
            }
        }
    }

    fn draw_glyphs(&mut self, cells: &Cells, wave: &[i32]) {
        let lay = self.layout;
        let (w, h) = (self.w as i32, self.h as i32);
        let (gw, gh) = (self.atlas.gw as i32, self.atlas.gh as i32);
        let stride = self.w;
        let buf = &mut self.buf;
        for r in 0..lay.rows {
            let y0 = lay.off_y + (r * lay.pitch_y) as i32;
            for c in 0..lay.cols {
                let i = r * lay.cols + c;
                let g = cells.glyph[i] as usize;
                if g == 0 {
                    continue;
                }
                let x0 = lay.off_x + (c * lay.pitch_x) as i32 + wave[r];
                let color = cells.color[i];
                let pixels = &self.atlas.glyphs[g];
                if x0 >= 0 && y0 >= 0 && x0 + gw <= w && y0 + gh <= h {
                    // Fast path: the whole cell is on screen.
                    let base = y0 as usize * stride + x0 as usize;
                    for gp in pixels {
                        let d = &mut buf[base + gp.dy as usize * stride + gp.dx as usize];
                        *d = if gp.a >= 256 {
                            color
                        } else {
                            blend(*d, color, gp.a as u32)
                        };
                    }
                } else {
                    for gp in pixels {
                        let (x, y) = (x0 + gp.dx as i32, y0 + gp.dy as i32);
                        if x >= 0 && y >= 0 && x < w && y < h {
                            let d = &mut buf[y as usize * stride + x as usize];
                            *d = if gp.a >= 256 {
                                color
                            } else {
                                blend(*d, color, gp.a as u32)
                            };
                        }
                    }
                }
            }
        }
    }

    /// Soft bloom: light per cell -> blur on the grid -> bilinear upsample, added on top.
    fn draw_bloom(&mut self, cells: &Cells, strength: f32) {
        self.light_grid(cells, strength);
        let lay = self.layout;
        let (cols, rows) = (lay.cols, lay.rows);
        self.upsample_bloom(cols, rows);
    }

    /// Bloom light per cell, blurred across ~2 cells. Values are 0..255-ish per channel.
    pub fn light_grid(&mut self, cells: &Cells, strength: f32) -> &[[f32; 3]] {
        let (cols, rows) = (self.layout.cols, self.layout.rows);
        let n = cols * rows;
        self.light.resize(n, [0.0; 3]);
        self.light_tmp.resize(n, [0.0; 3]);

        let gain = strength * 2.2 / 256.0;
        for i in 0..n {
            let g = cells.glyph[i] as usize;
            let c = cells.color[i];
            let k = if g == 0 {
                0.0
            } else {
                self.atlas.coverage[g] as f32 * gain
            };
            self.light[i] = [
                ((c >> 16) & 0xff) as f32 * k,
                ((c >> 8) & 0xff) as f32 * k,
                (c & 0xff) as f32 * k,
            ];
        }

        // Separable blur, 5 taps each way, run twice (≈ gaussian, radius ~2 cells).
        const K: [f32; 5] = [0.0625, 0.25, 0.375, 0.25, 0.0625];
        for _ in 0..2 {
            for r in 0..rows {
                for c in 0..cols {
                    let mut s = [0.0f32; 3];
                    for (k, wgt) in K.iter().enumerate() {
                        let cc = (c as isize + k as isize - 2).clamp(0, cols as isize - 1) as usize;
                        let v = self.light[r * cols + cc];
                        s[0] += v[0] * wgt;
                        s[1] += v[1] * wgt;
                        s[2] += v[2] * wgt;
                    }
                    self.light_tmp[r * cols + c] = s;
                }
            }
            for r in 0..rows {
                for c in 0..cols {
                    let mut s = [0.0f32; 3];
                    for (k, wgt) in K.iter().enumerate() {
                        let rr = (r as isize + k as isize - 2).clamp(0, rows as isize - 1) as usize;
                        let v = self.light_tmp[rr * cols + c];
                        s[0] += v[0] * wgt;
                        s[1] += v[1] * wgt;
                        s[2] += v[2] * wgt;
                    }
                    self.light[r * cols + c] = s;
                }
            }
        }
        &self.light
    }

    fn upsample_bloom(&mut self, cols: usize, rows: usize) {
        let lay = self.layout;
        // One horizontally-upsampled line per cell row (integer math, cached x map).
        let w = self.w;
        if self.xmap.len() != w {
            let half_x = lay.pitch_x as f32 / 2.0;
            self.xmap = (0..w)
                .map(|x| {
                    let pos =
                        ((x as f32 - lay.off_x as f32 - half_x) / lay.pitch_x as f32).clamp(0.0, (cols - 1) as f32);
                    let c0 = pos as usize;
                    (
                        c0 as u16,
                        (c0 + 1).min(cols - 1) as u16,
                        ((pos - c0 as f32) * 256.0) as u16,
                    )
                })
                .collect();
        }
        self.lines.resize(rows * w, 0);
        let mut row_lit = vec![false; rows];
        let mut packed = vec![0u32; cols];
        for r in 0..rows {
            let mut lit = false;
            for (c, out) in packed.iter_mut().enumerate() {
                let v = self.light[r * cols + c];
                *out = ((v[0].min(255.0) as u32) << 16) | ((v[1].min(255.0) as u32) << 8) | v[2].min(255.0) as u32;
                lit |= *out != 0;
            }
            row_lit[r] = lit;
            if !lit {
                continue;
            }
            let line = &mut self.lines[r * w..(r + 1) * w];
            for (out, &(c0, c1, f)) in line.iter_mut().zip(&self.xmap) {
                *out = blend(packed[c0 as usize], packed[c1 as usize], f as u32);
            }
        }

        // Vertical interpolation + saturating add into the frame.
        self.blend_line.resize(w, 0);
        let mut cached: Option<(usize, u16)> = None;
        let half_y = lay.pitch_y as f32 / 2.0;
        for y in 0..self.h {
            let pos = ((y as f32 - lay.off_y as f32 - half_y) / lay.pitch_y as f32).clamp(0.0, (rows - 1) as f32);
            let r0 = pos as usize;
            let r1 = (r0 + 1).min(rows - 1);
            if !row_lit[r0] && !row_lit[r1] {
                continue;
            }
            // Byte-wise math below vectorizes (SSE2) — 16 channels per instruction.
            let f = (((pos - r0 as f32) * 8.0) as u16) * 32; // 8 steps is plenty for a blur
            if cached != Some((r0, f)) {
                cached = Some((r0, f));
                let la = bytes(&self.lines[r0 * w..(r0 + 1) * w]);
                let lb = bytes(&self.lines[r1 * w..(r1 + 1) * w]);
                let out = bytes_mut(&mut self.blend_line);
                let fi = 256 - f;
                for ((o, &a), &b) in out.iter_mut().zip(la).zip(lb) {
                    *o = ((a as u16 * fi + b as u16 * f) >> 8) as u8;
                }
            }
            let src = bytes(&self.blend_line);
            let dst = bytes_mut(&mut self.buf[y * w..(y + 1) * w]);
            for (d, &s) in dst.iter_mut().zip(src) {
                *d = d.saturating_add(s);
            }
        }
    }
}

fn bytes(v: &[u32]) -> &[u8] {
    // SAFETY: u32 has no padding; any byte pattern is a valid u8.
    unsafe { std::slice::from_raw_parts(v.as_ptr() as *const u8, v.len() * 4) }
}

fn bytes_mut(v: &mut [u32]) -> &mut [u8] {
    // SAFETY: as above, and every byte pattern is also a valid u32.
    unsafe { std::slice::from_raw_parts_mut(v.as_mut_ptr() as *mut u8, v.len() * 4) }
}

/// dst + (src - dst) * a/256
#[inline]
fn blend(d: u32, s: u32, a: u32) -> u32 {
    let ia = 256 - a;
    let rb = ((s & 0xff00ff) * a + (d & 0xff00ff) * ia) >> 8 & 0xff00ff;
    let g = ((s & 0x00ff00) * a + (d & 0x00ff00) * ia) >> 8 & 0x00ff00;
    rb | g
}
