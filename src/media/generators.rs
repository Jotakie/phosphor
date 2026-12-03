//! Procedural sources. They render at a tiny resolution, so they're nearly free.

use super::{Img, Source};

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Plasma,
    Fire,
    Rings,
    Synthwave,
    Void,
}

const SIN_N: usize = 4096;
const SIN_K: f32 = SIN_N as f32 / std::f32::consts::TAU;

/// atan2 to within ~0.01 rad — plenty for a swirl pattern.
pub(crate) fn fast_atan2(y: f32, x: f32) -> f32 {
    let (ax, ay) = (x.abs(), y.abs());
    let a = ax.min(ay) / ax.max(ay).max(1e-9);
    let s = a * a;
    let mut r = ((-0.046_496_47 * s + 0.159_314_22) * s - 0.327_622_76) * s * a + a;
    if ay > ax {
        r = std::f32::consts::FRAC_PI_2 - r;
    }
    if x < 0.0 {
        r = std::f32::consts::PI - r;
    }
    if y < 0.0 {
        -r
    } else {
        r
    }
}

pub struct Generator {
    kind: Kind,
    img: Img,
    heat: Vec<f32>,
    last_step: f64,
    rng: u32,
    drawn: bool,
    sin: Vec<f32>,
    /// Static radial distance term for plasma.
    radial: Vec<f32>,
    /// Synthwave: static sky (with sun halo), mountain ridge per column, stars.
    sky: Vec<[f32; 3]>,
    ridge: Vec<f32>,
    stars: Vec<(usize, f32, f32)>,
}

pub fn open(name: &str, aspect: f32) -> Result<Box<dyn Source>, String> {
    let kind = match name {
        "plasma" => Kind::Plasma,
        "fire" => Kind::Fire,
        "rings" => Kind::Rings,
        "synthwave" => Kind::Synthwave,
        "void" => Kind::Void,
        other => return Err(format!("Unknown built-in source `{other}`")),
    };
    // Smooth patterns: a small image is plenty, the cell sampler interpolates.
    let w = if kind == Kind::Synthwave { 256usize } else { 128 };
    let h = ((w as f32 / aspect.max(0.2)).round() as usize).clamp(16, 600);
    let sin = (0..SIN_N).map(|i| (i as f32 / SIN_K).sin()).collect();
    let mut radial = vec![0.0; w * h];
    for y in 0..h {
        let fy = y as f32 / h as f32 * 6.0;
        for x in 0..w {
            let fx = x as f32 / w as f32 * 10.0;
            radial[y * w + x] = (fx * fx * 0.04 + fy * fy * 0.1).sqrt() * 2.0;
        }
    }
    Ok(Box::new(Generator {
        kind,
        img: Img::new(w, h),
        heat: vec![0.0; w * h],
        last_step: 0.0,
        rng: 0x9e37_79b9,
        drawn: false,
        sin,
        radial,
        sky: Vec::new(),
        ridge: Vec::new(),
        stars: Vec::new(),
    }))
}

