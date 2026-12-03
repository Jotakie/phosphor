//! Sakura: a cherry tree's whole life, on a loop. Sparks fall into a glowing
//! ember, a trunk grows and branches out, pink blossoms bloom, petals drift
//! down, the canopy turns to autumn gold, then scatters into the air and the
//! ember starts again, with a new tree every cycle.
//!
//! The tree is built in 3D and turns slowly; a small depth buffer keeps
//! branches visible through gaps in the canopy. When following the mouse, the
//! cursor sets the wind and pushes petals aside.

use super::*;

const CYCLE: f32 = 46.0;
const GROW_START: f32 = 3.0;
const GROW_SPEED: f32 = 0.085; // world units (screen heights) per second
const N: usize = 128;

struct Seg {
    a: [f32; 3],
    b: [f32; 3],
    w0: f32,
    w1: f32,
    t0: f32,
    t1: f32,
}

struct Bloom {
    c: [f32; 3],
    r: f32,
    t0: f32,
    /// When it starts to scatter.
    t_off: f32,
    seed: (f32, f32),
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Spark,
    Petal,
    Fallen,
    Drift,
}

struct Part {
    p: [f32; 3],
    v: [f32; 3],
    life: f32,
    max: f32,
    kind: Kind,
    phase: f32,
    autumn: f32,
}

pub struct Sakura {
    img: Img,
    bg: Vec<u8>,
    zbuf: Vec<f32>,
    tex: Vec<f32>,
    segs: Vec<Seg>,
    blooms: Vec<Bloom>,
    parts: Vec<Part>,
    rng: Rng,
    cycle: i64,
    last_step: f64,
    pointer: Option<(f32, f32)>,
    trig: Trig,
}

fn add(a: [f32; 3], b: [f32; 3], k: f32) -> [f32; 3] {
    [a[0] + b[0] * k, a[1] + b[1] * k, a[2] + b[2] * k]
}

fn norm(a: [f32; 3]) -> [f32; 3] {
    let l = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt().max(1e-6);
    [a[0] / l, a[1] / l, a[2] / l]
}

impl Sakura {
    pub fn new(aspect: f32, detail: usize) -> Sakura {
        let (w, h) = size(aspect, detail, 200, 340);
        let (wf, hf) = (w as f32, h as f32);
        let mut bg = vec![0u8; w * h * 3];
        let ground = hf * 0.88;
        for y in 0..h {
            for x in 0..w {
                let (u, v) = (x as f32 / wf - 0.5, y as f32 / hf - 0.5);
                let vig = (1.0 - (u * u * 1.3 + v * v * 1.8)).max(0.0);
                let mut c = scale([16.0, 6.0, 7.0], vig);
                if (y as f32) > ground {
                    c = scale(c, 1.25);
                }
                put(&mut bg, y * w + x, c);
            }
        }
        let mut s = Sakura {
            img: Img::new(w, h),
            bg,
            zbuf: vec![0.0; w * h],
            tex: noise_texture(N, 8.0, 4, 81),
            segs: Vec::new(),
            blooms: Vec::new(),
            parts: Vec::new(),
            rng: Rng(0x5a4b_0c0d),
            cycle: -1,
            last_step: 0.0,
            pointer: None,
            trig: Trig::new(),
        };
        s.new_tree(0);
        s
    }

    fn new_tree(&mut self, cycle: i64) {
        self.cycle = cycle;
        self.rng = Rng(0x5a4b_0c0d ^ (cycle as u32).wrapping_mul(0x9e37_79b9));
        self.segs.clear();
        self.blooms.clear();
        self.parts.clear();
        // Trunk: two slightly bent pieces, then the branching starts.
        let lean = self.rng.range(-0.12, 0.12);
        let a = [0.0, 0.0, 0.0];
        let d1 = norm([lean, 1.0, self.rng.range(-0.1, 0.1)]);
        let b = add(a, d1, 0.1);
        self.segs.push(Seg {
            a,
            b,
            w0: 0.03,
            w1: 0.024,
            t0: GROW_START,
            t1: GROW_START + 0.1 / GROW_SPEED,
        });
        let d2 = norm([-lean * 0.8, 1.0, self.rng.range(-0.15, 0.15)]);
        let t = GROW_START + 0.1 / GROW_SPEED;
        self.branch(b, d2, 0.12, 0.024, 1, t);
        // Blossom timing: lower and inner clusters first.
        let mut order: Vec<usize> = (0..self.blooms.len()).collect();
        order.sort_by(|&i, &j| self.blooms[i].c[1].partial_cmp(&self.blooms[j].c[1]).unwrap());
        for (k, &i) in order.iter().enumerate() {
            let frac = k as f32 / order.len().max(1) as f32;
            let b = &mut self.blooms[i];
            b.t0 = b.t0.max(13.0 + frac * 5.0 + (b.seed.0 * 7.0).fract() * 1.5);
            b.t_off = 34.5 + (1.0 - frac) * 4.0 + (b.seed.1 * 5.0).fract() * 1.5;
        }
    }

