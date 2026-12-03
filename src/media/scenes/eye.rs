//! Interactive eyes.
//!
//! The eyeball is a lit sphere. Its iris and sclera are textures painted once
//! in the eye's own coordinates and looked up through the eye's rotation, so
//! the iris foreshortens naturally as the eye turns toward the cursor. Lids,
//! blinking, micro-saccades and a breathing pupil keep it alive.

use super::*;

#[derive(Clone, Copy, PartialEq)]
pub enum Style {
    /// Pale iris with crimson fibers, veined sclera, dark skin. Glitches now and then.
    Crimson,
    /// Golden iris in a black almond on warm wood grain.
    Watcher,
}

const TEX: usize = 256;

pub struct Eye {
    style: Style,
    img: Img,
    bg: Vec<u8>,
    iris: Vec<Rgb>,
    sclera: Vec<Rgb>,
    trig: Trig,
    // geometry, in image pixels
    cx: f32,
    cy: f32,
    r: f32,
    half_w: f32,
    up_h: f32,
    lo_h: f32,
    /// Iris radius in sphere units.
    iris_r: f32,
    /// Lid curves of the open eye, per column (offset from cy).
    up0: Vec<f32>,
    lo0: Vec<f32>,
    lashes: Vec<(usize, f32, f32)>,
    // state
    yaw: f32,
    pitch: f32,
    t_yaw: f32,
    t_pitch: f32,
    jitter: (f32, f32),
    pupil: f32,
    pointer: Option<(f32, f32)>,
    last_pointer: Option<(f32, f32)>,
    still_for: f32,
    speed: f32,
    blink_at: f32,
    blink_phase: f32,
    double_blink: bool,
    wander_at: f32,
    saccade_at: f32,
    glitch_left: f32,
    glitch_amount: f32,
    next_glitch: f32,
    rng: Rng,
    last_t: f32,
    drawn: [f32; 4],
    first: bool,
}

impl Eye {
    pub fn new(style: Style, aspect: f32, detail: usize) -> Eye {
        let (w, h) = size(aspect, detail, 200, 360);
        let (wf, hf) = (w as f32, h as f32);
        let (cx, cy) = (wf * 0.5, hf * 0.5);
        let (half_w, up_h, lo_h, r, iris_r) = match style {
            Style::Crimson => {
                let hw = (wf * 0.43).min(hf * 1.05);
                (hw, hw * 0.44, hw * 0.33, hw * 1.0, 0.50)
            }
            Style::Watcher => {
                let hw = (wf * 0.40).min(hf * 1.0);
                (hw, hw * 0.38, hw * 0.38, hw * 0.64, 0.60)
            }
        };
        let mut e = Eye {
            style,
            img: Img::new(w, h),
            bg: vec![0; w * h * 3],
            iris: Vec::new(),
            sclera: Vec::new(),
            trig: Trig::new(),
            cx,
            cy,
            r,
            half_w,
            up_h,
            lo_h,
            iris_r,
            up0: vec![0.0; w],
            lo0: vec![0.0; w],
            lashes: Vec::new(),
            yaw: 0.0,
            pitch: 0.0,
            t_yaw: 0.0,
            t_pitch: 0.0,
            jitter: (0.0, 0.0),
            pupil: 0.42,
            pointer: None,
            last_pointer: None,
            still_for: 0.0,
            speed: 0.0,
            blink_at: 2.0,
            blink_phase: -1.0,
            double_blink: false,
            wander_at: 0.0,
            saccade_at: 0.0,
            glitch_left: 0.0,
            glitch_amount: 0.0,
            next_glitch: 9.0,
            rng: Rng(0x2545_f491),
            last_t: 0.0,
            drawn: [f32::NAN; 4],
            first: true,
        };
        for x in 0..w {
            let u = (x as f32 + 0.5 - cx) / half_w;
            e.up0[x] = e.upper(u);
            e.lo0[x] = e.lower(u);
        }
        e.paint_iris();
        e.paint_sclera();
        e.paint_background();
        if style == Style::Crimson {
            let mut rng = Rng(0x9e37_79b9);
            let mut x = (cx - half_w * 0.92) as usize;
            while (x as f32) < cx + half_w * 0.92 {
                let u = (x as f32 - cx) / half_w;
                let len = r * rng.range(0.05, 0.11) * (1.0 - u * u).sqrt();
                let lean = u * 1.1 + rng.range(-0.25, 0.25);
                e.lashes.push((x, len, lean));
                x += 1 + (rng.f() * 2.0) as usize;
            }
        }
        e
    }

