//! The wallpaper engine: draws behind the desktop icons, lives in the tray,
//! hot-reloads settings and pauses itself when you can't see the desktop.
#![windows_subsystem = "windows"]

use std::cell::RefCell;
use std::ffi::c_void;
use std::mem::zeroed;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime};

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use phosphor::gpu::GpuRenderer;
use phosphor::player::Player;
use phosphor::restore;
use phosphor::settings::{Monitor, Settings};
use phosphor::win::{self, log, wide, ENGINE_CLASS, WM_ENGINE_RELOAD, WM_ENGINE_TOGGLE_PAUSE};

const SURFACE_CLASS: &str = "PhosphorSurface";
const WM_TRAY: u32 = WM_APP + 10;
const ID_OPEN: usize = 1;
const ID_PAUSE: usize = 2;
const ID_QUIT: usize = 3;
const ID_PROFILE: usize = 100;

static SURFACE_LOST: AtomicBool = AtomicBool::new(false);
static DISPLAY_CHANGED: AtomicBool = AtomicBool::new(false);
static PRESENT_NEEDED: AtomicBool = AtomicBool::new(false);
static RELOAD: AtomicBool = AtomicBool::new(false);

enum Cmd {
    OpenSettings,
    TogglePause,
    Quit,
    Profile(String),
}

#[derive(Default)]
struct TrayState {
    profiles: Vec<String>,
    active: String,
    paused: bool,
    cmd: Option<Cmd>,
    taskbar_created: u32,
    icon: HICON,
}

thread_local! {
    static TRAY: RefCell<TrayState> = RefCell::new(TrayState::default());
}

// ======================================================================= tray

