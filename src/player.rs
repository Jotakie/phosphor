//! Ties a source, the pipeline and the canvas together and decides when a
//! new frame is actually needed. Used by the engine and by the GUI preview.

use std::time::{Duration, Instant};

use crate::canvas::Canvas;
use crate::media::{self, Source};
use crate::pipeline::Pipeline;
use crate::settings::Profile;

pub struct Player {
    profile: Profile,
    source: Box<dyn Source>,
    pipeline: Pipeline,
    pub canvas: Canvas,
    fps_cap: u32,
    t: f64,
    last_tick: Instant,
    last_render: Option<Instant>,
    /// A new frame is waiting for the fps cap.
    pending: bool,
    /// Settings changed: redraw right away.
    dirty: bool,
    /// Time spent per stage (advance, pipeline, compose) and frames rendered.
    pub stats: (Duration, Duration, Duration, u32),
    /// When false, only the cell grid is computed (a GPU renderer draws the pixels).
    cpu_compose: bool,
    /// Bumped whenever the canvas (font / glyph atlas / layout) is rebuilt.
    pub generation: u64,
    /// The source image changed since the pipeline last saw it.
    img_dirty: bool,
}

impl Player {
    /// `fps_cap` limits frames per second on top of the profile's own fps.
    pub fn new(profile: &Profile, w: usize, h: usize, fps_cap: u32) -> Result<Player, String> {
        let p = profile.sanitized();
        let canvas = Canvas::new(&p, w, h);
        let source = media::open(&p.source, w as f32 / h.max(1) as f32, canvas.layout.cols)?;
        let pipeline = Pipeline::new(&p, canvas.layout);
        Ok(Player {
            profile: p,
            source,
            pipeline,
            canvas,
            fps_cap,
            t: 0.0,
            last_tick: Instant::now(),
            last_render: None,
            pending: true,
            dirty: true,
            stats: Default::default(),
            cpu_compose: true,
            generation: 0,
            img_dirty: true,
        })
    }

    pub fn profile(&self) -> &Profile {
        &self.profile
    }

    /// Turn the CPU compositor off when a GPU renderer draws the frames.
    pub fn set_cpu_compose(&mut self, on: bool) {
        self.cpu_compose = on;
        self.dirty = true;
    }

    /// Everything a GPU renderer needs for one frame.
    pub fn gpu_inputs(&mut self) -> (&mut Canvas, &crate::pipeline::Cells, &Profile, f32) {
        (&mut self.canvas, &self.pipeline.cells, &self.profile, self.t as f32)
    }

    /// Apply new settings, keeping the open video/image when the source didn't change.
    pub fn set_profile(&mut self, profile: &Profile) -> Result<(), String> {
        let p = profile.sanitized();
        if p == self.profile {
            return Ok(());
        }
        let (w, h) = (self.canvas.w, self.canvas.h);
        let old = &self.profile;
        let canvas_changed = p.font != old.font
            || p.font_size != old.font_size
            || p.bold != old.bold
            || p.letter_spacing != old.letter_spacing
            || p.line_spacing != old.line_spacing
            || p.charset != old.charset
            || (p.glow > 0.0) != (old.glow > 0.0);
        // Build everything that can fail first, then commit, so a bad file never
        // leaves the canvas and the pipeline out of step.
        let new_canvas = canvas_changed.then(|| Canvas::new(&p, w, h));
        let cols = new_canvas.as_ref().unwrap_or(&self.canvas).layout.cols;
        if p.source != self.profile.source {
            self.source = media::open(&p.source, w as f32 / h.max(1) as f32, cols)?;
            self.t = 0.0;
            self.img_dirty = true;
        }
        if let Some(c) = new_canvas {
            self.canvas = c;
            self.generation += 1;
        }
        if !p.follow_mouse {
            self.source.set_pointer(None);
        }
        self.pipeline = Pipeline::new(&p, self.canvas.layout);
        self.profile = p;
        self.dirty = true;
        Ok(())
    }

