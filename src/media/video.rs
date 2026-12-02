//! Video decoding with Windows Media Foundation (built into Windows; no ffmpeg).
//!
//! Lightest path first: hardware decode plus GPU scaling through a D3D11
//! device, so only a small, already-shrunk frame is copied back to the CPU.
//! If that fails, the same thing runs on the CPU.

use std::path::Path;
use std::sync::Once;

use windows::core::{Interface, HSTRING};
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::IDXGIAdapter;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::System::Variant::VT_I8;

use super::{Img, Source};

/// Frames are scaled on the GPU so the long side is about the number of
/// character columns (at least this much, at most DECODE_MAX_SIDE).
const DECODE_MIN_SIDE: u32 = 384;
const DECODE_MAX_SIDE: u32 = 640;
const STREAM: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;

static MF_INIT: Once = Once::new();

fn init_mf() {
    unsafe {
        // Each thread needs COM; ignore "already initialized" results.
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        MF_INIT.call_once(|| {
            let _ = MFStartup(MF_VERSION, MFSTARTUP_FULL);
        });
    }
}

pub struct Video {
    reader: IMFSourceReader,
    _device: Option<(ID3D11Device, IMFDXGIDeviceManager)>,
    w: u32,
    h: u32,
    stride: i32,
    img: Img,
    /// Newest frame to show, still on the GPU; converted only if it gets drawn.
    current: Option<IMFSample>,
    /// Next decoded frame, waiting until its time comes.
    pending: Option<(f64, IMFSample)>,
    /// Added to timestamps so time keeps increasing across loops.
    loop_offset: f64,
    last_ts: f64,
    frame_dur: f64,
    hw: bool,
    src_w: u32,
    src_h: u32,
    started: bool,
}

pub fn open(path: &Path, detail: usize) -> Result<Box<dyn Source>, String> {
    let max_side = (detail as u32).clamp(DECODE_MIN_SIDE, DECODE_MAX_SIDE);
    init_mf();
    let url = path.to_string_lossy().to_string();
    let hw_err = match Video::new(&url, true, max_side) {
        Ok(v) => return Ok(Box::new(v)),
        Err(e) => e,
    };
    match Video::new(&url, false, max_side) {
        Ok(v) => Ok(Box::new(v)),
        Err(e) => Err(format!(
            "Windows could not play this video ({e}; GPU path: {hw_err}).\n\
             MP4 (H.264) always works. HEVC/AV1/VP9 need the matching free codec \
             extension from the Microsoft Store."
        )),
    }
}

fn hr(context: &str) -> impl Fn(windows::core::Error) -> String + '_ {
    move |e| format!("{context}: {}", e.message())
}

fn frame_size(mt: &IMFMediaType) -> Result<(u32, u32), String> {
    let v = unsafe { mt.GetUINT64(&MF_MT_FRAME_SIZE) }.map_err(hr("frame size"))?;
    Ok(((v >> 32) as u32, v as u32))
}

fn create_d3d_manager() -> Result<(ID3D11Device, IMFDXGIDeviceManager), String> {
    unsafe {
        let mut device: Option<ID3D11Device> = None;
        D3D11CreateDevice(
            None::<&IDXGIAdapter>,
            D3D_DRIVER_TYPE_HARDWARE,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_VIDEO_SUPPORT | D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            None,
        )
        .map_err(hr("D3D11 device"))?;
        let device = device.ok_or("no D3D11 device")?;
        if let Ok(mt) = device.cast::<ID3D11Multithread>() {
            let _ = mt.SetMultithreadProtected(true);
        }
        let mut token = 0u32;
        let mut manager: Option<IMFDXGIDeviceManager> = None;
        MFCreateDXGIDeviceManager(&mut token, &mut manager).map_err(hr("DXGI manager"))?;
        let manager = manager.ok_or("no DXGI manager")?;
        manager.ResetDevice(&device, token).map_err(hr("ResetDevice"))?;
        Ok((device, manager))
    }
}

