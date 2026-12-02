//! Dark neon theme and Windows system fonts for the settings app.

use std::sync::Arc;

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Shadow, Stroke, TextStyle,
};

pub const BG: Color32 = Color32::from_rgb(8, 11, 15);
pub const PANEL: Color32 = Color32::from_rgb(12, 16, 22);
pub const CARD: Color32 = Color32::from_rgb(18, 23, 31);
pub const CARD_HI: Color32 = Color32::from_rgb(25, 31, 42);
pub const HOVER: Color32 = Color32::from_rgb(33, 41, 55);
pub const STROKE: Color32 = Color32::from_rgb(33, 41, 54);
pub const TEXT: Color32 = Color32::from_rgb(218, 225, 236);
pub const WEAK: Color32 = Color32::from_rgb(122, 133, 151);
pub const ACCENT: Color32 = Color32::from_rgb(57, 255, 136);
pub const ACCENT_DIM: Color32 = Color32::from_rgb(22, 84, 52);
pub const WARN: Color32 = Color32::from_rgb(255, 184, 40);
pub const ERR: Color32 = Color32::from_rgb(255, 99, 99);

pub fn semibold() -> FontFamily {
    FontFamily::Name("semibold".into())
}

fn load_font(defs: &mut FontDefinitions, key: &str, files: &[&str]) -> bool {
    let dir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
    for f in files {
        if let Ok(bytes) = std::fs::read(format!("{dir}\\Fonts\\{f}")) {
            defs.font_data.insert(key.into(), Arc::new(FontData::from_owned(bytes)));
            return true;
        }
    }
    false
}

pub fn install(ctx: &egui::Context) {
    // ---- fonts: Segoe UI for text, Cascadia/Consolas for code, plus fallbacks
    let mut defs = FontDefinitions::default();
    let ui = load_font(&mut defs, "ui", &["segoeui.ttf"]);
    let sb = load_font(&mut defs, "ui-semibold", &["seguisb.ttf", "segoeuib.ttf"]);
    let mono = load_font(&mut defs, "mono", &["CascadiaMono.ttf", "consola.ttf"]);
    let sym = load_font(&mut defs, "symbols", &["seguisym.ttf"]);
    let jp = load_font(&mut defs, "jp", &["YuGothR.ttc", "msgothic.ttc", "meiryo.ttc"]);

    let prop = defs.families.entry(FontFamily::Proportional).or_default();
    if ui {
        prop.insert(0, "ui".into());
    }
    let mono_fam = defs.families.entry(FontFamily::Monospace).or_default();
    if mono {
        mono_fam.insert(0, "mono".into());
    }
    for fam in [FontFamily::Proportional, FontFamily::Monospace] {
        let list = defs.families.entry(fam).or_default();
        if sym {
            list.push("symbols".into());
        }
        if jp {
            list.push("jp".into());
        }
    }
    let mut semi = Vec::new();
    if sb {
        semi.push("ui-semibold".to_string());
    }
    semi.extend(defs.families[&FontFamily::Proportional].iter().cloned());
    defs.families.insert(semibold(), semi);
    ctx.set_fonts(defs);

    // ---- style
    ctx.set_theme(egui::ThemePreference::Dark);
    ctx.all_styles_mut(|style| {
        style.text_styles = [
            (TextStyle::Heading, FontId::new(20.0, semibold())),
            (TextStyle::Body, FontId::new(14.0, FontFamily::Proportional)),
            (TextStyle::Button, FontId::new(14.0, FontFamily::Proportional)),
            (TextStyle::Small, FontId::new(11.5, FontFamily::Proportional)),
            (TextStyle::Monospace, FontId::new(13.5, FontFamily::Monospace)),
        ]
        .into();

        let s = &mut style.spacing;
        s.item_spacing = egui::vec2(8.0, 8.0);
        s.button_padding = egui::vec2(12.0, 6.0);
        s.interact_size.y = 28.0;
        s.slider_width = 150.0;
        s.combo_width = 190.0;
        s.window_margin = Margin::same(14);
        s.menu_margin = Margin::same(8);

        let v = &mut style.visuals;
        v.dark_mode = true;
        v.panel_fill = PANEL;
        v.window_fill = CARD;
        v.window_stroke = Stroke::new(1.0, STROKE);
        v.window_corner_radius = CornerRadius::same(12);
        v.menu_corner_radius = CornerRadius::same(10);
        v.window_shadow = Shadow {
            offset: [0, 8],
            blur: 24,
            spread: 0,
            color: Color32::from_black_alpha(140),
        };
        v.popup_shadow = Shadow {
            offset: [0, 6],
            blur: 18,
            spread: 0,
            color: Color32::from_black_alpha(120),
        };
        v.extreme_bg_color = Color32::from_rgb(9, 12, 17);
        v.faint_bg_color = CARD_HI;
        v.code_bg_color = Color32::from_rgb(9, 12, 17);
        v.hyperlink_color = ACCENT;
        v.warn_fg_color = WARN;
        v.error_fg_color = ERR;
        v.slider_trailing_fill = true;
        v.selection.bg_fill = ACCENT_DIM;
        v.selection.stroke = Stroke::new(1.0, ACCENT);

        let r = CornerRadius::same(8);
        let w = &mut v.widgets;
        w.noninteractive.bg_fill = CARD;
        w.noninteractive.weak_bg_fill = CARD;
        w.noninteractive.bg_stroke = Stroke::new(1.0, STROKE);
        w.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
        w.noninteractive.corner_radius = r;

        w.inactive.bg_fill = CARD_HI;
        w.inactive.weak_bg_fill = CARD_HI;
        w.inactive.bg_stroke = Stroke::new(1.0, STROKE);
        w.inactive.fg_stroke = Stroke::new(1.0, TEXT);
        w.inactive.corner_radius = r;

        w.hovered.bg_fill = HOVER;
        w.hovered.weak_bg_fill = HOVER;
        w.hovered.bg_stroke = Stroke::new(1.0, ACCENT.gamma_multiply(0.6));
        w.hovered.fg_stroke = Stroke::new(1.5, Color32::WHITE);
        w.hovered.corner_radius = r;
        w.hovered.expansion = 0.0;

        w.active.bg_fill = Color32::from_rgb(40, 52, 70);
        w.active.weak_bg_fill = Color32::from_rgb(40, 52, 70);
        w.active.bg_stroke = Stroke::new(1.0, ACCENT);
        w.active.fg_stroke = Stroke::new(1.5, Color32::WHITE);
        w.active.corner_radius = r;
        w.active.expansion = 0.0;

        w.open.bg_fill = HOVER;
        w.open.weak_bg_fill = HOVER;
        w.open.bg_stroke = Stroke::new(1.0, ACCENT.gamma_multiply(0.6));
        w.open.corner_radius = r;
    });
}
