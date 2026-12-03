//! The settings app: profiles on the left, live preview in the middle,
//! every option on the right. Changes apply to the desktop instantly.

mod preview;
mod theme;
mod widgets;

use std::path::Path;
use std::time::{Duration, Instant, SystemTime};

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontId, Id, Layout, Margin, Pos2, Rect, RichText, Sense, Stroke,
    StrokeKind, TextureHandle, TextureOptions, Ui, Vec2,
};

use phosphor::media::scenes::{FORMULA_EXAMPLES, FORMULA_HELP};
use phosphor::media::VIDEO_EXT;
use phosphor::presets::{source_arg, source_kind, CHARSETS, GENERATORS, LOOKS};
use phosphor::settings::{ColorMode, Fit, Monitor, Profile, Rgb, Settings};
use phosphor::win::{self, EngineState};

use preview::Preview;
use theme::*;
use widgets::*;

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Style,
    Color,
    Effects,
    Motion,
    System,
}

/// `--screenshot` mode: render offscreen, save a PNG of the window, quit.
/// Used to make the README images without touching the real desktop.
pub struct Shot {
    pub path: std::path::PathBuf,
    pub tab: String,
}

struct ShotState {
    path: std::path::PathBuf,
    frames: u32,
    requested: bool,
    done: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

pub struct App {
    settings: Settings,
    dirty_since: Option<Instant>,
    file_mtime: Option<SystemTime>,
    last_file_check: Instant,
    preview: Preview,
    tex: Option<TextureHandle>,
    preview_info: String,
    preview_error: Option<String>,
    actual_size: bool,
    /// Last cursor position sent to the preview (0..1 over the preview).
    preview_pointer: Option<(f32, f32)>,
    /// Height of the source card last frame.
    source_card_h: f32,
    fonts: Vec<String>,
    tab: Tab,
    engine: EngineState,
    last_engine_poll: Instant,
    autostart: bool,
    renaming: Option<(usize, String)>,
    confirm_delete: Option<usize>,
    toast: Option<(String, Instant, bool)>,
    screen: (usize, usize),
    log_lines: Vec<String>,
    minimized: bool,
    shot: Option<ShotState>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, shot: Option<Shot>) -> App {
        theme::install(&cc.egui_ctx);
        let settings = Settings::load();
        let (sw, sh) = win::primary_size();
        // Preview renders at real screen size (capped) so it matches the desktop.
        let scale = (1920.0 / sw as f32).min(1.0);
        let screen = ((sw as f32 * scale) as usize, (sh as f32 * scale) as usize);
        // "Fit" view renders at half size (it is shown smaller anyway): 4x less work.
        let preview = Preview::start(
            cc.egui_ctx.clone(),
            screen.0 / 2,
            screen.1 / 2,
            preview_profile(&settings.active_profile(), scale * 0.5),
        );

        let mut toast = None;
        // The engine died without cleaning up (crash, Task Manager): fix the wallpaper.
        if shot.is_none() && phosphor::restore::unclean_exit() && win::engine_state() == EngineState::Stopped {
            phosphor::restore::restore_wallpaper();
        }
        // Opening the app turns the wallpaper on.
        if shot.is_none() && win::engine_state() == EngineState::Stopped {
            if let Err(e) = win::start_engine() {
                toast = Some((e, Instant::now(), true));
            }
        }

        App {
            settings,
            dirty_since: None,
            file_mtime: Settings::modified(),
            last_file_check: Instant::now(),
            preview,
            tex: None,
            preview_info: String::new(),
            preview_error: None,
            actual_size: false,
            preview_pointer: None,
            source_card_h: 190.0,
            fonts: win::monospace_fonts(),
            tab: match shot.as_ref().map(|s| s.tab.as_str()) {
                Some("color") => Tab::Color,
                Some("effects") => Tab::Effects,
                Some("motion") => Tab::Motion,
                Some("system") => Tab::System,
                _ => Tab::Style,
            },
            engine: if shot.is_some() {
                EngineState::Running(String::new())
            } else {
                win::engine_state()
            },
            last_engine_poll: Instant::now(),
            autostart: win::autostart_enabled(),
            renaming: None,
            confirm_delete: None,
            toast,
            screen,
            log_lines: if shot.is_some() { Vec::new() } else { win::log_tail(8) },
            minimized: false,
            shot: shot.map(|s| ShotState {
                path: s.path,
                frames: 0,
                requested: false,
                done: Default::default(),
            }),
        }
    }

    /// Preview render size and its scale relative to the real screen.
    fn preview_dims(&self) -> (usize, usize, f32) {
        let (sw, _) = win::primary_size();
        let base = self.screen.0 as f32 / sw as f32;
        if self.actual_size {
            (self.screen.0, self.screen.1, base)
        } else {
            (self.screen.0 / 2, self.screen.1 / 2, base * 0.5)
        }
    }

    fn preview_scale(&self) -> f32 {
        self.preview_dims().2
    }

    fn restart_preview(&mut self, ctx: &egui::Context) {
        let (w, h, scale) = self.preview_dims();
        self.preview = Preview::start(
            ctx.clone(),
            w,
            h,
            preview_profile(&self.settings.active_profile(), scale),
        );
        self.tex = None;
    }

    fn active(&self) -> usize {
        self.settings.active_index()
    }

    fn toast(&mut self, msg: impl Into<String>, error: bool) {
        self.toast = Some((msg.into(), Instant::now(), error));
    }

    /// Call after any change: schedules a save and refreshes the preview.
    fn changed(&mut self) {
        self.dirty_since = Some(Instant::now());
        let p = preview_profile(&self.settings.active_profile(), self.preview_scale());
        self.preview.set_profile(&p);
    }

    fn save_now(&mut self) {
        match self.settings.save() {
            Ok(()) => {
                self.file_mtime = Settings::modified();
                win::send_engine(win::WM_ENGINE_RELOAD);
            }
            Err(e) => self.toast(format!("Could not save settings: {e}"), true),
        }
        self.dirty_since = None;
    }

    // ------------------------------------------------------------------ housekeeping

