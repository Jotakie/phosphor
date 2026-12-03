//! Target: flickering red slabs on dark static, with a HUD crosshair that
//! tracks the cursor (or hunts on its own) and locks on when it stops.

use super::*;

pub struct Target {
    img: Img,
    bg: Vec<u8>,
    trig: Trig,
    rng: Rng,
    pointer: Option<(f32, f32)>,
    pos: (f32, f32),
    lag: (f32, f32),
    still: f32,
    goal: (f32, f32),
    goal_at: f32,
    glitch_left: f32,
    next_glitch: f32,
    last_t: f32,
}

impl Target {
    pub fn new(aspect: f32, detail: usize) -> Target {
        let (w, h) = size(aspect, detail, 180, 280);
        let mut bg = vec![0u8; w * h * 3];
        for y in 0..h {
            for x in 0..w {
                // Mostly dark, with patches of static and a faint HUD grid,
                // so the red slabs and the crosshair stand out.
                let n = fbm(x as f32 * 0.06, y as f32 * 0.1, 3, 71);
                let grain = hash(x as i32, y as i32, 72);
                let patch = smoothstep(0.5, 0.8, n);
                let mut k = 4.0 + 34.0 * patch * grain + if grain > 0.96 { 50.0 } else { 0.0 };
                if x % 20 == 0 || y % 14 == 0 {
                    k += 16.0;
                }
                put(&mut bg, y * w + x, [k, k, k * 1.03]);
            }
        }
        Target {
            img: Img::new(w, h),
            bg,
            trig: Trig::new(),
            rng: Rng(0x4242_4242),
            pointer: None,
            pos: (w as f32 * 0.5, h as f32 * 0.5),
            lag: (w as f32 * 0.5, h as f32 * 0.5),
            still: 0.0,
            goal: (0.5, 0.5),
            goal_at: 0.0,
            glitch_left: 0.0,
            next_glitch: 6.0,
            last_t: 0.0,
        }
    }

    fn plot(&mut self, x: i32, y: i32, c: Rgb) {
        let (w, h) = (self.img.w as i32, self.img.h as i32);
        if x >= 0 && y >= 0 && x < w && y < h {
            put(&mut self.img.rgb, (y * w + x) as usize, c);
        }
    }

    fn rect(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, c: Rgb) {
        for x in x0..=x1 {
            self.plot(x, y0, c);
            self.plot(x, y1, c);
        }
        for y in y0..=y1 {
            self.plot(x0, y, c);
            self.plot(x1, y, c);
        }
    }

    fn fill(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, c: Rgb) {
        for y in y0..=y1 {
            for x in x0..=x1 {
                self.plot(x, y, c);
            }
        }
    }
}

