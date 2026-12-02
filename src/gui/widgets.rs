//! Small reusable widgets: cards, labeled rows, switches, segmented controls.

use std::ops::RangeInclusive;

use eframe::egui::{self, Color32, CornerRadius, Response, RichText, Sense, Stroke, StrokeKind, Ui};

use super::theme::*;
use phosphor::settings::Rgb;

/// A rounded panel with a small uppercase title.
pub fn card<R>(ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    egui::Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0, STROKE))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(egui::Margin::same(14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if !title.is_empty() {
                caption(ui, title);
                ui.add_space(2.0);
            }
            add(ui)
        })
        .inner
}

pub fn caption(ui: &mut Ui, text: &str) {
    ui.label(
        RichText::new(text.to_uppercase())
            .size(11.0)
            .color(WEAK)
            .strong()
            .extra_letter_spacing(1.2),
    );
}

pub fn hint(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(12.0).color(WEAK));
}

/// Label on the left, control on the right (inside a 2-column grid).
pub fn row_label(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).color(TEXT));
}

pub fn slider(ui: &mut Ui, label: &str, v: &mut f32, range: RangeInclusive<f32>, decimals: usize, tip: &str) -> bool {
    row_label(ui, label);
    let r = ui.add(egui::Slider::new(v, range).fixed_decimals(decimals));
    let r = if tip.is_empty() { r } else { r.on_hover_text(tip) };
    ui.end_row();
    r.changed()
}

pub fn slider_i(ui: &mut Ui, label: &str, v: &mut i32, range: RangeInclusive<i32>, suffix: &str) -> bool {
    row_label(ui, label);
    let c = ui.add(egui::Slider::new(v, range).suffix(suffix)).changed();
    ui.end_row();
    c
}

pub fn slider_u(ui: &mut Ui, label: &str, v: &mut u32, range: RangeInclusive<u32>, suffix: &str, tip: &str) -> bool {
    row_label(ui, label);
    let r = ui.add(egui::Slider::new(v, range).suffix(suffix));
    let r = if tip.is_empty() { r } else { r.on_hover_text(tip) };
    ui.end_row();
    r.changed()
}

pub fn color(ui: &mut Ui, label: &str, c: &mut Rgb) -> bool {
    row_label(ui, label);
    let mut a = c.to_array();
    let changed = ui
        .horizontal(|ui| {
            let ch = ui.color_edit_button_srgb(&mut a).changed();
            ui.label(
                RichText::new(Rgb::from_array(a).to_hex())
                    .monospace()
                    .color(WEAK)
                    .size(12.0),
            );
            ch
        })
        .inner;
    ui.end_row();
    if changed {
        *c = Rgb::from_array(a);
    }
    changed
}

pub fn switch_row(ui: &mut Ui, label: &str, on: &mut bool, tip: &str) -> bool {
    row_label(ui, label);
    let r = switch(ui, on);
    let r = if tip.is_empty() { r } else { r.on_hover_text(tip) };
    ui.end_row();
    r.changed()
}

/// iOS-style on/off switch.
pub fn switch(ui: &mut Ui, on: &mut bool) -> Response {
    let size = egui::vec2(40.0, 22.0);
    let (rect, mut resp) = ui.allocate_exact_size(size, Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let t = ui.ctx().animate_bool_responsive(resp.id, *on);
    let radius = rect.height() / 2.0;
    let bg = lerp_color(Color32::from_rgb(44, 53, 68), ACCENT_DIM, t);
    let stroke = Stroke::new(1.0, lerp_color(STROKE, ACCENT, t));
    let p = ui.painter();
    p.rect(rect, radius, bg, stroke, StrokeKind::Inside);
    let x = egui::lerp((rect.left() + radius)..=(rect.right() - radius), t);
    let knob = lerp_color(Color32::from_rgb(170, 180, 196), ACCENT, t);
    p.circle_filled(egui::pos2(x, rect.center().y), radius - 4.0, knob);
    resp
}

/// Row of buttons where exactly one is selected.
pub fn segmented<T: PartialEq + Copy>(ui: &mut Ui, value: &mut T, options: &[(T, &str)]) -> bool {
    let mut changed = false;
    egui::Frame::new()
        .fill(Color32::from_rgb(11, 14, 19))
        .stroke(Stroke::new(1.0, STROKE))
        .corner_radius(CornerRadius::same(9))
        .inner_margin(egui::Margin::same(3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for (opt, label) in options {
                    let selected = *value == *opt;
                    let text = RichText::new(*label)
                        .size(13.0)
                        .color(if selected { Color32::BLACK } else { TEXT });
                    let mut b = egui::Button::new(text).corner_radius(CornerRadius::same(7));
                    b = if selected {
                        b.fill(ACCENT)
                    } else {
                        b.fill(Color32::TRANSPARENT).stroke(Stroke::NONE)
                    };
                    if ui.add(b).clicked() && !selected {
                        *value = *opt;
                        changed = true;
                    }
                }
            });
        });
    changed
}

/// Big filled accent button.
pub fn primary_button(ui: &mut Ui, text: &str) -> Response {
    ui.add(
        egui::Button::new(RichText::new(text).color(Color32::BLACK).strong())
            .fill(ACCENT)
            .corner_radius(CornerRadius::same(8))
            .min_size(egui::vec2(0.0, 32.0)),
    )
}

pub fn ghost_button(ui: &mut Ui, text: &str) -> Response {
    ui.add(
        egui::Button::new(RichText::new(text).color(TEXT))
            .fill(CARD_HI)
            .stroke(Stroke::new(1.0, STROKE))
            .corner_radius(CornerRadius::same(8))
            .min_size(egui::vec2(0.0, 32.0)),
    )
}

/// Rounded status pill with a colored dot.
pub fn pill(ui: &mut Ui, text: &str, color: Color32) -> Response {
    egui::Frame::new()
        .fill(color.gamma_multiply(0.12))
        .stroke(Stroke::new(1.0, color.gamma_multiply(0.5)))
        .corner_radius(CornerRadius::same(20))
        .inner_margin(egui::Margin::symmetric(12, 5))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let (r, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), Sense::hover());
                ui.painter().circle_filled(r.center(), 4.0, color);
                ui.label(RichText::new(text).size(12.5).color(color).strong());
            });
        })
        .response
}

pub fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t) as u8;
    Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}

pub fn rgb32(c: Rgb) -> Color32 {
    Color32::from_rgb(c.0, c.1, c.2)
}