    fn poll(&mut self, ctx: &egui::Context) {
        // Debounced save.
        if self
            .dirty_since
            .is_some_and(|t| t.elapsed() > Duration::from_millis(150))
        {
            self.save_now();
        }
        // Settings changed outside (tray menu): reload.
        if self.dirty_since.is_none() && self.last_file_check.elapsed() > Duration::from_secs(1) {
            self.last_file_check = Instant::now();
            let m = Settings::modified();
            if m != self.file_mtime {
                self.file_mtime = m;
                self.settings = Settings::load();
                let p = preview_profile(&self.settings.active_profile(), self.preview_scale());
                self.preview.set_profile(&p);
            }
        }
        if self.shot.is_none() && self.last_engine_poll.elapsed() > Duration::from_millis(700) {
            self.last_engine_poll = Instant::now();
            self.engine = win::engine_state();
            if self.tab == Tab::System {
                self.log_lines = win::log_tail(8);
            }
        }
        // Pause the preview while minimized or in the background (saves CPU).
        let hidden = ctx.input(|i| i.viewport().minimized.unwrap_or(false) || !i.viewport().focused.unwrap_or(true));
        let hidden = hidden && self.shot.is_none();
        if hidden != self.minimized {
            self.minimized = hidden;
            self.preview.set_visible(!hidden);
        }
        // New preview frame?
        let (frame, info, error) = {
            let mut s = self.preview.shared.lock().unwrap();
            (s.frame.take(), s.info.clone(), s.error.clone())
        };
        self.preview_info = info;
        self.preview_error = error;
        if let Some(img) = frame {
            let opts = TextureOptions {
                mipmap_mode: Some(egui::TextureFilter::Linear),
                ..TextureOptions::LINEAR
            };
            match &mut self.tex {
                Some(t) => t.set(img, opts),
                None => self.tex = Some(ctx.load_texture("preview", img, opts)),
            }
        }
        // Drag & drop a file anywhere.
        let dropped: Vec<String> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_string_lossy().to_string())
                .collect()
        });
        if let Some(path) = dropped.into_iter().next() {
            self.set_source(path);
        }
    }

    fn set_source(&mut self, src: String) {
        let i = self.active();
        self.settings.profiles[i].source = src;
        self.changed();
    }

    // ------------------------------------------------------------------ top bar

    fn top_bar(&mut self, ui: &mut Ui) {
        ui.horizontal_centered(|ui| {
            ui.label(RichText::new("▓▒░").font(FontId::monospace(22.0)).color(ACCENT));
            ui.label(
                RichText::new("Phosphor")
                    .font(FontId::new(19.0, semibold()))
                    .color(TEXT),
            );
            ui.label(
                RichText::new(concat!("v", env!("CARGO_PKG_VERSION")))
                    .size(11.0)
                    .color(WEAK),
            );

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| match self.engine.clone() {
                EngineState::Stopped => {
                    if primary_button(ui, "▶  Start wallpaper").clicked() {
                        match win::start_engine() {
                            Ok(()) => self.toast("Wallpaper started", false),
                            Err(e) => self.toast(e, true),
                        }
                        self.last_engine_poll = Instant::now() - Duration::from_secs(5);
                    }
                    pill(ui, "Stopped", WEAK);
                }
                EngineState::Running(info) => {
                    if ghost_button(ui, "■  Stop")
                        .on_hover_text("Turn the live wallpaper off")
                        .clicked()
                    {
                        win::stop_engine();
                    }
                    if ghost_button(ui, "❚❚  Pause").clicked() {
                        win::send_engine(win::WM_ENGINE_TOGGLE_PAUSE);
                    }
                    pill(ui, "Live on desktop", ACCENT).on_hover_text(info);
                }
                EngineState::Paused(info) => {
                    if ghost_button(ui, "■  Stop").clicked() {
                        win::stop_engine();
                    }
                    if primary_button(ui, "▶  Resume").clicked() {
                        win::send_engine(win::WM_ENGINE_TOGGLE_PAUSE);
                    }
                    let label = if info.starts_with("auto-paused") {
                        "Auto-paused"
                    } else {
                        "Paused"
                    };
                    pill(ui, label, WARN).on_hover_text(info);
                }
            });
        });
    }

    // ------------------------------------------------------------------ sidebar

    fn sidebar(&mut self, ui: &mut Ui) {
        caption(ui, "Profiles");
        ui.add_space(2.0);
        let active = self.active();
        let mut select: Option<usize> = None;
        let mut action: Option<(&str, usize)> = None;

        egui::ScrollArea::vertical()
            .id_salt("profiles")
            .max_height(ui.available_height() * 0.5)
            .show(ui, |ui| {
                for i in 0..self.settings.profiles.len() {
                    let p = &self.settings.profiles[i];
                    if let Some((ri, buf)) = &mut self.renaming {
                        if *ri == i {
                            let r = ui.add(egui::TextEdit::singleline(buf).desired_width(f32::INFINITY));
                            r.request_focus();
                            if r.lost_focus() || ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                                action = Some(("rename-commit", i));
                            }
                            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                                action = Some(("rename-cancel", i));
                            }
                            continue;
                        }
                    }
                    let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 50.0), Sense::click());
                    let selected = i == active;
                    let fill = if selected {
                        CARD_HI
                    } else if resp.hovered() {
                        CARD
                    } else {
                        Color32::TRANSPARENT
                    };
                    let painter = ui.painter();
                    painter.rect_filled(rect, 10.0, fill);
                    if selected {
                        painter.rect_stroke(
                            rect,
                            10.0,
                            Stroke::new(1.0, ACCENT.gamma_multiply(0.45)),
                            StrokeKind::Inside,
                        );
                        let bar = Rect::from_min_size(
                            rect.min + egui::vec2(0.0, 12.0),
                            egui::vec2(3.0, rect.height() - 24.0),
                        );
                        painter.rect_filled(bar, 2.0, ACCENT);
                    }
                    // mini swatch of the profile's colors
                    let sw = Rect::from_min_size(rect.min + egui::vec2(12.0, 11.0), egui::vec2(28.0, 28.0));
                    painter.rect_filled(sw, 7.0, rgb32(p.background));
                    painter.text(
                        sw.center(),
                        Align2::CENTER_CENTER,
                        "@",
                        FontId::monospace(15.0),
                        rgb32(swatch_fg(p)),
                    );
                    painter.rect_stroke(sw, 7.0, Stroke::new(1.0, STROKE), StrokeKind::Inside);

                    painter.text(
                        rect.min + egui::vec2(50.0, 9.0),
                        Align2::LEFT_TOP,
                        &p.name,
                        FontId::new(14.0, semibold()),
                        TEXT,
                    );
                    painter.text(
                        rect.min + egui::vec2(50.0, 28.0),
                        Align2::LEFT_TOP,
                        source_label(&p.source),
                        FontId::proportional(11.5),
                        WEAK,
                    );
                    if selected {
                        painter.text(
                            rect.right_center() - egui::vec2(12.0, 0.0),
                            Align2::RIGHT_CENTER,
                            "LIVE",
                            FontId::new(10.5, semibold()),
                            ACCENT,
                        );
                    }
                    if resp.clicked() {
                        select = Some(i);
                    }
                    if resp.double_clicked() {
                        action = Some(("rename", i));
                    }
                    resp.context_menu(|ui| {
                        if ui.button("Rename").clicked() {
                            action = Some(("rename", i));
                            ui.close();
                        }
                        if ui.button("Duplicate").clicked() {
                            action = Some(("duplicate", i));
                            ui.close();
                        }
                        if ui.button(RichText::new("Delete").color(ERR)).clicked() {
                            action = Some(("delete", i));
                            ui.close();
                        }
                    });
                }
            });

        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ghost_button(ui, "+ New")
                .on_hover_text("New profile with default settings")
                .clicked()
            {
                action = Some(("new", active));
            }
            if ghost_button(ui, "Duplicate").clicked() {
                action = Some(("duplicate", active));
            }
        });
        ui.horizontal(|ui| {
            if ghost_button(ui, "Rename").clicked() {
                action = Some(("rename", active));
            }
            let can_delete = self.settings.profiles.len() > 1;
            if ui
                .add_enabled(
                    can_delete,
                    egui::Button::new(RichText::new("Delete").color(ERR))
                        .fill(CARD_HI)
                        .stroke(Stroke::new(1.0, STROKE))
                        .corner_radius(8)
                        .min_size(egui::vec2(0.0, 32.0)),
                )
                .clicked()
            {
                action = Some(("delete", active));
            }
        });

        if let Some(i) = select {
            if i != active {
                self.settings.active = self.settings.profiles[i].name.clone();
                self.changed();
            }
        }
        if let Some((what, i)) = action {
            self.profile_action(what, i);
        }

        ui.add_space(14.0);
        caption(ui, "Looks");
        hint(ui, "Apply a style to the current profile.");
        ui.add_space(4.0);
        egui::ScrollArea::vertical().id_salt("looks").show(ui, |ui| {
            let w = (ui.available_width() - 8.0) / 2.0;
            egui::Grid::new("looks-grid")
                .num_columns(2)
                .spacing([8.0, 8.0])
                .show(ui, |ui| {
                    for (k, look) in LOOKS.iter().enumerate() {
                        if look_tile(ui, look, w).clicked() {
                            let i = self.active();
                            (look.apply)(&mut self.settings.profiles[i]);
                            self.changed();
                            self.toast(format!("Applied look “{}”", look.name), false);
                        }
                        if k % 2 == 1 {
                            ui.end_row();
                        }
                    }
                });
        });
    }

    fn profile_action(&mut self, what: &str, i: usize) {
        match what {
            "new" => {
                let name = self.settings.unique_name("New profile");
                self.settings.profiles.push(Profile {
                    name: name.clone(),
                    ..Profile::default()
                });
                self.settings.active = name;
                self.renaming = Some((self.settings.profiles.len() - 1, self.settings.active.clone()));
                self.changed();
            }
            "duplicate" => {
                let mut p = self.settings.profiles[i].clone();
                p.name = self.settings.unique_name(&format!("{} copy", p.name));
                self.settings.active = p.name.clone();
                self.settings.profiles.insert(i + 1, p);
                self.changed();
            }
            "rename" => self.renaming = Some((i, self.settings.profiles[i].name.clone())),
            "rename-cancel" => self.renaming = None,
            "rename-commit" => {
                if let Some((ri, buf)) = self.renaming.take() {
                    let new = buf.trim().to_string();
                    let old = self.settings.profiles[ri].name.clone();
                    if !new.is_empty() && new != old {
                        let new = self.settings.unique_name(&new);
                        if self.settings.active == old {
                            self.settings.active = new.clone();
                        }
                        self.settings.profiles[ri].name = new;
                        self.changed();
                    }
                }
            }
            "delete" => self.confirm_delete = Some(i),
            _ => {}
        }
    }

    // ------------------------------------------------------------------ center

    fn center(&mut self, ui: &mut Ui) {
        // The source card's height from the last frame (it grows with the
        // formula editor and wrapped buttons); the preview takes the rest.
        let source_card_h = self.source_card_h;
        let avail = ui.available_size() - egui::vec2(0.0, source_card_h + 14.0);

        egui::Frame::new()
            .fill(CARD)
            .stroke(Stroke::new(1.0, STROKE))
            .corner_radius(CornerRadius::same(14))
            .inner_margin(Margin::same(12))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    caption(ui, "Preview");
                    ui.label(RichText::new(&self.preview_info).size(12.0).color(WEAK));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let mut actual = self.actual_size;
                        if segmented(ui, &mut actual, &[(false, "Fit"), (true, "1:1")]) {
                            self.actual_size = actual;
                            let ctx = ui.ctx().clone();
                            self.restart_preview(&ctx);
                        }
                    });
                });
                ui.add_space(4.0);

                let aspect = self.screen.0 as f32 / self.screen.1 as f32;
                let max = egui::vec2(ui.available_width(), (avail.y - 70.0).max(120.0));
                let size = if max.x / max.y > aspect {
                    egui::vec2(max.y * aspect, max.y)
                } else {
                    egui::vec2(max.x, max.x / aspect)
                };

                if self.actual_size {
                    let ppp = ui.ctx().pixels_per_point();
                    let full = egui::vec2(self.screen.0 as f32, self.screen.1 as f32) / ppp;
                    egui::ScrollArea::both().id_salt("pv").max_height(max.y).show(ui, |ui| {
                        let (rect, _) = ui.allocate_exact_size(full, Sense::hover());
                        self.paint_preview(ui, rect);
                        self.track_pointer(ui, rect);
                    });
                } else {
                    ui.vertical_centered(|ui| {
                        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                        self.paint_preview(ui, rect);
                        self.track_pointer(ui, rect);
                    });
                }
            });

        ui.add_space(14.0);
        let h = ui.scope(|ui| self.source_card(ui)).response.rect.height();
        if (h - self.source_card_h).abs() > 1.0 {
            self.source_card_h = h;
            ui.ctx().request_repaint();
        }
    }

    /// Interactive scenes in the preview follow the cursor anywhere over this window.
    fn track_pointer(&mut self, ui: &Ui, rect: Rect) {
        let p = ui.input(|i| i.pointer.hover_pos()).map(|pos| {
            (
                (pos.x - rect.min.x) / rect.width(),
                (pos.y - rect.min.y) / rect.height(),
            )
        });
        let moved = match (p, self.preview_pointer) {
            (Some(a), Some(b)) => (a.0 - b.0).abs() + (a.1 - b.1).abs() > 0.002,
            (a, b) => a.is_some() != b.is_some(),
        };
        if moved {
            self.preview_pointer = p;
            self.preview.set_pointer(p);
        }
    }

    fn paint_preview(&self, ui: &Ui, rect: Rect) {
        let painter = ui.painter_at(rect.expand(1.0));
        painter.rect_filled(rect, 8.0, Color32::BLACK);
        if let Some(tex) = &self.tex {
            let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
            painter.image(tex.id(), rect, uv, Color32::WHITE);
        } else {
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                "Loading…",
                FontId::proportional(14.0),
                WEAK,
            );
        }
        painter.rect_stroke(rect, 8.0, Stroke::new(1.0, STROKE), StrokeKind::Outside);
        if let Some(err) = &self.preview_error {
            let band = Rect::from_min_max(rect.left_bottom() - egui::vec2(0.0, 74.0), rect.right_bottom());
            painter.rect_filled(band, 0.0, Color32::from_black_alpha(215));
            let galley = painter.layout(
                format!("⚠  {err}"),
                FontId::proportional(13.0),
                ERR,
                band.width() - 28.0,
            );
            painter.galley(band.min + egui::vec2(14.0, 10.0), galley, ERR);
        }
    }

    fn source_card(&mut self, ui: &mut Ui) {
        let i = self.active();
        card(ui, "Source", |ui| {
            let mut src = self.settings.profiles[i].source.clone();
            ui.horizontal(|ui| {
                let w = ui.available_width() - 200.0;
                let r = ui.add(
                    egui::TextEdit::singleline(&mut src)
                        .hint_text("Path to a picture or video — or drop a file anywhere")
                        .desired_width(w)
                        .margin(Margin::symmetric(8, 6)),
                );
                if r.lost_focus() && src != self.settings.profiles[i].source {
                    self.set_source(src.clone());
                }
                if primary_button(ui, "Browse…").clicked() {
                    if let Some(path) = win::pick_media_file() {
                        self.set_source(path);
                    }
                }
                let file = Path::new(&self.settings.profiles[i].source).to_path_buf();
                let open = ui.add_enabled(
                    file.is_file(),
                    egui::Button::new(RichText::new("Open folder").color(TEXT))
                        .fill(CARD_HI)
                        .stroke(Stroke::new(1.0, STROKE))
                        .corner_radius(8)
                        .min_size(egui::vec2(0.0, 32.0)),
                );
                if open.on_hover_text("Show the file in Explorer").clicked() {
                    if let Some(dir) = file.parent() {
                        win::open_in_explorer(dir);
                    }
                }
            });
            ui.add_space(4.0);
            let current = self.settings.profiles[i].source.clone();
            let kind = source_kind(&current).to_string();
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Built-in:").color(WEAK).size(13.0));
                for (label, value) in GENERATORS {
                    let selected = kind == source_kind(value);
                    let text = RichText::new(*label)
                        .size(13.0)
                        .color(if selected { Color32::BLACK } else { TEXT });
                    let mut b = egui::Button::new(text).corner_radius(CornerRadius::same(14));
                    b = if selected { b.fill(ACCENT) } else { b.fill(CARD_HI) };
                    if ui.add(b).clicked() && !selected {
                        self.set_source(value.to_string());
                    }
                }
            });
            if kind == "builtin:formula" {
                ui.add_space(6.0);
                let mut text = source_arg(&current).unwrap_or("").to_string();
                let r = ui.add(
                    egui::TextEdit::multiline(&mut text)
                        .font(egui::TextStyle::Monospace)
                        .desired_rows(2)
                        .desired_width(f32::INFINITY)
                        .hint_text("Try: 0.5 + 0.5*sin(x*10 + t)")
                        .margin(Margin::symmetric(8, 6)),
                );
                if r.changed() {
                    self.set_source(format!("builtin:formula:{text}"));
                }
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Examples:").color(WEAK).size(12.0));
                    for (name, f) in FORMULA_EXAMPLES {
                        if ui.small_button(*name).on_hover_text(*f).clicked() {
                            self.set_source(format!("builtin:formula:{f}"));
                        }
                    }
                });
                if let Some(err) = &self.preview_error {
                    ui.label(RichText::new(err).color(ERR).size(12.5));
                }
                ui.collapsing(RichText::new("How formulas work").size(12.5).color(WEAK), |ui| {
                    hint(ui, FORMULA_HELP);
                });
            } else if kind == "builtin:banner" {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Text").color(WEAK).size(13.0));
                    let mut text = source_arg(&current).unwrap_or("").to_string();
                    let r = ui.add(
                        egui::TextEdit::singleline(&mut text)
                            .char_limit(24)
                            .desired_width(260.0)
                            .margin(Margin::symmetric(8, 6)),
                    );
                    if r.changed() {
                        self.set_source(format!("builtin:banner:{text}"));
                    }
                });
            }
            if !current.starts_with("builtin:") && !current.trim().is_empty() {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Fit to screen").color(WEAK).size(13.0));
                    let mut fit = self.settings.profiles[i].fit;
                    if segmented(
                        ui,
                        &mut fit,
                        &[(Fit::Cover, "Fill"), (Fit::Contain, "Fit"), (Fit::Stretch, "Stretch")],
                    ) {
                        self.settings.profiles[i].fit = fit;
                        self.changed();
                    }
                    let what = match fit {
                        Fit::Cover => "Covers the screen, trimming the edges if the shape differs.",
                        Fit::Contain => "Shows the whole picture, with bars if the shape differs.",
                        Fit::Stretch => "Stretches it to the screen's exact size.",
                    };
                    ui.label(RichText::new(what).color(WEAK).size(12.0));
                });
            }
            if is_interactive(&kind) {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let mut on = self.settings.profiles[i].follow_mouse;
                    if switch(ui, &mut on)
                        .on_hover_text("Off: the scene moves on its own")
                        .changed()
                    {
                        self.settings.profiles[i].follow_mouse = on;
                        self.changed();
                    }
                    ui.label(RichText::new("Follow mouse").color(TEXT).size(13.0));
                    let what = match kind.as_str() {
                        "builtin:eye" | "builtin:watcher" => "The eye watches your cursor.",
                        "builtin:target" => "The crosshair tracks your cursor.",
                        "builtin:formula" => "mx, my and md follow your cursor.",
                        "builtin:sakura" => "Your cursor sets the wind.",
                        _ => "The scene reacts to your cursor.",
                    };
                    ui.label(RichText::new(what).color(WEAK).size(12.0));
                });
            }
            hint(ui, "Pictures: PNG, JPG, BMP, WEBP, GIF  ·  Videos: MP4, MOV, MKV, AVI, WMV (decoded by Windows, on the GPU)");
        });
    }

    // ------------------------------------------------------------------ right panel

    fn controls(&mut self, ui: &mut Ui) {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let mut tab = self.tab;
            segmented(
                ui,
                &mut tab,
                &[
                    (Tab::Style, "Style"),
                    (Tab::Color, "Color"),
                    (Tab::Effects, "Effects"),
                    (Tab::Motion, "Motion"),
                    (Tab::System, "System"),
                ],
            );
            if tab != self.tab {
                self.tab = tab;
                if tab == Tab::System {
                    self.log_lines = win::log_tail(8);
                    self.autostart = win::autostart_enabled();
                }
            }
        });
        ui.add_space(8.0);

        let i = self.active();
        let before = self.settings.profiles[i].clone();
        let mut p = before.clone();
        egui::ScrollArea::vertical()
            .id_salt("controls")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                match self.tab {
                    Tab::Style => self.tab_style(ui, &mut p),
                    Tab::Color => tab_color(ui, &mut p),
                    Tab::Effects => tab_effects(ui, &mut p),
                    Tab::Motion => tab_motion(ui, &mut p),
                    Tab::System => self.tab_system(ui),
                }
                ui.add_space(20.0);
            });
        if p != before {
            self.settings.profiles[i] = p;
            self.changed();
        }
    }

    fn tab_style(&mut self, ui: &mut Ui, p: &mut Profile) {
        card(ui, "Characters", |ui| {
            let current = CHARSETS
                .iter()
                .find(|(_, c)| *c == p.charset)
                .map(|(n, _)| *n)
                .unwrap_or("Custom");
            egui::Grid::new("chars")
                .num_columns(2)
                .spacing([12.0, 10.0])
                .show(ui, |ui| {
                    row_label(ui, "Preset");
                    egui::ComboBox::from_id_salt("charset")
                        .selected_text(current)
                        .show_ui(ui, |ui| {
                            for (name, chars) in CHARSETS {
                                let label = format!("{name}   {}", chars.chars().take(12).collect::<String>());
                                if ui.selectable_label(p.charset == *chars, label).clicked() {
                                    p.charset = chars.to_string();
                                }
                            }
                        });
                    ui.end_row();
                    row_label(ui, "Characters");
                    ui.add(
                        egui::TextEdit::singleline(&mut p.charset)
                            .font(egui::TextStyle::Monospace)
                            .desired_width(f32::INFINITY),
                    )
                    .on_hover_text("Darkest first, brightest last. Any characters work.");
                    ui.end_row();
                    switch_row(
                        ui,
                        "Dithering",
                        &mut p.dither,
                        "Spreads rounding errors for smoother gradients",
                    );
                });
            hint(ui, "Order matters: the first character is used for the darkest areas.");
        });
        ui.add_space(10.0);
        card(ui, "Font", |ui| {
            egui::Grid::new("font")
                .num_columns(2)
                .spacing([12.0, 10.0])
                .show(ui, |ui| {
                    row_label(ui, "Family");
                    egui::ComboBox::from_id_salt("font")
                        .selected_text(&p.font)
                        .height(320.0)
                        .show_ui(ui, |ui| {
                            for f in &self.fonts {
                                ui.selectable_value(&mut p.font, f.clone(), f);
                            }
                        });
                    ui.end_row();
                    slider_u(
                        ui,
                        "Size",
                        &mut p.font_size,
                        6..=48,
                        " px",
                        "Smaller = more detail, a bit more CPU",
                    );
                    switch_row(ui, "Bold", &mut p.bold, "");
                    slider_i(ui, "Letter spacing", &mut p.letter_spacing, -2..=16, " px");
                    slider_i(ui, "Line spacing", &mut p.line_spacing, -4..=16, " px");
                });
        });
        ui.add_space(10.0);
        card(ui, "Layout", |ui| {
            egui::Grid::new("layout")
                .num_columns(2)
                .spacing([12.0, 10.0])
                .show(ui, |ui| {
                    row_label(ui, "Fit");
                    segmented(
                        ui,
                        &mut p.fit,
                        &[(Fit::Cover, "Fill"), (Fit::Contain, "Fit"), (Fit::Stretch, "Stretch")],
                    );
                    ui.end_row();
                    row_label(ui, "Screens");
                    segmented(
                        ui,
                        &mut p.monitor,
                        &[(Monitor::Primary, "Main screen"), (Monitor::All, "Span all")],
                    );
                    ui.end_row();
                });
        });
    }

    fn tab_system(&mut self, ui: &mut Ui) {
        card(ui, "Wallpaper engine", |ui| {
            let (text, color) = match &self.engine {
                EngineState::Stopped => ("Not running".to_string(), WEAK),
                EngineState::Running(info) => (info.clone(), ACCENT),
                EngineState::Paused(info) => (format!("Paused — {info}"), WARN),
            };
            ui.label(RichText::new(text).color(color).size(13.0));
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if self.engine == EngineState::Stopped {
                    if primary_button(ui, "Start").clicked() {
                        if let Err(e) = win::start_engine() {
                            self.toast(e, true);
                        }
                    }
                } else {
                    if ghost_button(ui, "Stop").clicked() {
                        win::stop_engine();
                    }
                    if ghost_button(ui, "Restart").clicked() {
                        win::stop_engine();
                        std::thread::sleep(Duration::from_millis(600));
                        if let Err(e) = win::start_engine() {
                            self.toast(e, true);
                        }
                    }
                }
            });
            ui.add_space(4.0);
            if ghost_button(ui, "Restore my normal wallpaper")
                .on_hover_text("Stops the live wallpaper and puts your regular Windows wallpaper back")
                .clicked()
            {
                if self.engine == EngineState::Stopped {
                    phosphor::restore::restore_wallpaper();
                } else {
                    win::stop_engine(); // the engine restores it on the way out
                }
                self.toast("Your normal wallpaper is back", false);
            }
            ui.add_space(6.0);
            egui::Grid::new("sys")
                .num_columns(2)
                .spacing([12.0, 10.0])
                .show(ui, |ui| {
                    let mut on = self.autostart;
                    if switch_row(
                        ui,
                        "Start with Windows",
                        &mut on,
                        "Runs the wallpaper (not this window) when you sign in",
                    ) {
                        match win::set_autostart(on) {
                            Ok(()) => self.autostart = on,
                            Err(e) => self.toast(e, true),
                        }
                    }
                });
            hint(
                ui,
                "Closing this window keeps the wallpaper running. Find it in the tray (▲ next to the clock).",
            );
        });
        ui.add_space(10.0);
        card(ui, "Save resources", |ui| {
            let mut s = self.settings.clone();
            egui::Grid::new("pause")
                .num_columns(2)
                .spacing([12.0, 10.0])
                .show(ui, |ui| {
                    switch_row(
                        ui,
                        "Pause during fullscreen apps",
                        &mut s.pause_fullscreen,
                        "Games, videos, presentations",
                    );
                    switch_row(
                        ui,
                        "Pause when the desktop is covered",
                        &mut s.pause_maximized,
                        "Any maximized window hides the desktop, so drawing it would be wasted work",
                    );
                    switch_row(ui, "Pause on battery", &mut s.pause_battery, "");
                });
            if s != self.settings {
                self.settings = s;
                self.changed();
            }
        });
        ui.add_space(10.0);
        card(ui, "Files", |ui| {
            ui.horizontal(|ui| {
                if ghost_button(ui, "Open settings folder").clicked() {
                    win::open_in_explorer(&Settings::dir());
                }
                if ghost_button(ui, "Open log").clicked() {
                    win::open_in_explorer(&Settings::log_path());
                }
            });
            ui.add_space(4.0);
            egui::Frame::new()
                .fill(Color32::from_rgb(9, 12, 17))
                .corner_radius(8)
                .inner_margin(8)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    if self.log_lines.is_empty() {
                        ui.label(RichText::new("(log is empty)").monospace().size(11.5).color(WEAK));
                    }
                    for l in &self.log_lines {
                        ui.label(RichText::new(l).monospace().size(11.0).color(WEAK));
                    }
                });
        });
    }

    // ------------------------------------------------------------------ screenshot mode

    /// Once the preview has been running for a moment, grab the window and quit.
    fn screenshot_step(&mut self, ctx: &egui::Context) {
        let has_frame = self.tex.is_some();
        let Some(shot) = self.shot.as_mut() else {
            return;
        };
        ctx.request_repaint();
        if shot.done.load(std::sync::atomic::Ordering::Relaxed) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        if has_frame {
            shot.frames += 1;
        }
        let wait = std::env::var("PHOSPHOR_SHOT_FRAMES")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(45);
        if shot.frames >= wait && !shot.requested {
            shot.requested = true;
            let (path, done) = (shot.path.clone(), shot.done.clone());
            ctx.request_screenshot(move |img| {
                let [w, h] = img.size;
                let rgba: Vec<u8> = img.pixels.iter().flat_map(|c| c.to_srgba_unmultiplied()).collect();
                if let Some(buf) = image::RgbaImage::from_raw(w as u32, h as u32, rgba) {
                    let _ = buf.save(&path);
                }
                done.store(true, std::sync::atomic::Ordering::Relaxed);
            });
        }
    }

    // ------------------------------------------------------------------ overlays

    fn overlays(&mut self, ctx: &egui::Context) {
        // Drop hint
        if ctx.input(|i| !i.raw.hovered_files.is_empty()) {
            let screen = ctx.content_rect();
            let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, Id::unique("drop")));
            painter.rect_filled(screen, 0.0, Color32::from_black_alpha(190));
            let r = screen.shrink(40.0);
            painter.rect_stroke(r, 18.0, Stroke::new(2.0, ACCENT), StrokeKind::Inside);
            painter.text(
                r.center(),
                Align2::CENTER_CENTER,
                "Drop to use as your wallpaper",
                FontId::new(26.0, semibold()),
                ACCENT,
            );
        }

        // Delete confirmation
        if let Some(i) = self.confirm_delete {
            let name = self
                .settings
                .profiles
                .get(i)
                .map(|p| p.name.clone())
                .unwrap_or_default();
            let mut open = true;
            egui::Window::new("Delete profile")
                .collapsible(false)
                .resizable(false)
                .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
                .open(&mut open)
                .show(ctx, |ui| {
                    ui.label(format!("Delete “{name}”? This can't be undone."));
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui
                            .add(egui::Button::new(RichText::new("Delete").color(Color32::BLACK).strong()).fill(ERR))
                            .clicked()
                        {
                            if self.settings.profiles.len() > 1 && i < self.settings.profiles.len() {
                                let removed = self.settings.profiles.remove(i);
                                if removed.name == self.settings.active {
                                    let ni = i.min(self.settings.profiles.len() - 1);
                                    self.settings.active = self.settings.profiles[ni].name.clone();
                                }
                                self.changed();
                            }
                            self.confirm_delete = None;
                        }
                        if ghost_button(ui, "Cancel").clicked() {
                            self.confirm_delete = None;
                        }
                    });
                });
            if !open {
                self.confirm_delete = None;
            }
        }

        // Toast
        if let Some((msg, at, err)) = self.toast.clone() {
            if at.elapsed() > Duration::from_secs(4) {
                self.toast = None;
            } else {
                egui::Area::new(Id::unique("toast"))
                    .anchor(Align2::CENTER_BOTTOM, egui::vec2(0.0, -48.0))
                    .order(egui::Order::Foreground)
                    .show(ctx, |ui| {
                        egui::Frame::new()
                            .fill(CARD_HI)
                            .stroke(Stroke::new(1.0, if err { ERR } else { ACCENT.gamma_multiply(0.6) }))
                            .corner_radius(10)
                            .inner_margin(Margin::symmetric(16, 10))
                            .shadow(egui::Shadow {
                                offset: [0, 6],
                                blur: 20,
                                spread: 0,
                                color: Color32::from_black_alpha(150),
                            })
                            .show(ui, |ui| {
                                ui.label(RichText::new(&msg).color(if err { ERR } else { TEXT }));
                            });
                    });
                ctx.request_repaint_after(Duration::from_millis(250));
            }
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.poll(&ctx);

        let bar = |fill: Color32| egui::Frame::new().fill(fill).inner_margin(Margin::symmetric(18, 10));
        egui::Panel::top("top")
            .exact_size(60.0)
            .frame(bar(PANEL))
            .show(ui, |ui| self.top_bar(ui));
        egui::Panel::bottom("status")
            .exact_size(30.0)
            .frame(bar(PANEL).inner_margin(Margin::symmetric(18, 6)))
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    let (t, c) = if self.dirty_since.is_some() {
                        ("● Saving…", WARN)
                    } else {
                        ("● Saved", ACCENT)
                    };
                    ui.label(RichText::new(t).size(12.0).color(c));
                    ui.label(
                        RichText::new(r"%APPDATA%\Phosphor\settings.toml")
                            .size(11.5)
                            .color(WEAK),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new("Closing this window keeps the wallpaper running in the tray")
                                .size(11.5)
                                .color(WEAK),
                        );
                    });
                });
            });
        egui::Panel::left("profiles")
            .exact_size(250.0)
            .frame(bar(PANEL).inner_margin(Margin::same(14)))
            .show(ui, |ui| self.sidebar(ui));
        egui::Panel::right("controls")
            .exact_size(390.0)
            .frame(bar(PANEL).inner_margin(Margin::same(14)))
            .show(ui, |ui| self.controls(ui));
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(BG).inner_margin(Margin::same(18)))
            .show(ui, |ui| self.center(ui));

        self.overlays(&ctx);
        self.screenshot_step(&ctx);
        ctx.request_repaint_after(Duration::from_millis(700));
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if self.dirty_since.is_some() {
            self.save_now();
        }
    }
}