impl Source for Target {
    fn advance(&mut self, t: f64) -> Result<bool, String> {
        let t = t as f32;
        let dt = (t - self.last_t).clamp(0.0, 0.25);
        self.last_t = t;
        let (w, h) = (self.img.w, self.img.h);
        let (wf, hf) = (w as f32, h as f32);

        // Where the crosshair wants to be.
        let want = match self.pointer {
            Some((px, py)) => (px.clamp(0.0, 1.0) * wf, py.clamp(0.0, 1.0) * hf),
            None => {
                if t >= self.goal_at {
                    self.goal = (self.rng.range(0.15, 0.85), self.rng.range(0.2, 0.8));
                    self.goal_at = t + self.rng.range(1.2, 3.0);
                }
                (self.goal.0 * wf, self.goal.1 * hf)
            }
        };
        let k = 1.0 - (-dt * if self.pointer.is_some() { 18.0 } else { 5.0 }).exp();
        let moved = ((want.0 - self.pos.0).powi(2) + (want.1 - self.pos.1).powi(2)).sqrt();
        self.pos.0 += (want.0 - self.pos.0) * k;
        self.pos.1 += (want.1 - self.pos.1) * k;
        let kl = 1.0 - (-dt * 2.5).exp();
        self.lag.0 += (self.pos.0 - self.lag.0) * kl;
        self.lag.1 += (self.pos.1 - self.lag.1) * kl;
        self.still = if moved < 0.8 { self.still + dt } else { 0.0 };
        let lock = smoothstep(0.4, 0.9, self.still);
        let (cx, cy) = self.pos;

        // Background static plus diagonal red slabs.
        self.img.rgb.copy_from_slice(&self.bg);
        let (sa, ca) = (0.56f32.sin(), 0.56f32.cos());
        let reach = 1.0 / (hf * 0.35).powi(2);
        for y in 0..h {
            for x in 0..w {
                let (xf, yf) = (x as f32, y as f32);
                let p = xf * ca + yf * sa + t * 3.0;
                let q = -xf * sa + yf * ca;
                let (cw, ch) = (hf * 0.16, hf * 0.065);
                let (gx, gy) = ((p / cw).floor() as i32, (q / ch).floor() as i32);
                let epoch = (t * 0.7 + hash(gx, gy, 73) * 9.0).floor() as i32;
                let on = hash(gx * 31 + epoch, gy, 74);
                if on < 0.27 {
                    let (fx, fy) = (p / cw - gx as f32, q / ch - gy as f32);
                    let inset = fx > 0.06 && fx < 0.94 && fy > 0.12 && fy < 0.88;
                    if inset {
                        let near = (-((xf - cx).powi(2) + (yf - cy).powi(2)) * reach).exp();
                        let tex = 0.75 + 0.25 * hash(x as i32 / 2, y as i32, 75);
                        let k = (0.55 + 0.45 * near + 0.2 * lock * near) * tex;
                        put(&mut self.img.rgb, y * w + x, [255.0 * k, 66.0 * k, 70.0 * k]);
                    }
                }
            }
        }

        // Crosshair lines with a gap around the center.
        let (ix, iy) = (cx.round() as i32, cy.round() as i32);
        let gap = (hf * 0.06) as i32;
        let line = [205.0, 205.0, 215.0];
        for x in 0..w as i32 {
            if (x - ix).abs() > gap {
                self.plot(x, iy, line);
                self.plot(x, iy + 1, line);
            }
        }
        for y in 0..h as i32 {
            if (y - iy).abs() > gap {
                self.plot(ix, y, line);
            }
        }
        // Brackets: wide while moving, tight and red once locked.
        let size = (hf * (0.16 - 0.07 * lock)) as i32;
        let arm = (size / 2).max(2);
        let bc: Rgb = mix([240.0, 240.0, 240.0], [255.0, 60.0, 60.0], lock);
        for (sx, sy) in [(-1, -1), (1, -1), (-1, 1), (1, 1)] {
            let (x0, y0) = (ix + sx * size, iy + sy * size);
            // Two pixels thick so the brackets survive the ASCII pass.
            for k in 0..arm {
                self.plot(x0 - sx * k, y0, bc);
                self.plot(x0 - sx * k, y0 - sy, bc);
                self.plot(x0, y0 - sy * k, bc);
                self.plot(x0 - sx, y0 - sy * k, bc);
            }
        }
        let pulse = 0.5 + 0.5 * self.trig.sin(t * 8.0);
        self.fill(
            ix - 1,
            iy - 1,
            ix + 1,
            iy + 2,
            mix([120.0, 0.0, 0.0], [255.0, 80.0, 80.0], pulse),
        );
        // Label box beside the crosshair.
        let (bx, by) = (ix + size + 4, iy + size / 2);
        let bw = (wf * 0.14) as i32;
        self.fill(bx, by, bx + bw, by + 9, mix([14.0, 14.0, 16.0], [60.0, 6.0, 8.0], lock));
        self.rect(bx, by, bx + bw, by + 9, bc);
        let filled = ((bw - 4) as f32 * (0.4 + 0.6 * lock)) as i32;
        for k in 0..filled {
            if k % 4 != 3 {
                self.plot(bx + 2 + k, by + 3, [250.0, 250.0, 250.0]);
                self.plot(bx + 2 + k, by + 4, [250.0, 250.0, 250.0]);
            }
            if k < filled / 2 {
                self.plot(bx + 2 + k, by + 7, [150.0, 150.0, 160.0]);
            }
        }
        // A trailing frame that follows lazily.
        let (lx, ly) = (self.lag.0 as i32, self.lag.1 as i32);
        let fw = (wf * 0.2) as i32;
        let fh = (hf * 0.22) as i32;
        self.rect(lx - fw, ly - fh, lx + fw, ly + fh, [120.0, 120.0, 128.0]);
        self.rect(lx - fw, ly - fh + 1, lx + fw, ly + fh - 1, [120.0, 120.0, 128.0]);

        if self.glitch_left > 0.0 {
            self.glitch_left -= dt;
            glitch(&mut self.img, &mut self.rng, 0.8);
        } else if t >= self.next_glitch {
            self.glitch_left = self.rng.range(0.06, 0.2);
            self.next_glitch = t + self.rng.range(4.0, 10.0);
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
        "Built-in · Target".into()
    }
    fn set_pointer(&mut self, p: Option<(f32, f32)>) {
        self.pointer = p;
    }
    fn uses_pointer(&self) -> bool {
        true
    }
}
