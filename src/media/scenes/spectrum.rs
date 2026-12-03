//! Spectrum: a scrolling spectrogram over a bar visualizer, driven by a
//! little synthetic track (kick, hats and a chord that changes every bar).

use super::*;

pub struct Spectrum {
    img: Img,
    /// Spectrogram history, `w` columns of `top` rows, oldest first (ring buffer).
    hist: Vec<f32>,
    head: usize,
    top: usize,
    bands: Vec<f32>,
    pal: Vec<[u8; 3]>,
    rng: Rng,
    last_step: f64,
}

impl Spectrum {
    pub fn new(aspect: f32, detail: usize) -> Spectrum {
        let (w, h) = size(aspect, detail, 180, 320);
        let top = (h as f32 * 0.6) as usize;
        let mut s = Spectrum {
            img: Img::new(w, h),
            hist: vec![0.0; w * top],
            head: 0,
            top,
            bands: vec![0.0; top],
            pal: palette(&[
                (0.0, [6.0, 0.0, 16.0]),
                (0.3, [52.0, 12.0, 90.0]),
                (0.55, [130.0, 50.0, 180.0]),
                (0.8, [230.0, 120.0, 220.0]),
                (1.0, [255.0, 236.0, 255.0]),
            ]),
            rng: Rng(0x0dd_ba11),
            last_step: 0.0,
        };
        // Fill the history so the screen isn't empty at the start.
        for k in 0..w {
            s.analyse((k as f32 - w as f32) / 30.0 + 100.0);
            for b in 0..top {
                s.hist[b * w + s.head] = s.bands[b];
            }
            s.head = (s.head + 1) % w;
        }
        s
    }

    /// One analysis frame of the synthetic track at time t.
    fn analyse(&mut self, t: f32) {
        let n = self.top;
        let beat = 0.5;
        let kick = (-(t % beat) / 0.07).exp();
        let hat = (-((t + beat * 0.5) % (beat * 0.5)) / 0.025).exp();
        let bar = (t / (beat * 8.0)).floor() as i32;
        let roots = [0.18, 0.24, 0.21, 0.27];
        let root = roots[bar.rem_euclid(4) as usize];
        let swell = 0.6 + 0.4 * (t * 0.7).sin().abs();
        for b in 0..n {
            // Row 0 is the top of the spectrogram = highest frequency.
            let f = 1.0 - b as f32 / n as f32;
            let mut e = 0.02 + 0.1 * (1.0 - f).powi(2);
            e += kick * (-(f / 0.12).powi(2)).exp() * 1.1;
            e += hat * smoothstep(0.65, 0.95, f) * 0.6;
            for (k, mult) in [1.0f32, 1.25, 1.5, 2.0, 3.0].iter().enumerate() {
                let p = root * mult;
                let amp = swell * 0.95 / (k as f32 + 1.0);
                e += amp * (-((f - p) / 0.016).powi(2)).exp();
            }
            // An arpeggio up high: one note per half beat, decaying.
            let step = (t / (beat * 0.5)).floor() as i32;
            let note = [1.0f32, 1.25, 1.5, 2.0, 1.5, 1.25][step.rem_euclid(6) as usize];
            let env = (-(t % (beat * 0.5)) / 0.18).exp();
            e += env * 1.0 * (-((f - root * note * 2.4) / 0.012).powi(2)).exp();
            e += env * 0.5 * (-((f - root * note * 4.8) / 0.012).powi(2)).exp();
            e += self.rng.f() * self.rng.f() * 0.2;
            self.bands[b] = self.bands[b] * 0.35 + e.min(1.3) * 0.65;
        }
    }
}

impl Source for Spectrum {
    fn advance(&mut self, t: f64) -> Result<bool, String> {
        let (w, h, top) = (self.img.w, self.img.h, self.top);
        // Fixed 30 Hz analysis steps so the scroll speed doesn't depend on fps.
        let mut steps = 0;
        while self.last_step < t && steps < 8 {
            self.analyse(self.last_step as f32);
            for b in 0..top {
                self.hist[b * w + self.head] = self.bands[b];
            }
            self.head = (self.head + 1) % w;
            self.last_step += 1.0 / 30.0;
            steps += 1;
        }
        if self.last_step < t {
            self.last_step = t;
        }
        self.img.rgb.iter_mut().for_each(|b| *b = 0);
        // Spectrogram, newest column on the right.
        for y in 0..top {
            for x in 0..w {
                let col = (self.head + x) % w;
                let v = self.hist[y * w + col];
                let c = self.pal[(v.clamp(0.0, 1.0) * 255.0) as usize];
                self.img.rgb[(y * w + x) * 3..(y * w + x) * 3 + 3].copy_from_slice(&c);
            }
        }
        // Bars: a mirrored waveform below, one bar every other column.
        let base = top + (h - top) / 2 + 1;
        let max_h = ((h - top) / 2).saturating_sub(2) as f32;
        let tf = t as f32;
        for x in (0..w).step_by(2) {
            let f = x as f32 / w as f32;
            let b = ((1.0 - f) * (top - 1) as f32) as usize;
            let wav = (tf * 9.0 + f * 40.0).sin() * 0.25 + (tf * 3.1 + f * 13.0).sin() * 0.2;
            let amp = (self.bands[b.min(top - 1)] * 0.8 + wav.abs()).min(1.0);
            let len = (amp * max_h) as usize;
            for k in 0..=len {
                let bright = 1.0 - k as f32 / (max_h + 1.0) * 0.6;
                let c = [110.0 * bright, 180.0 * bright, 255.0 * bright];
                for y in [base.saturating_sub(k), (base + k).min(h - 1)] {
                    put(&mut self.img.rgb, y * w + x, c);
                }
            }
        }
        // Thin baseline.
        for x in 0..w {
            put(&mut self.img.rgb, base * w + x, [70.0, 110.0, 160.0]);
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
        "Built-in · Spectrum".into()
    }
}