impl Video {
    fn new(url: &str, hw: bool, max_side: u32) -> Result<Self, String> {
        unsafe {
            let mut attrs: Option<IMFAttributes> = None;
            MFCreateAttributes(&mut attrs, 4).map_err(hr("attributes"))?;
            let attrs = attrs.ok_or("no attributes")?;
            attrs
                .SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1)
                .map_err(hr("video processing"))?;

            let device = if hw {
                let (dev, mgr) = create_d3d_manager()?;
                attrs
                    .SetUnknown(&MF_SOURCE_READER_D3D_MANAGER, &mgr)
                    .map_err(hr("D3D manager"))?;
                attrs
                    .SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)
                    .map_err(hr("hw transforms"))?;
                Some((dev, mgr))
            } else {
                None
            };

            let reader = MFCreateSourceReaderFromURL(&HSTRING::from(url), &attrs).map_err(hr("open"))?;
            reader
                .SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)
                .map_err(hr("streams"))?;
            reader.SetStreamSelection(STREAM, true).map_err(hr("no video stream"))?;

            let native = reader.GetNativeMediaType(STREAM, 0).map_err(hr("no video stream"))?;
            let (src_w, src_h) = frame_size(&native)?;
            if src_w == 0 || src_h == 0 {
                return Err("video has no size".into());
            }

            // Ask for small RGB32 frames; fall back to full size if scaling isn't offered.
            let scale = (max_side as f64 / src_w.max(src_h) as f64).min(1.0);
            let tw = (((src_w as f64 * scale) as u32) & !1).max(2);
            let th = (((src_h as f64 * scale) as u32) & !1).max(2);
            let want = |size: Option<(u32, u32)>| -> windows::core::Result<()> {
                let mt = MFCreateMediaType()?;
                mt.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
                mt.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
                if let Some((w, h)) = size {
                    mt.SetUINT64(&MF_MT_FRAME_SIZE, ((w as u64) << 32) | h as u64)?;
                }
                reader.SetCurrentMediaType(STREAM, None, &mt)
            };
            if want(Some((tw, th))).is_err() {
                want(None).map_err(hr("no RGB output"))?;
            }

            let mut v = Video {
                reader,
                _device: device,
                w: 0,
                h: 0,
                stride: 0,
                img: Img::new(1, 1),
                current: None,
                pending: None,
                loop_offset: 0.0,
                last_ts: 0.0,
                frame_dur: 1.0 / 30.0,
                hw,
                src_w,
                src_h,
                started: false,
            };
            v.refresh_format()?;
            // Decode one frame now so broken files fail here, not later.
            match v.read_raw()? {
                Some(frame) => v.pending = Some(frame),
                None => return Err("video has no frames".into()),
            }
            Ok(v)
        }
    }

    fn refresh_format(&mut self) -> Result<(), String> {
        let mt = unsafe { self.reader.GetCurrentMediaType(STREAM) }.map_err(hr("media type"))?;
        let (w, h) = frame_size(&mt)?;
        self.w = w;
        self.h = h;
        self.stride = unsafe { mt.GetUINT32(&MF_MT_DEFAULT_STRIDE) }
            .map(|s| s as i32)
            .unwrap_or(w as i32 * 4);
        Ok(())
    }

    /// Reads the next frame in file order. `None` at end of stream.
    fn read_raw(&mut self) -> Result<Option<(f64, IMFSample)>, String> {
        unsafe {
            loop {
                let mut flags = 0u32;
                let mut ts = 0i64;
                let mut sample: Option<IMFSample> = None;
                self.reader
                    .ReadSample(STREAM, 0, None, Some(&mut flags), Some(&mut ts), Some(&mut sample))
                    .map_err(hr("decode"))?;
                if flags & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32 != 0 {
                    self.refresh_format()?;
                }
                if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                    return Ok(None);
                }
                if let Some(sample) = sample {
                    return Ok(Some((ts as f64 / 10_000_000.0, sample)));
                }
                // Gaps / stream ticks carry no sample: keep reading.
            }
        }
    }

    /// BGRA (MF RGB32) buffer -> our RGB image.
    fn convert(&self, sample: &IMFSample) -> Result<Img, String> {
        let (w, h) = (self.w as usize, self.h as usize);
        let mut img = Img::new(w, h);
        unsafe {
            let buffer = sample.ConvertToContiguousBuffer().map_err(hr("buffer"))?;
            let copy_rows = |base: *const u8, pitch: isize, img: &mut Img| {
                for y in 0..h {
                    let row = std::slice::from_raw_parts(base.offset(pitch * y as isize), w * 4);
                    let out = &mut img.rgb[y * w * 3..(y + 1) * w * 3];
                    for (o, px) in out.chunks_exact_mut(3).zip(row.chunks_exact(4)) {
                        o[0] = px[2];
                        o[1] = px[1];
                        o[2] = px[0];
                    }
                }
            };
            if let Ok(b2) = buffer.cast::<IMF2DBuffer>() {
                let mut scan0 = std::ptr::null_mut();
                let mut pitch = 0i32;
                b2.Lock2D(&mut scan0, &mut pitch).map_err(hr("lock"))?;
                copy_rows(scan0, pitch as isize, &mut img);
                let _ = b2.Unlock2D();
            } else {
                let mut ptr = std::ptr::null_mut();
                let mut len = 0u32;
                buffer.Lock(&mut ptr, None, Some(&mut len)).map_err(hr("lock"))?;
                let stride = self.stride as isize;
                let needed = stride.unsigned_abs() * h;
                if (len as usize) >= needed {
                    // Negative stride = bottom-up: the top row is the last one in memory.
                    let base = if stride < 0 {
                        ptr.offset(-stride * (h as isize - 1))
                    } else {
                        ptr
                    };
                    copy_rows(base, stride, &mut img);
                }
                let _ = buffer.Unlock();
            }
        }
        Ok(img)
    }

    fn rewind(&mut self) -> Result<(), String> {
        unsafe {
            let mut pos = PROPVARIANT::default();
            (*pos.Anonymous.Anonymous).vt = VT_I8;
            (*pos.Anonymous.Anonymous).Anonymous.hVal = 0;
            self.reader
                .SetCurrentPosition(&windows::core::GUID::zeroed(), &pos)
                .map_err(hr("seek"))?;
        }
        self.loop_offset += self.last_ts + self.frame_dur;
        self.last_ts = 0.0;
        Ok(())
    }

    /// Next frame on the continuous (looping) timeline.
    fn read_next(&mut self) -> Result<(f64, IMFSample), String> {
        let mut rewound = false;
        loop {
            match self.read_raw()? {
                Some((ts, sample)) => {
                    if ts > self.last_ts {
                        self.frame_dur = (ts - self.last_ts).clamp(1.0 / 240.0, 1.0);
                    }
                    self.last_ts = ts;
                    return Ok((self.loop_offset + ts, sample));
                }
                None if !rewound => {
                    self.rewind()?;
                    rewound = true;
                }
                None => return Err("video stopped producing frames".into()),
            }
        }
    }
}

