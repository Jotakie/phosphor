//! Clockwork: interlocking gears that really mesh (each turns at the right
//! ratio and phase for its neighbour), with brushed-metal shading.

use super::*;

struct Gear {
    x: f32,
    y: f32,
    /// Pitch radius (where teeth meet), pixels.
    rp: f32,
    teeth: f32,
    /// Rotation = speed * t + phase.
    speed: f32,
    phase: f32,
    color: Rgb,
    spokes: f32,
}

pub struct Gears {
    img: Img,
    bg: Vec<u8>,
    gears: Vec<Gear>,
    module: f32,
}

impl Gears {
    pub fn new(aspect: f32, detail: usize) -> Gears {
        let (w, h) = size(aspect, detail, 180, 320);
        let (wf, hf) = (w as f32, h as f32);
        let m = hf * 0.022; // tooth size
        let white = [228.0, 232.0, 240.0];
        let cyan = [80.0, 210.0, 240.0];
        // (parent index, direction from parent, teeth, color, spokes)
        let plan: [(Option<usize>, f32, f32, Rgb, f32); 5] = [
            (None, 0.0, 22.0, white, 6.0),
            (Some(0), -0.25, 14.0, cyan, 5.0),
            (Some(0), 2.6, 11.0, white, 4.0),
            (Some(1), 0.9, 9.0, white, 3.0),
            (Some(1), -1.2, 8.0, cyan, 3.0),
        ];
        let mut gears: Vec<Gear> = Vec::new();
        for (parent, dir, teeth, color, spokes) in plan {
            let rp = teeth * m * 0.5;
            let g = match parent {
                None => Gear {
                    x: 0.0,
                    y: 0.0,
                    rp,
                    teeth,
                    speed: 0.22,
                    phase: 0.0,
                    color,
                    spokes,
                },
                Some(pi) => {
                    let p = &gears[pi];
                    let dist = p.rp + rp;
                    let ratio = p.teeth / teeth;
                    // Child turns the other way; phase lines a gap up with the
                    // parent's tooth on the line between centers.
                    let speed = -p.speed * ratio;
                    let pi = std::f32::consts::PI;
                    let phase = dir + pi + (dir - pi / p.teeth - p.phase) * ratio;
                    Gear {
                        x: p.x + dist * dir.cos(),
                        y: p.y + dist * dir.sin(),
                        rp,
                        teeth,
                        speed,
                        phase,
                        color,
                        spokes,
                    }
                }
            };
            gears.push(g);
        }
        // Center the whole assembly.
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for g in &gears {
            let ro = g.rp + m;
            x0 = x0.min(g.x - ro);
            x1 = x1.max(g.x + ro);
            y0 = y0.min(g.y - ro);
            y1 = y1.max(g.y + ro);
        }
        let fit = ((wf * 0.86) / (x1 - x0)).min((hf * 0.92) / (y1 - y0));
        let (ox, oy) = ((x0 + x1) * 0.5, (y0 + y1) * 0.5);
        for g in &mut gears {
            g.x = wf * 0.5 + (g.x - ox) * fit;
            g.y = hf * 0.5 + (g.y - oy) * fit;
            g.rp *= fit;
        }
        let module = m * fit;

        let mut bg = vec![0u8; w * h * 3];
        for y in 0..h {
            for x in 0..w {
                let (u, v) = (x as f32 / wf - 0.5, y as f32 / hf - 0.5);
                let vig = 1.0 - (u * u * 1.6 + v * v * 2.0);
                let dots = if x % 6 == 0 && y % 4 == 0 { 26.0 } else { 0.0 };
                let n = fbm(x as f32 * 0.04, y as f32 * 0.06, 3, 51) * 22.0;
                // Soft shadows under the gears.
                let mut shade: f32 = 1.0;
                for g in &gears {
                    let d = ((x as f32 - g.x - module * 0.8).powi(2) + (y as f32 - g.y - module * 1.2).powi(2)).sqrt();
                    shade = shade.min(0.35 + 0.65 * smoothstep(g.rp * 0.9, g.rp + module * 3.0, d));
                }
                let k = (8.0 + n + dots) * vig * shade;
                put(&mut bg, y * w + x, [k * 0.8, k * 0.9, k * 1.1]);
            }
        }
        Gears {
            img: Img::new(w, h),
            bg,
            gears,
            module,
        }
    }
}

impl Source for Gears {
    fn advance(&mut self, t: f64) -> Result<bool, String> {
        let t = t as f32;
        let (w, h) = (self.img.w, self.img.h);
        self.img.rgb.copy_from_slice(&self.bg);
        let m = self.module;
        let tau = std::f32::consts::TAU;
        let light = -2.3f32;
        for g in &self.gears {
            let rot = g.speed * t + g.phase;
            let (rr, ro) = (g.rp - 1.25 * m, g.rp + m);
            let x0 = (g.x - ro).floor().max(0.0) as usize;
            let x1 = ((g.x + ro).ceil() as usize).min(w - 1);
            let y0 = (g.y - ro).floor().max(0.0) as usize;
            let y1 = ((g.y + ro).ceil() as usize).min(h - 1);
            let (hub, ring_in, ring_out) = (g.rp * 0.16, g.rp * 0.3, g.rp * 0.72);
            for y in y0..=y1 {
                for x in x0..=x1 {
                    let (dx, dy) = (x as f32 + 0.5 - g.x, y as f32 + 0.5 - g.y);
                    let d = (dx * dx + dy * dy).sqrt();
                    if d > ro || d < hub {
                        continue;
                    }
                    let a = atan2(dy, dx);
                    let rel = a - rot;
                    // Teeth: trapezoids, wide at the root and narrower at the tip.
                    let mut on = d <= rr;
                    let mut tooth = false;
                    if !on {
                        let f = (rel * g.teeth / tau).rem_euclid(1.0);
                        let td = (f - 0.5).abs();
                        let k = ((d - rr) / (ro - rr)).clamp(0.0, 1.0);
                        if td < 0.31 - 0.09 * k {
                            on = true;
                            tooth = true;
                        }
                    }
                    if !on {
                        continue;
                    }
                    // Spoke windows between the hub ring and the rim.
                    if d > ring_in && d < ring_out {
                        let f = (rel * g.spokes / tau).rem_euclid(1.0);
                        if (f - 0.5).abs() < 0.3 {
                            continue;
                        }
                    }
                    let lit = 0.5 + 0.5 * (a - light).cos();
                    let mut k = if tooth {
                        0.62 + 0.38 * lit
                    } else if d > rr - m * 1.2 {
                        0.55 + 0.45 * lit // outer rim bevel
                    } else if d < ring_in {
                        0.5 + 0.5 * (1.0 - lit) // raised hub
                    } else {
                        0.6 + 0.12 * (d * 1.7).sin() + 0.1 * lit // brushed face
                    };
                    // Dark lines at the edges of every part.
                    let near = (d - ring_in).abs().min((d - ring_out).abs());
                    if near < 0.7 && !tooth {
                        k *= 0.55;
                    }
                    put(&mut self.img.rgb, y * w + x, scale(g.color, k));
                }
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
        "Built-in · Gears".into()
    }
}
