//! Turns a source image into a grid of (glyph, color) cells and applies the
//! cell-level effects. Everything here runs on the small cell grid, never on
//! full-resolution pixels, and anything that didn't change since the last
//! frame is reused, so it costs very little.

use crate::canvas::Layout;
use crate::media::Img;
use crate::settings::{ColorMode, Fit, Profile, Rgb};

pub const EDGE_CHARS: [char; 4] = ['|', '/', '-', '\\'];

/// 65536 / n, for averaging 1..=4 samples without dividing.
const RECIP: [u32; 5] = [0, 65536, 32768, 21846, 16384];

/// Output of the pipeline, input of the canvas / GPU renderer.
pub struct Cells {
    pub cols: usize,
    pub rows: usize,
    /// Index into the glyph table; 0 = blank.
    pub glyph: Vec<u16>,
    /// Text color, 0x00RRGGBB.
    pub color: Vec<u32>,
    /// Backdrop color per cell (only used when backdrop > 0).
    pub back: Vec<u32>,
}

/// All characters the canvas must rasterize. Index 0 is always a space.
pub fn glyph_table(p: &Profile) -> Vec<char> {
    let mut chars = vec![' '];
    let mut push = |c: char| {
        if !chars.contains(&c) {
            chars.push(c);
        }
    };
    p.charset.chars().for_each(&mut push);
    EDGE_CHARS.iter().copied().for_each(&mut push);
    if p.charset.chars().filter(|c| *c != ' ').count() < 2 {
        push('0');
        push('1');
    }
    chars
}

#[derive(Clone, Copy, Default)]
struct RainDrop {
    y: f32,
    speed: f32,
    len: f32,
    active: bool,
}

pub struct Pipeline {
    p: Profile,
    cols: usize,
    rows: usize,
    lay: Layout,
    level_glyph: Vec<u16>,
    /// luma (0..255, after invert) -> glyph, for the non-dithered path.
    level_lut: [u16; 256],
    edge_glyph: [u16; 4],
    rain_glyphs: Vec<u16>,
    tone: [u8; 256],
    gradient_lut: [u32; 256],
    /// Per-cell brightness multiplier (0..256); empty when vignette is off.
    vignette: Vec<u16>,
    /// Original colors are only needed for some looks.
    need_rgb: bool,
    // sampling cache, rebuilt when the source size changes
    samp_for: (usize, usize),
    xs: Vec<[i32; 2]>,
    ys: Vec<[i32; 2]>,
    // per-cell scratch
    rgb: Vec<[u8; 3]>,
    luma: Vec<u8>,
    valid: Vec<bool>,
    bright: Vec<f32>,
    err: Vec<f32>,
    // cached result of the static stages
    base_glyph: Vec<u16>,
    base_color: Vec<u32>,
    base_valid: bool,
    sampled: bool,
    rain: Vec<RainDrop>,
    rng: u32,
    pub cells: Cells,
}