fn make_icon() -> HICON {
    let size = 32usize;
    let rgba = win::icon_rgba(size);
    unsafe {
        let mut bmi: BITMAPINFO = zeroed();
        bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = size as i32;
        bmi.bmiHeader.biHeight = -(size as i32);
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB;
        let mut bits: *mut c_void = null_mut();
        let dc = GetDC(null_mut());
        let color = CreateDIBSection(dc, &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        ReleaseDC(null_mut(), dc);
        if !bits.is_null() {
            let out = std::slice::from_raw_parts_mut(bits as *mut u8, size * size * 4);
            for (o, i) in out.chunks_exact_mut(4).zip(rgba.chunks_exact(4)) {
                o.copy_from_slice(&[i[2], i[1], i[0], i[3]]);
            }
        }
        let mask = CreateBitmap(size as i32, size as i32, 1, 1, null());
        let info = ICONINFO {
            fIcon: TRUE,
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask,
            hbmColor: color,
        };
        let icon = CreateIconIndirect(&info);
        DeleteObject(mask);
        DeleteObject(color);
        icon
    }
}

fn copy_wide(dst: &mut [u16], s: &str) {
    let w: Vec<u16> = s.encode_utf16().take(dst.len() - 1).collect();
    dst[..w.len()].copy_from_slice(&w);
    dst[w.len()] = 0;
}

fn tray_data(hwnd: HWND) -> NOTIFYICONDATAW {
    let mut nid: NOTIFYICONDATAW = unsafe { zeroed() };
    nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = 1;
    nid
}

fn tray_add(hwnd: HWND) {
    let mut nid = tray_data(hwnd);
    nid.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    nid.uCallbackMessage = WM_TRAY;
    nid.hIcon = TRAY.with(|t| t.borrow().icon);
    copy_wide(&mut nid.szTip, "Phosphor");
    unsafe { Shell_NotifyIconW(NIM_ADD, &nid) };
}

fn tray_tip(hwnd: HWND, tip: &str) {
    let mut nid = tray_data(hwnd);
    nid.uFlags = NIF_TIP;
    copy_wide(&mut nid.szTip, tip);
    unsafe { Shell_NotifyIconW(NIM_MODIFY, &nid) };
}

fn tray_balloon(hwnd: HWND, title: &str, text: &str) {
    let mut nid = tray_data(hwnd);
    nid.uFlags = NIF_INFO;
    nid.dwInfoFlags = NIIF_WARNING;
    copy_wide(&mut nid.szInfoTitle, title);
    copy_wide(&mut nid.szInfo, text);
    unsafe { Shell_NotifyIconW(NIM_MODIFY, &nid) };
}

fn tray_remove(hwnd: HWND) {
    let nid = tray_data(hwnd);
    unsafe { Shell_NotifyIconW(NIM_DELETE, &nid) };
}

fn show_menu(hwnd: HWND) {
    unsafe {
        let menu = CreatePopupMenu();
        let sub = CreatePopupMenu();
        let (profiles, active, paused) = TRAY.with(|t| {
            let t = t.borrow();
            (t.profiles.clone(), t.active.clone(), t.paused)
        });
        for (i, name) in profiles.iter().enumerate() {
            let flags = if *name == active {
                MF_STRING | MF_CHECKED
            } else {
                MF_STRING
            };
            AppendMenuW(sub, flags, ID_PROFILE + i, wide(name).as_ptr());
        }
        AppendMenuW(menu, MF_STRING, ID_OPEN, wide("Open settings…").as_ptr());
        AppendMenuW(
            menu,
            MF_STRING,
            ID_PAUSE,
            wide(if paused { "Resume" } else { "Pause" }).as_ptr(),
        );
        AppendMenuW(menu, MF_POPUP, sub as usize, wide("Profile").as_ptr());
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
        AppendMenuW(menu, MF_STRING, ID_QUIT, wide("Quit").as_ptr());
        SetMenuDefaultItem(menu, ID_OPEN as u32, 0);

        let mut pt = POINT { x: 0, y: 0 };
        GetCursorPos(&mut pt);
        SetForegroundWindow(hwnd);
        TrackPopupMenu(menu, TPM_RIGHTBUTTON | TPM_BOTTOMALIGN, pt.x, pt.y, 0, hwnd, null());
        PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(menu);
    }
}

fn set_cmd(cmd: Cmd) {
    TRAY.with(|t| t.borrow_mut().cmd = Some(cmd));
}

unsafe extern "system" fn control_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let taskbar_created = TRAY.with(|t| t.borrow().taskbar_created);
    match msg {
        WM_CLOSE => {
            PostQuitMessage(0);
            0
        }
        WM_ENGINE_TOGGLE_PAUSE => {
            set_cmd(Cmd::TogglePause);
            0
        }
        WM_ENGINE_RELOAD => {
            RELOAD.store(true, Ordering::Relaxed);
            0
        }
        WM_ENDSESSION => {
            // Logging off / shutting down: Windows shows the normal wallpaper at
            // next sign-in anyway, so just tell the watchdog this exit is expected.
            if wp != 0 {
                restore::on_engine_stop();
            }
            0
        }
        WM_DISPLAYCHANGE => {
            DISPLAY_CHANGED.store(true, Ordering::Relaxed);
            0
        }
        WM_TRAY => {
            match (lp & 0xffff) as u32 {
                WM_LBUTTONDBLCLK | WM_LBUTTONUP => set_cmd(Cmd::OpenSettings),
                WM_RBUTTONUP | WM_CONTEXTMENU => show_menu(hwnd),
                _ => {}
            }
            0
        }
        WM_COMMAND => {
            let id = wp & 0xffff;
            match id {
                ID_OPEN => set_cmd(Cmd::OpenSettings),
                ID_PAUSE => set_cmd(Cmd::TogglePause),
                ID_QUIT => set_cmd(Cmd::Quit),
                _ if id >= ID_PROFILE => {
                    let name = TRAY.with(|t| t.borrow().profiles.get(id - ID_PROFILE).cloned());
                    if let Some(name) = name {
                        set_cmd(Cmd::Profile(name));
                    }
                }
                _ => {}
            }
            0
        }
        _ if msg == taskbar_created && msg != 0 => {
            // Explorer restarted: tray icon and wallpaper layer are gone.
            tray_add(hwnd);
            SURFACE_LOST.store(true, Ordering::Relaxed);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

fn create_control_window() -> HWND {
    unsafe {
        let hinst = GetModuleHandleW(null());
        let class = wide(ENGINE_CLASS);
        let mut wc: WNDCLASSW = zeroed();
        wc.lpfnWndProc = Some(control_proc);
        wc.hInstance = hinst;
        wc.lpszClassName = class.as_ptr();
        RegisterClassW(&wc);
        let title = wide("running|starting");
        CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class.as_ptr(),
            title.as_ptr(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            hinst,
            null(),
        )
    }
}

// ======================================================================= wallpaper surface

unsafe extern "system" fn surface_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = zeroed();
            BeginPaint(hwnd, &mut ps);
            EndPaint(hwnd, &ps);
            PRESENT_NEEDED.store(true, Ordering::Relaxed);
            0
        }
        WM_ERASEBKGND => 1,
        WM_DESTROY => {
            SURFACE_LOST.store(true, Ordering::Relaxed);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

unsafe extern "system" fn find_workerw(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let defview = wide("SHELLDLL_DefView");
    if !FindWindowExW(hwnd, null_mut(), defview.as_ptr(), null()).is_null() {
        let out = lparam as *mut HWND;
        *out = FindWindowExW(null_mut(), hwnd, wide("WorkerW").as_ptr(), null());
    }
    TRUE
}

/// The window between the wallpaper and the desktop icons.
fn wallpaper_host() -> Option<HWND> {
    unsafe {
        let progman = FindWindowW(wide("Progman").as_ptr(), null());
        if progman.is_null() {
            return None;
        }
        let mut res = 0usize;
        SendMessageTimeoutW(progman, 0x052C, 0xD, 0x1, SMTO_NORMAL, 1000, &mut res);
        SendMessageTimeoutW(progman, 0x052C, 0, 0, SMTO_NORMAL, 1000, &mut res);
        let mut workerw: HWND = null_mut();
        EnumWindows(Some(find_workerw), &mut workerw as *mut HWND as LPARAM);
        if !workerw.is_null() {
            return Some(workerw);
        }
        // Newer Windows 11 builds keep the WorkerW inside Progman.
        let child = FindWindowExW(progman, null_mut(), wide("WorkerW").as_ptr(), null());
        Some(if child.is_null() { progman } else { child })
    }
}

struct Surface {
    hwnd: HWND,
    w: usize,
    h: usize,
    monitor: Monitor,
    /// Top-left corner of the surface in screen coordinates (for the cursor).
    origin: (i32, i32),
}

impl Surface {
    fn create(monitor: Monitor) -> Option<Surface> {
        let host = wallpaper_host()?;
        let (vx, vy, vw, vh) = win::virtual_rect();
        let (x, y, w, h) = match monitor {
            Monitor::Primary => {
                let (pw, ph) = win::primary_size();
                (-vx, -vy, pw as i32, ph as i32)
            }
            Monitor::All => (0, 0, vw, vh),
        };
        unsafe {
            let hinst = GetModuleHandleW(null());
            let class = wide(SURFACE_CLASS);
            let mut wc: WNDCLASSW = zeroed();
            wc.lpfnWndProc = Some(surface_proc);
            wc.hInstance = hinst;
            wc.lpszClassName = class.as_ptr();
            RegisterClassW(&wc); // fails harmlessly when already registered
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                class.as_ptr(),
                wide("Phosphor Surface").as_ptr(),
                WS_POPUP,
                x,
                y,
                w,
                h,
                null_mut(),
                null_mut(),
                hinst,
                null(),
            );
            if hwnd.is_null() {
                return None;
            }
            SetParent(hwnd, host);
            SetWindowLongPtrW(hwnd, GWL_STYLE, (WS_CHILD | WS_VISIBLE) as isize);
            SetWindowPos(
                hwnd,
                null_mut(),
                x,
                y,
                w,
                h,
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            SURFACE_LOST.store(false, Ordering::Relaxed);
            Some(Surface {
                hwnd,
                w: w as usize,
                h: h as usize,
                monitor,
                // The primary monitor's top-left is the screen origin.
                origin: match monitor {
                    Monitor::Primary => (0, 0),
                    Monitor::All => (vx, vy),
                },
            })
        }
    }

    /// Cursor position over this surface, 0..1 across it (outside that range
    /// when the cursor is on another monitor).
    fn cursor(&self) -> Option<(f32, f32)> {
        let mut pt = POINT { x: 0, y: 0 };
        if unsafe { GetCursorPos(&mut pt) } == 0 {
            return None;
        }
        Some((
            (pt.x - self.origin.0) as f32 / self.w.max(1) as f32,
            (pt.y - self.origin.1) as f32 / self.h.max(1) as f32,
        ))
    }

    fn present(&self, buf: &[u32]) {
        unsafe {
            let mut bmi: BITMAPINFO = zeroed();
            bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bmi.bmiHeader.biWidth = self.w as i32;
            bmi.bmiHeader.biHeight = -(self.h as i32);
            bmi.bmiHeader.biPlanes = 1;
            bmi.bmiHeader.biBitCount = 32;
            bmi.bmiHeader.biCompression = BI_RGB;
            let dc = GetDC(self.hwnd);
            SetDIBitsToDevice(
                dc,
                0,
                0,
                self.w as u32,
                self.h as u32,
                0,
                0,
                0,
                self.h as u32,
                buf.as_ptr() as *const c_void,
                &bmi,
                DIB_RGB_COLORS,
            );
            ReleaseDC(self.hwnd, dc);
        }
    }

    fn destroy(self) {
        unsafe { DestroyWindow(self.hwnd) };
        SURFACE_LOST.store(false, Ordering::Relaxed);
    }
}

// ======================================================================= auto pause

fn class_name(hwnd: HWND) -> String {
    let mut buf = [0u16; 128];
    let n = unsafe { GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

/// A real, on-screen app window (not hidden, minimized, cloaked or part of the shell).
unsafe fn is_real_window(hwnd: HWND) -> bool {
    if hwnd.is_null() || IsIconic(hwnd) != 0 || IsWindowVisible(hwnd) == 0 {
        return false;
    }
    // Invisible ("cloaked") windows: other virtual desktops, suspended store apps.
    let mut cloaked = 0u32;
    DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED as u32, &mut cloaked as *mut u32 as *mut c_void, 4);
    if cloaked != 0 {
        return false;
    }
    let class = class_name(hwnd);
    !matches!(
        class.as_str(),
        "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
    )
}

/// Monitor rect if `hwnd` covers its whole monitor.
unsafe fn covers_monitor(hwnd: HWND) -> Option<HMONITOR> {
    let mut r: RECT = zeroed();
    GetWindowRect(hwnd, &mut r);
    let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL);
    let mut mi: MONITORINFO = zeroed();
    mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
    if mon.is_null() || GetMonitorInfoW(mon, &mut mi) == 0 {
        return None;
    }
    let m = mi.rcMonitor;
    (r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom).then_some(mon)
}

unsafe extern "system" fn collect_covered(hwnd: HWND, lp: LPARAM) -> BOOL {
    let covered = &mut *(lp as *mut Vec<HMONITOR>);
    if is_real_window(hwnd) {
        let mon = if IsZoomed(hwnd) != 0 {
            Some(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL)).filter(|m| !m.is_null())
        } else {
            covers_monitor(hwnd)
        };
        if let Some(m) = mon {
            if !covered.contains(&m) {
                covered.push(m);
            }
        }
    }
    TRUE
}

/// Why the wallpaper should pause right now, if it should.
fn auto_pause_reason(s: &Settings, monitor: Monitor) -> Option<&'static str> {
    unsafe {
        if s.pause_battery {
            let mut ps: SYSTEM_POWER_STATUS = zeroed();
            if GetSystemPowerStatus(&mut ps) != 0 && ps.ACLineStatus == 0 {
                return Some("on battery");
            }
        }
        if s.pause_fullscreen {
            let fg = GetForegroundWindow();
            if is_real_window(fg) && covers_monitor(fg).is_some() {
                return Some("fullscreen app");
            }
        }
        if s.pause_maximized {
            // Any maximized or fullscreen window hides the desktop of its monitor,
            // whatever its place in the window stack.
            let mut covered: Vec<HMONITOR> = Vec::new();
            EnumWindows(Some(collect_covered), &mut covered as *mut Vec<HMONITOR> as LPARAM);
            let hidden = match monitor {
                Monitor::Primary => {
                    let primary = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
                    covered.contains(&primary)
                }
                Monitor::All => covered.len() as i32 >= GetSystemMetrics(SM_CMONITORS),
            };
            if hidden {
                return Some("desktop hidden by a maximized window");
            }
        }
        None
    }
}

// ======================================================================= main

fn open_settings_app() {
    let exe = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("phosphor.exe")));
    if let Some(exe) = exe {
        if let Err(e) = std::process::Command::new(&exe).spawn() {
            log(&format!("could not open settings app: {e}"));
        }
    }
}