    /// Open upper lid, as an offset from the eye center (negative = up).
    fn upper(&self, u: f32) -> f32 {
        let k = (1.0 - u * u).max(0.0);
        match self.style {
            Style::Crimson => -self.up_h * k.powf(0.72) * (1.0 - 0.14 * u) - self.half_w * 0.05 * u,
            Style::Watcher => -self.up_h * k,
        }
    }

    fn lower(&self, u: f32) -> f32 {
        let k = (1.0 - u * u).max(0.0);
        match self.style {
            Style::Crimson => self.lo_h * k.powf(0.9) * (1.0 + 0.1 * u) - self.half_w * 0.05 * u,
            Style::Watcher => self.lo_h * k,
        }
    }

    // ------------------------------------------------------------ textures

    fn paint_iris(&mut self) {
        let mut rng = Rng(0x1234_5678);
        // (angle, half width, start radius, end radius, strength)
        let fibers: Vec<(f32, f32, f32, f32, f32)> = match self.style {
            Style::Crimson => (0..44)
                .map(|k| {
                    (
                        k as f32 / 44.0 * std::f32::consts::TAU + rng.range(-0.04, 0.04),
                        rng.range(0.045, 0.1),
                        rng.range(0.29, 0.4),
                        rng.range(0.66, 0.9),
                        rng.range(0.6, 1.0),
                    )
                })
                .collect(),
            Style::Watcher => Vec::new(),
        };
        self.iris = vec![[0.0; 3]; TEX * TEX];
        for ty in 0..TEX {
            for tx in 0..TEX {
                let qx = tx as f32 / (TEX - 1) as f32 * 2.0 - 1.0;
                let qy = ty as f32 / (TEX - 1) as f32 * 2.0 - 1.0;
                let rr = (qx * qx + qy * qy).sqrt();
                let th = qy.atan2(qx);
                let a01 = (th + std::f32::consts::PI) / std::f32::consts::TAU;
                let c = match self.style {
                    Style::Crimson => {
                        let grain = 0.86 + 0.28 * tile_noise(a01 * 120.0, rr * 4.0, 120, 3);
                        let mut c = scale(mix([232.0, 224.0, 224.0], [176.0, 166.0, 170.0], rr), grain);
                        let mut f: f32 = 0.0;
                        for &(fa, fw, rs, re, s) in &fibers {
                            if rr < rs || rr > re {
                                continue;
                            }
                            let d = (th - fa).rem_euclid(std::f32::consts::TAU);
                            let d = d.min(std::f32::consts::TAU - d);
                            let along = (rr - rs) / (re - rs);
                            let tw = fw * (1.0 - 0.65 * along);
                            if d < tw {
                                let ends = smoothstep(0.0, 0.12, along) * smoothstep(1.0, 0.75, along);
                                f = f.max(s * smoothstep(tw, tw * 0.25, d) * ends);
                            }
                        }
                        c = mix(c, [208.0, 30.0, 42.0], f);
                        c = mix(c, [96.0, 14.0, 22.0], smoothstep(0.36, 0.29, rr));
                        c = scale(c, 1.0 - 0.35 * (-((rr - 0.53) / 0.025).powi(2)).exp());
                        mix(c, [18.0, 10.0, 12.0], smoothstep(0.84, 0.97, rr))
                    }
                    Style::Watcher => {
                        let base = ramp(
                            &[
                                (0.0, [250.0, 220.0, 130.0]),
                                (0.42, [236.0, 196.0, 104.0]),
                                (0.55, [184.0, 140.0, 58.0]),
                                (0.85, [104.0, 76.0, 30.0]),
                                (1.0, [60.0, 42.0, 16.0]),
                            ],
                            rr,
                        );
                        let streak = tile_noise(a01 * 150.0, rr * 3.0, 150, 11);
                        let fine = tile_noise(a01 * 300.0, rr * 6.0, 300, 12);
                        let mut c = scale(base, 0.62 + 0.5 * streak + 0.22 * (fine - 0.5));
                        let crypt = tile_noise(a01 * 18.0, rr * 9.0, 18, 13);
                        if rr > 0.5 && rr < 0.85 {
                            c = scale(c, 1.0 - 0.5 * smoothstep(0.7, 0.85, crypt));
                        }
                        let collar = 0.47 + 0.05 * tile_noise(a01 * 10.0, 0.0, 10, 14);
                        c = mix(c, [255.0, 236.0, 160.0], 0.6 * (-((rr - collar) / 0.02).powi(2)).exp());
                        mix(c, [24.0, 16.0, 6.0], smoothstep(0.82, 0.98, rr))
                    }
                };
                self.iris[ty * TEX + tx] = c;
            }
        }
    }

