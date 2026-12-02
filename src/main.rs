//! Phosphor settings app. The wallpaper itself runs in
//! `phosphor-engine.exe`, so closing this window keeps it going.
#![windows_subsystem = "windows"]

mod gui;

use eframe::egui;

const TITLE: &str = "Phosphor";

fn main() -> eframe::Result {
    // `--screenshot out.png [tab]`: render offscreen and save the window (README images).
    let args: Vec<String> = std::env::args().collect();
    let shot = (args.get(1).map(String::as_str) == Some("--screenshot")).then(|| gui::Shot {
        path: args.get(2).cloned().unwrap_or_else(|| "screenshot.png".into()).into(),
        tab: args.get(3).cloned().unwrap_or_default(),
    });

    // Only one settings window: bring the existing one to the front.
    if shot.is_none() {
        unsafe {
            use windows_sys::Win32::UI::WindowsAndMessaging::{
                FindWindowW, SetForegroundWindow, ShowWindow, SW_RESTORE,
            };
            let title = phosphor::win::wide(TITLE);
            let existing = FindWindowW(std::ptr::null(), title.as_ptr());
            if !existing.is_null() {
                ShowWindow(existing, SW_RESTORE);
                SetForegroundWindow(existing);
                return Ok(());
            }
        }
    }

    let size = 64;
    let icon = egui::IconData {
        rgba: phosphor::win::icon_rgba(size),
        width: size as u32,
        height: size as u32,
    };
    let mut viewport = egui::ViewportBuilder::default()
        .with_title(TITLE)
        .with_inner_size([1320.0, 820.0])
        .with_min_inner_size([1060.0, 660.0])
        .with_icon(icon);
    if shot.is_some() {
        // Off-screen and never focused, so it doesn't get in the way.
        viewport = viewport
            .with_position([-6000.0, -6000.0])
            .with_active(false)
            .with_taskbar(false);
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        TITLE,
        options,
        Box::new(move |cc| Ok(Box::new(gui::App::new(cc, shot)))),
    )
}
