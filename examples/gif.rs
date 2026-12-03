//! Dev tool: render a source + look into an optimized, looping GIF.
//! One shared palette for the whole clip, and each frame stores only the
//! rectangle that changed (unchanged pixels are transparent).
//!
//! cargo run --release --example gif -- <source> <look> <out.gif> [key=value ...]
//!   keys: w h font secs fps colors warmup glow charset speed rain mouse fit cursor
//!   mouse=path moves a pretend cursor around (for the interactive scenes);
//!   mouse=0.2,0.3 parks it at a spot (0..1 across the frame).
//!   cursor=1 draws an arrow where the pretend cursor is (2 = double size).

use std::borrow::Cow;
use std::fs::File;
use std::io::BufWriter;

use phosphor::player::Player;
use phosphor::presets;
use phosphor::settings::Profile;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 4 {
        eprintln!("usage: gif <source> <look> <out.gif> [w=800 h=450 font=10 secs=4 fps=15 colors=128 warmup=2]");
        std::process::exit(2);
    }
    let (source, look, out) = (&args[1], &args[2], &args[3]);
    let opt = |key: &str| -> Option<String> {
        args[4..]
            .iter()
            .find_map(|a| a.strip_prefix(&format!("{key}=")).map(str::to_string))
    };
    let num = |key: &str, default: f64| opt(key).and_then(|v| v.parse().ok()).unwrap_or(default);

    let (w, h) = (num("w", 800.0) as usize, num("h", 450.0) as usize);
    let fps = num("fps", 15.0);
    let frames = (num("secs", 4.0) * fps).round() as usize;
    let colors = (num("colors", 128.0) as usize).clamp(8, 255);

    let mut p = Profile {
        source: source.clone(),
        ..Profile::default()
    };
    if let Some(l) = presets::look(look) {
        (l.apply)(&mut p);
    } else {
        eprintln!("unknown look `{look}`");
        std::process::exit(2);
    }
    p.font_size = num("font", 10.0) as u32;
    if let Some(g) = opt("glow") {
        p.glow = g.parse().unwrap_or(p.glow);
    }
    if let Some(r) = opt("rain") {
        p.rain = r.parse().unwrap_or(p.rain);
    }
    if let Some(c) = opt("charset") {
        p.charset = c;
    }
    p.speed = num("speed", 1.0) as f32;
    match opt("fit").as_deref() {
        Some("stretch") => p.fit = phosphor::settings::Fit::Stretch,
        Some("contain") => p.fit = phosphor::settings::Fit::Contain,
        _ => {}
    }
    if let Some(c) = opt("contrast") {
        p.contrast = c.parse().unwrap_or(p.contrast);
    }
    if let Some(b) = opt("brightness") {
        p.brightness = b.parse().unwrap_or(p.brightness);
    }

    let mut player = Player::new(&p, w, h, 60).unwrap_or_else(|e| {
        eprintln!("error: {e}");
        std::process::exit(1);
    });
    let dt = 1.0 / fps;
    let mouse = opt("mouse");
    let cursor = num("cursor", 0.0) as usize;
    let warmup = num("warmup", 2.0);
    let mut clock = 0.0f64;
    // The path starts when recording starts, so a clip of 7.7 s loops cleanly.
    let pointer_at = |clock: f64| -> Option<(f32, f32)> {
        match mouse.as_deref() {
            None => None,
            Some("path") => Some(mouse_path((clock - warmup).max(0.0) as f32)),
            Some(xy) => xy
                .split_once(',')
                .and_then(|(x, y)| Some((x.parse().ok()?, y.parse().ok()?))),
        }
    };
    for _ in 0..(warmup * fps) as usize {
        player.set_pointer(pointer_at(clock));
        player.step(dt).unwrap();
        clock += dt;
    }
    let mut clip: Vec<Vec<u32>> = Vec::with_capacity(frames);
    for _ in 0..frames {
        let at = pointer_at(clock);
        player.set_pointer(at);
        player.step(dt).unwrap();
        clock += dt;
        let mut frame = player.canvas.buf.clone();
        if let (Some((x, y)), true) = (at, cursor > 0) {
            draw_cursor(&mut frame, w, h, x * w as f32, y * h as f32, cursor);
        }
        clip.push(frame);
    }

    // A .png output just saves the last frame as a still.
    if out.to_ascii_lowercase().ends_with(".png") {
        let last = clip.last().expect("at least one frame");
        let rgb: Vec<u8> = last
            .iter()
            .flat_map(|&px| [(px >> 16) as u8, (px >> 8) as u8, px as u8])
            .collect();
        image::RgbImage::from_raw(w as u32, h as u32, rgb)
            .unwrap()
            .save(out)
            .expect("save png");
        println!("{out}: {w}×{h} still");
        return;
    }

    // ---- one palette for the whole clip (NeuQuant on a sample of pixels)
    let mut sample = Vec::new();
    for f in clip.iter().step_by(3) {
        for &px in f.iter().step_by(5) {
            sample.extend_from_slice(&[(px >> 16) as u8, (px >> 8) as u8, px as u8, 255]);
        }
    }
    let nq = color_quant::NeuQuant::new(10, colors, &sample);
    let mut palette = nq.color_map_rgb();
    let transparent = colors as u8; // extra entry after the real colors
    palette.extend_from_slice(&[0, 0, 0]);

    // 18-bit color -> palette index cache (lookups are the slow part).
    let mut cache = vec![u16::MAX; 1 << 18];
    let mut index_of = |px: u32| -> u8 {
        let key = (((px >> 18) & 0x3f) << 12 | ((px >> 10) & 0x3f) << 6 | ((px >> 2) & 0x3f)) as usize;
        if cache[key] == u16::MAX {
            cache[key] = nq.index_of(&[(px >> 16) as u8, (px >> 8) as u8, px as u8, 255]) as u16;
        }
        cache[key] as u8
    };
    let indexed: Vec<Vec<u8>> = clip
        .iter()
        .map(|f| f.iter().map(|&px| index_of(px)).collect())
        .collect();

    // ---- encode: first frame full, then only the changed rectangle
    let file = BufWriter::new(File::create(out).expect("create gif"));
    let mut enc = gif::Encoder::new(file, w as u16, h as u16, &palette).expect("gif encoder");
    enc.set_repeat(gif::Repeat::Infinite).unwrap();
    let delay = (100.0 / fps).round() as u16;
    for k in 0..indexed.len() {
        let cur = &indexed[k];
        let frame = if k == 0 {
            gif::Frame {
                width: w as u16,
                height: h as u16,
                buffer: Cow::Borrowed(cur.as_slice()),
                delay,
                dispose: gif::DisposalMethod::Keep,
                ..Default::default()
            }
        } else {
            let prev = &indexed[k - 1];
            let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
            for y in 0..h {
                for x in 0..w {
                    if cur[y * w + x] != prev[y * w + x] {
                        x0 = x0.min(x);
                        x1 = x1.max(x);
                        y0 = y0.min(y);
                        y1 = y1.max(y);
                    }
                }
            }
            if x0 > x1 {
                (x0, y0, x1, y1) = (0, 0, 0, 0); // nothing changed: 1×1 transparent frame
            }
            let (fw, fh) = (x1 - x0 + 1, y1 - y0 + 1);
            let mut buf = Vec::with_capacity(fw * fh);
            for y in y0..=y1 {
                for x in x0..=x1 {
                    let i = y * w + x;
                    buf.push(if cur[i] == prev[i] { transparent } else { cur[i] });
                }
            }
            gif::Frame {
                left: x0 as u16,
                top: y0 as u16,
                width: fw as u16,
                height: fh as u16,
                buffer: Cow::Owned(buf),
                transparent: Some(transparent),
                delay,
                dispose: gif::DisposalMethod::Keep,
                ..Default::default()
            }
        };
        enc.write_frame(&frame).expect("write frame");
    }
    drop(enc);
    let size = std::fs::metadata(out).map(|m| m.len()).unwrap_or(0);
    println!(
        "{out}: {w}×{h}, {frames} frames @ {fps} fps, {colors} colors, {:.2} MB",
        size as f64 / 1e6
    );
}

