//! Settings file shared by the engine and the settings app:
//! `%APPDATA%\Phosphor\settings.toml`.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fs;
use std::path::PathBuf;
use std::time::SystemTime;

// ---------------------------------------------------------------- color type

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    pub const fn hex(v: u32) -> Self {
        Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
    }
    pub fn parse(s: &str) -> Option<Self> {
        let h = s.trim().trim_start_matches('#');
        if h.len() != 6 {
            return None;
        }
        u32::from_str_radix(h, 16).ok().map(Rgb::hex)
    }
    pub fn to_hex(self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.0, self.1, self.2)
    }
    /// 0x00RRGGBB, the canvas pixel format.
    #[inline]
    pub fn to_u32(self) -> u32 {
        ((self.0 as u32) << 16) | ((self.1 as u32) << 8) | self.2 as u32
    }
    pub fn to_array(self) -> [u8; 3] {
        [self.0, self.1, self.2]
    }
    pub fn from_array(a: [u8; 3]) -> Self {
        Rgb(a[0], a[1], a[2])
    }
}

impl Serialize for Rgb {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_hex())
    }
}

impl<'de> Deserialize<'de> for Rgb {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        Rgb::parse(&s).ok_or_else(|| serde::de::Error::custom("expected a color like #33ff66"))
    }
}

// ---------------------------------------------------------------- enums

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Fit {
    Cover,
    Contain,
    Stretch,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum ColorMode {
    Mono,
    Original,
    Gradient,
    Rainbow,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Monitor {
    Primary,
    All,
}

// ---------------------------------------------------------------- profile

/// Everything that defines one wallpaper look.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Profile {
    pub name: String,
    /// File path, or a built-in scene such as `builtin:plasma`, `builtin:eye`,
    /// `builtin:banner:SOME TEXT` or `builtin:formula:sin(x*10 + t)`.
    pub source: String,
    pub fit: Fit,
    pub monitor: Monitor,

    // characters
    pub charset: String,
    pub font: String,
    pub font_size: u32,
    pub bold: bool,
    pub letter_spacing: i32,
    pub line_spacing: i32,

    // color
    pub color_mode: ColorMode,
    pub foreground: Rgb,
    pub gradient_low: Rgb,
    pub gradient_high: Rgb,
    pub background: Rgb,
    /// 0 = solid background, 1 = full-color pixel blocks behind the text.
    pub backdrop: f32,
    pub saturation: f32,
    pub vivid: bool,
    pub rainbow_speed: f32,

    // tone
    pub brightness: f32,
    pub contrast: f32,
    pub gamma: f32,
    pub invert: bool,
    pub edges: f32,
    pub dither: bool,

    // effects
    pub glow: f32,
    pub scanlines: f32,
    pub vignette: f32,
    pub flicker: f32,
    pub rain: f32,
    pub rain_speed: f32,
    pub rain_color: Rgb,
    pub wave: f32,
    pub wave_speed: f32,

    // playback
    pub fps: u32,
    pub speed: f32,
    /// Interactive scenes (eyes, target, formulas using mx/my...) follow the cursor.
    pub follow_mouse: bool,
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            name: "Default".into(),
            source: "builtin:plasma".into(),
            fit: Fit::Cover,
            monitor: Monitor::Primary,
            charset: " .:-=+*#%@".into(),
            font: "Consolas".into(),
            font_size: 14,
            bold: false,
            letter_spacing: 0,
            line_spacing: 0,
            color_mode: ColorMode::Mono,
            foreground: Rgb::hex(0x39ff88),
            gradient_low: Rgb::hex(0x1b2a6b),
            gradient_high: Rgb::hex(0x39ffd5),
            background: Rgb::hex(0x050807),
            backdrop: 0.0,
            saturation: 1.0,
            vivid: true,
            rainbow_speed: 0.3,
            brightness: 0.0,
            contrast: 1.0,
            gamma: 1.0,
            invert: false,
            edges: 0.0,
            dither: false,
            glow: 0.0,
            scanlines: 0.0,
            vignette: 0.0,
            flicker: 0.0,
            rain: 0.0,
            rain_speed: 1.0,
            rain_color: Rgb::hex(0x39ff88),
            wave: 0.0,
            wave_speed: 1.0,
            fps: 20,
            speed: 1.0,
            follow_mouse: true,
        }
    }
}

