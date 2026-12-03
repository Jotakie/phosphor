//! Larger procedural scenes: the eyes, gears, nebula, banner, spectrum,
//! target, golden waves, sakura, and the formula wallpaper.
//!
//! They all render into a small RGB image (about one pixel per character
//! column) and keep their static layers precomputed, so a frame costs well
//! under a millisecond.

mod banner;
mod eye;
mod formula;
mod gears;
mod nebula;
mod sakura;
mod spectrum;
mod target;
mod waves;

pub use formula::{FORMULA_EXAMPLES, FORMULA_HELP};

use super::{Img, Source};

/// Opens a scene by name. `arg` is whatever followed a second colon, e.g. the
/// text of `builtin:banner:HELLO`. Returns None for names that aren't scenes.
pub fn open(name: &str, arg: Option<&str>, aspect: f32, detail: usize) -> Option<Result<Box<dyn Source>, String>> {
    let s: Box<dyn Source> = match name {
        "eye" => Box::new(eye::Eye::new(eye::Style::Crimson, aspect, detail)),
        "watcher" => Box::new(eye::Eye::new(eye::Style::Watcher, aspect, detail)),
        "target" => Box::new(target::Target::new(aspect, detail)),
        "gears" => Box::new(gears::Gears::new(aspect, detail)),
        "waves" => Box::new(waves::Waves::new(aspect, detail)),
        "nebula" => Box::new(nebula::Nebula::new(aspect, detail)),
        "banner" => Box::new(banner::Banner::new(arg.unwrap_or("DOPAMINE"), aspect, detail)),
        "spectrum" => Box::new(spectrum::Spectrum::new(aspect, detail)),
        "sakura" => Box::new(sakura::Sakura::new(aspect, detail)),
        "formula" => {
            let f = formula::Formula::new(arg.unwrap_or(formula::DEFAULT), aspect, detail);
            return Some(f.map(|f| Box::new(f) as Box<dyn Source>));
        }
        _ => return None,
    };
    Some(Ok(s))
}

// ---------------------------------------------------------------- helpers

/// Image size for a scene: about one pixel per character column.
pub(crate) fn size(aspect: f32, detail: usize, min: usize, max: usize) -> (usize, usize) {
    let w = detail.clamp(min, max);
    let h = ((w as f32 / aspect.max(0.2)).round() as usize).clamp(16, 1200);
    (w, h)
}

/// Small xorshift generator.
pub(crate) struct Rng(pub u32);

impl Rng {
    pub fn f(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as f32 / 16_777_216.0
    }
    pub fn range(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.f()
    }
}

/// Integer hash to 0..1.
#[inline]
pub(crate) fn hash(x: i32, y: i32, seed: u32) -> f32 {
    let mut h =
        (x as u32).wrapping_mul(0x8da6_b343) ^ (y as u32).wrapping_mul(0xd816_3841) ^ seed.wrapping_mul(0xcb1a_b31f);
    h ^= h >> 13;
    h = h.wrapping_mul(0x5bd1_e995);
    h ^= h >> 15;
    (h & 0x00ff_ffff) as f32 / 16_777_215.0
}

/// Smooth value noise, 0..1.
#[inline]
pub(crate) fn noise(x: f32, y: f32, seed: u32) -> f32 {
    let (fx, fy) = (x.floor(), y.floor());
    let (ix, iy) = (fx as i32, fy as i32);
    let (tx, ty) = (x - fx, y - fy);
    let (sx, sy) = (tx * tx * (3.0 - 2.0 * tx), ty * ty * (3.0 - 2.0 * ty));
    let a = hash(ix, iy, seed);
    let b = hash(ix + 1, iy, seed);
    let c = hash(ix, iy + 1, seed);
    let d = hash(ix + 1, iy + 1, seed);
    let top = a + (b - a) * sx;
    let bot = c + (d - c) * sx;
    top + (bot - top) * sy
}

/// Fractal noise, 0..1.
pub(crate) fn fbm(x: f32, y: f32, octaves: u32, seed: u32) -> f32 {
    let (mut sum, mut amp, mut norm, mut f) = (0.0, 0.5, 0.0, 1.0);
    for o in 0..octaves {
        sum += noise(x * f, y * f, seed.wrapping_add(o * 7919)) * amp;
        norm += amp;
        amp *= 0.5;
        f *= 2.03;
    }
    sum / norm
}