impl Source for Video {
    fn prepare(&mut self) -> Result<(), String> {
        if let Some(sample) = self.current.take() {
            self.img = self.convert(&sample)?;
        }
        Ok(())
    }
    fn advance(&mut self, t: f64) -> Result<bool, String> {
        let mut changed = false;
        if !self.started {
            // Show the first frame right away.
            self.started = true;
            if let Some((_, sample)) = self.pending.take() {
                self.current = Some(sample);
                changed = true;
            }
        }
        // Decode forward until the pending frame is in the future.
        for _ in 0..240 {
            if self.pending.is_none() {
                self.pending = Some(self.read_next()?);
            }
            let due = self.pending.as_ref().map(|p| p.0).unwrap_or(f64::MAX);
            if due > t {
                break;
            }
            self.current = Some(self.pending.take().unwrap().1);
            changed = true;
        }
        if self.pending.is_none() {
            self.pending = Some(self.read_next()?);
        }
        Ok(changed)
    }
    fn image(&self) -> &Img {
        &self.img
    }
    fn next_due(&self) -> Option<f64> {
        self.pending.as_ref().map(|p| p.0)
    }
    fn animated(&self) -> bool {
        true
    }
    fn describe(&self) -> String {
        format!(
            "Video {}×{} · decoded at {}×{} · {}",
            self.src_w,
            self.src_h,
            self.w,
            self.h,
            if self.hw { "GPU" } else { "CPU" }
        )
    }
}
