//! One window: a second start hands its file to the running window over a named pipe.
//! (winit gives no way to see WM_COPYDATA without subclassing its window, so no window messages.)
use std::ffi::OsString;
use std::fs::File;
use std::io::{Read, Write};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::io::{AsRawHandle, FromRawHandle};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc;
use windows::Win32::Foundation::{ERROR_NO_DATA, ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, HANDLE};
use windows::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX};
use windows::Win32::System::Pipes::*;
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;
use windows::core::HSTRING;

/// A file and whether to open it in edit mode. An empty path only brings the window back (a start without a file).
pub type Request = (PathBuf, bool);

/// A message is a u16 kind, then the path: 0 opens it, 1 opens it for editing, 2 (no path) exits.
/// Any other kind (from a newer version, say after an update) is answered and otherwise ignored.
const QUIT: u16 = 2;
static QUIT_ASKED: AtomicBool = AtomicBool::new(false);

/// The window is closing for good: a file sent now is not confirmed, so its sender opens its own window.
static CLOSING: AtomicBool = AtomicBool::new(false);

pub fn closing() {
    CLOSING.store(true, Relaxed);
}

/// `--quit` arrived since the last call.
pub fn quit_asked() -> bool {
    QUIT_ASKED.swap(false, Relaxed)
}

/// Per session, so another signed-in user's window never gets our files. Tests and the bench have their own,
/// so they never reach the user's running rustview.
fn name() -> String {
    let mut session = 0;
    let _ = unsafe { ProcessIdToSessionId(std::process::id(), &mut session) };
    let own = if cfg!(test) { "-test" } else if crate::bench::on() { "-bench" } else { "" };
    format!(r"\\.\pipe\RustView-{session}{own}")
}

/// The pipe, if this is the first window; None when another window already has it.
pub fn listen() -> Option<File> {
    let mode = PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS;
    let pipe = unsafe { CreateNamedPipeW(&HSTRING::from(name()), PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE, mode, 1, 512, 1 << 16, 0, None) };
    // From here the File owns the handle and closes it.
    (!pipe.is_invalid()).then(|| unsafe { File::from_raw_handle(pipe.0) })
}

/// Answers on its own thread: each file sent brings the window back at once (eframe would take up to 100 ms to
/// notice while it is hidden), then arrives on the receiver and wakes the UI.
pub fn serve(pipe: File, ctx: eframe::egui::Context) -> mpsc::Receiver<Request> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let h = HANDLE(pipe.as_raw_handle());
        let mut buf = vec![0u8; 1 << 16];
        loop {
            if let Err(e) = unsafe { ConnectNamedPipe(h, None) }
                && e.code() != ERROR_PIPE_CONNECTED.to_hresult()
                && e.code() != ERROR_NO_DATA.to_hresult()
            {
                return; // the pipe is broken: later starts open their own window
            }
            if let Ok(n) = (&pipe).read(&mut buf)
                && n >= 2
            {
                let wide: Vec<u16> = buf[..n].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
                match wide[0] {
                    // No reply: the sender opens the file itself. `--quit` is still answered, so it waits for the exit.
                    0 | 1 if CLOSING.load(Relaxed) => {
                        let _ = unsafe { DisconnectNamedPipe(h) };
                        continue;
                    }
                    0 | 1 => {
                        crate::background::show();
                        if tx.send((OsString::from_wide(&wide[1..]).into(), wide[0] == 1)).is_err() {
                            return;
                        }
                    }
                    // Not shown: a hidden window exits unseen.
                    QUIT => QUIT_ASKED.store(true, Relaxed),
                    _ => {}
                }
                ctx.request_repaint();
                // The reply tells the sender its file arrived; FlushFileBuffers waits until it has read it.
                let _ = (&pipe).write_all(&[1]).and_then(|()| pipe.sync_all());
            }
            let _ = unsafe { DisconnectNamedPipe(h) };
        }
    });
    rx
}

/// Hands the file (None: only the window) to the running window. False when there is none or it did not confirm,
/// so the caller opens its own window instead.
pub fn send(path: Option<&Path>, edit: bool) -> bool {
    let Ok(path) = path.map_or(Ok(PathBuf::new()), std::path::absolute) else { return false };
    let msg: Vec<u8> = std::iter::once(edit as u16).chain(path.as_os_str().encode_wide()).flat_map(u16::to_le_bytes).collect();
    talk(&msg).is_some()
}

/// `--quit`: the running rustview exits as its tray's "Çıkış" would, asking about unsaved edits first. True once it
/// has exited (within a minute, time for that question) or when none runs. Never opens a window.
pub fn quit() -> bool {
    use windows::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject};
    let Some(pid) = talk(&QUIT.to_le_bytes()) else { return true };
    // Gone already, or nothing to wait on.
    let Ok(process) = (unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, pid) }) else { return true };
    let exited = unsafe { WaitForSingleObject(process, 60_000) } == WAIT_OBJECT_0;
    let _ = unsafe { CloseHandle(process) };
    exited
}

/// Writes `msg` to the running window's pipe: its process id once it confirmed, None when nobody listens or it did not.
fn talk(msg: &[u8]) -> Option<u32> {
    for _ in 0..40 {
        match std::fs::OpenOptions::new().read(true).write(true).open(name()) {
            Ok(mut pipe) => {
                // Only the process the user just started may bring a window to the front, so pass that on.
                let mut pid = 0;
                if unsafe { GetNamedPipeServerProcessId(HANDLE(pipe.as_raw_handle()), &mut pid) }.is_ok() {
                    let _ = unsafe { AllowSetForegroundWindow(pid) };
                }
                return (pipe.write_all(msg).is_ok() && pipe.read_exact(&mut [0]).is_ok()).then_some(pid);
            }
            // Another file is being handed over right now.
            Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY.0 as i32) => std::thread::sleep(std::time::Duration::from_millis(50)),
            Err(_) => return None,
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn second_start_hands_over_and_first_pipe_wins() {
        let file = Path::new("klasör/fotoğraf 1.jpg");
        assert!(!send(Some(file), false), "nobody listens yet");
        assert!(quit(), "nothing runs: nothing to wait for");
        let pipe = listen().expect("first window gets the pipe");
        assert!(listen().is_none(), "second window must not");
        let rx = serve(pipe, eframe::egui::Context::default());
        let wait = std::time::Duration::from_secs(2);
        for edit in [true, false] {
            assert!(send(Some(file), edit));
            assert_eq!(rx.recv_timeout(wait).unwrap(), (std::path::absolute(file).unwrap(), edit));
        }
        assert!(send(None, false));
        assert_eq!(rx.recv_timeout(wait).unwrap(), (PathBuf::new(), false), "a start without a file");
        // `--quit` asks the window that answers, and says which process to wait for; it opens nothing.
        assert_eq!(talk(&QUIT.to_le_bytes()), Some(std::process::id()));
        assert!(rx.recv_timeout(std::time::Duration::from_millis(200)).is_err());
        assert!(quit_asked() && !quit_asked());
        // A newer version's request: answered, otherwise ignored.
        assert_eq!(talk(&[7, 0, b'x', 0]), Some(std::process::id()));
        assert!(rx.recv_timeout(std::time::Duration::from_millis(200)).is_err() && !quit_asked());
        // Closing for good: files are not confirmed (their sender opens its own window), `--quit` still is.
        closing();
        assert!(!send(Some(file), false));
        assert!(rx.recv_timeout(std::time::Duration::from_millis(200)).is_err());
        assert_eq!(talk(&QUIT.to_le_bytes()), Some(std::process::id()));
        assert!(quit_asked());
        CLOSING.store(false, Relaxed);
    }
}