// ---------------------------------------------------------------------- free functions

fn tab_color(ui: &mut Ui, p: &mut Profile) {
    card(ui, "Color mode", |ui| {
        segmented(
            ui,
            &mut p.color_mode,
            &[
                (ColorMode::Mono, "Single"),
                (ColorMode::Original, "Original"),
                (ColorMode::Gradient, "Gradient"),
                (ColorMode::Rainbow, "Rainbow"),
            ],
        );
        ui.add_space(6.0);
        egui::Grid::new("colors")
            .num_columns(2)
            .spacing([12.0, 10.0])
            .show(ui, |ui| match p.color_mode {
                ColorMode::Mono => {
                    color(ui, "Text color", &mut p.foreground);
                    row_label(ui, "Quick picks");
                    ui.horizontal(|ui| {
                        for hex in [
                            0x39ff88, 0xffb000, 0x00e5ff, 0xff3df2, 0xffffff, 0xff4040, 0x7aa2ff, 0xb8ff3d,
                        ] {
                            let c = Rgb::hex(hex);
                            let (r, resp) = ui.allocate_exact_size(egui::vec2(20.0, 20.0), Sense::click());
                            ui.painter().circle_filled(r.center(), 9.0, rgb32(c));
                            if p.foreground == c {
                                ui.painter()
                                    .circle_stroke(r.center(), 10.5, Stroke::new(1.5, Color32::WHITE));
                            }
                            if resp.clicked() {
                                p.foreground = c;
                            }
                        }
                    });
                    ui.end_row();
                }
                ColorMode::Original => {
                    slider(
                        ui,
                        "Saturation",
                        &mut p.saturation,
                        0.0..=3.0,
                        2,
                        "0 = gray, 1 = original",
                    );
                    switch_row(
                        ui,
                        "Vivid",
                        &mut p.vivid,
                        "Full-brightness colors; the characters carry the shading",
                    );
                }
                ColorMode::Gradient => {
                    color(ui, "Dark color", &mut p.gradient_low);
                    color(ui, "Bright color", &mut p.gradient_high);
                    row_label(ui, "");
                    let (r, _) =
                        ui.allocate_exact_size(egui::vec2(ui.available_width().min(200.0), 14.0), Sense::hover());
                    for k in 0..40 {
                        let t = k as f32 / 39.0;
                        let x0 = r.left() + r.width() * k as f32 / 40.0;
                        let seg = Rect::from_min_max(
                            egui::pos2(x0, r.top()),
                            egui::pos2(x0 + r.width() / 40.0 + 0.5, r.bottom()),
                        );
                        ui.painter().rect_filled(
                            seg,
                            0.0,
                            lerp_color(rgb32(p.gradient_low), rgb32(p.gradient_high), t),
                        );
                    }
                    ui.end_row();
                }
                ColorMode::Rainbow => {
                    slider(
                        ui,
                        "Cycle speed",
                        &mut p.rainbow_speed,
                        0.0..=3.0,
                        2,
                        "0 = static rainbow",
                    );
                }
            });
    });
    ui.add_space(10.0);
    card(ui, "Background", |ui| {
        egui::Grid::new("bg")
            .num_columns(2)
            .spacing([12.0, 10.0])
            .show(ui, |ui| {
                color(ui, "Color", &mut p.background);
                slider(
                    ui,
                    "Pixel backdrop",
                    &mut p.backdrop,
                    0.0..=1.0,
                    2,
                    "Show the picture as soft color blocks behind the text",
                );
            });
    });
}

