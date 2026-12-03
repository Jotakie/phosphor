//! Built-in character sets, looks and starter profiles.

use crate::settings::{ColorMode, Profile, Rgb};

/// (name, characters from dark to bright)
pub const CHARSETS: &[(&str, &str)] = &[
    ("Classic", " .:-=+*#%@"),
    (
        "Detailed",
        " .'`^\",:;Il!i><~+_-?][}{1)(|\\/tfjrxnuvczXYUJCLQ0OZmwqpdbkhao*#MW&8%B@$",
    ),
    ("Blocks", " ░▒▓█"),
    ("Dots", " ·•●"),
    ("Binary", " 01"),
    ("Hex", " 0123456789ABCDEF"),
    ("Katakana", " ･ｰｦｧｨｩｪｫｬｭｮｯｱｲｳｴｵｶｷｸｹｺｻｼｽｾｿﾀﾁﾂﾃﾄﾅﾆﾇﾈﾉﾊﾋﾌﾍﾎﾏﾐﾑﾒﾓﾔﾕﾖﾗﾘﾙﾚﾛﾜﾝ"),
    ("Slashes", " .-/\\|X#"),
    ("Simple", " .oO@"),
    ("Shapes", " .:+x*oO#@"),
];

/// Built-in animated sources: (label, source string). Scenes that take a
/// setting carry a default after a second colon (banner text, formula).
pub const GENERATORS: &[(&str, &str)] = &[
    ("Crimson Eye", "builtin:eye"),
    ("Watcher", "builtin:watcher"),
    ("Sakura", "builtin:sakura"),
    ("Target", "builtin:target"),
    ("Gears", "builtin:gears"),
    ("Golden Waves", "builtin:waves"),
    ("Nebula", "builtin:nebula"),
    ("Banner", "builtin:banner:DOPAMINE"),
    ("Spectrum", "builtin:spectrum"),
    ("Formula", FORMULA_SOURCE),
    ("Synthwave", "builtin:synthwave"),
    ("Plasma", "builtin:plasma"),
    ("Fire", "builtin:fire"),
    ("Rings", "builtin:rings"),
    ("Void", "builtin:void"),
];

pub const FORMULA_SOURCE: &str = "builtin:formula:0.5 + 0.5*sin(r*10 - t*2 + sin(a*3 + t))";

/// `builtin:banner:HELLO` -> `builtin:banner`; files and simple names unchanged.
pub fn source_kind(src: &str) -> &str {
    match src.strip_prefix("builtin:") {
        Some(rest) => match rest.find(':') {
            Some(i) => &src[..8 + i],
            None => src,
        },
        None => src,
    }
}

/// The setting part of a parameterized built-in (`HELLO` in `builtin:banner:HELLO`).
pub fn source_arg(src: &str) -> Option<&str> {
    src.strip_prefix("builtin:")?.split_once(':').map(|(_, a)| a)
}

/// A look changes only styling, never the profile's name or source.
pub struct Look {
    pub name: &'static str,
    pub apply: fn(&mut Profile),
}

fn reset_style(p: &mut Profile) {
    let keep = (
        p.name.clone(),
        p.source.clone(),
        p.fit,
        p.monitor,
        p.fps,
        p.speed,
        p.font.clone(),
        p.font_size,
    );
    *p = Profile::default();
    (p.name, p.source, p.fit, p.monitor, p.fps, p.speed, p.font, p.font_size) = keep;
}