/// Tileable fractal noise texture (`n`×`n`, 0..1), for scenes that scroll or
/// rotate a noise field instead of computing it per frame.
pub(crate) fn noise_texture(n: usize, cells: f32, octaves: u32, seed: u32) -> Vec<f32> {
    let mut out = vec![0.0; n * n];
    let period = cells as i32;
    for y in 0..n {
        for x in 0..n {
            let (u, v) = (x as f32 / n as f32 * cells, y as f32 / n as f32 * cells);
            let (mut sum, mut amp, mut norm, mut f) = (0.0, 0.5, 0.0, 1);
            for o in 0..octaves {
                sum += tile_noise(u * f as f32, v * f as f32, period * f, seed + o) * amp;
                norm += amp;
                amp *= 0.5;
                f *= 2;
            }
            out[y * n + x] = sum / norm;
        }
    }
    // Stretch to the full 0..1 range.
    let (lo, hi) = out.iter().fold((1.0f32, 0.0f32), |(l, h), &v| (l.min(v), h.max(v)));
    let k = 1.0 / (hi - lo).max(1e-6);
    out.iter_mut().for_each(|v| *v = (*v - lo) * k);
    out
}

pub(crate) fn tile_noise(x: f32, y: f32, period: i32, seed: u32) -> f32 {
    let (fx, fy) = (x.floor(), y.floor());
    let (ix, iy) = (fx as i32, fy as i32);
    let (tx, ty) = (x - fx, y - fy);
    let (sx, sy) = (tx * tx * (3.0 - 2.0 * tx), ty * ty * (3.0 - 2.0 * ty));
    let h = |a: i32, b: i32| hash(a.rem_euclid(period), b.rem_euclid(period), seed);
    let top = h(ix, iy) + (h(ix + 1, iy) - h(ix, iy)) * sx;
    let bot = h(ix, iy + 1) + (h(ix + 1, iy + 1) - h(ix, iy + 1)) * sx;
    top + (bot - top) * sy
}

/// Bilinear lookup into a tileable square texture.
#[inline]
pub(crate) fn sample_wrap(tex: &[f32], n: usize, u: f32, v: f32) -> f32 {
    let (x, y) = (u * n as f32, v * n as f32);
    let (fx, fy) = (x.floor(), y.floor());
    let (tx, ty) = (x - fx, y - fy);
    let m = n as i32 - 1; // n is a power of two
    let (x0, y0) = (fx as i32 & m, fy as i32 & m);
    let (x1, y1) = ((x0 + 1) & m, (y0 + 1) & m);
    let (x0, y0, x1, y1) = (x0 as usize, y0 as usize * n, x1 as usize, y1 as usize * n);
    let top = tex[y0 + x0] + (tex[y0 + x1] - tex[y0 + x0]) * tx;
    let bot = tex[y1 + x0] + (tex[y1 + x1] - tex[y1 + x0]) * tx;
    top + (bot - top) * ty
}

#[inline]
pub(crate) fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub(crate) type Rgb = [f32; 3];

#[inline]
pub(crate) fn mix(a: Rgb, b: Rgb, k: f32) -> Rgb {
    [
        a[0] + (b[0] - a[0]) * k,
        a[1] + (b[1] - a[1]) * k,
        a[2] + (b[2] - a[2]) * k,
    ]
}

#[inline]
pub(crate) fn scale(c: Rgb, k: f32) -> Rgb {
    [c[0] * k, c[1] * k, c[2] * k]
}

/// Multi-stop gradient; `stops` are (position, color) with ascending positions.
pub(crate) fn ramp(stops: &[(f32, Rgb)], v: f32) -> Rgb {
    if v <= stops[0].0 {
        return stops[0].1;
    }
    for w in stops.windows(2) {
        if v <= w[1].0 {
            let k = (v - w[0].0) / (w[1].0 - w[0].0);
            return mix(w[0].1, w[1].1, k);
        }
    }
    stops[stops.len() - 1].1
}

