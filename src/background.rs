//! Running in the background: closing hides the window and frees the open file, and the pipe or the tray bring it
//! back from their own threads at once (eframe repaints a hidden window at most every 100 ms).
//! The window is shown and hidden through eframe (`ViewportCommand::Visible`), so winit's idea of it stays right;
//! only the way back starts with a direct `ShowWindow`, which the next frame then tells eframe about (`reveal`).
use super::*;
use std::sync::atomic::{AtomicIsize, Ordering::Relaxed};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAK, DwmSetWindowAttribute};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

/// The app window, once made.
static WINDOW: AtomicIsize = AtomicIsize::new(0);

pub(crate) fn window() -> Option<HWND> {
    let h = WINDOW.load(Relaxed);
    (h != 0).then_some(HWND(h as *mut _))
}

/// The exe's own icon (resource 1, see build.rs) at `size` pixels.
pub fn icon(size: i32) -> Option<HICON> {
    let exe = unsafe { GetModuleHandleW(None) }.ok()?;
    let icon = unsafe { LoadImageW(Some(exe.into()), windows::core::PCWSTR(1 as _), IMAGE_ICON, size, size, LR_DEFAULTCOLOR) };
    icon.ok().map(|h| HICON(h.0))
}

/// Remembers the window and gives it the exe's icon (eframe's own is turned off in `main`). No window in tests.
pub fn attach(cc: &eframe::CreationContext) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let Ok(RawWindowHandle::Win32(h)) = cc.window_handle().map(|h| h.as_raw()) else { return };
    WINDOW.store(h.hwnd.get(), Relaxed);
    let hwnd = HWND(h.hwnd.get() as *mut _);
    if bench::on() {
        // An owned window never gets a taskbar button, however often it is shown again (winit's skip-taskbar
        // only lasts until the next show).
        if let Ok(owner) = unsafe { CreateWindowExW(Default::default(), windows::core::w!("STATIC"), windows::core::PCWSTR::null(), WS_POPUP, 0, 0, 0, 0, None, None, None, None) } {
            unsafe { SetWindowLongPtrW(hwnd, GWLP_HWNDPARENT, owner.0 as isize) };
        }
    }
    for (kind, metric) in [(ICON_BIG, SM_CXICON), (ICON_SMALL, SM_CXSMICON)] {
        if let Some(icon) = icon(unsafe { GetSystemMetrics(metric) }) {
            unsafe { SendMessageW(hwnd, WM_SETICON, Some(WPARAM(kind as usize)), Some(LPARAM(icon.0 as isize))) };
        }
    }
}

/// A cloaked window is "shown" but never drawn: `--background` starts this way, so eframe's first show is not seen.
pub fn cloak(on: bool) {
    if let Some(h) = window() {
        let v = windows::core::BOOL::from(on);
        let _ = unsafe { DwmSetWindowAttribute(h, DWMWA_CLOAK, (&raw const v).cast(), size_of_val(&v) as u32) };
    }
}

/// Brings the window back from hidden or minimized and to the front, from any thread. Nothing before it exists.
pub fn show() {
    let Some(h) = window() else { return };
    cloak(false);
    unsafe {
        // The bench's off-screen window must never take the user's focus.
        let cmd = if IsIconic(h).as_bool() { SW_RESTORE } else if bench::on() { SW_SHOWNOACTIVATE } else { SW_SHOW };
        let _ = ShowWindow(h, cmd);
        if !bench::on() {
            // Allowed: the starting process passed its right on (`instance::send`), the tray got it from the click.
            let _ = SetForegroundWindow(h);
        }
    }
}

impl App {
    /// Hides the window instead of closing it. The file, its undo history, the neighbors and the video player go,
    /// and with no repaint requested the hidden window costs no CPU.
    pub(super) fn hide(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.close_video(frame.gl().map(|gl| gl.as_ref()));
        self.unshow();
        self.cache.clear();
        self.files.clear();
        (self.want, self.pending, self.listed, self.recent, self.defaults) = (None, None, None, None, None);
        (self.panel, self.page, self.settled) = (false, false, false);
        self.status.clear();
        // Neighbors not decoded yet are not wanted any more.
        self.loader.ask(Vec::new());
        if fullscreen(ctx) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
        self.hidden = true;
        self.trim_later(ctx);
        // A hidden process may end with the session, without `on_exit`.
        if !bench::on() {
            let _ = self.settings.save();
        }
    }

    /// The window is back (`show` ran): tells eframe, which still thinks it hidden, and brings it forward.
    pub(super) fn reveal(&mut self, ctx: &egui::Context) {
        if std::mem::take(&mut self.hidden) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            self.trim = None;
        }
        // Come to the front, so a question about unsaved edits shows over this window.
        if ctx.input(|i| i.viewport().minimized == Some(true)) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        }
        if !bench::on() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
    }

    /// Asks for `trim` once the textures are deleted (after the next frame).
    pub(super) fn trim_later(&mut self, ctx: &egui::Context) {
        self.trim = Some(Instant::now() + Duration::from_millis(500));
        let ctx = ctx.clone();
        // Not `request_repaint_after`: eframe drops that timer for a window it has just hidden (measured).
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(600));
            ctx.request_repaint();
        });
    }

    /// Once, after hiding, the process's memory goes back to Windows; what is used again returns from the standby
    /// list. Runs from `logic`, as a hidden window gets no `ui`.
    pub(super) fn trim(&mut self) {
        if self.hidden && self.trim.is_some_and(|t| Instant::now() >= t) {
            self.trim = None;
            bench::stamp(&format!("trim: working set {:.1} MB before", bench::working_set_mb()));
            let _ = unsafe { windows::Win32::System::ProcessStatus::EmptyWorkingSet(windows::Win32::System::Threading::GetCurrentProcess()) };
            bench::stamp(&format!("trim: working set {:.1} MB after", bench::working_set_mb()));
        }
    }

    /// The tray icon exists exactly when this window runs in the background with the icon turned on.
    pub(super) fn sync_tray(&mut self, ctx: &egui::Context) {
        let want = self.owner && self.settings.keep_running && self.settings.tray_icon;
        if want != self.tray.is_some() {
            self.tray = if want { tray::start(ctx) } else { None };
        }
    }
}
