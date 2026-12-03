//! Media sources: still images, animated GIFs, videos and built-in generators.
//! Every source hands out a small RGB image; the pipeline samples it per cell.

mod generators;
pub mod scenes;
mod still;
mod video;

use std::path::Path;

/// A plain RGB image (3 bytes per pixel, top-down).
#[derive(Clone, Default)]
pub struct Img {
    pub w: usize,
    pub h: usize,
    pub rgb: Vec<u8>,
}

impl Img {
    pub fn new(w: usize, h: usize) -> Self {
        Img {
            w,
            h,
            rgb: vec![0; w * h * 3],
        }
    }
}

pub trait Source {
    /// Move to playback time `t` (seconds). Returns true when the image changed.
    fn advance(&mut self, t: f64) -> Result<bool, String>;
    /// Called right before `image()` when a frame is about to be drawn
    /// (lets video skip converting frames that are never shown).
    fn prepare(&mut self) -> Result<(), String> {
        Ok(())
    }
    fn image(&self) -> &Img;
    /// Playback time of the next new frame, if the source knows it.
    fn next_due(&self) -> Option<f64>;
    /// True when the source changes over time.
    fn animated(&self) -> bool;
    /// Short human-readable description, e.g. "Video 640x360 · GPU decode".
    fn describe(&self) -> String;
    /// Cursor position over the wallpaper, 0..1 across the screen (it can be
    /// outside that range when the cursor is on another monitor). None = the
    /// scene isn't following the mouse and should move on its own.
    fn set_pointer(&mut self, _p: Option<(f32, f32)>) {}
    /// True when the scene reacts to the cursor.
    fn uses_pointer(&self) -> bool {
        false
    }
}

pub const IMAGE_EXT: &[&str] = &["png", "jpg", "jpeg", "bmp", "webp", "gif"];
pub const VIDEO_EXT: &[&str] = &[
    "mp4", "m4v", "mov", "mkv", "avi", "wmv", "webm", "3gp", "mpg", "mpeg", "ts",
];

/// Opens a source. `aspect` is the target screen's width / height
/// (used by generators so they fill the screen without stretching).
/// `detail` = number of character columns; videos are decoded about that wide.
pub fn open(source: &str, aspect: f32, detail: usize) -> Result<Box<dyn Source>, String> {
    if let Some(name) = source.strip_prefix("builtin:") {
        let (kind, arg) = match name.split_once(':') {
            Some((k, a)) => (k, Some(a)),
            None => (name, None),
        };
        if let Some(scene) = scenes::open(kind, arg, aspect, detail) {
            return scene;
        }
        return generators::open(kind, aspect);
    }
    let path = Path::new(source.trim().trim_matches('"'));
    if source.trim().is_empty() {
        return Err("No source selected. Pick a picture, a video or a built-in effect.".into());
    }
    if !path.exists() {
        return Err(format!("File not found: {}", path.display()));
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if ext == "gif" {
        return still::open_gif(path);
    }
    if IMAGE_EXT.contains(&ext.as_str()) {
        return still::open_image(path);
    }
    // Anything else: let Media Foundation try (it knows more formats than our list).
    video::open(path, detail)
}