pub const LOOKS: &[Look] = &[
    Look {
        name: "Luminous",
        apply: |p| {
            reset_style(p);
            p.color_mode = ColorMode::Original;
            p.vivid = true;
            p.background = Rgb::hex(0x000000);
            p.contrast = 1.3;
            p.glow = 0.55;
            p.scanlines = 0.15;
            p.vignette = 0.25;
        },
    },
    Look {
        name: "Retrowave",
        apply: |p| {
            reset_style(p);
            p.color_mode = ColorMode::Original;
            p.vivid = true;
            p.background = Rgb::hex(0x000000);
            p.glow = 0.7;
            p.scanlines = 0.25;
            p.vignette = 0.3;
        },
    },
    Look {
        name: "Terminal",
        apply: |p| {
            reset_style(p);
            p.foreground = Rgb::hex(0x39ff88);
            p.background = Rgb::hex(0x050807);
            p.glow = 0.35;
        },
    },
    Look {
        name: "Matrix",
        apply: |p| {
            reset_style(p);
            p.charset = CHARSETS[6].1.into();
            p.foreground = Rgb::hex(0x1f9e4a);
            p.background = Rgb::hex(0x000000);
            p.rain = 0.55;
            p.rain_color = Rgb::hex(0x5dff8f);
            p.glow = 0.6;
            p.vignette = 0.4;
        },
    },
    Look {
        name: "Amber CRT",
        apply: |p| {
            reset_style(p);
            p.foreground = Rgb::hex(0xffb000);
            p.background = Rgb::hex(0x120a00);
            p.glow = 0.7;
            p.scanlines = 0.45;
            p.vignette = 0.55;
            p.flicker = 0.08;
        },
    },
    Look {
        name: "Cyberpunk",
        apply: |p| {
            reset_style(p);
            p.color_mode = ColorMode::Gradient;
            p.gradient_low = Rgb::hex(0x7b00ff);
            p.gradient_high = Rgb::hex(0x00f0ff);
            p.background = Rgb::hex(0x0a0014);
            p.charset = CHARSETS[3].1.into();
            p.glow = 0.8;
            p.scanlines = 0.25;
        },
    },
    Look {
        name: "Full Color",
        apply: |p| {
            reset_style(p);
            p.color_mode = ColorMode::Original;
            p.vivid = true;
            p.saturation = 1.2;
            p.background = Rgb::hex(0x000000);
            p.charset = CHARSETS[1].1.into();
        },
    },
    Look {
        name: "Mosaic",
        apply: |p| {
            reset_style(p);
            p.color_mode = ColorMode::Original;
            p.vivid = false;
            p.backdrop = 0.35;
            p.background = Rgb::hex(0x000000);
        },
    },
    Look {
        name: "Rainbow",
        apply: |p| {
            reset_style(p);
            p.color_mode = ColorMode::Rainbow;
            p.rainbow_speed = 0.4;
            p.background = Rgb::hex(0x050505);
            p.glow = 0.4;
        },
    },
    Look {
        name: "Blueprint",
        apply: |p| {
            reset_style(p);
            p.foreground = Rgb::hex(0xdce9ff);
            p.background = Rgb::hex(0x0b3d91);
            p.edges = 0.45;
            p.charset = CHARSETS[7].1.into();
        },
    },
    Look {
        name: "Paper",
        apply: |p| {
            reset_style(p);
            p.foreground = Rgb::hex(0x2b2b2b);
            p.background = Rgb::hex(0xf2ead8);
            p.invert = true;
            p.vignette = 0.3;
        },
    },
    Look {
        name: "Thermal",
        apply: |p| {
            reset_style(p);
            p.color_mode = ColorMode::Gradient;
            p.gradient_low = Rgb::hex(0x2200aa);
            p.gradient_high = Rgb::hex(0xffdd00);
            p.background = Rgb::hex(0x000000);
            p.charset = CHARSETS[2].1.into();
        },
    },
    Look {
        name: "Ghost",
        apply: |p| {
            reset_style(p);
            p.foreground = Rgb::hex(0xbfe6ff);
            p.background = Rgb::hex(0x02060a);
            p.edges = 0.6;
            p.contrast = 1.4;
            p.glow = 0.9;
            p.wave = 1.5;
            p.wave_speed = 0.6;
        },
    },
    Look {
        name: "Binary Rain",
        apply: |p| {
            reset_style(p);
            p.charset = CHARSETS[4].1.into();
            p.foreground = Rgb::hex(0x0f5f8f);
            p.background = Rgb::hex(0x00040a);
            p.rain = 0.7;
            p.rain_speed = 1.4;
            p.rain_color = Rgb::hex(0x7fd8ff);
            p.glow = 0.5;
        },
    },
];

pub fn look(name: &str) -> Option<&'static Look> {
    LOOKS.iter().find(|l| l.name == name)
}

/// Profiles created on first run.
pub fn starter_profiles() -> Vec<Profile> {
    let make = |name: &str, source: &str, look_name: &str| {
        let mut p = Profile {
            name: name.into(),
            source: source.into(),
            ..Profile::default()
        };
        if let Some(l) = look(look_name) {
            (l.apply)(&mut p);
        }
        p
    };
    let mut v = vec![
        make("Synthwave", "builtin:synthwave", "Retrowave"),
        make("Terminal Plasma", "builtin:plasma", "Terminal"),
        make("Matrix", "builtin:void", "Matrix"),
        make("Cyber Rings", "builtin:rings", "Cyberpunk"),
        make("Inferno", "builtin:fire", "Thermal"),
    ];
    v.extend(scene_profiles());
    v
}

/// Profiles for the 0.4 scenes. Also added once to existing settings.
pub fn scene_profiles() -> Vec<Profile> {
    let make = |name: &str, source: &str, look_name: &str| {
        let mut p = Profile {
            name: name.into(),
            source: source.into(),
            ..Profile::default()
        };
        if let Some(l) = look(look_name) {
            (l.apply)(&mut p);
        }
        p
    };
    vec![
        make("Crimson Eye", "builtin:eye", "Luminous"),
        make("Watcher", "builtin:watcher", "Luminous"),
        make("Sakura", "builtin:sakura", "Luminous"),
        make("Lock On", "builtin:target", "Luminous"),
        make("Clockwork", "builtin:gears", "Luminous"),
        make("Golden Waves", "builtin:waves", "Retrowave"),
        make("Nebula", "builtin:nebula", "Retrowave"),
        make("Dopamine", "builtin:banner:DOPAMINE", "Luminous"),
        make("Spectrum", "builtin:spectrum", "Retrowave"),
        make("Formula", FORMULA_SOURCE, "Cyberpunk"),
    ]
}
