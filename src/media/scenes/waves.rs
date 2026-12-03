//! Golden waves: diagonal ribbons filled with fine rippling stripes, like
//! moiré on brushed gold. The cursor leaves a ripple when following the mouse.

use super::*;

pub struct Waves {
    img: Img,
    trig: Trig,
    pal: Vec<[u8; 3]>,
    pointer: Option<(f32, f32)>,
    ripple: (f32, f32, f32),
}

impl Waves {
    pub fn new(aspect: f32, detail: usize) -> Waves {
        let (w, h) = size(aspect, detail, 150, 230);
        Waves {
            img: Img::new(w, h),
            trig: Trig::new(),
            pal: palette(&[
                (0.0, [0.0, 0.0, 0.0]),
                (0.25, [70.0, 26.0, 0.0]),
                (0.55, [196.0, 112.0, 10.0]),
                (0.8, [255.0, 196.0, 40.0]),
                (1.0, [255.0, 244.0, 170.0]),
            ]),
            pointer: None,
            ripple: (0.5, 0.5, 0.0),
        }
    }
}

impl Source for Waves {
    fn advance(&mut self, t: f64) -> Result<bool, String> {
        let t = t as f32;
        let (w, h) = (self.img.w, self.img.h);
        let hf = h as f32;
        let (sa, ca) = (0.48f32.sin(), 0.48f32.cos());
        let period = hf / 2.4; // ribbons across the screen
        let stripe = hf / 26.0; // fine stripes inside a ribbon
        let tau = std::f32::consts::TAU;
        // The ripple eases toward the cursor and fades when it stops.
        let (rx, ry, ra) = &mut self.ripple;
        match self.pointer {
            Some((px, py)) => {
                let moved = ((px - *rx).powi(2) + (py - *ry).powi(2)).sqrt();
                *rx += (px - *rx) * 0.3;
                *ry += (py - *ry) * 0.3;
                *ra = (*ra * 0.96 + moved * 6.0).min(1.0);
            }
            None => *ra *= 0.9,
        }
        let (rx, ry, ra) = (self.ripple.0 * w as f32, self.ripple.1 * hf, self.ripple.2);
        let sigma = 1.0 / (hf * 0.22).powi(2);
        for y in 0..h {
            let yf = y as f32;
            for x in 0..w {
                let xf = x as f32;
                let along = xf * ca - yf * sa;
                let across = xf * sa + yf * ca;
                let wob = 0.9 * self.trig.sin(along / period * 0.9 + t * 0.25);
                let band = self.trig.sin(across / period * tau + wob);
                let m = smoothstep(-0.55, 0.35, band);
                if m <= 0.0 {
                    self.img.rgb[(y * w + x) * 3..(y * w + x) * 3 + 3].copy_from_slice(&[0, 0, 0]);
                    continue;
                }
                let mut phase =
                    along / stripe * tau * 0.5 + 1.8 * self.trig.sin(across / period * tau * 2.0 + t * 1.1) + t * 1.6;
                if ra > 0.01 {
                    let d2 = (xf - rx).powi(2) + (yf - ry).powi(2);
                    let k = (-d2 * sigma).exp();
                    if k > 0.01 {
                        phase += ra * 3.0 * k * self.trig.sin(d2.sqrt() * 0.35 - t * 7.0);
                    }
                }
                let s = 0.5 + 0.5 * self.trig.sin(phase);
                let shimmer = 0.75 + 0.25 * self.trig.sin(along * 0.04 - t * 1.3 + across * 0.02);
                let v = m * s * s * shimmer * (0.55 + 0.45 * m);
                let c = self.pal[(v * 255.0).clamp(0.0, 255.0) as usize];
                self.img.rgb[(y * w + x) * 3..(y * w + x) * 3 + 3].copy_from_slice(&c);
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
        true
    }
    fn describe(&self) -> String {
        "Built-in · Golden Waves".into()
    }
    fn set_pointer(&mut self, p: Option<(f32, f32)>) {
        self.pointer = p;
    }
    fn uses_pointer(&self) -> bool {
        true
    }
}
