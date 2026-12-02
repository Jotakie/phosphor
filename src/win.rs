//! Small Win32 helpers shared by the engine and the settings app.

use std::ffi::c_void;
use std::io::Write;
use std::mem::zeroed;
use std::path::PathBuf;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::System::SystemInformation::GetLocalTime;
use windows_sys::Win32::UI::Controls::Dialogs::*;
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::settings::Settings;

/// Class name of the engine's hidden control window.
pub const ENGINE_CLASS: &str = "PhosphorEngineControl";
/// Sent to the engine to toggle pause.
pub const WM_ENGINE_TOGGLE_PAUSE: u32 = WM_APP + 1;
/// Sent to the engine to reload settings immediately.
pub const WM_ENGINE_RELOAD: u32 = WM_APP + 2;

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Appends a timestamped line to `%APPDATA%\Phosphor\engine.log`.
pub fn log(msg: &str) {
    let path = Settings::log_path();
    let _ = std::fs::create_dir_all(Settings::dir());
    // Keep the log small.
    if std::fs::metadata(&path).map(|m| m.len() > 256 * 1024).unwrap_or(false) {
        let _ = std::fs::remove_file(&path);
    }
    let t = unsafe {
        let mut st = zeroed();
        GetLocalTime(&mut st);
        st
    };
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(
            f,
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}  {msg}",
            t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond
        );
    }
}

/// Last `n` lines of the engine log.
pub fn log_tail(n: usize) -> Vec<String> {
    let text = std::fs::read_to_string(Settings::log_path()).unwrap_or_default();
    let lines: Vec<String> = text.lines().map(str::to_string).collect();
    lines[lines.len().saturating_sub(n)..].to_vec()
}

// ---------------------------------------------------------------- engine control

#[derive(Clone, Debug, PartialEq)]
pub enum EngineState {
    Stopped,
    Running(String),
    Paused(String),
}

fn engine_window() -> HWND {
    let class = wide(ENGINE_CLASS);
    unsafe { FindWindowW(class.as_ptr(), null()) }
}

/// Reads the engine's state from its control window title ("running|info").
pub fn engine_state() -> EngineState {
    let hwnd = engine_window();
    if hwnd.is_null() {
        return EngineState::Stopped;
    }
    let mut buf = [0u16; 512];
    let n = unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
    let title = String::from_utf16_lossy(&buf[..n.max(0) as usize]);
    let (state, info) = title.split_once('|').unwrap_or((&title, ""));
    match state {
        "paused" => EngineState::Paused(info.to_string()),
        _ => EngineState::Running(info.to_string()),
    }
}

pub fn engine_exe() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("phosphor-engine.exe")))
        .unwrap_or_else(|| PathBuf::from("phosphor-engine.exe"))
}

pub fn start_engine() -> Result<(), String> {
    if !engine_window().is_null() {
        return Ok(());
    }
    let exe = engine_exe();
    std::process::Command::new(&exe)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Could not start {}: {e}", exe.display()))
}

pub fn stop_engine() {
    let hwnd = engine_window();
    if !hwnd.is_null() {
        unsafe { PostMessageW(hwnd, WM_CLOSE, 0, 0) };
    }
}

pub fn send_engine(msg: u32) {
    let hwnd = engine_window();
    if !hwnd.is_null() {
        unsafe { PostMessageW(hwnd, msg, 0, 0) };
    }
}

// ---------------------------------------------------------------- screens

/// Size of the primary monitor in physical pixels (call after DPI awareness is set).
pub fn primary_size() -> (usize, usize) {
    unsafe {
        (
            GetSystemMetrics(SM_CXSCREEN).max(320) as usize,
            GetSystemMetrics(SM_CYSCREEN).max(200) as usize,
        )
    }
}

/// Bounding box of all monitors: (x, y, w, h).
pub fn virtual_rect() -> (i32, i32, i32, i32) {
    unsafe {
        (
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
            GetSystemMetrics(SM_CXVIRTUALSCREEN).max(320),
            GetSystemMetrics(SM_CYVIRTUALSCREEN).max(200),
        )
    }
}

// ---------------------------------------------------------------- dialogs & shell

/// Native "Open" dialog for pictures and videos.
pub fn pick_media_file() -> Option<String> {
    let filter: Vec<u16> =
        "Pictures & videos\0*.png;*.jpg;*.jpeg;*.bmp;*.webp;*.gif;*.mp4;*.m4v;*.mov;*.mkv;*.avi;*.wmv;*.webm\0\
Videos\0*.mp4;*.m4v;*.mov;*.mkv;*.avi;*.wmv;*.webm\0\
Pictures\0*.png;*.jpg;*.jpeg;*.bmp;*.webp;*.gif\0\
All files\0*.*\0\0"
            .encode_utf16()
            .collect();
    let mut file = vec![0u16; 2048];
    let title = wide("Choose a picture or video");
    unsafe {
        let mut ofn: OPENFILENAMEW = zeroed();
        ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
        ofn.hwndOwner = GetForegroundWindow();
        ofn.lpstrFilter = filter.as_ptr();
        ofn.lpstrFile = file.as_mut_ptr();
        ofn.nMaxFile = file.len() as u32;
        ofn.lpstrTitle = title.as_ptr();
        ofn.Flags = OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_EXPLORER | OFN_NOCHANGEDIR;
        if GetOpenFileNameW(&mut ofn) == 0 {
            return None;
        }
    }
    let len = file.iter().position(|&c| c == 0).unwrap_or(file.len());
    Some(String::from_utf16_lossy(&file[..len]))
}