    fn paint_sclera(&mut self) {
        self.sclera = vec![[0.0; 3]; TEX * TEX];
        let ir = self.iris_r;
        let mut veins = vec![0.0f32; TEX * TEX];
        if self.style == Style::Crimson {
            let mut rng = Rng(0x0bad_cafe);
            let mut stack: Vec<(f32, f32, f32, f32, f32)> = Vec::new();
            for k in 0..26 {
                let a = k as f32 / 26.0 * std::f32::consts::TAU + rng.range(-0.1, 0.1);
                stack.push((
                    a.cos() * 0.99,
                    a.sin() * 0.99,
                    a + std::f32::consts::PI,
                    1.0,
                    rng.range(0.25, 0.5),
                ));
            }
            while let Some((mut x, mut y, mut dir, strength, len)) = stack.pop() {
                let steps = (len * 160.0) as usize;
                for s in 0..steps {
                    dir += rng.range(-0.35, 0.35);
                    x += dir.cos() * 0.006;
                    y += dir.sin() * 0.006;
                    let rho = (x * x + y * y).sqrt();
                    if rho < ir * 1.05 {
                        break;
                    }
                    let fade = strength * (1.0 - s as f32 / steps as f32);
                    let (tx, ty) = (
                        ((x * 0.5 + 0.5) * TEX as f32) as i32,
                        ((y * 0.5 + 0.5) * TEX as f32) as i32,
                    );
                    let rad = if fade > 0.6 { 1 } else { 0 };
                    for oy in -rad..=rad {
                        for ox in -rad..=rad {
                            let (px, py) = (tx + ox, ty + oy);
                            if px >= 0 && py >= 0 && (px as usize) < TEX && (py as usize) < TEX {
                                let v = &mut veins[py as usize * TEX + px as usize];
                                *v = v.max(fade);
                            }
                        }
                    }
                    if strength > 0.4 && rng.f() < 0.012 {
                        stack.push((x, y, dir + rng.range(-1.0, 1.0), strength * 0.6, len * 0.5));
                    }
                }
            }
        }
        for ty in 0..TEX {
            for tx in 0..TEX {
                let lx = tx as f32 / (TEX - 1) as f32 * 2.0 - 1.0;
                let ly = ty as f32 / (TEX - 1) as f32 * 2.0 - 1.0;
                let rho = (lx * lx + ly * ly).sqrt();
                let c = match self.style {
                    Style::Crimson => {
                        let mut c = mix([248.0, 242.0, 240.0], [200.0, 130.0, 130.0], smoothstep(0.6, 1.0, rho));
                        c = scale(c, 0.92 + 0.12 * noise(lx * 9.0, ly * 9.0, 5));
                        c = mix(c, [150.0, 16.0, 26.0], veins[ty * TEX + tx] * 0.9);
                        // A second, thin ring outside the iris.
                        let ring = (-((rho - ir * 1.34) / 0.016).powi(2)).exp();
                        c = mix(c, [44.0, 34.0, 36.0], ring * 0.9);
                        scale(c, 1.0 - 0.3 * smoothstep(ir + 0.08, ir, rho))
                    }
                    Style::Watcher => {
                        let glow = (-(rho - ir).max(0.0) * 9.0).exp();
                        mix([16.0, 11.0, 6.0], [120.0, 82.0, 26.0], glow * 0.55)
                    }
                };
                self.sclera[ty * TEX + tx] = c;
            }
        }
    }

