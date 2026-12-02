use std::fs::File;
use std::io::BufReader;
use std::path::Path;

use image::codecs::gif::GifDecoder;
use image::{AnimationDecoder, DynamicImage};

use super::{Img, Source};

/// Images bigger than this are shrunk on load; the grid never needs more.
const MAX_SIDE: u32 = 1600;
/// GIF frames are kept small so long GIFs don't eat memory.
const GIF_MAX_SIDE: u32 = 480;
const GIF_MAX_FRAMES: usize = 1500;

fn to_img(img: DynamicImage, max_side: u32) -> Img {
    let img = if img.width() > max_side || img.height() > max_side {
        img.thumbnail(max_side, max_side)
    } else {
        img
    };
    let rgb = img.to_rgb8();
    Img {
        w: rgb.width() as usize,
        h: rgb.height() as usize,
        rgb: rgb.into_raw(),
    }
}

// ---------------------------------------------------------------- still image

pub struct StillImage {
    img: Img,
    shown: bool,
    desc: String,
}

pub fn open_image(path: &Path) -> Result<Box<dyn Source>, String> {
    let dynimg = image::open(path).map_err(|e| format!("Could not open image: {e}"))?;
    let desc = format!("Picture {}×{}", dynimg.width(), dynimg.height());
    Ok(Box::new(StillImage {
        img: to_img(dynimg, MAX_SIDE),
        shown: false,
        desc,
    }))
}

impl Source for StillImage {
    fn advance(&mut self, _t: f64) -> Result<bool, String> {
        Ok(!std::mem::replace(&mut self.shown, true))
    }
    fn image(&self) -> &Img {
        &self.img
    }
    fn next_due(&self) -> Option<f64> {
        None
    }
    fn animated(&self) -> bool {
        false
    }
    fn describe(&self) -> String {
        self.desc.clone()
    }
}

// ---------------------------------------------------------------- animated GIF

pub struct Gif {
    frames: Vec<Img>,
    /// End time of each frame within one loop, in seconds.
    ends: Vec<f64>,
    total: f64,
    current: usize,
    started: bool,
    desc: String,
}

pub fn open_gif(path: &Path) -> Result<Box<dyn Source>, String> {
    let file = File::open(path).map_err(|e| format!("Could not open GIF: {e}"))?;
    let decoder = GifDecoder::new(BufReader::new(file)).map_err(|e| format!("Could not read GIF: {e}"))?;

    let mut frames = Vec::new();
    let mut ends = Vec::new();
    let mut total = 0.0;
    let (mut w, mut h) = (0, 0);
    for frame in decoder.into_frames().take(GIF_MAX_FRAMES) {
        let frame = frame.map_err(|e| format!("Broken GIF frame: {e}"))?;
        let (num, den) = frame.delay().numer_denom_ms();
        let mut secs = num as f64 / den.max(1) as f64 / 1000.0;
        if secs < 0.02 {
            secs = 0.1; // browsers treat 0 / tiny delays as 100 ms
        }
        let buf = frame.into_buffer();
        w = buf.width();
        h = buf.height();
        frames.push(to_img(DynamicImage::ImageRgba8(buf), GIF_MAX_SIDE));
        total += secs;
        ends.push(total);
    }
    if frames.is_empty() {
        return Err("GIF has no frames".into());
    }
    let desc = format!("GIF {w}×{h} · {} frames", frames.len());
    Ok(Box::new(Gif {
        frames,
        ends,
        total,
        current: 0,
        started: false,
        desc,
    }))
}

impl Gif {
    fn frame_at(&self, t: f64) -> usize {
        let local = t.rem_euclid(self.total);
        self.ends
            .partition_point(|&end| end <= local)
            .min(self.frames.len() - 1)
    }
}

impl Source for Gif {
    fn advance(&mut self, t: f64) -> Result<bool, String> {
        let idx = self.frame_at(t);
        let changed = !self.started || idx != self.current;
        self.started = true;
        self.current = idx;
        Ok(changed)
    }
    fn image(&self) -> &Img {
        &self.frames[self.current]
    }
    fn next_due(&self) -> Option<f64> {
        None // the player re-checks at its fps cap; GIF timing is coarse anyway
    }
    fn animated(&self) -> bool {
        self.frames.len() > 1
    }
    fn describe(&self) -> String {
        self.desc.clone()
    }
}