fn tab_effects(ui: &mut Ui, p: &mut Profile) {
    card(ui, "Tone", |ui| {
        egui::Grid::new("tone")
            .num_columns(2)
            .spacing([12.0, 10.0])
            .show(ui, |ui| {
                slider(ui, "Brightness", &mut p.brightness, -1.0..=1.0, 2, "");
                slider(ui, "Contrast", &mut p.contrast, 0.0..=3.0, 2, "");
                slider(ui, "Gamma", &mut p.gamma, 0.3..=3.0, 2, "Above 1 lifts shadows");
                switch_row(
                    ui,
                    "Invert",
                    &mut p.invert,
                    "Dense characters for dark areas (good on light backgrounds)",
                );
                slider(
                    ui,
                    "Edge lines",
                    &mut p.edges,
                    0.0..=1.0,
                    2,
                    "Draws outlines with / | \\ - characters",
                );
            });
    });
    ui.add_space(10.0);
    card(ui, "Glow & screen", |ui| {
        egui::Grid::new("fx")
            .num_columns(2)
            .spacing([12.0, 10.0])
            .show(ui, |ui| {
                slider(
                    ui,
                    "Glow",
                    &mut p.glow,
                    0.0..=2.0,
                    2,
                    "Soft neon bloom around bright text",
                );
                slider(ui, "Scanlines", &mut p.scanlines, 0.0..=1.0, 2, "CRT monitor lines");
                slider(ui, "Vignette", &mut p.vignette, 0.0..=1.0, 2, "Darker corners");
                slider(
                    ui,
                    "Flicker",
                    &mut p.flicker,
                    0.0..=1.0,
                    2,
                    "Glitchy characters and brightness noise",
                );
            });
    });
    ui.add_space(10.0);
    card(ui, "Digital rain", |ui| {
        egui::Grid::new("rain")
            .num_columns(2)
            .spacing([12.0, 10.0])
            .show(ui, |ui| {
                slider(ui, "Density", &mut p.rain, 0.0..=1.0, 2, "0 = off");
                slider(ui, "Speed", &mut p.rain_speed, 0.1..=4.0, 2, "");
                color(ui, "Color", &mut p.rain_color);
            });
    });
    ui.add_space(10.0);
    card(ui, "Wave", |ui| {
        egui::Grid::new("wave")
            .num_columns(2)
            .spacing([12.0, 10.0])
            .show(ui, |ui| {
                slider(ui, "Amount", &mut p.wave, 0.0..=6.0, 1, "Rows sway sideways; 0 = off");
                slider(ui, "Speed", &mut p.wave_speed, 0.0..=5.0, 2, "");
            });
    });
    ui.add_space(10.0);
    if ghost_button(ui, "Reset all effects").clicked() {
        let d = Profile::default();
        (p.brightness, p.contrast, p.gamma, p.invert, p.edges) = (d.brightness, d.contrast, d.gamma, d.invert, d.edges);
        (p.glow, p.scanlines, p.vignette, p.flicker, p.rain, p.wave) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    }
}