    fn paint_background(&mut self) {
        let (w, h) = (self.img.w, self.img.h);
        let (wf, hf) = (w as f32, h as f32);
        for y in 0..h {
            for x in 0..w {
                let (dx, dy) = (x as f32 + 0.5 - self.cx, y as f32 + 0.5 - self.cy);
                let u = dx / self.half_w;
                let uc = u.clamp(-1.0, 1.0);
                let (yu, yl) = (self.upper(uc), self.lower(uc));
                let vig = 1.0 - 0.55 * (((x as f32 / wf) - 0.5).powi(2) * 2.2 + ((y as f32 / hf) - 0.5).powi(2) * 2.6);
                let c = match self.style {
                    Style::Crimson => {
                        let m = fbm(x as f32 * 0.05, y as f32 * 0.08, 4, 21);
                        let pores = hash(x as i32, y as i32, 22) - 0.5;
                        let mut k = 0.45 + 0.8 * m + 0.25 * pores;
                        let above = yu - dy;
                        if above > 0.0 {
                            let fold = self.up_h * 0.45;
                            let lid = (std::f32::consts::PI * (above / fold).min(1.0)).sin();
                            if above < fold {
                                k *= 1.0 + 0.45 * lid;
                            }
                            k *= 1.0 - 0.7 * (-((above - fold) / (self.up_h * 0.07)).powi(2)).exp();
                            let wr = self.trig.sin(above * 0.5 + m * 6.0);
                            k *= 1.0 - 0.35 * smoothstep(0.7, 0.95, wr) * smoothstep(fold * 3.5, fold, above);
                        }
                        let below = dy - yl;
                        if below > 0.0 {
                            let bag = self.lo_h * 0.6;
                            k *= 1.0 + 0.25 * (std::f32::consts::PI * (below / bag).min(1.0)).sin();
                            k *= 1.0 - 0.55 * (-((below - bag) / (self.lo_h * 0.08)).powi(2)).exp();
                            let wr = self.trig.sin(below * 0.6 + m * 5.0);
                            k *= 1.0 - 0.3 * smoothstep(0.75, 0.95, wr) * smoothstep(bag * 3.0, bag, below);
                        }
                        // Crow's feet beyond the corners.
                        if u.abs() > 0.95 {
                            let (ox, oy) = (dx - u.signum() * self.half_w, dy);
                            let ang = atan2(oy, ox.abs());
                            let dist = (ox * ox + oy * oy).sqrt();
                            let lines = self.trig.sin(ang * 16.0 + m * 4.0);
                            k *= 1.0 - 0.4 * smoothstep(0.75, 0.98, lines) * smoothstep(self.half_w * 0.5, 0.0, dist);
                        }
                        scale([84.0, 40.0, 42.0], (0.35 + 0.65 * k) * vig * vig.sqrt())
                    }
                    Style::Watcher => {
                        let (nx, ny) = (x as f32 / hf, y as f32 / hf);
                        let warp = fbm(nx * 2.2, ny * 5.0, 4, 31) * 6.0;
                        let rings = self.trig.sin(ny * 34.0 + warp);
                        let fiber = fbm(nx * 30.0, ny * 2.5, 3, 32);
                        let mut c = mix([96.0, 38.0, 12.0], [236.0, 124.0, 48.0], 0.5 + 0.5 * rings);
                        c = scale(c, 0.72 + 0.5 * fiber);
                        // Shadow next to the almond.
                        let edge = if dy < 0.0 { yu - dy } else { dy - yl };
                        if u.abs() < 1.0 {
                            c = scale(c, 0.55 + 0.45 * smoothstep(0.0, self.up_h * 0.5, edge));
                        }
                        // The almond's line runs on across the whole frame.
                        let line = (self.half_w * 0.025).max(1.2);
                        if u.abs() >= 0.98 && dy.abs() < line {
                            c = [6.0, 4.0, 2.0];
                        }
                        scale(c, vig)
                    }
                };
                put(&mut self.bg, y * w + x, c);
            }
        }
    }

    // ------------------------------------------------------------ behaviour

