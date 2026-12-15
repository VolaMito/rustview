//! The notification-area icon of the background process: a click shows the window; its menu has Aç, Ayarlar, Çıkış.
//! Its own thread and hidden window, a plain top-level one: message-only windows miss `TaskbarCreated`, which
//! Explorer broadcasts after it restarts and the icon has to be added again.
use super::*;
use std::cell::RefCell;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Action {
    Open,
    Settings,
    Quit,
}

/// What the menu shows, in order; the ids are positions + 1, 0 being a separator.
const MENU: [(usize, &str); 4] = [(1, k("Aç")), (2, k("Ayarlar")), (0, ""), (3, k("Çıkış"))];
const ACTIONS: [Action; 3] = [Action::Open, Action::Settings, Action::Quit];
const CALLBACK: u32 = WM_APP + 1;
/// NIN_SELECT with the NINF_KEY bit: the icon chosen with the keyboard.
const NIN_KEYSELECT: u32 = NIN_SELECT | 1;

struct Shared {
    tx: mpsc::Sender<Action>,
    ctx: egui::Context,
    /// The `TaskbarCreated` message.
    restarted: u32,
}

thread_local!(static SHARED: RefCell<Option<Shared>> = const { RefCell::new(None) });

/// The icon and its clicks; dropping it removes it.
pub struct Tray(HWND, pub mpsc::Receiver<Action>);

impl Drop for Tray {
    fn drop(&mut self) {
        // Here and not on the tray thread: the process may exit before that thread runs again.
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &data(self.0));
            let _ = PostMessageW(Some(self.0), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
}

/// Adds the icon. Never in tests or the bench: nothing may appear on the user's taskbar.
pub fn start(ctx: &egui::Context) -> Option<Tray> {
    if cfg!(test) || bench::on() {
        return None;
    }
    let (tx, rx) = mpsc::channel();
    let (made, hwnd) = mpsc::channel();
    let ctx = ctx.clone();
    std::thread::spawn(move || unsafe {
        let class = w!("rustview-tray");
        let instance = GetModuleHandleW(None).ok().map(Into::into);
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: instance.unwrap_or_default(), lpszClassName: class, ..Default::default() });
        let Ok(h) = CreateWindowExW(WINDOW_EX_STYLE(0), class, w!("rustview"), WS_OVERLAPPED, 0, 0, 0, 0, None, None, instance, None) else { return };
        SHARED.set(Some(Shared { tx, ctx, restarted: RegisterWindowMessageW(w!("TaskbarCreated")) }));
        // Before adding: that talks to Explorer, and the UI thread waits for this.
        let _ = made.send(h.0 as isize);
        add(h);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    });
    hwnd.recv().ok().map(|h| Tray(HWND(h as *mut _), rx))
}

fn data(h: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: h, uID: 1, ..Default::default() }
}

unsafe fn add(h: HWND) {
    let mut d = data(h);
    d.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
    d.uCallbackMessage = CALLBACK;
    d.hIcon = background::icon(unsafe { GetSystemMetrics(SM_CXSMICON) }).unwrap_or_default();
    for (to, c) in d.szTip.iter_mut().zip("rustview".encode_utf16()) {
        *to = c;
    }
    // Version 4: keyboard selection and the context-menu key arrive too, with the click position in `wparam`.
    d.Anonymous.uVersion = NOTIFYICON_VERSION_4;
    unsafe {
        let _ = Shell_NotifyIconW(NIM_ADD, &d);
        let _ = Shell_NotifyIconW(NIM_SETVERSION, &d);
    }
}

/// The menu at the click; the chosen action.
unsafe fn menu(h: HWND, wp: WPARAM) -> Option<Action> {
    unsafe {
        let m = CreatePopupMenu().ok()?;
        // Made at each click, so it is in the language chosen since.
        for (id, text) in MENU {
            let text = windows::core::HSTRING::from(t(text));
            let _ = AppendMenuW(m, if id == 0 { MF_SEPARATOR } else { MF_STRING }, id, if id == 0 { PCWSTR::null() } else { PCWSTR(text.as_ptr()) });
        }
        let _ = SetMenuDefaultItem(m, 1, 0);
        // Without this the menu stays open when the user clicks elsewhere.
        let _ = SetForegroundWindow(h);
        let (x, y) = ((wp.0 & 0xFFFF) as i16 as i32, (wp.0 >> 16 & 0xFFFF) as i16 as i32);
        let id = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY, x, y, None, h, None).0;
        let _ = DestroyMenu(m);
        ACTIONS.get((id as usize).checked_sub(1)?).copied()
    }
}

unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let act = |a: Action| {
        SHARED.with_borrow(|s| {
            let Some(s) = s else { return };
            if a != Action::Quit {
                background::show();
            }
            let _ = s.tx.send(a);
            s.ctx.request_repaint();
        })
    };
    match msg {
        CALLBACK => match (lp.0 & 0xFFFF) as u32 {
            NIN_SELECT | NIN_KEYSELECT => act(Action::Open),
            WM_CONTEXTMENU => {
                if let Some(a) = unsafe { menu(h, wp) } {
                    act(a)
                }
            }
            _ => {}
        },
        WM_DESTROY => unsafe { PostQuitMessage(0) },
        m if SHARED.with_borrow(|s| s.as_ref().is_some_and(|s| s.restarted == m)) => unsafe { add(h) },
        _ => return unsafe { DefWindowProcW(h, msg, wp, lp) },
    }
    LRESULT(0)
}