impl Pipeline {
    pub fn new(p: &Profile, lay: Layout) -> Self {
        let table = glyph_table(p);
        let idx = |c: char| table.iter().position(|&x| x == c).unwrap_or(0) as u16;
        let level_glyph: Vec<u16> = p.charset.chars().map(idx).collect();
        let edge_glyph = [
            idx(EDGE_CHARS[0]),
            idx(EDGE_CHARS[1]),
            idx(EDGE_CHARS[2]),
            idx(EDGE_CHARS[3]),
        ];
        let mut rain_glyphs: Vec<u16> = p.charset.chars().filter(|c| *c != ' ').map(idx).collect();
        if rain_glyphs.len() < 2 {
            rain_glyphs = vec![idx('0'), idx('1')];
        }

        let mut tone = [0u8; 256];
        for (i, t) in tone.iter_mut().enumerate() {
            let mut v = i as f32 / 255.0;
            v = (v - 0.5) * p.contrast + 0.5 + p.brightness;
            v = v.clamp(0.0, 1.0).powf(1.0 / p.gamma);
            *t = (v * 255.0).round() as u8;
        }
        let levels = level_glyph.len().max(1);
        let mut level_lut = [0u16; 256];
        for (l, g) in level_lut.iter_mut().enumerate() {
            let q = ((l as f32 / 255.0) * (levels - 1) as f32).round() as usize;
            *g = level_glyph[q.min(levels - 1)];
        }
        let mut gradient_lut = [0u32; 256];
        for (l, c) in gradient_lut.iter_mut().enumerate() {
            *c = lerp(p.gradient_low, p.gradient_high, l as f32 / 255.0).to_u32();
        }

        let (cols, rows) = (lay.cols, lay.rows);
        let n = cols * rows;
        let mut vignette = Vec::new();
        if p.vignette > 0.0 {
            vignette = vec![256u16; n];
            for r in 0..rows {
                for c in 0..cols {
                    let dx = (c as f32 + 0.5) / cols as f32 * 2.0 - 1.0;
                    let dy = (r as f32 + 0.5) / rows as f32 * 2.0 - 1.0;
                    let d = (dx * dx + dy * dy) * 0.5;
                    let f = (1.0 - p.vignette * d.powf(1.3) * 1.25).clamp(0.0, 1.0);
                    vignette[r * cols + c] = (f * 256.0) as u16;
                }
            }
        }

        Pipeline {
            need_rgb: p.color_mode == ColorMode::Original || p.backdrop > 0.0,
            p: p.clone(),
            cols,
            rows,
            lay,
            level_glyph,
            level_lut,
            edge_glyph,
            rain_glyphs,
            tone,
            gradient_lut,
            vignette,
            samp_for: (0, 0),
            xs: Vec::new(),
            ys: Vec::new(),
            rgb: vec![[0; 3]; n],
            luma: vec![0; n],
            valid: vec![false; n],
            bright: vec![0.0; n],
            err: vec![0.0; n],
            base_glyph: vec![0; n],
            base_color: vec![0; n],
            base_valid: false,
            sampled: false,
            rain: vec![RainDrop::default(); cols],
            rng: 0x1234_5678,
            cells: Cells {
                cols,
                rows,
                glyph: vec![0; n],
                color: vec![0; n],
                back: vec![0; n],
            },
        }
    }