    fn update(&mut self, t: f32, dt: f32) {
        let (wf, hf) = (self.img.w as f32, self.img.h as f32);
        if let Some(p) = self.pointer {
            match self.last_pointer {
                Some(lp) => {
                    let d = ((p.0 - lp.0).powi(2) + (p.1 - lp.1).powi(2)).sqrt();
                    if dt > 0.0 {
                        self.speed += (d / dt - self.speed) * 0.35;
                    }
                    if d > 0.0015 {
                        self.still_for = 0.0;
                    } else {
                        self.still_for += dt;
                    }
                }
                None => self.still_for = 0.0,
            }
        } else {
            self.speed *= 0.8;
        }
        self.last_pointer = self.pointer;

        let look_at = |px: f32, py: f32, cx: f32, cy: f32, r: f32| {
            let (vx, vy, dz) = (px - cx, py - cy, r * 2.3);
            (
                vx.atan2(dz).clamp(-0.68, 0.68),
                vy.atan2((vx * vx + dz * dz).sqrt()).clamp(-0.42, 0.42),
            )
        };
        let following = self.pointer.is_some() && self.still_for < 6.0;
        let rate = if following {
            let p = self.pointer.unwrap();
            (self.t_yaw, self.t_pitch) = look_at(p.0 * wf, p.1 * hf, self.cx, self.cy, self.r);
            16.0
        } else {
            if t >= self.wander_at {
                let roll = self.rng.f();
                (self.t_yaw, self.t_pitch) = match self.pointer {
                    Some(p) if roll < 0.35 => look_at(p.0 * wf, p.1 * hf, self.cx, self.cy, self.r),
                    _ if roll < 0.55 => (0.0, 0.0),
                    _ => (self.rng.range(-0.5, 0.5), self.rng.range(-0.28, 0.28)),
                };
                self.wander_at = t + self.rng.range(0.7, 3.4);
            }
            24.0
        };
        if t >= self.saccade_at {
            self.jitter = (self.rng.range(-0.018, 0.018), self.rng.range(-0.012, 0.012));
            self.saccade_at = t + self.rng.range(0.35, 1.3);
        }
        let k = 1.0 - (-dt * rate).exp();
        self.yaw += (self.t_yaw + self.jitter.0 - self.yaw) * k;
        self.pitch += (self.t_pitch + self.jitter.1 - self.pitch) * k;

        // Pupil: breathes slowly, tightens when the cursor darts or hovers on it.
        let base = if self.style == Style::Crimson { 0.47 } else { 0.36 };
        let mut target = base + 0.045 * self.trig.sin(t * 0.8) + 0.02 * self.trig.sin(t * 2.3);
        if self.speed > 2.0 {
            target -= 0.14;
        }
        if let (true, Some(p)) = (following, self.pointer) {
            let (ix, iy) = (self.cx + self.r * self.yaw.sin(), self.cy + self.r * self.pitch.sin());
            let d = ((p.0 * wf - ix).powi(2) + (p.1 * hf - iy).powi(2)).sqrt();
            if d < self.iris_r * self.r {
                target -= 0.12;
            }
        }
        self.pupil += (target - self.pupil) * (1.0 - (-dt * 5.0).exp());

        // Blinks.
        if self.blink_phase < 0.0 && t >= self.blink_at {
            self.blink_phase = 0.0;
        }
        if self.blink_phase >= 0.0 {
            self.blink_phase += dt / 0.21;
            if self.blink_phase >= 1.0 {
                self.blink_phase = -1.0;
                if self.double_blink {
                    self.double_blink = false;
                    self.blink_at = t + 0.1;
                } else {
                    self.blink_at = t + self.rng.range(2.4, 6.5);
                    self.double_blink = self.rng.f() < 0.18;
                }
            }
        }

        // Glitches (crimson only): now and then, and when the cursor is flung.
        if self.glitch_left > 0.0 {
            self.glitch_left -= dt;
        } else if self.style == Style::Crimson
            && (t >= self.next_glitch || (self.speed > 5.0 && t > self.next_glitch - 6.0))
        {
            self.glitch_left = self.rng.range(0.08, 0.32);
            self.glitch_amount = self.rng.range(0.6, 1.5);
            self.next_glitch = t + self.rng.range(8.0, 20.0);
        }
    }