/// 256-entry palette from a gradient, for per-pixel lookups.
pub(crate) fn palette(stops: &[(f32, Rgb)]) -> Vec<[u8; 3]> {
    (0..256)
        .map(|i| {
            let c = ramp(stops, i as f32 / 255.0);
            [
                c[0].clamp(0.0, 255.0) as u8,
                c[1].clamp(0.0, 255.0) as u8,
                c[2].clamp(0.0, 255.0) as u8,
            ]
        })
        .collect()
}

#[inline]
pub(crate) fn put(rgb: &mut [u8], i: usize, c: Rgb) {
    let p = &mut rgb[i * 3..i * 3 + 3];
    p[0] = c[0].clamp(0.0, 255.0) as u8;
    p[1] = c[1].clamp(0.0, 255.0) as u8;
    p[2] = c[2].clamp(0.0, 255.0) as u8;
}

#[inline]
pub(crate) fn get(rgb: &[u8], i: usize) -> Rgb {
    [rgb[i * 3] as f32, rgb[i * 3 + 1] as f32, rgb[i * 3 + 2] as f32]
}

/// Fast sine/cosine through a table with linear interpolation (error ~1e-5).
pub(crate) struct Trig {
    t: Vec<f32>,
}

const TRIG_N: usize = 4096;
const TRIG_K: f32 = TRIG_N as f32 / std::f32::consts::TAU;

impl Trig {
    pub fn new() -> Trig {
        Trig {
            t: (0..=TRIG_N).map(|i| (i as f32 / TRIG_K).sin()).collect(),
        }
    }
    #[inline]
    pub fn sin(&self, x: f32) -> f32 {
        let p = x * TRIG_K;
        if p.is_nan() || p.abs() >= 1.0e9 {
            return x.sin(); // huge or NaN: let the slow path deal with it
        }
        let f = p.floor();
        // TRIG_N is a power of two, so masking wraps negatives correctly too.
        let i = (f as i32 as u32 & (TRIG_N as u32 - 1)) as usize;
        let k = p - f;
        self.t[i] + (self.t[i + 1] - self.t[i]) * k
    }
    #[inline]
    pub fn cos(&self, x: f32) -> f32 {
        self.sin(x + std::f32::consts::FRAC_PI_2)
    }
}

/// atan2 to within ~0.01 rad.
#[inline]
pub(crate) fn atan2(y: f32, x: f32) -> f32 {
    super::generators::fast_atan2(y, x)
}

/// Digital glitch: displaced row bands plus red/blue channel split.
pub(crate) fn glitch(img: &mut Img, rng: &mut Rng, amount: f32) {
    let (w, h) = (img.w, img.h);
    if amount <= 0.0 || w < 8 {
        return;
    }
    let src = img.rgb.clone();
    // Channel split.
    let split = ((amount * 4.0).round() as usize).clamp(1, 6);
    for y in 0..h {
        for x in 0..w {
            let i = (y * w + x) * 3;
            let xr = (x + split).min(w - 1);
            let xb = x.saturating_sub(split);
            img.rgb[i] = src[(y * w + xr) * 3];
            img.rgb[i + 2] = src[(y * w + xb) * 3 + 2];
        }
    }
    // Shifted bands.
    let bands = 2 + (rng.f() * 5.0 * amount) as usize;
    let snapshot = img.rgb.clone();
    for _ in 0..bands {
        let y0 = (rng.f() * h as f32) as usize;
        let bh = 1 + (rng.f() * h as f32 * 0.08) as usize;
        let shift = ((rng.f() - 0.5) * w as f32 * 0.25 * amount) as i32;
        for y in y0..(y0 + bh).min(h) {
            for x in 0..w {
                let sx = (x as i32 - shift).rem_euclid(w as i32) as usize;
                let (d, s) = ((y * w + x) * 3, (y * w + sx) * 3);
                img.rgb[d..d + 3].copy_from_slice(&snapshot[s..s + 3]);
            }
        }
    }
}

/// Where an interactive scene should look when the user isn't steering it:
/// a slow, smooth path around the screen (in 0..1 screen coordinates).
pub(crate) fn drift_point(t: f32) -> (f32, f32) {
    (
        0.5 + 0.32 * (t * 0.23).sin() + 0.08 * (t * 0.61).sin(),
        0.5 + 0.26 * (t * 0.31 + 1.0).sin() + 0.06 * (t * 0.83).cos(),
    )
}