    fn branch(&mut self, p: [f32; 3], dir: [f32; 3], len: f32, width: f32, depth: u32, t0: f32) {
        let end = add(p, dir, len);
        let t1 = t0 + len / GROW_SPEED;
        self.segs.push(Seg {
            a: p,
            b: end,
            w0: width,
            w1: width * 0.78,
            t0,
            t1,
        });
        let seed = (self.rng.f() * 50.0, self.rng.f() * 50.0);
        if depth >= 5 || len < 0.03 {
            let r = self.rng.range(0.06, 0.09);
            self.blooms.push(Bloom {
                c: end,
                r,
                t0: t1,
                t_off: 0.0,
                seed,
            });
            return;
        }
        if depth >= 3 && self.rng.f() < 0.35 {
            let r = self.rng.range(0.035, 0.05);
            self.blooms.push(Bloom {
                c: end,
                r,
                t0: t1,
                t_off: 0.0,
                seed,
            });
        }
        // Perpendicular basis around the branch direction.
        let helper = if dir[1].abs() < 0.9 {
            [0.0, 1.0, 0.0]
        } else {
            [1.0, 0.0, 0.0]
        };
        let u = norm([
            dir[1] * helper[2] - dir[2] * helper[1],
            dir[2] * helper[0] - dir[0] * helper[2],
            dir[0] * helper[1] - dir[1] * helper[0],
        ]);
        let v = [
            dir[1] * u[2] - dir[2] * u[1],
            dir[2] * u[0] - dir[0] * u[2],
            dir[0] * u[1] - dir[1] * u[0],
        ];
        let kids = if depth >= 2 && self.rng.f() < 0.25 { 3 } else { 2 };
        let phi0 = self.rng.f() * std::f32::consts::TAU;
        for k in 0..kids {
            let phi = phi0 + k as f32 * std::f32::consts::TAU / kids as f32 + self.rng.range(-0.4, 0.4);
            let spread = if depth <= 2 {
                self.rng.range(0.55, 0.95)
            } else {
                self.rng.range(0.4, 0.8)
            };
            let side = add(scale(u, phi.cos()), scale(v, phi.sin()), 1.0);
            let mut nd = add(scale(dir, spread.cos()), side, spread.sin());
            nd[1] += 0.06; // reach for the light
            let nd = norm(nd);
            let nl = len * self.rng.range(0.74, 0.9);
            self.branch(end, nd, nl, width * 0.68, depth + 1, t1);
        }
    }

