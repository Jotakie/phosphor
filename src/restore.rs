//! Putting the user's normal wallpaper back when the engine stops.
//!
//! Re-applying "the current wallpaper path" is not enough: that path often
//! points to a file that was deleted after it was set (Windows keeps showing
//! its own cached copy). So at engine start we copy Windows' cache
//! (`TranscodedWallpaper`) and fall back to that copy when needed.
//! A marker file tells us whether the engine exited without cleaning up
//! (crash or Task Manager), so the watchdog or the settings app can fix it.

use std::ffi::c_void;
use std::path::{Path, PathBuf};

use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::Shell::{DesktopWallpaper, IDesktopWallpaper, DSD_FORWARD, DSS_ENABLED, DSS_SLIDESHOW};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    SystemParametersInfoW, SPIF_SENDCHANGE, SPIF_UPDATEINIFILE, SPI_GETDESKWALLPAPER, SPI_SETDESKWALLPAPER,
};

use crate::settings::Settings;
use crate::win::{log, wide};

fn backup_path() -> PathBuf {
    Settings::dir().join("previous-wallpaper.jpg")
}

fn flag_path() -> PathBuf {
    Settings::dir().join("engine.running")
}

fn transcoded_path() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join("Microsoft\\Windows\\Themes\\TranscodedWallpaper"))
}

/// Path Windows says the wallpaper is ("" for a solid color).
fn current_path() -> String {
    let mut buf = [0u16; 1024];
    unsafe {
        SystemParametersInfoW(
            SPI_GETDESKWALLPAPER,
            buf.len() as u32,
            buf.as_mut_ptr() as *mut c_void,
            0,
        )
    };
    let len = buf.iter().position(|&c| c == 0).unwrap_or(0);
    String::from_utf16_lossy(&buf[..len])
}

fn set_wallpaper(path: &str, persist: bool) -> bool {
    let mut w = wide(path);
    let flags = if persist {
        SPIF_UPDATEINIFILE | SPIF_SENDCHANGE
    } else {
        SPIF_SENDCHANGE
    };
    unsafe { SystemParametersInfoW(SPI_SETDESKWALLPAPER, 0, w.as_mut_ptr() as *mut c_void, flags) != 0 }
}

/// Call when the engine starts: remember the wallpaper and mark the engine as running.
pub fn on_engine_start() {
    let _ = std::fs::create_dir_all(Settings::dir());
    if let Some(t) = transcoded_path().filter(|t| t.is_file()) {
        if let Err(e) = std::fs::copy(&t, backup_path()) {
            log(&format!("could not back up the current wallpaper: {e}"));
        }
    }
    let _ = std::fs::write(flag_path(), std::process::id().to_string());
}

/// Call when the engine stops on purpose, after restoring.
pub fn on_engine_stop() {
    let _ = std::fs::remove_file(flag_path());
}

/// True if the engine was running and didn't shut down cleanly.
pub fn unclean_exit() -> bool {
    flag_path().exists()
}

fn slideshow_active() -> Option<IDesktopWallpaper> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let dw: IDesktopWallpaper = CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL).ok()?;
        let st = dw.GetStatus().ok()?;
        (st.0 & DSS_ENABLED.0 != 0 && st.0 & DSS_SLIDESHOW.0 != 0).then_some(dw)
    }
}

/// Makes Windows redraw the user's own wallpaper over whatever we drew.
pub fn restore_wallpaper() {
    // Slideshow: advancing it repaints without breaking the slideshow settings.
    if let Some(dw) = slideshow_active() {
        if unsafe { dw.AdvanceSlideshow(windows::core::PCWSTR::null(), DSD_FORWARD) }.is_ok() {
            log("restored wallpaper (slideshow)");
            on_engine_stop();
            return;
        }
    }

    let current = current_path();
    let ok = if current.is_empty() {
        // Solid color background.
        set_wallpaper("", false)
    } else if Path::new(&current).is_file() {
        set_wallpaper(&current, false)
    } else if backup_path().is_file() {
        // The original file is gone; use the copy we took at startup.
        log(&format!("wallpaper file is missing ({current}); using the saved copy"));
        set_wallpaper(&backup_path().to_string_lossy(), true)
    } else {
        set_wallpaper(&current, false)
    };
    log(if ok {
        "restored wallpaper"
    } else {
        "could not restore the wallpaper"
    });
    on_engine_stop();
}
