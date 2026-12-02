//! Dev tool: plays a source through the full pipeline without touching the
//! desktop, reports speed, and saves the last frame as a PNG.
//!
//! cargo run --release --example probe -- <source> [look] [seconds] [out.png]

use std::time::{Duration, Instant};

use phosphor::player::Player;
use phosphor::presets;
use phosphor::settings::Profile;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let source = args.get(1).cloned().unwrap_or_else(|| "builtin:plasma".into());
    let look = args.get(2).cloned().unwrap_or_else(|| "Terminal".into());
    let secs: f64 = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(3.0);
    let out = args.get(4).cloned().unwrap_or_else(|| "probe.png".into());

    let mut p = Profile {
        source: source.clone(),
        ..Profile::default()
    };
    if let Some(l) = presets::look(&look) {
        (l.apply)(&mut p);
    }
    if let Ok(cs) = std::env::var("CHARSET") {
        p.charset = cs;
    }
    if let Some(g) = std::env::var("GLOW").ok().and_then(|v| v.parse().ok()) {
        p.glow = g;
    }
    if let Some(fs) = std::env::var("FONTSIZE").ok().and_then(|v| v.parse().ok()) {
        p.font_size = fs;
    }
    let (w, h) = (1920, 1080);
    let t0 = Instant::now();
    let gpu_like = std::env::var("NOCOMPOSE").is_ok();
    let cap: u32 = std::env::var("FPSCAP").ok().and_then(|v| v.parse().ok()).unwrap_or(24);
    let mut player = match Player::new(&p, w, h, cap) {
        Ok(pl) => pl,
        Err(e) => {
            eprintln!("ERROR opening source: {e}");
            std::process::exit(1);
        }
    };
    if gpu_like {
        player.set_cpu_compose(false);
    }
    println!("opened in {:?}: {}", t0.elapsed(), player.describe());

    let cpu0 = cpu_time();
    let cyc0 = cycles();
    let start = Instant::now();
    let (mut frames, mut busy) = (0u32, Duration::ZERO);
    while start.elapsed().as_secs_f64() < secs {
        let t = Instant::now();
        match player.tick() {
            Ok(true) => {
                frames += 1;
                busy += t.elapsed();
            }
            Ok(false) => {}
            Err(e) => {
                eprintln!("ERROR during playback: {e}");
                std::process::exit(1);
            }
        }
        if let Some(wait) = player.next_wake() {
            std::thread::sleep(wait.min(Duration::from_millis(100)));
        } else if frames > 0 {
            break; // static source: one frame is all there is
        }
    }
    let el = start.elapsed().as_secs_f64();
    let cpu = cpu_time() - cpu0;
    let cyc = (cycles() - cyc0) as f64;
    println!("cycles: {:.2}% of one 3.4 GHz core", cyc / (3.4e9 * el) * 100.0);
    println!("process CPU time: {:.1}% of one core", cpu / el * 100.0);
    println!(
        "{frames} frames in {el:.1}s = {:.1} fps, avg {:.2} ms/frame, busy {:.1}% of one core",
        frames as f64 / el,
        busy.as_secs_f64() * 1000.0 / frames.max(1) as f64,
        busy.as_secs_f64() / el * 100.0
    );

    let s = player.stats;
    let n = s.3.max(1) as f64;
    println!(
        "per frame: advance {:.2} ms, pipeline {:.2} ms, compose {:.2} ms",
        s.0.as_secs_f64() * 1000.0 / n,
        s.1.as_secs_f64() * 1000.0 / n,
        s.2.as_secs_f64() * 1000.0 / n
    );

    if gpu_like {
        return;
    }
    let buf = &player.canvas.buf;
    let mut rgb = Vec::with_capacity(w * h * 3);
    for px in buf {
        rgb.extend_from_slice(&[(px >> 16) as u8, (px >> 8) as u8, *px as u8]);
    }
    image::RgbImage::from_raw(w as u32, h as u32, rgb)
        .unwrap()
        .save(&out)
        .unwrap();
    println!("saved {out}");
}

/// User + kernel CPU seconds used by this process so far.
fn cpu_time() -> f64 {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
    let z = || FILETIME {
        dwLowDateTime: 0,
        dwHighDateTime: 0,
    };
    let (mut a, mut b, mut k, mut u) = (z(), z(), z(), z());
    unsafe { GetProcessTimes(GetCurrentProcess(), &mut a, &mut b, &mut k, &mut u) };
    let f = |t: FILETIME| ((t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64) as f64 / 1e7;
    f(k) + f(u)
}

/// CPU cycles used by this process so far (precise, unlike tick-based times).
fn cycles() -> u64 {
    #[link(name = "kernel32")]
    extern "system" {
        fn QueryProcessCycleTime(h: *mut core::ffi::c_void, c: *mut u64) -> i32;
        fn GetCurrentProcess() -> *mut core::ffi::c_void;
    }
    let mut c = 0u64;
    unsafe { QueryProcessCycleTime(GetCurrentProcess(), &mut c) };
    c
}