pub fn open_in_explorer(path: &std::path::Path) {
    let op = wide("open");
    let p = wide(&path.to_string_lossy());
    unsafe {
        ShellExecuteW(null_mut(), op.as_ptr(), p.as_ptr(), null(), null(), SW_SHOWNORMAL);
    }
}

// ---------------------------------------------------------------- fonts

unsafe extern "system" fn font_cb(lf: *const LOGFONTW, _tm: *const TEXTMETRICW, _ty: u32, lp: LPARAM) -> i32 {
    let out = &mut *(lp as *mut Vec<String>);
    let lf = &*lf;
    if (lf.lfPitchAndFamily & 0x3) as u32 == FIXED_PITCH as u32 {
        let len = lf.lfFaceName.iter().position(|&c| c == 0).unwrap_or(32);
        let name = String::from_utf16_lossy(&lf.lfFaceName[..len]);
        if !name.starts_with('@') && !out.contains(&name) {
            out.push(name);
        }
    }
    1
}

/// Installed monospaced fonts, sorted.
pub fn monospace_fonts() -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    unsafe {
        let dc = GetDC(null_mut());
        let mut lf: LOGFONTW = zeroed();
        lf.lfCharSet = DEFAULT_CHARSET as _;
        EnumFontFamiliesExW(dc, &lf, Some(font_cb), &mut out as *mut Vec<String> as LPARAM, 0);
        ReleaseDC(null_mut(), dc);
    }
    out.sort_by_key(|s| s.to_lowercase());
    if !out.iter().any(|f| f == "Consolas") {
        out.insert(0, "Consolas".into());
    }
    out
}

// ---------------------------------------------------------------- start with Windows

const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const RUN_VALUE: &str = "Phosphor";

pub fn autostart_enabled() -> bool {
    let key = wide(RUN_KEY);
    let val = wide(RUN_VALUE);
    let mut size = 0u32;
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            val.as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            null_mut(),
            &mut size,
        ) == ERROR_SUCCESS
    }
}

pub fn set_autostart(on: bool) -> Result<(), String> {
    let key = wide(RUN_KEY);
    let val = wide(RUN_VALUE);
    let rc = unsafe {
        if on {
            let cmd = wide(&format!("\"{}\"", engine_exe().display()));
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                val.as_ptr(),
                REG_SZ,
                cmd.as_ptr() as *const c_void,
                (cmd.len() * 2) as u32,
            )
        } else {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), val.as_ptr())
        }
    };
    if rc == ERROR_SUCCESS || (!on && rc == ERROR_FILE_NOT_FOUND) {
        Ok(())
    } else {
        Err(format!("Registry error {rc}"))
    }
}

// ---------------------------------------------------------------- app icon

/// The app icon (a ">_" terminal prompt in a rounded square), as RGBA pixels.
pub fn icon_rgba(size: usize) -> Vec<u8> {
    let s = size as f32;
    let mut px = vec![0u8; size * size * 4];
    let radius = s * 0.22;
    let stroke = (s * 0.09).max(1.5);
    // distance from point p to segment a-b
    let seg = |p: (f32, f32), a: (f32, f32), b: (f32, f32)| -> f32 {
        let (vx, vy) = (b.0 - a.0, b.1 - a.1);
        let t = (((p.0 - a.0) * vx + (p.1 - a.1) * vy) / (vx * vx + vy * vy)).clamp(0.0, 1.0);
        let (dx, dy) = (p.0 - (a.0 + vx * t), p.1 - (a.1 + vy * t));
        (dx * dx + dy * dy).sqrt()
    };
    let chevron = [((0.24, 0.30), (0.46, 0.50)), ((0.46, 0.50), (0.24, 0.70))];
    let underscore = ((0.54, 0.70), (0.78, 0.70));
    for y in 0..size {
        for x in 0..size {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            // rounded-square coverage
            let qx = (fx - s / 2.0).abs() - (s / 2.0 - radius);
            let qy = (fy - s / 2.0).abs() - (s / 2.0 - radius);
            let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - radius;
            let cover = (0.5 - outside).clamp(0.0, 1.0);
            if cover <= 0.0 {
                continue;
            }
            let p = (fx / s, fy / s);
            let d = chevron
                .iter()
                .map(|(a, b)| seg(p, *a, *b))
                .fold(seg(p, underscore.0, underscore.1), f32::min)
                * s;
            let ink = (stroke / 2.0 + 0.5 - d).clamp(0.0, 1.0);
            // background gradient + neon ink
            let bg = [10.0 + fy / s * 8.0, 16.0 + fy / s * 10.0, 22.0 + fy / s * 12.0];
            let fg = [57.0, 255.0, 136.0];
            let i = (y * size + x) * 4;
            for c in 0..3 {
                px[i + c] = (bg[c] + (fg[c] - bg[c]) * ink) as u8;
            }
            px[i + 3] = (cover * 255.0) as u8;
        }
    }
    px
}