fn tab_motion(ui: &mut Ui, p: &mut Profile) {
    card(ui, "Playback", |ui| {
        egui::Grid::new("play")
            .num_columns(2)
            .spacing([12.0, 10.0])
            .show(ui, |ui| {
                slider_u(
                    ui,
                    "Max FPS",
                    &mut p.fps,
                    1..=60,
                    " fps",
                    "Lower = less CPU. 24–30 looks smooth.",
                );
                slider(ui, "Speed", &mut p.speed, 0.1..=4.0, 2, "Video and animation speed");
                switch_row(
                    ui,
                    "Follow mouse",
                    &mut p.follow_mouse,
                    "Interactive scenes (eyes, target, sakura, formulas using mx/my) react to the cursor",
                );
            });
        if !is_interactive(source_kind(&p.source)) {
            hint(
                ui,
                "Follow mouse only affects the interactive scenes: Crimson Eye, Watcher, Target, \
                 Golden Waves, Nebula, Banner, Sakura and Formula.",
            );
        }
    });
    ui.add_space(10.0);
    card(ui, "How resources are used", |ui| {
        hint(
            ui,
            "• Every pixel is drawn by the GPU; the CPU only prepares the small character grid.\n\
             • Pictures without animated effects are drawn once, then use no CPU at all.\n\
             • Videos are decoded and scaled by the GPU (Windows Media Foundation).\n\
             • Rain, wave, flicker and rainbow redraw every frame — lower FPS = less CPU.\n\
             • The wallpaper pauses while a fullscreen app runs or the desktop is covered.\n\
             • This settings window's preview pauses when the window is in the background.",
        );
    });
}