impl Profile {
    /// Clamp everything into safe ranges (files can be hand-edited).
    pub fn sanitized(&self) -> Profile {
        let mut p = self.clone();
        if p.charset.chars().count() < 2 {
            p.charset = " #".into();
        }
        if p.font.trim().is_empty() {
            p.font = "Consolas".into();
        }
        p.font_size = p.font_size.clamp(5, 96);
        p.letter_spacing = p.letter_spacing.clamp(-4, 32);
        p.line_spacing = p.line_spacing.clamp(-8, 32);
        p.backdrop = p.backdrop.clamp(0.0, 1.0);
        p.saturation = p.saturation.clamp(0.0, 3.0);
        p.brightness = p.brightness.clamp(-1.0, 1.0);
        p.contrast = p.contrast.clamp(0.0, 4.0);
        p.gamma = p.gamma.clamp(0.2, 5.0);
        p.edges = p.edges.clamp(0.0, 1.0);
        p.glow = p.glow.clamp(0.0, 2.0);
        p.scanlines = p.scanlines.clamp(0.0, 1.0);
        p.vignette = p.vignette.clamp(0.0, 1.0);
        p.flicker = p.flicker.clamp(0.0, 1.0);
        p.rain = p.rain.clamp(0.0, 1.0);
        p.rain_speed = p.rain_speed.clamp(0.05, 5.0);
        p.wave = p.wave.clamp(0.0, 10.0);
        p.wave_speed = p.wave_speed.clamp(0.0, 10.0);
        p.rainbow_speed = p.rainbow_speed.clamp(0.0, 5.0);
        p.fps = p.fps.clamp(1, 60);
        p.speed = p.speed.clamp(0.1, 4.0);
        p
    }

    /// Whether effects alone need continuous redraws (even for still images).
    pub fn has_animated_effects(&self) -> bool {
        self.rain > 0.0
            || self.wave > 0.0
            || self.flicker > 0.0
            || (self.color_mode == ColorMode::Rainbow && self.rainbow_speed > 0.0)
    }
}

// ---------------------------------------------------------------- settings

/// Current bundle of built-in scene profiles (see `Settings::scene_pack`).
const SCENE_PACK: u32 = 1;

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Settings {
    /// Name of the profile shown on the desktop.
    pub active: String,
    pub pause_fullscreen: bool,
    pub pause_maximized: bool,
    pub pause_battery: bool,
    pub profiles: Vec<Profile>,
    /// Which bundle of new built-in profiles has been added to this file
    /// (1 = the 0.4 scenes). Lets an update add them exactly once.
    #[serde(default)]
    pub scene_pack: u32,
}

impl Default for Settings {
    fn default() -> Self {
        let profiles = crate::presets::starter_profiles();
        Self {
            active: profiles[0].name.clone(),
            pause_fullscreen: true,
            pause_maximized: true,
            pause_battery: false,
            profiles,
            scene_pack: SCENE_PACK,
        }
    }
}

impl Settings {
    pub fn dir() -> PathBuf {
        // Override for demos and testing (e.g. README screenshots with sample profiles).
        if let Some(d) = std::env::var_os("PHOSPHOR_SETTINGS_DIR") {
            return PathBuf::from(d);
        }
        let base = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        base.join("Phosphor")
    }

    pub fn path() -> PathBuf {
        Self::dir().join("settings.toml")
    }

    pub fn log_path() -> PathBuf {
        Self::dir().join("engine.log")
    }

    pub fn modified() -> Option<SystemTime> {
        fs::metadata(Self::path()).and_then(|m| m.modified()).ok()
    }

    /// Loads settings; creates the file with starter profiles if missing.
    pub fn load() -> Settings {
        let path = Self::path();
        let mut s = match fs::read_to_string(&path) {
            Ok(text) => match toml::from_str::<Settings>(&text) {
                Ok(s) => s,
                Err(e) => {
                    // Keep the broken file for the user, start fresh.
                    let _ = fs::copy(&path, path.with_extension("toml.broken"));
                    crate::win::log(&format!("settings.toml could not be read ({e}); using defaults"));
                    Settings::default()
                }
            },
            Err(_) => {
                let s = Settings::default();
                let _ = s.save();
                s
            }
        };
        if s.profiles.is_empty() {
            s.profiles = crate::presets::starter_profiles();
        }
        if s.scene_pack < SCENE_PACK {
            // An update brought new scenes: add them once, keeping the user's own.
            for p in crate::presets::scene_profiles() {
                if !s.profiles.iter().any(|q| q.name == p.name) {
                    s.profiles.push(p);
                }
            }
            s.scene_pack = SCENE_PACK;
            let _ = s.save();
        }
        if !s.profiles.iter().any(|p| p.name == s.active) {
            s.active = s.profiles[0].name.clone();
        }
        s
    }

    /// Atomic save (write temp file, then rename) so the engine never reads half a file.
    pub fn save(&self) -> std::io::Result<()> {
        fs::create_dir_all(Self::dir())?;
        let text = toml::to_string_pretty(self).map_err(std::io::Error::other)?;
        let tmp = Self::path().with_extension("toml.tmp");
        fs::write(&tmp, text)?;
        fs::rename(&tmp, Self::path())
    }

    pub fn active_index(&self) -> usize {
        self.profiles.iter().position(|p| p.name == self.active).unwrap_or(0)
    }

    pub fn active_profile(&self) -> Profile {
        self.profiles.get(self.active_index()).cloned().unwrap_or_default()
    }

    /// A name not used by any profile yet, e.g. "Neon 2".
    pub fn unique_name(&self, base: &str) -> String {
        if !self.profiles.iter().any(|p| p.name == base) {
            return base.to_string();
        }
        (2..)
            .map(|i| format!("{base} {i}"))
            .find(|n| !self.profiles.iter().any(|p| &p.name == n))
            .unwrap()
    }
}