    /// True when the current scene reacts to the cursor and the profile lets it.
    pub fn wants_pointer(&self) -> bool {
        self.profile.follow_mouse && self.source.uses_pointer()
    }

    /// Cursor position over the wallpaper (0..1 across it), or None.
    pub fn set_pointer(&mut self, p: Option<(f32, f32)>) {
        let p = if self.profile.follow_mouse { p } else { None };
        self.source.set_pointer(p);
    }

    fn min_interval(&self) -> f64 {
        1.0 / self.profile.fps.min(self.fps_cap).max(1) as f64
    }

    fn effects_animated(&self) -> bool {
        self.profile.has_animated_effects() || self.source.animated()
    }

    /// Call after a pause so playback continues where it stopped.
    pub fn resume(&mut self) {
        self.last_tick = Instant::now();
        self.dirty = true;
    }

    /// Advance time and render if needed. Returns true when `canvas.buf` changed.
    pub fn tick(&mut self) -> Result<bool, String> {
        let now = Instant::now();
        let dt = (now - self.last_tick).as_secs_f64().min(0.25);
        self.last_tick = now;
        self.t += dt * self.profile.speed as f64;

        let a0 = Instant::now();
        let advanced = self.source.advance(self.t)?;
        self.img_dirty |= advanced;
        self.stats.0 += a0.elapsed();
        if advanced || self.effects_animated() {
            self.pending = true;
        }
        let since = self.last_render.map(|l| (now - l).as_secs_f64()).unwrap_or(f64::MAX);
        let ready = since >= self.min_interval() * 0.97;
        if self.dirty || (self.pending && ready) {
            let frame_dt = since.min(0.25) as f32;
            self.source.prepare()?;
            let p0 = Instant::now();
            self.pipeline
                .run(self.source.image(), self.t as f32, frame_dt, self.img_dirty);
            self.img_dirty = false;
            let c0 = Instant::now();
            if self.cpu_compose {
                self.canvas.compose(&self.pipeline.cells, &self.profile, self.t as f32);
            }
            self.stats.1 += c0 - p0;
            self.stats.2 += c0.elapsed();
            self.stats.3 += 1;
            self.last_render = Some(now);
            self.pending = false;
            self.dirty = false;
            return Ok(true);
        }
        Ok(false)
    }

    /// Render the frame exactly `dt` seconds after the previous one, ignoring the
    /// wall clock. For offline rendering (GIFs for the README, tests).
    pub fn step(&mut self, dt: f64) -> Result<(), String> {
        self.t += dt * self.profile.speed as f64;
        let advanced = self.source.advance(self.t)?;
        self.img_dirty |= advanced;
        self.source.prepare()?;
        self.pipeline
            .run(self.source.image(), self.t as f32, dt as f32, self.img_dirty);
        self.img_dirty = false;
        if self.cpu_compose {
            self.canvas.compose(&self.pipeline.cells, &self.profile, self.t as f32);
        }
        self.dirty = false;
        self.pending = false;
        Ok(())
    }

    /// How long until `tick` has work to do. `None` = nothing until settings change.
    pub fn next_wake(&self) -> Option<Duration> {
        if self.dirty {
            return Some(Duration::ZERO);
        }
        let since = self.last_render.map(|l| l.elapsed().as_secs_f64()).unwrap_or(f64::MAX);
        let until_cap = (self.min_interval() - since).max(0.0);
        if self.pending {
            return Some(Duration::from_secs_f64(until_cap));
        }
        let mut wake: Option<f64> = None;
        if self.profile.has_animated_effects() || (self.source.animated() && self.source.next_due().is_none()) {
            wake = Some(until_cap);
        }
        if let Some(due) = self.source.next_due() {
            let secs = ((due - self.t) / self.profile.speed as f64).max(0.0).max(until_cap);
            wake = Some(wake.map_or(secs, |w| w.min(secs)));
        }
        wake.map(|s| Duration::from_secs_f64(s.min(1.0)))
    }

    pub fn describe(&self) -> String {
        let l = self.canvas.layout;
        format!("{} · {}×{} characters", self.source.describe(), l.cols, l.rows)
    }
}