    fn rand(&mut self) -> f32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        (self.rng & 0xffffff) as f32 / 16_777_215.0
    }

    /// Precompute where each cell samples the source (2×2 points per cell, 1 for tiny cells),
    /// as byte offsets into the image.
    fn build_sampler(&mut self, iw: usize, ih: usize) {
        self.samp_for = (iw, ih);
        let (w, h) = (self.lay.w as f32, self.lay.h as f32);
        let (iwf, ihf) = (iw as f32, ih as f32);
        let (sx, sy, ox, oy) = match self.p.fit {
            Fit::Stretch => (iwf / w, ihf / h, 0.0, 0.0),
            Fit::Cover | Fit::Contain => {
                let s = if self.p.fit == Fit::Cover {
                    (w / iwf).max(h / ihf)
                } else {
                    (w / iwf).min(h / ihf)
                };
                (1.0 / s, 1.0 / s, (w - iwf * s) / 2.0, (h - ihf * s) / 2.0)
            }
        };
        // Tiny characters: one sample each is enough (and halves the work for big grids).
        let fracs: &[f32] = if self.lay.pitch_x * self.lay.pitch_y <= 80 {
            &[0.5]
        } else {
            &[0.25, 0.75]
        };
        let axis = |count: usize, pitch: usize, off: i32, o: f32, scale: f32, limit: usize, stride: usize| {
            (0..count)
                .map(|i| {
                    let start = off as f32 + (i * pitch) as f32;
                    let mut out = [-1i32; 2];
                    for (k, frac) in fracs.iter().enumerate() {
                        let v = ((start + frac * pitch as f32) - o) * scale;
                        if v >= 0.0 && (v as usize) < limit {
                            out[k] = (v as usize * stride) as i32;
                        }
                    }
                    out
                })
                .collect::<Vec<[i32; 2]>>()
        };
        self.xs = axis(self.cols, self.lay.pitch_x, self.lay.off_x, ox, sx, iw, 3);
        self.ys = axis(self.rows, self.lay.pitch_y, self.lay.off_y, oy, sy, ih, iw * 3);
    }

    /// Fill `rgb` / `luma` / `valid` from the image.
    fn sample(&mut self, img: &Img) {
        if self.samp_for != (img.w, img.h) {
            self.build_sampler(img.w, img.h);
        }
        self.sampled = true;
        let sat = self.p.saturation;
        let invert = self.p.invert;
        let px = &img.rgb;

        // Fast path: one sample per cell and plain colors (small fonts, most looks).
        let single = self.xs.first().is_some_and(|x| x[1] < 0) && self.ys.first().is_some_and(|y| y[1] < 0);
        if single && !self.need_rgb {
            let tone = &self.tone;
            for r in 0..self.rows {
                let y = self.ys[r][0];
                let row = r * self.cols;
                for c in 0..self.cols {
                    let x = self.xs[c][0];
                    let i = row + c;
                    if y < 0 || x < 0 {
                        self.valid[i] = false;
                        self.luma[i] = 0;
                        continue;
                    }
                    let o = (y + x) as usize;
                    let l = ((tone[px[o] as usize] as u32 * 77
                        + tone[px[o + 1] as usize] as u32 * 150
                        + tone[px[o + 2] as usize] as u32 * 29)
                        >> 8) as u8;
                    self.valid[i] = true;
                    self.luma[i] = if invert { 255 - l } else { l };
                }
            }
            return;
        }

        for r in 0..self.rows {
            let ys = self.ys[r];
            for c in 0..self.cols {
                let xs = self.xs[c];
                let i = r * self.cols + c;
                let (mut sr, mut sg, mut sb, mut n) = (0u32, 0u32, 0u32, 0u32);
                for &y in &ys {
                    if y < 0 {
                        continue;
                    }
                    for &x in &xs {
                        if x < 0 {
                            continue;
                        }
                        let o = (y + x) as usize;
                        sr += px[o] as u32;
                        sg += px[o + 1] as u32;
                        sb += px[o + 2] as u32;
                        n += 1;
                    }
                }
                if n == 0 {
                    self.valid[i] = false;
                    self.luma[i] = 0;
                    continue;
                }
                // Average via reciprocal multiply (integer division is slow).
                let k = RECIP[n as usize];
                let (r8, g8, b8) = (
                    self.tone[((sr * k) >> 16) as usize],
                    self.tone[((sg * k) >> 16) as usize],
                    self.tone[((sb * k) >> 16) as usize],
                );
                let l = ((r8 as u32 * 77 + g8 as u32 * 150 + b8 as u32 * 29) >> 8) as u8;
                self.valid[i] = true;
                self.luma[i] = if invert { 255 - l } else { l };
                if self.need_rgb {
                    self.rgb[i] = if sat == 1.0 {
                        [r8, g8, b8]
                    } else {
                        // Saturation around the pixel's own gray.
                        let gray = l as f32;
                        let s = |v: u8| (gray + (v as f32 - gray) * sat).clamp(0.0, 255.0) as u8;
                        [s(r8), s(g8), s(b8)]
                    };
                }
            }
        }
    }

    /// `img_changed`: the source image differs from the one seen last time.
    pub fn run(&mut self, img: &Img, t: f32, dt: f32, img_changed: bool) {
        let time_based = self.p.color_mode == ColorMode::Rainbow && self.p.rainbow_speed > 0.0;
        if img_changed || !self.sampled {
            self.sample(img);
            self.base_valid = false;
        }
        if !self.base_valid || time_based {
            self.build_base(t);
            if self.p.flicker > 0.0 || self.p.rain > 0.0 {
                self.base_glyph.copy_from_slice(&self.cells.glyph);
                self.base_color.copy_from_slice(&self.cells.color);
            }
            self.base_valid = true;
        } else if self.p.flicker > 0.0 || self.p.rain > 0.0 {
            // Only the overlays change: start again from the cached base.
            self.cells.glyph.copy_from_slice(&self.base_glyph);
            self.cells.color.copy_from_slice(&self.base_color);
        }
        if self.p.flicker > 0.0 {
            self.flicker();
        }
        if self.p.rain > 0.0 {
            self.rain_step(t, dt);
        }
    }

    /// Characters and colors from the sampled image (everything except overlays).
    fn build_base(&mut self, t: f32) {
        let (cols, rows) = (self.cols, self.rows);
        let n = cols * rows;

        // ---- characters
        if self.p.dither {
            let levels = self.level_glyph.len().max(1);
            let maxl = (levels - 1) as f32;
            for i in 0..n {
                self.err[i] = self.luma[i] as f32 / 255.0;
            }
            let err = &mut self.err;
            for r in 0..rows {
                for c in 0..cols {
                    let i = r * cols + c;
                    let v = (err[i] * maxl).clamp(0.0, maxl);
                    let q = v.round();
                    self.cells.glyph[i] = self.level_glyph[q as usize];
                    let e = (v - q) / maxl.max(1.0);
                    if c + 1 < cols {
                        err[i + 1] += e * 7.0 / 16.0;
                    }
                    if r + 1 < rows {
                        if c > 0 {
                            err[i + cols - 1] += e * 3.0 / 16.0;
                        }
                        err[i + cols] += e * 5.0 / 16.0;
                        if c + 1 < cols {
                            err[i + cols + 1] += e / 16.0;
                        }
                    }
                }
            }
        } else {
            for i in 0..n {
                self.cells.glyph[i] = self.level_lut[self.luma[i] as usize];
            }
        }
        for i in 0..n {
            if !self.valid[i] {
                self.cells.glyph[i] = 0;
            }
            self.bright[i] = self.luma[i] as f32 * (1.0 / 255.0);
        }

        // ---- edges: Sobel on the luma grid, drawn with line characters
        if self.p.edges > 0.0 && cols > 2 && rows > 2 {
            let threshold = 0.65 - self.p.edges * 0.55;
            for r in 1..rows - 1 {
                for c in 1..cols - 1 {
                    let i = r * cols + c;
                    let l = |dr: isize, dc: isize| {
                        self.luma[(i as isize + dr * cols as isize + dc) as usize] as f32 / 255.0
                    };
                    let gx = (l(-1, 1) + 2.0 * l(0, 1) + l(1, 1)) - (l(-1, -1) + 2.0 * l(0, -1) + l(1, -1));
                    let gy = (l(1, -1) + 2.0 * l(1, 0) + l(1, 1)) - (l(-1, -1) + 2.0 * l(-1, 0) + l(-1, 1));
                    let mag = (gx * gx + gy * gy).sqrt() / 4.0;
                    if mag > threshold {
                        let a = gy.atan2(gx).to_degrees().rem_euclid(180.0);
                        let k = if !(22.5..157.5).contains(&a) {
                            0
                        } else if a < 67.5 {
                            1
                        } else if a < 112.5 {
                            2
                        } else {
                            3
                        };
                        self.cells.glyph[i] = self.edge_glyph[k];
                        self.bright[i] = self.bright[i].max(0.9);
                    }
                }
            }
        }

        // ---- colors
        match self.p.color_mode {
            ColorMode::Mono => self.cells.color.fill(self.p.foreground.to_u32()),
            ColorMode::Gradient => {
                for i in 0..n {
                    let l = (self.bright[i] * 255.0) as usize;
                    self.cells.color[i] = self.gradient_lut[l.min(255)];
                }
            }
            ColorMode::Original => {
                for i in 0..n {
                    let [r8, g8, b8] = self.rgb[i];
                    self.cells.color[i] = if self.p.vivid {
                        let m = r8.max(g8).max(b8).max(1) as u32;
                        ((r8 as u32 * 255 / m) << 16) | ((g8 as u32 * 255 / m) << 8) | (b8 as u32 * 255 / m)
                    } else {
                        ((r8 as u32) << 16) | ((g8 as u32) << 8) | b8 as u32
                    };
                }
            }
            ColorMode::Rainbow => {
                let shift = t * self.p.rainbow_speed * 0.15;
                for r in 0..rows {
                    for c in 0..cols {
                        let h = (c as f32 / cols as f32 * 0.8 + r as f32 / rows as f32 * 0.3 + shift).rem_euclid(1.0);
                        self.cells.color[r * cols + c] = hsv(h, 0.8, 1.0).to_u32();
                    }
                }
            }
        }
        if !self.vignette.is_empty() {
            for i in 0..n {
                self.cells.color[i] = scale(self.cells.color[i], self.vignette[i] as u32);
            }
        }

        // ---- backdrop
        if self.p.backdrop > 0.0 {
            let (bg, k) = (self.p.background, self.p.backdrop);
            for i in 0..n {
                let [r8, g8, b8] = self.rgb[i];
                let b = lerp(bg, Rgb(r8, g8, b8), k * self.bright[i].max(0.15)).to_u32();
                self.cells.back[i] = if self.vignette.is_empty() {
                    b
                } else {
                    scale(b, self.vignette[i] as u32)
                };
            }
        }
    }

    /// A few random characters change every frame, plus brightness noise.
    fn flicker(&mut self) {
        let n = self.cols * self.rows;
        let f = ((1.0 - self.p.flicker * 0.3 * self.rand()) * 256.0) as u32;
        for c in &mut self.cells.color {
            *c = scale(*c, f);
        }
        let count = (n as f32 * self.p.flicker * 0.02) as usize;
        for _ in 0..count {
            let i = (self.rand() * n as f32) as usize % n;
            if self.cells.glyph[i] != 0 {
                let g = (self.rand() * self.rain_glyphs.len() as f32) as usize % self.rain_glyphs.len();
                self.cells.glyph[i] = self.rain_glyphs[g];
            }
        }
    }

    fn rain_step(&mut self, t: f32, dt: f32) {
        let (cols, rows) = (self.cols, self.rows);
        let rows_f = rows as f32;
        let speed = self.p.rain_speed;
        let density = self.p.rain;
        let rc = self.p.rain_color;
        let head = lerp(rc, Rgb(255, 255, 255), 0.75).to_u32();
        let tick = (t * 9.0) as u32;
        for c in 0..cols {
            let mut d = self.rain[c];
            if !d.active {
                if self.rand() < density * dt * 0.9 {
                    d = RainDrop {
                        y: -self.rand() * rows_f * 0.2,
                        speed: (10.0 + self.rand() * 22.0) * speed,
                        len: 6.0 + self.rand() * rows_f * 0.55,
                        active: true,
                    };
                }
            } else {
                d.y += d.speed * dt;
                if d.y - d.len > rows_f {
                    d.active = false;
                }
            }
            self.rain[c] = d;
            if !d.active {
                continue;
            }
            let hy = d.y.floor() as i32;
            let top = (hy - d.len as i32).max(0);
            for r in top..=hy.min(rows as i32 - 1) {
                let i = r as usize * cols + c;
                let k = 1.0 - (hy - r) as f32 / d.len;
                if k <= self.bright[i] {
                    continue;
                }
                let n = self.rain_glyphs.len() as u32;
                let hsh = (c as u32).wrapping_mul(73_856_093)
                    ^ (r as u32).wrapping_mul(19_349_663)
                    ^ (tick / 2 + (c as u32 % 3)).wrapping_mul(83_492_791);
                self.cells.glyph[i] = self.rain_glyphs[(hsh % n) as usize];
                let v = if self.vignette.is_empty() {
                    256
                } else {
                    self.vignette[i] as u32
                };
                self.cells.color[i] = if r == hy {
                    head
                } else {
                    scale(rc.to_u32(), (k * k * 256.0) as u32 * v >> 8)
                };
            }
        }
    }
}

fn lerp(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let t = t.clamp(0.0, 1.0);
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t) as u8;
    Rgb(f(a.0, b.0), f(a.1, b.1), f(a.2, b.2))
}

/// Multiply a 0x00RRGGBB color by `f`/256.
#[inline]
pub fn scale(c: u32, f: u32) -> u32 {
    if f >= 256 {
        return c;
    }
    let rb = ((c & 0xff00ff) * f >> 8) & 0xff00ff;
    let g = ((c & 0x00ff00) * f >> 8) & 0x00ff00;
    rb | g
}

fn hsv(h: f32, s: f32, v: f32) -> Rgb {
    let i = (h * 6.0).floor();
    let f = h * 6.0 - i;
    let (p, q, t) = (v * (1.0 - s), v * (1.0 - f * s), v * (1.0 - (1.0 - f) * s));
    let (r, g, b) = match i as i32 % 6 {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    };
    Rgb((r * 255.0) as u8, (g * 255.0) as u8, (b * 255.0) as u8)
}