fn set_title(hwnd: HWND, title: &str) {
    unsafe { SetWindowTextW(hwnd, wide(title).as_ptr()) };
}

/// Watchdog mode: wait (using no CPU) for the engine to exit. If it didn't
/// clean up (crash, Task Manager), put the normal wallpaper back.
fn watchdog(pid: u32) {
    unsafe {
        let h = OpenProcess(PROCESS_SYNCHRONIZE, FALSE, pid);
        if h.is_null() {
            return;
        }
        WaitForSingleObject(h, INFINITE);
        CloseHandle(h);
    }
    std::thread::sleep(Duration::from_millis(300));
    if restore::unclean_exit() {
        log("engine exited unexpectedly; restoring the wallpaper");
        restore::restore_wallpaper();
    }
}

fn spawn_watchdog() {
    use std::os::windows::process::CommandExt;
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::process::Command::new(exe)
            .args(["--watch", &std::process::id().to_string()])
            .creation_flags(0x0800_0000 | 0x0000_0040) // no window, idle priority
            .spawn();
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("--watch") => {
            if let Some(pid) = args.get(2).and_then(|s| s.parse().ok()) {
                watchdog(pid);
            }
            return;
        }
        Some("--restore") => {
            restore::restore_wallpaper();
            return;
        }
        _ => {}
    }
    unsafe {
        let mutex = CreateMutexW(null(), TRUE, wide("Local\\PhosphorEngine").as_ptr());
        if mutex.is_null() || GetLastError() == ERROR_ALREADY_EXISTS {
            return; // already running
        }
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        SetPriorityClass(GetCurrentProcess(), BELOW_NORMAL_PRIORITY_CLASS);
    }
    log("engine started");
    restore::on_engine_start();
    spawn_watchdog();

    let ctrl = create_control_window();
    TRAY.with(|t| {
        let mut t = t.borrow_mut();
        t.icon = make_icon();
        t.taskbar_created = unsafe { RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()) };
    });
    tray_add(ctrl);

    let timer =
        unsafe { CreateWaitableTimerExW(null(), null(), CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS) };

    let mut settings = Settings::load();
    let mut mtime: Option<SystemTime> = Settings::modified();
    let mut surface: Option<Surface> = None;
    let mut gpu: Option<GpuRenderer> = None;
    let mut player: Option<Player> = None;
    // Profile that failed to load; don't retry until settings change.
    let mut failed: Option<phosphor::settings::Profile> = None;
    let mut paused_user = false;
    let mut paused_auto: Option<&'static str> = None;
    let mut was_paused = false;
    let mut last_settings_check = Instant::now();
    let mut last_pause_check = Instant::now() - Duration::from_secs(10);
    let mut surface_retry = Instant::now();
    let mut title = String::new();
    let mut last_status = Instant::now() - Duration::from_secs(5);
    let mut was_paused_status = false;

    'main: loop {
        // ---- messages
        unsafe {
            let mut msg: MSG = zeroed();
            while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                if msg.message == WM_QUIT {
                    break 'main;
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }

        // ---- commands (tray menu / settings app)
        let mut reload = RELOAD.swap(false, Ordering::Relaxed);
        if let Some(cmd) = TRAY.with(|t| t.borrow_mut().cmd.take()) {
            match cmd {
                Cmd::OpenSettings => open_settings_app(),
                Cmd::TogglePause => paused_user = !paused_user,
                Cmd::Quit => break 'main,
                Cmd::Profile(name) => {
                    settings.active = name;
                    let _ = settings.save();
                    reload = true;
                }
            }
        }

        // ---- settings hot reload
        if reload || last_settings_check.elapsed() > Duration::from_millis(400) {
            last_settings_check = Instant::now();
            let m = Settings::modified();
            if reload || m != mtime {
                mtime = m;
                settings = Settings::load();
                failed = None;
                if let Some(p) = player.as_mut() {
                    let prof = settings.active_profile();
                    let before = p.describe();
                    if let Err(e) = p.set_profile(&prof) {
                        log(&format!("profile '{}': {e}", prof.name));
                        tray_balloon(ctrl, "Phosphor", &e);
                        failed = Some(prof);
                    } else if p.describe() != before {
                        log(&format!("showing '{}': {}", prof.name, p.describe()));
                    }
                }
            }
        }

        // ---- wallpaper surface (re)creation
        let profile = settings.active_profile();
        let need_surface = surface.as_ref().map_or(true, |s| s.monitor != profile.monitor)
            || SURFACE_LOST.load(Ordering::Relaxed)
            || DISPLAY_CHANGED.swap(false, Ordering::Relaxed);
        if need_surface && surface_retry <= Instant::now() {
            gpu = None;
            if let Some(s) = surface.take() {
                s.destroy();
            }
            player = None;
            surface = Surface::create(profile.monitor);
            match &surface {
                None => {
                    log("desktop window not found; retrying");
                    surface_retry = Instant::now() + Duration::from_secs(2);
                }
                Some(s) => match GpuRenderer::new(s.hwnd, s.w, s.h) {
                    Ok(g) => {
                        log(&format!(
                            "GPU renderer ({})",
                            if g.flip_model { "flip model" } else { "blt model" }
                        ));
                        gpu = Some(g);
                    }
                    Err(e) => log(&format!("GPU renderer unavailable, drawing on the CPU: {e}")),
                },
            }
        }

        // ---- player
        if let (Some(s), None) = (&surface, &player) {
            if failed.as_ref() != Some(&profile) {
                match Player::new(&profile, s.w, s.h, 60) {
                    Ok(mut p) => {
                        p.set_cpu_compose(gpu.is_none());
                        log(&format!("showing '{}': {}", profile.name, p.describe()));
                        player = Some(p);
                    }
                    Err(e) => {
                        log(&format!("profile '{}': {e}", profile.name));
                        tray_balloon(ctrl, "Phosphor", &e);
                        failed = Some(profile.clone());
                    }
                }
            }
        }

        // ---- auto pause
        if last_pause_check.elapsed() > Duration::from_secs(1) {
            last_pause_check = Instant::now();
            paused_auto = auto_pause_reason(&settings, profile.monitor);
        }
        let paused = paused_user || paused_auto.is_some();
        if was_paused && !paused {
            if let Some(p) = player.as_mut() {
                p.resume();
            }
        }
        was_paused = paused;

        // ---- render
        if let (Some(s), Some(p)) = (&surface, player.as_mut()) {
            let mut drew = false;
            if !paused {
                if p.wants_pointer() {
                    p.set_pointer(s.cursor());
                }
                match p.tick() {
                    Ok(d) => drew = d,
                    Err(e) => {
                        log(&format!("playback stopped: {e}"));
                        tray_balloon(ctrl, "Phosphor", &e);
                        failed = Some(profile.clone());
                        player = None;
                        continue;
                    }
                }
            }
            let repaint = PRESENT_NEEDED.swap(false, Ordering::Relaxed);
            if drew || repaint {
                match gpu.as_mut() {
                    Some(g) => {
                        let r = if drew { g.render(p) } else { g.redraw() };
                        if let Err(e) = r {
                            // Device lost (driver update, GPU reset): continue on the CPU.
                            log(&format!("GPU renderer failed, switching to CPU: {e}"));
                            gpu = None;
                            p.set_cpu_compose(true);
                        }
                    }
                    None if !p.canvas.buf.is_empty() => s.present(&p.canvas.buf),
                    None => {}
                }
            }
        }

        // ---- status for the settings app and the tray tooltip (about once a second)
        let status_due = last_status.elapsed() > Duration::from_secs(1) || paused != was_paused_status;
        if status_due {
            last_status = Instant::now();
            was_paused_status = paused;
            TRAY.with(|t| {
                let mut t = t.borrow_mut();
                t.profiles = settings.profiles.iter().map(|p| p.name.clone()).collect();
                t.active = settings.active.clone();
                t.paused = paused_user;
            });
            let info = match (&player, &failed) {
                (Some(p), _) => format!("{} — {}", settings.active, p.describe()),
                (None, Some(_)) => format!("{} — could not open source (see log)", settings.active),
                (None, None) => "starting…".into(),
            };
            let new_title = match (paused_user, paused_auto) {
                (true, _) => format!("paused|{info}"),
                (false, Some(why)) => format!("paused|auto-paused ({why}) · {info}"),
                _ => format!("running|{info}"),
            };
            if new_title != title {
                set_title(ctrl, &new_title);
                let tip = format!(
                    "Phosphor — {}{}",
                    settings.active,
                    if paused { " (paused)" } else { "" }
                );
                tray_tip(ctrl, &tip);
                title = new_title;
            }
        }

        // ---- sleep until the next frame or the next message
        let wait = match (&player, paused) {
            (Some(p), false) => p
                .next_wake()
                .unwrap_or(Duration::from_millis(500))
                .min(Duration::from_millis(500)),
            _ => Duration::from_millis(500),
        };
        if !wait.is_zero() {
            unsafe {
                let due = -((wait.as_nanos() / 100) as i64).max(1);
                SetWaitableTimer(timer, &due, 0, None, null(), FALSE);
                MsgWaitForMultipleObjects(1, &timer, FALSE, 1000, QS_ALLINPUT);
            }
        }
    }

    tray_remove(ctrl);
    drop(player);
    drop(gpu);
    if let Some(s) = surface.take() {
        s.destroy();
    }
    restore::restore_wallpaper();
    log("engine stopped");
}
