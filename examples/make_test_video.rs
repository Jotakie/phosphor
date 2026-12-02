//! Dev tool: writes a synthetic H.264 MP4 (moving shapes) using Windows' own
//! encoder, for testing video playback without any real footage.
//!
//! cargo run --example make_test_video -- out.mp4

use windows::core::HSTRING;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

const W: u32 = 1280;
const H: u32 = 720;
const FPS: u32 = 30;
const SECONDS: u32 = 6;

fn main() -> windows::core::Result<()> {
    let out = std::env::args().nth(1).unwrap_or_else(|| "test_video.mp4".into());
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        MFStartup(MF_VERSION, MFSTARTUP_FULL)?;

        let writer = MFCreateSinkWriterFromURL(&HSTRING::from(out.as_str()), None, None)?;
        let set_common = |mt: &IMFMediaType| -> windows::core::Result<()> {
            mt.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            mt.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
            mt.SetUINT64(&MF_MT_FRAME_SIZE, ((W as u64) << 32) | H as u64)?;
            mt.SetUINT64(&MF_MT_FRAME_RATE, ((FPS as u64) << 32) | 1)?;
            mt.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, (1u64 << 32) | 1)
        };
        let enc = MFCreateMediaType()?;
        set_common(&enc)?;
        enc.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264)?;
        enc.SetUINT32(&MF_MT_AVG_BITRATE, 4_000_000)?;
        let stream = writer.AddStream(&enc)?;

        let input = MFCreateMediaType()?;
        set_common(&input)?;
        input.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
        writer.SetInputMediaType(stream, &input, None)?;
        writer.BeginWriting()?;

        let frame_len = W * H * 4;
        let dur = 10_000_000i64 / FPS as i64;
        for f in 0..FPS * SECONDS {
            let t = f as f32 / FPS as f32;
            let buf = MFCreateMemoryBuffer(frame_len)?;
            let mut ptr = std::ptr::null_mut();
            buf.Lock(&mut ptr, None, None)?;
            let px = std::slice::from_raw_parts_mut(ptr as *mut u32, (W * H) as usize);
            let (cx, cy) = (
                W as f32 * (0.5 + 0.35 * (t * 1.3).sin()),
                H as f32 * (0.5 + 0.3 * (t * 0.9).cos()),
            );
            for y in 0..H {
                // RGB32 input is bottom-up: flip so the picture is upright.
                let row = (H - 1 - y) as usize * W as usize;
                for x in 0..W {
                    let (dx, dy) = (x as f32 - cx, y as f32 - cy);
                    let d = (dx * dx + dy * dy).sqrt();
                    let ring = ((d * 0.05 - t * 4.0).sin() * 0.5 + 0.5) * (1.0 - (d / 700.0).min(1.0));
                    let bar = if ((x as f32 + t * 200.0) as u32 / 80) % 2 == 0 && y > H * 3 / 4 {
                        1.0
                    } else {
                        0.0
                    };
                    let v = (ring + bar * 0.7).min(1.0);
                    let r = (v * 255.0) as u32;
                    let g = (v * (x as f32 / W as f32) * 255.0) as u32;
                    let b = ((1.0 - v) * (y as f32 / H as f32) * 180.0) as u32;
                    px[row + x as usize] = (r << 16) | (g << 8) | b;
                }
            }
            buf.Unlock()?;
            buf.SetCurrentLength(frame_len)?;
            let sample = MFCreateSample()?;
            sample.AddBuffer(&buf)?;
            sample.SetSampleTime(f as i64 * dur)?;
            sample.SetSampleDuration(dur)?;
            writer.WriteSample(stream, &sample)?;
        }
        writer.Finalize()?;
    }
    println!("wrote {out}");
    Ok(())
}