/// Show a look as a little tile: its background with sample text in its colors.
fn look_tile(ui: &mut Ui, look: &phosphor::presets::Look, w: f32) -> egui::Response {
    let mut p = Profile::default();
    (look.apply)(&mut p);
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, 50.0), Sense::click());
    let painter = ui.painter();
    painter.rect_filled(rect, 9.0, rgb32(p.background));
    let fg = swatch_fg(&p);
    let sample: String = p.charset.chars().filter(|c| *c != ' ').rev().take(6).collect();
    painter.text(
        rect.left_top() + egui::vec2(10.0, 7.0),
        Align2::LEFT_TOP,
        sample,
        FontId::monospace(13.0),
        rgb32(fg),
    );
    painter.text(
        rect.left_bottom() + egui::vec2(10.0, -7.0),
        Align2::LEFT_BOTTOM,
        look.name,
        FontId::new(12.0, semibold()),
        if is_light(p.background) {
            Color32::from_rgb(30, 30, 30)
        } else {
            Color32::from_rgb(235, 240, 245)
        },
    );
    let stroke = if resp.hovered() {
        Stroke::new(1.5, ACCENT)
    } else {
        Stroke::new(1.0, STROKE)
    };
    painter.rect_stroke(rect, 9.0, stroke, StrokeKind::Inside);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn swatch_fg(p: &Profile) -> Rgb {
    match p.color_mode {
        ColorMode::Mono => p.foreground,
        ColorMode::Gradient => p.gradient_high,
        ColorMode::Original => Rgb::hex(0xffd479),
        ColorMode::Rainbow => Rgb::hex(0xff5ad1),
    }
}

