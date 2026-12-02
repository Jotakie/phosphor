//! Dev tool: render a source + look into an optimized, looping GIF.
//! One shared palette for the whole clip, and each frame stores only the
//! rectangle that changed (unchanged pixels are transparent).
//!
//! cargo run --release --example gif -- <source> <look> <out.gif> [key=value ...]
//!   keys: w h font secs fps colors warmup glow charset speed rain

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
    for _ in 0..(num("warmup", 2.0) * fps) as usize {
        player.step(dt).unwrap();
    }
    let mut clip: Vec<Vec<u32>> = Vec::with_capacity(frames);
    for _ in 0..frames {
        player.step(dt).unwrap();
        clip.push(player.canvas.buf.clone());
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