/// The classic arrow pointer: `X` is the black outline, `.` the white fill.
const ARROW: [&str; 17] = [
    "X",
    "XX",
    "X.X",
    "X..X",
    "X...X",
    "X....X",
    "X.....X",
    "X......X",
    "X.......X",
    "X........X",
    "X.....XXXXX",
    "X..X..X",
    "X.XX..X",
    "XX  X..X",
    "X   X..X",
    "     X..X",
    "     XXX",
];

fn draw_cursor(buf: &mut [u32], w: usize, h: usize, x: f32, y: f32, scale: usize) {
    let (x, y) = (x as i64, y as i64);
    for (row, line) in ARROW.iter().enumerate() {
        for (col, ch) in line.bytes().enumerate() {
            let px = match ch {
                b'X' => 0x000000,
                b'.' => 0xffffff,
                _ => continue,
            };
            for dy in 0..scale {
                for dx in 0..scale {
                    let (cx, cy) = (x + (col * scale + dx) as i64, y + (row * scale + dy) as i64);
                    if cx >= 0 && cy >= 0 && (cx as usize) < w && (cy as usize) < h {
                        buf[cy as usize * w + cx as usize] = px;
                    }
                }
            }
        }
    }
}

/// A cursor that wanders like a person's: glides to a spot, rests, moves on.
fn mouse_path(t: f32) -> (f32, f32) {
    let spots = [
        (0.5, 0.5),
        (0.15, 0.2),
        (0.85, 0.25),
        (0.8, 0.85),
        (0.25, 0.8),
        (0.5, 0.15),
        (0.5, 0.5),
    ];
    let seg = 1.1;
    let i = (t / seg) as usize;
    let f = (t / seg).fract();
    let (a, b) = (spots[i % spots.len()], spots[(i + 1) % spots.len()]);
    let k = (f / 0.55).min(1.0);
    let k = k * k * (3.0 - 2.0 * k);
    (a.0 + (b.0 - a.0) * k, a.1 + (b.1 - a.1) * k)
}