    fn openness(&self) -> f32 {
        let p = self.blink_phase;
        if p < 0.0 {
            1.0
        } else if p < 0.4 {
            1.0 - smoothstep(0.0, 0.4, p)
        } else {
            smoothstep(0.4, 1.0, p)
        }
    }

    // ------------------------------------------------------------ drawing

    fn render(&mut self) {
        let (w, h) = (self.img.w, self.img.h);
        self.img.rgb.copy_from_slice(&self.bg);
        let open = self.openness();
        let (cy, cx, r) = (self.cy, self.cx, self.r);

        // Eye basis: forward f, right ex, down ey.
        let f = [
            self.yaw.sin() * self.pitch.cos(),
            self.pitch.sin(),
            self.yaw.cos() * self.pitch.cos(),
        ];
        let n = (f[2] * f[2] + f[0] * f[0]).sqrt().max(1e-6);
        let ex = [f[2] / n, 0.0, -f[0] / n];
        let ey = [
            f[1] * ex[2] - f[2] * ex[1],
            f[2] * ex[0] - f[0] * ex[2],
            f[0] * ex[1] - f[1] * ex[0],
        ];
        let ir = self.iris_r;
        let ir2 = ir * ir;
        let pupil = self.pupil.clamp(0.2, 0.75);
        let crimson = self.style == Style::Crimson;
        let margin_up = if crimson {
            (r * 0.035).max(1.5)
        } else {
            (self.half_w * 0.04).max(2.0)
        };
        let margin_lo = if crimson { (r * 0.022).max(1.0) } else { margin_up };
        let pitch_shift = self.pitch * self.up_h * 0.55;
        // Cornea glint, fixed toward the light.
        let (gx, gy) = (cx + r * f[0] - 0.22 * ir * r, cy + r * f[1] - 0.26 * ir * r);
        let gr = r * if crimson { 0.07 } else { 0.06 };
        let x0 = (cx - self.half_w).floor().max(0.0) as usize;
        let x1 = ((cx + self.half_w).ceil() as usize).min(w - 1);

        for x in x0..=x1 {
            let u = (x as f32 + 0.5 - cx) / self.half_w;
            if u.abs() >= 1.0 {
                continue;
            }
            let up0 = self.up0[x];
            let lo0 = self.lo0[x];
            let closed = if crimson { lo0 * 0.78 } else { lo0 * 0.25 };
            let yu_rel = (closed + (up0 - closed) * open + pitch_shift * open).min(lo0 - 0.5);
            let yl_rel = lo0 * (0.9 + 0.1 * open) + self.pitch * self.lo_h * 0.18;
            let (yu, yl) = (cy + yu_rel, cy + yl_rel);
            let y0 = (yu - margin_up - 1.0).floor().max(0.0) as usize;
            let y1 = ((yl + margin_lo + 1.0).ceil() as usize).min(h - 1);
            let corner = 1.0 - 0.55 * u.powi(6);
            for y in y0..=y1 {
                let py = y as f32 + 0.5;
                let i = y * w + x;
                if py < yu {
                    let d = (yu - py) / margin_up;
                    if d < 1.0 {
                        let c = get(&self.img.rgb, i);
                        put(&mut self.img.rgb, i, scale(c, 0.12 + 0.88 * d * d));
                    }
                    continue;
                }
                if py > yl {
                    let d = (py - yl) / margin_lo;
                    if d < 1.0 {
                        let c = get(&self.img.rgb, i);
                        put(&mut self.img.rgb, i, scale(c, 0.2 + 0.8 * d));
                    }
                    continue;
                }
                let sx = (x as f32 + 0.5 - cx) / r;
                let sy = (py - cy) / r;
                let d2 = sx * sx + sy * sy;
                let mut c = if d2 >= 0.995 {
                    if crimson {
                        [70.0, 26.0, 30.0]
                    } else {
                        [10.0, 7.0, 4.0]
                    }
                } else {
                    let z = (1.0 - d2).sqrt();
                    let lx = sx * ex[0] + sy * ex[1] + z * ex[2];
                    let ly = sx * ey[0] + sy * ey[1] + z * ey[2];
                    let lz = sx * f[0] + sy * f[1] + z * f[2];
                    let rho2 = lx * lx + ly * ly;
                    let mut c = if lz > 0.0 && rho2 < ir2 {
                        let q = rho2.sqrt() / ir;
                        if q < pupil {
                            let k = smoothstep(0.82, 1.0, q / pupil);
                            if crimson {
                                mix([5.0, 2.0, 3.0], [46.0, 10.0, 14.0], k)
                            } else {
                                mix([3.0, 2.0, 1.0], [60.0, 40.0, 10.0], k)
                            }
                        } else {
                            let qt = 0.30 + (q - pupil) / (1.0 - pupil) * 0.70;
                            let s = qt / q.max(1e-4) / ir;
                            tex(&self.iris, lx * s, ly * s)
                        }
                    } else {
                        tex(&self.sclera, lx, ly)
                    };
                    let diffuse = (-0.38 * sx - 0.5 * sy + 0.78 * z).max(0.0);
                    let amb = if crimson { 0.5 } else { 0.55 };
                    c = scale(c, amb + (1.0 - amb) * diffuse);
                    c
                };
                let lid_shadow = 0.22 + 0.78 * smoothstep(0.0, self.up_h * 0.55, py - yu);
                let low_shadow = 0.55 + 0.45 * smoothstep(0.0, self.lo_h * 0.35, yl - py);
                c = scale(c, lid_shadow * low_shadow * corner);
                let gd = ((x as f32 + 0.5 - gx).powi(2) + (py - gy).powi(2)).sqrt();
                if gd < gr {
                    c = mix(c, [255.0, 250.0, 246.0], smoothstep(gr, gr * 0.35, gd) * lid_shadow);
                }
                put(&mut self.img.rgb, i, c);
            }
            // Lashes ride on the upper lid.
            if crimson && open > 0.15 {
                if let Ok(k) = self.lashes.binary_search_by(|l| l.0.cmp(&x)) {
                    let (_, len, lean) = self.lashes[k];
                    let len = len * (0.6 + 0.4 * open);
                    let steps = (len * 1.5) as usize;
                    for s in 0..steps {
                        let f = s as f32 / steps.max(1) as f32;
                        let px = x as f32 + lean * len * f * f;
                        let py = yu - margin_up * 0.5 - len * f;
                        if px >= 0.0 && py >= 0.0 && (px as usize) < w && (py as usize) < h {
                            let j = py as usize * w + px as usize;
                            let c = get(&self.img.rgb, j);
                            put(&mut self.img.rgb, j, scale(c, 0.15 + 0.5 * f));
                        }
                    }
                }
            }
        }
        if self.glitch_left > 0.0 {
            glitch(&mut self.img, &mut self.rng, self.glitch_amount);
        }
    }
}

