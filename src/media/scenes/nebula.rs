//! Nebula: a swirling violet orb inside a slowly turning hexagon, on a field
//! of faint stars. Two noise layers rotate against each other; the cursor
//! tugs the core toward it when following the mouse.

use super::*;

const N: usize = 256;

pub struct Nebula {
    img: Img,
    tex: Vec<f32>,
    tex2: Vec<f32>,
    stars: Vec<(usize, f32, f32)>,
    trig: Trig,
    pointer: Option<(f32, f32)>,
    pull: (f32, f32),
    /// Density 0..1.4 -> color.
    pal: Vec<[u8; 3]>,
}

impl Nebula {
    pub fn new(aspect: f32, detail: usize) -> Nebula {
        let (w, h) = size(aspect, detail, 150, 230);
        let mut rng = Rng(0x5eed_1234);
        let stars = (0..(w * h / 90))
            .map(|_| {
                let i = (rng.f() * (w * h) as f32) as usize % (w * h);
                (i, rng.range(0.0, std::f32::consts::TAU), rng.range(0.5, 2.0))
            })
            .collect();
        Nebula {
            img: Img::new(w, h),
            tex: noise_texture(N, 6.0, 5, 41),
            tex2: noise_texture(N, 4.0, 4, 42),
            stars,
            trig: Trig::new(),
            pointer: None,
            pull: (0.0, 0.0),
            pal: palette(&[
                (0.0, [0.0, 0.0, 0.0]),
                (0.25 / 1.4, [58.0, 8.0, 92.0]),
                (0.55 / 1.4, [176.0, 48.0, 196.0]),
                (0.85 / 1.4, [250.0, 140.0, 232.0]),
                (1.2 / 1.4, [255.0, 236.0, 255.0]),
            ]),
        }
    }
}

impl Source for Nebula {
    fn advance(&mut self, t: f64) -> Result<bool, String> {
        let t = t as f32;
        let (w, h) = (self.img.w, self.img.h);
        let (wf, hf) = (w as f32, h as f32);
        let rad = hf * 0.36;
        let target = match self.pointer {
            Some((px, py)) => ((px - 0.5) * wf * 0.08, (py - 0.5) * hf * 0.08),
            None => (0.0, 0.0),
        };
        self.pull.0 += (target.0 - self.pull.0) * 0.08;
        self.pull.1 += (target.1 - self.pull.1) * 0.08;
        let (cx, cy) = (wf * 0.5 + self.pull.0, hf * 0.5 + self.pull.1);
        let hex_rot = t * 0.12;
        let sweep = (t * 0.9) % std::f32::consts::TAU;
        self.img.rgb.iter_mut().for_each(|b| *b = 0);
        for &(i, ph, sp) in &self.stars {
            let tw = 0.35 + 0.65 * (0.5 + 0.5 * self.trig.sin(t * sp + ph));
            let v = (110.0 * tw) as u8;
            self.img.rgb[i * 3..i * 3 + 3].copy_from_slice(&[v, v, (v as f32 * 1.2).min(255.0) as u8]);
        }
        for y in 0..h {
            for x in 0..w {
                let (dx, dy) = ((x as f32 + 0.5 - cx) / rad, (y as f32 + 0.5 - cy) / rad);
                let d = (dx * dx + dy * dy).sqrt();
                if d > 1.45 {
                    continue;
                }
                let a = atan2(dy, dx);
                let i = y * w + x;
                let mut c = get(&self.img.rgb, i);
                // Hexagon frame.
                let seg = std::f32::consts::PI / 3.0;
                let local = (a - hex_rot).rem_euclid(seg) - seg * 0.5;
                let hex_r = 1.22 * (seg * 0.5).cos() / local.cos();
                let edge = (d - hex_r).abs();
                if edge < 0.06 {
                    let mut lit = (-(((a - sweep).rem_euclid(std::f32::consts::TAU)) * 1.2)).exp();
                    lit = 0.35 + 0.65 * lit;
                    let k = smoothstep(0.06, 0.0, edge) * lit;
                    c = mix(c, [150.0, 120.0, 255.0], k);
                }
                if d < 1.15 {
                    // Two counter-rotating, twisted layers.
                    let twist = (1.0 - d) * 2.2;
                    let a1 = a + t * 0.18 + twist;
                    let a2 = a - t * 0.11 - twist * 0.6;
                    let (u1, v1) = (0.5 + d * 0.42 * self.trig.cos(a1), 0.5 + d * 0.42 * self.trig.sin(a1));
                    let (u2, v2) = (0.5 + d * 0.5 * self.trig.cos(a2), 0.5 + d * 0.5 * self.trig.sin(a2));
                    let n1 = sample_wrap(&self.tex, N, u1, v1);
                    let n2 = sample_wrap(&self.tex2, N, u2 + t * 0.01, v2);
                    let fall = smoothstep(1.12, 0.15, d);
                    let dens = (n1 * 0.75 + n2 * 0.55 - 0.45).max(0.0) * 1.9 * fall;
                    let core = (-d * d * 7.0).exp() * 0.9;
                    let v = (dens + core).min(1.4);
                    let pc = self.pal[(v * (255.0 / 1.4)) as usize];
                    let mut neb = [pc[0] as f32, pc[1] as f32, pc[2] as f32];
                    // Cyan filaments where the second layer peaks.
                    let fil = smoothstep(0.62, 0.8, n2) * fall * 0.8;
                    neb = mix(neb, [70.0, 210.0, 255.0], fil * 0.6);
                    c = [c[0].max(neb[0]), c[1].max(neb[1]), c[2].max(neb[2])];
                }
                put(&mut self.img.rgb, i, c);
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
        "Built-in · Nebula".into()
    }
    fn set_pointer(&mut self, p: Option<(f32, f32)>) {
        self.pointer = p;
    }
    fn uses_pointer(&self) -> bool {
        true
    }
}