fn is_light(c: Rgb) -> bool {
    (c.0 as u32 * 299 + c.1 as u32 * 587 + c.2 as u32 * 114) / 1000 > 150
}

/// Built-in scenes that can follow the cursor.
fn is_interactive(kind: &str) -> bool {
    matches!(
        kind,
        "builtin:eye"
            | "builtin:watcher"
            | "builtin:target"
            | "builtin:waves"
            | "builtin:nebula"
            | "builtin:banner"
            | "builtin:sakura"
            | "builtin:formula"
    )
}

fn source_label(src: &str) -> String {
    if let Some((label, _)) = GENERATORS.iter().find(|(_, v)| source_kind(v) == source_kind(src)) {
        return format!("Built-in · {label}");
    }
    if let Some(name) = src.strip_prefix("builtin:") {
        let mut n = name.to_string();
        if let Some(f) = n.get_mut(0..1) {
            f.make_ascii_uppercase();
        }
        return format!("Built-in · {n}");
    }
    if src.trim().is_empty() {
        return "No source".into();
    }
    let path = Path::new(src);
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| src.to_string());
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let kind = if VIDEO_EXT.contains(&ext.as_str()) {
        "Video"
    } else if ext == "gif" {
        "GIF"
    } else {
        "Picture"
    };
    let short: String = if name.chars().count() > 22 {
        format!("{}…", name.chars().take(21).collect::<String>())
    } else {
        name
    };
    format!("{kind} · {short}")
}

/// The preview may render smaller than the real screen; scale the font to match.
fn preview_profile(p: &Profile, scale: f32) -> Profile {
    let mut q = p.clone();
    if scale < 0.999 {
        q.font_size = ((p.font_size as f32 * scale).round() as u32).max(4);
        q.letter_spacing = (p.letter_spacing as f32 * scale).round() as i32;
        q.line_spacing = (p.line_spacing as f32 * scale).round() as i32;
    }
    q
}