#[inline]
fn tex(t: &[Rgb], x: f32, y: f32) -> Rgb {
    let tx = (((x * 0.5 + 0.5) * (TEX - 1) as f32) as i32).clamp(0, TEX as i32 - 1) as usize;
    let ty = (((y * 0.5 + 0.5) * (TEX - 1) as f32) as i32).clamp(0, TEX as i32 - 1) as usize;
    t[ty * TEX + tx]
}

impl Source for Eye {
    fn advance(&mut self, t: f64) -> Result<bool, String> {
        let t = t as f32;
        let dt = (t - self.last_t).clamp(0.0, 0.25);
        self.last_t = t;
        self.update(t, dt);
        let key = [self.yaw, self.pitch, self.pupil, self.openness()];
        let moved = key
            .iter()
            .zip(&self.drawn)
            .any(|(a, b)| (a - b).is_nan() || (a - b).abs() >= 0.0015);
        if self.first || moved || self.glitch_left > 0.0 {
            self.first = false;
            self.drawn = key;
            self.render();
            return Ok(true);
        }
        Ok(false)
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
        match self.style {
            Style::Crimson => "Built-in · Crimson Eye",
            Style::Watcher => "Built-in · Watcher",
        }
        .into()
    }
    fn set_pointer(&mut self, p: Option<(f32, f32)>) {
        self.pointer = p;
    }
    fn uses_pointer(&self) -> bool {
        true
    }
}