    fn step(&mut self, tc: f32, dt: f32) {
        let wind = match self.pointer {
            Some((px, _)) => (px - 0.5) * 0.25,
            None => 0.035 * self.trig.sin(tc * 0.23) + 0.015,
        };
        // Sparks rain down into the ember at the start.
        if tc < 7.0 && self.rng.f() < 0.6 {
            let x = self.rng.range(-0.35, 0.35);
            self.parts.push(Part {
                p: [x, self.rng.range(0.7, 0.95), self.rng.range(-0.2, 0.2)],
                v: [-x * 0.25, -0.18, 0.0],
                life: 0.0,
                max: 6.0,
                kind: Kind::Spark,
                phase: self.rng.f() * 6.0,
                autumn: 0.0,
            });
        }
        // Petals fall while the tree is in bloom.
        let autumn = smoothstep(29.0, 33.0, tc);
        if (16.0..35.0).contains(&tc) && !self.blooms.is_empty() {
            let rate = 1.4;
            let mut n = rate * smoothstep(16.0, 20.0, tc);
            while n > 0.0 {
                if self.rng.f() < n {
                    let i = (self.rng.f() * self.blooms.len() as f32) as usize % self.blooms.len();
                    let b = &self.blooms[i];
                    if tc > b.t0 + 1.5 {
                        let off = [
                            self.rng.range(-1.0, 1.0),
                            self.rng.range(-1.0, 0.3),
                            self.rng.range(-1.0, 1.0),
                        ];
                        let p = add(b.c, off, b.r * 0.8);
                        self.parts.push(Part {
                            p,
                            v: [0.0, -0.05, 0.0],
                            life: 0.0,
                            max: self.rng.range(6.0, 10.0),
                            kind: Kind::Petal,
                            phase: self.rng.f() * std::f32::consts::TAU,
                            autumn,
                        });
                    }
                }
                n -= 1.0;
            }
        }
        // Scattering canopy: bits drift up and away.
        for i in 0..self.blooms.len() {
            let b = &self.blooms[i];
            if tc > b.t_off && tc < b.t_off + 3.0 && self.rng.f() < 0.55 {
                let off = [
                    self.rng.range(-1.0, 1.0),
                    self.rng.range(-1.0, 1.0),
                    self.rng.range(-1.0, 1.0),
                ];
                let p = add(b.c, off, b.r);
                self.parts.push(Part {
                    p,
                    v: [self.rng.range(-0.03, 0.03), self.rng.range(0.04, 0.12), 0.0],
                    life: 0.0,
                    max: self.rng.range(2.5, 4.5),
                    kind: Kind::Drift,
                    phase: self.rng.f() * std::f32::consts::TAU,
                    autumn,
                });
            }
        }
        for p in &mut self.parts {
            p.life += dt;
            match p.kind {
                Kind::Spark => {
                    p.v[0] += -p.p[0] * 0.6 * dt;
                    p.v[2] += -p.p[2] * 0.6 * dt;
                    if p.p[1] <= 0.01 {
                        p.life = p.max;
                    }
                }
                Kind::Petal => {
                    let sway = (p.life * 2.2 + p.phase).sin() * 0.05;
                    p.v[0] += ((wind + sway) - p.v[0]) * (1.0 - (-dt * 1.5).exp());
                    p.v[1] = -0.055 - 0.015 * (p.life * 1.7 + p.phase).cos();
                    if p.p[1] <= 0.0 {
                        p.p[1] = 0.0;
                        p.kind = Kind::Fallen;
                        p.life = 0.0;
                        p.max = 6.0;
                    }
                }
                Kind::Fallen => p.v = [0.0, 0.0, 0.0],
                Kind::Drift => {
                    p.v[0] += (wind * 0.6 - p.v[0]) * (1.0 - (-dt).exp());
                    p.v[1] += 0.02 * dt;
                }
            }
            for k in 0..3 {
                p.p[k] += p.v[k] * dt;
            }
        }
        self.parts.retain(|p| p.life < p.max);
        if self.parts.len() > 1500 {
            let extra = self.parts.len() - 1500;
            self.parts.drain(0..extra);
        }
    }