impl Generator {
    fn rand(&mut self) -> f32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        (self.rng & 0xffff) as f32 / 65535.0
    }

    /// Table sine: one lookup instead of a real `sin` per pixel.
    #[inline]
    fn s(&self, x: f32) -> f32 {
        self.sin[((x * SIN_K) as i32 & (SIN_N as i32 - 1)) as usize]
    }

    fn plasma(&mut self, t: f32) {
        let (w, h) = (self.img.w, self.img.h);
        // Per-column / per-row terms; sin(X+Y) = sinX·cosY + cosX·sinY keeps the
        // diagonal wave separable too.
        let ax: Vec<f32> = (0..w).map(|x| self.s(x as f32 / w as f32 * 10.0 + t)).collect();
        let (sx, cx): (Vec<f32>, Vec<f32>) = (0..w)
            .map(|x| {
                let v = x as f32 / w as f32 * 10.0 + t * 0.5;
                (self.s(v), self.s(v + std::f32::consts::FRAC_PI_2))
            })
            .unzip();
        let by: Vec<f32> = (0..h)
            .map(|y| self.s(y as f32 / h as f32 * 6.0 * 1.3 - t * 0.7))
            .collect();
        let (sy, cy): (Vec<f32>, Vec<f32>) = (0..h)
            .map(|y| {
                let v = y as f32 / h as f32 * 6.0;
                (self.s(v), self.s(v + std::f32::consts::FRAC_PI_2))
            })
            .unzip();
        // Palette for this frame (256 entries instead of 3 sins per pixel).
        let pal: Vec<[u8; 3]> = (0..256)
            .map(|i| {
                let v = i as f32 / 255.0 * std::f32::consts::TAU;
                [
                    (self.s(v + t * 0.3) * 127.0 + 128.0) as u8,
                    (self.s(v + 2.1) * 127.0 + 128.0) as u8,
                    (self.s(v + 4.2 - t * 0.2) * 127.0 + 128.0) as u8,
                ]
            })
            .collect();
        let rt = t * 1.2;
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                let diag = sx[x] * cy[y] + cx[x] * sy[y];
                let v = ax[x] + by[y] + self.s(diag * 1.5) + self.s(self.radial[i] - rt);
                let idx = ((v * 0.125 + 0.5) * 255.0).clamp(0.0, 255.0) as usize;
                self.img.rgb[i * 3..i * 3 + 3].copy_from_slice(&pal[idx]);
            }
        }
    }

    fn rings(&mut self, t: f32) {
        let (w, h) = (self.img.w, self.img.h);
        let (cx, cy) = (
            w as f32 * (0.5 + 0.15 * (t * 0.3).sin()),
            h as f32 * (0.5 + 0.15 * (t * 0.23).cos()),
        );
        let inv = 1.0 / w as f32;
        for y in 0..h {
            let dy = (y as f32 - cy) * inv;
            for x in 0..w {
                let dx = (x as f32 - cx) * inv;
                let d = (dx * dx + dy * dy).sqrt();
                // Angle term via table: sin(6·atan2) ≈ swirl, cheap approximation.
                let a = fast_atan2(dy, dx);
                let fade = (1.0 - (d * 1.4).min(1.0)).sqrt();
                let v = (self.s(d * 40.0 - t * 3.0) * 0.5 + 0.5) * fade + self.s(a * 6.0 + t) * 0.15;
                let v = v.clamp(0.0, 1.0);
                let i = (y * w + x) * 3;
                self.img.rgb[i] = (v * 255.0) as u8;
                self.img.rgb[i + 1] = (v * 200.0) as u8;
                self.img.rgb[i + 2] = (v * v * 255.0) as u8;
            }
        }
    }

    /// Retro sunset: striped sun, mountains and a neon grid rolling toward you.
    fn synthwave(&mut self, t: f32) {
        let (w, h) = (self.img.w, self.img.h);
        let (wf, hf) = (w as f32, h as f32);
        let horizon = (hf * 0.62).round();
        let (sun_x, sun_r) = (wf * 0.5, hf * 0.27);
        let sun_y = horizon - sun_r * 0.42;
        let mix = |a: [f32; 3], b: [f32; 3], k: f32| -> [f32; 3] {
            let k = k.clamp(0.0, 1.0);
            [
                a[0] + (b[0] - a[0]) * k,
                a[1] + (b[1] - a[1]) * k,
                a[2] + (b[2] - a[2]) * k,
            ]
        };

        // Static layers, built once.
        if self.sky.is_empty() {
            let top = [6.0, 2.0, 16.0];
            let mid = [44.0, 8.0, 70.0];
            let low = [150.0, 30.0, 110.0];
            self.sky = vec![[0.0; 3]; w * h];
            for y in 0..horizon as usize {
                let v = y as f32 / horizon;
                let base = if v < 0.6 {
                    mix(top, mid, v / 0.6)
                } else {
                    mix(mid, low, (v - 0.6) / 0.4)
                };
                for x in 0..w {
                    // Soft halo around the sun.
                    let (dx, dy) = ((x as f32 - sun_x) / sun_r, (y as f32 - sun_y) / sun_r);
                    let glow = (-((dx * dx + dy * dy).sqrt() - 1.0).max(0.0) * 3.5).exp() * 0.35;
                    self.sky[y * w + x] = mix(base, [255.0, 120.0, 120.0], glow);
                }
            }
            self.ridge = (0..w)
                .map(|x| {
                    let xf = x as f32;
                    let peaks = 0.05
                        + 0.11 * (xf * 0.031 + 1.0).sin().abs()
                        + 0.06 * (xf * 0.089 + 2.0).sin().abs()
                        + 0.02 * (xf * 0.23).sin();
                    let valley = 0.35 + 0.65 * ((xf / wf - 0.5).abs() * 2.0).powf(0.8);
                    horizon - peaks * valley * hf
                })
                .collect();
            for k in 0..70u32 {
                let hsh = k.wrapping_mul(2_654_435_761);
                let x = (hsh % w as u32) as usize;
                let y = ((hsh >> 11) % (horizon as u32 * 2 / 3).max(1)) as usize;
                self.stars
                    .push((y * w + x, (hsh >> 20) as f32 * 0.01, 1.0 + (hsh >> 25) as f32 * 0.05));
            }
        }

        // Sky, sun, mountains.
        for y in 0..horizon as usize {
            let yf = y as f32;
            for x in 0..w {
                let i = y * w + x;
                let mut c = self.sky[i];
                let (dx, dy) = (x as f32 - sun_x, yf - sun_y);
                if dx * dx + dy * dy < sun_r * sun_r {
                    let k = (yf - (sun_y - sun_r)) / (2.0 * sun_r);
                    let below = (yf - sun_y) / sun_r; // 0 at the middle, 1 at the bottom
                    let band = (below * 7.0 - t * 0.35).rem_euclid(1.0);
                    let gap = if below > -0.05 {
                        0.12 + 0.45 * below.max(0.0)
                    } else {
                        0.0
                    };
                    if band >= gap {
                        c = mix([255.0, 236.0, 110.0], [255.0, 46.0, 136.0], k);
                    }
                }
                if yf >= self.ridge[x] {
                    let edge = (yf - self.ridge[x]) < 1.0;
                    c = if edge {
                        [255.0, 79.0, 216.0]
                    } else {
                        mix([46.0, 10.0, 84.0], [16.0, 4.0, 34.0], (yf - self.ridge[x]) / 12.0)
                    };
                }
                self.img.rgb[i * 3..i * 3 + 3].copy_from_slice(&[c[0] as u8, c[1] as u8, c[2] as u8]);
            }
        }
        for &(i, phase, speed) in &self.stars {
            if self.ridge[i % w] > (i / w) as f32 {
                let tw = 150.0 + 105.0 * self.s(t * speed * 2.0 + phase);
                for ch in 0..3 {
                    let p = &mut self.img.rgb[i * 3 + ch];
                    *p = (*p).max(tw as u8);
                }
            }
        }

        // Ground: perspective grid scrolling toward the viewer.
        let ground = hf - horizon;
        for y in horizon as usize..h {
            let d = (y as f32 - horizon + 0.5) / ground; // 0 at the horizon, 1 at the bottom
            let z = 1.0 / d;
            let px_z = 1.0 / (d * d * ground); // depth covered by one pixel row
                                               // Rows between horizontal lines; when they get closer than a few pixels
                                               // (far away) the lines would just alias into noise, so fade them out.
            let row_gap = 1.0 / (0.9 * px_z);
            let hl = (z * 0.9 + t * 0.9).rem_euclid(1.0);
            let horizontal = row_gap > 4.0 && hl < px_z * 0.9 * 2.0;
            let col_gap = wf / (z * 14.0);
            let fog = (d * 2.5).min(1.0);
            let base = mix([40.0, 8.0, 66.0], [0.0, 0.0, 4.0], d * 4.0);
            for x in 0..w {
                let xw = (x as f32 - sun_x) / wf * z * 14.0;
                let vl = (xw + 0.5).rem_euclid(1.0) - 0.5;
                let vertical = col_gap > 7.0 && vl.abs() * col_gap < 1.1;
                let mut c = base;
                // Glowing haze and the sun's reflection just below the horizon.
                let refl = (-(d * 10.0)).exp() * (-((x as f32 - sun_x) / sun_r).powi(2)).exp();
                c = mix(c, [255.0, 90.0, 170.0], refl * 0.9);
                if horizontal || vertical {
                    c = mix([150.0, 40.0, 170.0], [255.0, 170.0, 250.0], fog);
                }
                let i = y * w + x;
                self.img.rgb[i * 3..i * 3 + 3].copy_from_slice(&[c[0] as u8, c[1] as u8, c[2] as u8]);
            }
        }
    }

    fn fire_step(&mut self) {
        let (w, h) = (self.img.w, self.img.h);
        // Seed the bottom row with random embers.
        for x in 0..w {
            let r = self.rand();
            self.heat[(h - 1) * w + x] = if r > 0.45 { 1.0 } else { r * 0.6 };
        }
        // Heat rises and cools.
        for y in 0..h - 1 {
            for x in 0..w {
                let below = (y + 1) * w;
                let l = self.heat[below + x.saturating_sub(1)];
                let c = self.heat[below + x];
                let r = self.heat[below + (x + 1).min(w - 1)];
                let b2 = self.heat[((y + 2).min(h - 1)) * w + x];
                let cool = 0.009 + self.rand() * 0.014;
                self.heat[y * w + x] = ((l + c + r + b2) * 0.25 - cool * (72.0 / h as f32)).max(0.0);
            }
        }
    }

    fn fire_paint(&mut self) {
        for (i, &v) in self.heat.iter().enumerate() {
            let p = i * 3;
            self.img.rgb[p] = (v * 3.0).min(1.0).mul_add(255.0, 0.0) as u8;
            self.img.rgb[p + 1] = ((v * 3.0 - 1.0).clamp(0.0, 1.0) * 255.0) as u8;
            self.img.rgb[p + 2] = ((v * 3.0 - 2.0).clamp(0.0, 1.0) * 255.0) as u8;
        }
    }
}

impl Source for Generator {
    fn advance(&mut self, t: f64) -> Result<bool, String> {
        match self.kind {
            Kind::Plasma => self.plasma(t as f32 * 0.8),
            Kind::Rings => self.rings(t as f32),
            Kind::Synthwave => self.synthwave(t as f32),
            Kind::Fire => {
                // Fixed 30 Hz simulation steps so speed doesn't depend on fps.
                let mut steps = 0;
                while self.last_step < t && steps < 8 {
                    self.fire_step();
                    self.last_step += 1.0 / 30.0;
                    steps += 1;
                }
                if self.last_step < t {
                    self.last_step = t;
                }
                self.fire_paint();
            }
            Kind::Void => {
                return Ok(!std::mem::replace(&mut self.drawn, true));
            }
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
        self.kind != Kind::Void
    }
    fn describe(&self) -> String {
        match self.kind {
            Kind::Plasma => "Built-in · Plasma",
            Kind::Fire => "Built-in · Fire",
            Kind::Rings => "Built-in · Rings",
            Kind::Synthwave => "Built-in · Synthwave",
            Kind::Void => "Built-in · Void (effects only)",
        }
        .into()
    }
}
