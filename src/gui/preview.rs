//! Live preview: a background thread runs the same Player as the engine and
//! hands finished frames to the UI.

use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use eframe::egui::{Color32, ColorImage, Context};

use phosphor::player::Player;
use phosphor::settings::Profile;

#[derive(Default)]
pub struct Shared {
    pub frame: Option<ColorImage>,
    pub info: String,
    pub error: Option<String>,
}

enum Cmd {
    Profile(Profile),
    Visible(bool),
    Pointer(Option<(f32, f32)>),
    Quit,
}

pub struct Preview {
    tx: mpsc::Sender<Cmd>,
    pub shared: Arc<Mutex<Shared>>,
    handle: Option<JoinHandle<()>>,
}

/// Preview frames per second cap (the desktop can go higher).
const PREVIEW_FPS: u32 = 20;

impl Preview {
    pub fn start(ctx: Context, w: usize, h: usize, profile: Profile) -> Preview {
        let (tx, rx) = mpsc::channel();
        let shared = Arc::new(Mutex::new(Shared::default()));
        let sh = shared.clone();
        let handle = std::thread::Builder::new()
            .name("preview".into())
            .spawn(move || worker(rx, sh, ctx, w, h, profile))
            .ok();
        Preview { tx, shared, handle }
    }

    pub fn set_profile(&self, p: &Profile) {
        let _ = self.tx.send(Cmd::Profile(p.clone()));
    }

    pub fn set_pointer(&self, p: Option<(f32, f32)>) {
        let _ = self.tx.send(Cmd::Pointer(p));
    }

    pub fn set_visible(&self, v: bool) {
        let _ = self.tx.send(Cmd::Visible(v));
    }
}

impl Drop for Preview {
    fn drop(&mut self) {
        let _ = self.tx.send(Cmd::Quit);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn worker(rx: mpsc::Receiver<Cmd>, shared: Arc<Mutex<Shared>>, ctx: Context, w: usize, h: usize, first: Profile) {
    let mut player: Option<Player> = None;
    let mut want = Some(first);
    let mut visible = true;
    let mut pointer = None;
    loop {
        // Wait for the next frame or the next command, whichever comes first.
        let wait = match (&player, visible) {
            (Some(p), true) => p.next_wake(),
            _ => None,
        };
        let first_cmd = match wait {
            Some(d) => match rx.recv_timeout(d.max(Duration::from_millis(1))) {
                Ok(c) => Some(c),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            },
            None => match rx.recv_timeout(Duration::from_millis(250)) {
                Ok(c) => Some(c),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            },
        };
        // Drain everything queued; only the newest profile matters.
        for cmd in first_cmd.into_iter().chain(rx.try_iter()) {
            match cmd {
                Cmd::Profile(p) => want = Some(p),
                Cmd::Visible(v) => {
                    if v && !visible {
                        if let Some(p) = player.as_mut() {
                            p.resume();
                        }
                    }
                    visible = v;
                }
                Cmd::Pointer(p) => pointer = p,
                Cmd::Quit => return,
            }
        }

        if let Some(p) = want.take() {
            let result = match player.as_mut() {
                Some(pl) => pl.set_profile(&p),
                None => Player::new(&p, w, h, PREVIEW_FPS).map(|pl| {
                    player = Some(pl);
                }),
            };
            let mut s = shared.lock().unwrap();
            match result {
                Ok(()) => {
                    s.error = None;
                    s.info = player.as_ref().map(|p| p.describe()).unwrap_or_default();
                }
                Err(e) => s.error = Some(e),
            }
            drop(s);
            ctx.request_repaint();
        }

        if !visible {
            continue;
        }
        if let Some(pl) = player.as_mut() {
            pl.set_pointer(pointer);
            match pl.tick() {
                Ok(true) => {
                    let pixels: Vec<Color32> = pl
                        .canvas
                        .buf
                        .iter()
                        .map(|&px| Color32::from_rgb((px >> 16) as u8, (px >> 8) as u8, px as u8))
                        .collect();
                    let img = ColorImage::new([pl.canvas.w, pl.canvas.h], pixels);
                    shared.lock().unwrap().frame = Some(img);
                    ctx.request_repaint();
                }
                Ok(false) => {}
                Err(e) => {
                    shared.lock().unwrap().error = Some(e);
                    player = None;
                    ctx.request_repaint();
                }
            }
        }
    }
}