    fn render(&mut self, tc: f32) {
        let (w, h) = (self.img.w, self.img.h);
        let (wf, hf) = (w as f32, h as f32);
        self.img.rgb.copy_from_slice(&self.bg);
        self.zbuf.iter_mut().for_each(|z| *z = f32::MAX);

        // Camera: slow turn, and a gentle zoom into the canopy at full bloom.
        let turn = tc * 0.1 + self.cycle as f32 * 1.7;
        let (st, ct) = (turn.sin(), turn.cos());
        let zoom_k = smoothstep(21.0, 26.0, tc) * (1.0 - smoothstep(29.0, 33.0, tc));
        let zoom = 1.0 + 0.4 * zoom_k;
        let pivot = 0.42;
        let ground_px = hf * 0.88;
        let proj = |p: [f32; 3]| -> (f32, f32, f32, f32) {
            let x = p[0] * ct + p[2] * st;
            let z = -p[0] * st + p[2] * ct;
            let persp = 1.0 / (1.0 + z * 0.35);
            let k = zoom * persp * hf;
            (wf * 0.5 + x * k, ground_px - pivot * hf - (p[1] - pivot) * k, z, k)
        };

        // Ember glow on the ground.
        let life =
            smoothstep(0.0, 2.5, tc) * (1.0 - 0.45 * smoothstep(10.0, 16.0, tc)) + 0.45 * smoothstep(38.0, 43.0, tc);
        let flick = 0.88 + 0.12 * self.trig.sin(tc * 9.0) * self.trig.sin(tc * 3.7);
        let (ex, ey, _, ek) = proj([0.0, 0.0, 0.0]);
        let strength = (life * flick).min(1.2);
        if strength > 0.01 {
            let (rx, ry) = (0.11 * ek, 0.035 * ek);
            let y0 = (ey - ry * 3.0).max(0.0) as usize;
            let y1 = ((ey + ry * 3.0) as usize).min(h - 1);
            let x0 = (ex - rx * 3.0).max(0.0) as usize;
            let x1 = ((ex + rx * 3.0) as usize).min(w - 1);
            for y in y0..=y1 {
                for x in x0..=x1 {
                    let (dx, dy) = ((x as f32 - ex) / rx, (y as f32 - ey) / ry);
                    let g = (-(dx * dx + dy * dy)).exp() * strength;
                    if g > 0.01 {
                        let i = y * w + x;
                        let c = get(&self.img.rgb, i);
                        let hot = mix([255.0, 60.0, 24.0], [255.0, 190.0, 120.0], (g - 0.7).max(0.0) * 2.0);
                        put(&mut self.img.rgb, i, mix(c, hot, g.min(1.0)));
                    }
                }
            }
        }

        // Branches.
        let branch_fade = 1.0 - smoothstep(37.0, 42.0, tc);
        if branch_fade > 0.0 {
            for si in 0..self.segs.len() {
                let s = &self.segs[si];
                let g = ((tc - s.t0) / (s.t1 - s.t0)).clamp(0.0, 1.0);
                if g <= 0.0 {
                    continue;
                }
                let tip = add(s.a, [s.b[0] - s.a[0], s.b[1] - s.a[1], s.b[2] - s.a[2]], g);
                let (ax, ay, az, ak) = proj(s.a);
                let (bx, by, bz, bk) = proj(tip);
                let wa = (s.w0 * ak * 0.6).max(0.7);
                let wb = ((s.w0 + (s.w1 - s.w0) * g) * bk * 0.6).max(0.7);
                let growing = g < 1.0;
                self.capsule(ax, ay, az, wa, bx, by, bz, wb, growing, branch_fade);
            }
        }

        // Blossom clumps.
        let autumn = smoothstep(29.0, 33.0, tc);
        for bi in 0..self.blooms.len() {
            let b = &self.blooms[bi];
            let open = smoothstep(b.t0, b.t0 + 2.5, tc);
            let gone = smoothstep(b.t_off, b.t_off + 3.0, tc);
            if open <= 0.0 || gone >= 1.0 {
                continue;
            }
            let (cx, cy, cz, k) = proj(b.c);
            let r = b.r * k * (0.35 + 0.65 * open);
            let x0 = (cx - r * 1.4).max(0.0) as usize;
            let x1 = ((cx + r * 1.4).max(0.0) as usize).min(w - 1);
            let y0 = (cy - r * 1.4).max(0.0) as usize;
            let y1 = ((cy + r * 1.4).max(0.0) as usize).min(h - 1);
            let depth_light = 0.78 + 0.22 * (-cz).clamp(-1.0, 1.0);
            let (sx, sy) = b.seed;
            for y in y0..=y1 {
                for x in x0..=x1 {
                    let (dx, dy) = (x as f32 - cx, y as f32 - cy);
                    let d = (dx * dx + dy * dy).sqrt() / r;
                    if d > 1.4 {
                        continue;
                    }
                    let n = sample_wrap(&self.tex, N, sx + x as f32 * 0.03, sy + y as f32 * 0.03);
                    let dens = 1.0 - d * 1.1 + (n - 0.5) * 1.5 - gone * 1.4;
                    if dens <= 0.0 {
                        continue;
                    }
                    let i = y * w + x;
                    if cz > self.zbuf[i] + 0.04 {
                        continue;
                    }
                    let a = smoothstep(0.0, 0.18, dens) * open;
                    let shade = (n * 1.15 + dens * 0.4).min(1.2);
                    let spring = ramp(
                        &[
                            (0.0, [120.0, 20.0, 64.0]),
                            (0.45, [236.0, 96.0, 160.0]),
                            (0.8, [255.0, 160.0, 210.0]),
                            (1.1, [255.0, 232.0, 244.0]),
                        ],
                        shade,
                    );
                    let fall = ramp(
                        &[
                            (0.0, [120.0, 40.0, 8.0]),
                            (0.45, [236.0, 120.0, 30.0]),
                            (0.8, [255.0, 180.0, 60.0]),
                            (1.1, [255.0, 236.0, 150.0]),
                        ],
                        shade,
                    );
                    let col = scale(mix(spring, fall, autumn), depth_light);
                    let cur = get(&self.img.rgb, i);
                    put(&mut self.img.rgb, i, mix(cur, col, a));
                    self.zbuf[i] = self.zbuf[i].min(cz);
                }
            }
        }

        // Particles.
        for pi in 0..self.parts.len() {
            let p = &self.parts[pi];
            let (x, y, _, _) = proj(p.p);
            if x < 0.0 || y < 0.0 || x >= wf || y >= hf {
                continue;
            }
            let fade_in = smoothstep(0.0, 0.4, p.life);
            let fade_out = 1.0 - smoothstep(p.max * 0.7, p.max, p.life);
            let a = fade_in * fade_out;
            let col = match p.kind {
                Kind::Spark => [255.0, 180.0, 90.0],
                Kind::Petal | Kind::Fallen => mix([255.0, 150.0, 200.0], [255.0, 170.0, 60.0], p.autumn),
                Kind::Drift => mix([255.0, 170.0, 215.0], [255.0, 190.0, 80.0], p.autumn),
            };
            let twinkle = 0.75 + 0.25 * self.trig.sin(p.life * 6.0 + p.phase);
            let i = y as usize * w + x as usize;
            let cur = get(&self.img.rgb, i);
            put(&mut self.img.rgb, i, mix(cur, col, a * twinkle));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn capsule(
        &mut self,
        ax: f32,
        ay: f32,
        az: f32,
        wa: f32,
        bx: f32,
        by: f32,
        bz: f32,
        wb: f32,
        growing: bool,
        fade: f32,
    ) {
        let (w, h) = (self.img.w, self.img.h);
        let pad = wa.max(wb) + 1.0;
        let x0 = (ax.min(bx) - pad).max(0.0) as usize;
        let x1 = ((ax.max(bx) + pad).max(0.0) as usize).min(w - 1);
        let y0 = (ay.min(by) - pad).max(0.0) as usize;
        let y1 = ((ay.max(by) + pad).max(0.0) as usize).min(h - 1);
        let (dx, dy) = (bx - ax, by - ay);
        let len2 = (dx * dx + dy * dy).max(1e-6);
        for y in y0..=y1 {
            for x in x0..=x1 {
                let (px, py) = (x as f32 + 0.5 - ax, y as f32 + 0.5 - ay);
                let t = ((px * dx + py * dy) / len2).clamp(0.0, 1.0);
                let (qx, qy) = (px - dx * t, py - dy * t);
                let d = (qx * qx + qy * qy).sqrt();
                let wid = wa + (wb - wa) * t;
                let cov = (wid - d + 0.5).clamp(0.0, 1.0) * wid.min(1.0);
                if cov <= 0.0 {
                    continue;
                }
                let z = az + (bz - az) * t;
                let i = y * w + x;
                if z > self.zbuf[i] {
                    continue;
                }
                self.zbuf[i] = z;
                let bark = 0.75 + 0.35 * hash(x as i32, y as i32, 83);
                let mut col = scale([235.0, 128.0, 52.0], bark * (0.8 + 0.2 * (-z).clamp(-1.0, 1.0)));
                if growing && t > 0.8 {
                    col = mix(col, [255.0, 220.0, 140.0], (t - 0.8) * 5.0);
                }
                let cur = get(&self.img.rgb, i);
                put(&mut self.img.rgb, i, mix(cur, col, cov * fade));
            }
        }
    }
}

impl Source for Sakura {
    fn advance(&mut self, t: f64) -> Result<bool, String> {
        let cycle = (t / CYCLE as f64).floor() as i64;
        if cycle != self.cycle {
            self.new_tree(cycle);
            self.last_step = cycle as f64 * CYCLE as f64;
        }
        // Fixed 30 Hz particle steps so motion doesn't depend on fps.
        let mut steps = 0;
        while self.last_step < t && steps < 10 {
            let tc = (self.last_step - cycle as f64 * CYCLE as f64) as f32;
            self.step(tc, 1.0 / 30.0);
            self.last_step += 1.0 / 30.0;
            steps += 1;
        }
        if self.last_step < t {
            self.last_step = t;
        }
        let tc = (t - cycle as f64 * CYCLE as f64) as f32;
        self.render(tc);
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
        "Built-in · Sakura".into()
    }
    fn set_pointer(&mut self, p: Option<(f32, f32)>) {
        self.pointer = p;
    }
    fn uses_pointer(&self) -> bool {
        true
    }
}
