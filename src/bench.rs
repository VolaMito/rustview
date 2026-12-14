//! `rustview.exe --bench <file> [<out.txt>] [--script | --handoff] [setting=value ...]`: opens the photo or video the
//! way a double-click does, but in a window placed off-screen, writes when each startup stage was reached ("<stage> <ms
//! since the process was created>", one per line) and exits once the file is on screen. Without `<out.txt>` the lines
//! go to stdout, which a GUI-subsystem exe only has when redirected. Never reads or writes the settings file, the
//! registry or the user's pipe, never shows a tray icon; its data folder is `<out.txt>`'s; `setting=value` lines
//! override the defaults it starts with. Videos are always muted.
//! `--script` (videos) instead runs `run`: measurements and PNG readbacks of the window next to `<out.txt>`.
//! `--handoff` (photos) starts hidden like `--background`, then `handoff` times second starts handing it `<file>`.
use super::*;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

static ON: AtomicBool = AtomicBool::new(false);
static SCRIPT: AtomicBool = AtomicBool::new(false);
/// The script pretends fullscreen: a real one would put the window on the user's screen.
static FULL: AtomicBool = AtomicBool::new(false);
static PASSES: AtomicU64 = AtomicU64::new(0);
static LOG: Mutex<String> = Mutex::new(String::new());
static OUT: OnceLock<Option<PathBuf>> = OnceLock::new();
/// The photo `--handoff` hands over.
static HANDOFF: OnceLock<PathBuf> = OnceLock::new();
/// The file on screen and since when (ms).
static SHOWN: Mutex<Option<(PathBuf, f64)>> = Mutex::new(None);
/// What the script wants on screen for a readback: "bars" (the video overlays), "volume" or "more" (their popups).
static POKE: Mutex<&str> = Mutex::new("");

/// The script wants `what` shown (see `POKE`); always false outside `--script`.
/// The script asked for something to show (the video overlays then stay).
pub fn poked() -> bool {
    script() && !wants("")
}

pub fn wants(what: &str) -> bool {
    script() && *POKE.lock().unwrap_or_else(|e| e.into_inner()) == what
}

fn poke(ctx: &egui::Context, what: &'static str) {
    *POKE.lock().unwrap_or_else(|e| e.into_inner()) = what;
    ctx.request_repaint();
}

/// Milliseconds since Windows created this process.
fn since_start() -> f64 {
    use windows::Win32::{Foundation::FILETIME, System::Threading::*};
    let [mut created, mut exited, mut kernel, mut user] = [FILETIME::default(); 4];
    let _ = unsafe { GetProcessTimes(GetCurrentProcess(), &mut created, &mut exited, &mut kernel, &mut user) };
    // FILETIME counts 100 ns steps since 1601, 11644473600 s before the Unix epoch.
    let created = ((created.dwHighDateTime as u64) << 32 | created.dwLowDateTime as u64) as f64 / 1e4 - 11_644_473_600_000.0;
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs_f64() * 1e3 - created
}

pub fn on() -> bool {
    ON.load(Relaxed)
}

fn script() -> bool {
    SCRIPT.load(Relaxed)
}

pub fn fullscreen() -> bool {
    FULL.load(Relaxed)
}

/// The folder of `<out.txt>`.
pub fn dir() -> Option<PathBuf> {
    OUT.get()?.as_ref()?.parent().map(Path::to_path_buf)
}

/// Records a stage; does nothing outside `--bench`, so the app can call it anywhere.
pub fn stamp(stage: &str) {
    if on() {
        let line = format!("{stage} {:.1}\n", since_start());
        LOG.lock().unwrap_or_else(|e| e.into_inner()).push_str(&line);
    }
}

/// Stamps `what` when it differs from the last time.
pub fn changed(what: String) {
    static LAST: Mutex<String> = Mutex::new(String::new());
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if on() && *last != what {
        stamp(&what);
        *last = what;
    }
}

/// Writes the log and ends the process at once, so nothing is saved on the way out.
fn finish(code: i32) -> ! {
    // Held until exit, so the timeout thread and the window cannot both write.
    let log = LOG.lock().unwrap_or_else(|e| e.into_inner());
    match OUT.get().cloned().flatten() {
        Some(path) => drop(std::fs::write(path, log.as_str())),
        None => print!("{log}"),
    }
    std::process::exit(code)
}

pub fn start(out: Option<PathBuf>, with_script: bool, handoff: Option<PathBuf>) {
    ON.store(true, Relaxed);
    SCRIPT.store(with_script || handoff.is_some(), Relaxed);
    let _ = OUT.set(out);
    let limit = if with_script { 240 } else if handoff.is_some() { 90 } else { 5 };
    if let Some(file) = handoff {
        let _ = HANDOFF.set(file);
    }
    stamp("main");
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(limit));
        stamp("timeout");
        finish(2)
    });
}

/// `--bench-send <file> <out.txt>`: the second start of `handoff`, the same `instance::send` as a double-click on
/// the bench's pipe. Appends to `<out.txt>` how long it took and whether OpenGL or mpv got loaded (they must not).
pub fn send(file: Option<PathBuf>, out: Option<PathBuf>) -> ! {
    use std::io::Write;
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    ON.store(true, Relaxed);
    let sent = instance::send(file.as_deref(), false);
    let loaded = |dll: &str| unsafe { GetModuleHandleW(&windows::core::HSTRING::from(dll)) }.is_ok();
    let line = format!(
        "sent {sent} at {:.1} ms; loaded: opengl32 {}, nvoglv64 {}, libmpv-2 {}\n",
        since_start(),
        loaded("opengl32.dll"),
        loaded("nvoglv64.dll"),
        loaded("libmpv-2.dll")
    );
    if let Some(out) = out {
        let _ = std::fs::OpenOptions::new().create(true).append(true).open(out).and_then(|mut f| f.write_all(line.as_bytes()));
    }
    std::process::exit(!sent as i32)
}

/// The window closed (only the script closes it): how long the way out took.
pub fn closed() {
    if on() {
        stamp("closed");
        finish(0)
    }
}

/// Called first in every frame with the file on screen, if any. eframe paints and swaps a frame before it starts
/// the next one, so a frame starting with the photo's texture made (or a video frame drawn) means it is on screen:
/// "shown", "full" once not a stand-in.
pub fn frame(ctx: &egui::Context, shown: Option<&Path>, stand_in: bool) {
    static ONCE: AtomicBool = AtomicBool::new(false);
    if !on() || ctx.current_pass_index() != 0 {
        return;
    }
    PASSES.fetch_add(1, Relaxed);
    if ctx.cumulative_frame_nr() == 1 {
        stamp("frame1");
    }
    let mut s = SHOWN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(path) = shown {
        if !ONCE.swap(true, Relaxed) {
            stamp("shown");
        }
        if s.as_ref().is_none_or(|(p, _)| p != path) {
            *s = Some((path.to_owned(), since_start()));
        }
        if !stand_in && !script() {
            stamp("full");
            finish(0)
        }
    } else {
        // So the same file shown again (`handoff`) counts again.
        *s = None;
    }
    drop(s);
    // The script measures idle CPU, so it must not keep the window busy.
    if !script() {
        ctx.request_repaint();
    }
}

/// With `--script`: the script's way to open files (as a second start would) and the script itself.
pub fn inbox(ctx: &egui::Context) -> Option<mpsc::Receiver<instance::Request>> {
    if !script() {
        return None;
    }
    let (tx, rx) = mpsc::channel();
    let ctx = ctx.clone();
    std::thread::spawn(move || run(ctx, tx));
    Some(rx)
}

// ---------------------------------------------------------------- the script (its own thread, never the GL thread)

fn cpu_ms() -> f64 {
    use windows::Win32::{Foundation::FILETIME, System::Threading::*};
    let [mut a, mut b, mut k, mut u] = [FILETIME::default(); 4];
    let _ = unsafe { GetProcessTimes(GetCurrentProcess(), &mut a, &mut b, &mut k, &mut u) };
    let t = |f: FILETIME| ((f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64) as f64 / 1e4;
    t(k) + t(u)
}

pub fn working_set_mb() -> f64 {
    use windows::Win32::System::{ProcessStatus::*, Threading::GetCurrentProcess};
    let mut c = PROCESS_MEMORY_COUNTERS::default();
    let _ = unsafe { GetProcessMemoryInfo(GetCurrentProcess(), &mut c, size_of::<PROCESS_MEMORY_COUNTERS>() as u32) };
    c.WorkingSetSize as f64 / 1048576.0
}

fn sleep(secs: f64) {
    std::thread::sleep(Duration::from_secs_f64(secs));
}

/// Waits until `path` is on screen (shown after `after`), waking the window meanwhile if `ctx`; the time it appeared.
fn wait_shown(ctx: Option<&egui::Context>, path: Option<&Path>, after: f64, secs: f64) -> Option<f64> {
    let end = since_start() + secs * 1000.0;
    while since_start() < end {
        if let Some((p, t)) = SHOWN.lock().unwrap_or_else(|e| e.into_inner()).clone()
            && t > after
            && path.is_none_or(|path| path == p)
        {
            return Some(t);
        }
        if let Some(ctx) = ctx {
            ctx.request_repaint();
        }
        sleep(0.005);
    }
    None
}

/// With `--handoff`: runs `run_handoff` on its own thread.
pub fn handoff(ctx: &egui::Context) {
    if let Some(file) = HANDOFF.get().cloned() {
        let ctx = ctx.clone();
        std::thread::spawn(move || run_handoff(ctx, file));
    }
}

fn foreground_is_ours() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut pid)) };
    pid == std::process::id()
}

/// The background window brought back by a second start, nine times: from starting `--bench-send` to the photo on
/// screen, with nothing but the real pipe waking the window. Each time the window is closed again, which hides it.
fn run_handoff(ctx: egui::Context, file: PathBuf) {
    let exe = std::env::current_exe().unwrap_or_default();
    let log = dir().map(|d| d.join("send.txt"));
    sleep(1.5);
    measure("hidden from the start", 2.0);
    let mut times = Vec::new();
    for i in 0..9 {
        let t0 = since_start();
        let child = std::process::Command::new(&exe).arg("--bench-send").arg(&file).args(&log).spawn();
        match wait_shown(None, Some(&file), t0, 5.0) {
            Some(t) => {
                times.push(t - t0);
                stamp(&format!("handoff {i}: {:.1} ms |", t - t0));
            }
            None => stamp(&format!("handoff {i} TIMED OUT |")),
        }
        let _ = child.map(|mut c| c.wait());
        sleep(0.5);
        stamp(&format!("foreground is ours: {} |", foreground_is_ours()));
        if i == 0 {
            measure("photo shown", 1.0);
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        ctx.request_repaint();
        sleep(1.5);
        if i == 0 {
            measure("hidden after close", 2.0);
        }
    }
    times.sort_by(f64::total_cmp);
    if let (Some(min), Some(max)) = (times.first(), times.last()) {
        stamp(&format!("handoff median {:.1} ms, min {min:.1}, max {max:.1}, of {} |", times[times.len() / 2], times.len()));
    }
    finish(0)
}

/// Reads the window back into `<name>.png` beside the log.
fn shot(ctx: &egui::Context, name: &str) {
    let Some(path) = dir().map(|d| d.join(format!("{name}.png"))) else { return };
    let (tx, rx) = mpsc::channel();
    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |img| {
        let size = (img.width() as u32, img.height() as u32);
        let _ = tx.send(image::save_buffer(&path, img.as_raw(), size.0, size.1, image::ExtendedColorType::Rgba8).map(|()| size));
    })));
    ctx.request_repaint();
    stamp(&format!("shot {name} {:?}", rx.recv_timeout(Duration::from_secs(5)).map(|r| r.map_err(|e| e.to_string()))));
}

fn resize(ctx: &egui::Context, w: f32, h: f32) {
    ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(vec2(w, h)));
    ctx.request_repaint();
    sleep(0.8);
}

fn measure(label: &str, secs: f64) {
    let (w, c, p) = (since_start(), cpu_ms(), PASSES.load(Relaxed));
    sleep(secs);
    let dt = since_start() - w;
    let cpu = (cpu_ms() - c) / dt * 100.0;
    let passes = (PASSES.load(Relaxed) - p) as f64 / dt * 1000.0;
    stamp(&format!("[{label}] CPU %{cpu:.1} of one core, {passes:.1} ui passes/s, working set {:.0} MB |", working_set_mb()));
}

fn num(m: mpv::Mpv, prop: &str) -> f64 {
    m.get(prop).and_then(|v| v.parse().ok()).unwrap_or(f64::NAN)
}

fn run(ctx: egui::Context, open: mpsc::Sender<instance::Request>) {
    let Some(t) = wait_shown(Some(&ctx), None, 0.0, 10.0) else {
        // The DLL missing or failing: the message must be there instead of a crash.
        shot(&ctx, "video-yok");
        finish(4)
    };
    let Some(m) = video::made() else { finish(5) };
    let first = SHOWN.lock().unwrap_or_else(|e| e.into_inner()).clone().map(|(p, _)| p).unwrap_or_default();
    stamp(&format!("first shown at {t:.1} |"));
    for p in ["hwdec-current", "current-ao", "options/mute", "options/ytdl", "options/load-scripts", "options/sub-codepage", "video-codec"] {
        stamp(&format!("{p} = {:?} |", m.get(p)));
    }
    resize(&ctx, 1280.0, 800.0);
    poke(&ctx, "bars");
    sleep(0.7);
    shot(&ctx, "1280-oynuyor");
    measure("playing, overlays shown", 4.0);
    // Nobody moves the mouse: the overlays fade out after 2.5 s.
    poke(&ctx, "");
    sleep(3.0);
    shot(&ctx, "1280-gizli");
    measure("playing, overlays hidden", 3.0);
    m.command(&["set", "pause", "yes"]);
    sleep(0.6);
    shot(&ctx, "1280-duraklatildi");
    measure("paused", 4.0);
    m.command(&["set", "pause", "no"]);
    for popup in ["volume", "more"] {
        poke(&ctx, popup);
        sleep(0.6);
        shot(&ctx, &format!("1280-{popup}"));
    }
    poke(&ctx, "bars");
    FULL.store(true, Relaxed);
    ctx.request_repaint();
    sleep(0.8);
    shot(&ctx, "1280-tamekran-cubuklar");
    FULL.store(false, Relaxed);
    m.command(&["seek", "0", "absolute+exact"]);
    sleep(0.5);
    let (p0, w0, d0) = (num(m, "time-pos"), since_start(), num(m, "frame-drop-count"));
    let mut worst: f64 = 0.0;
    for _ in 0..80 {
        sleep(0.25);
        worst = worst.max(num(m, "avsync").abs());
    }
    let drift = (num(m, "time-pos") - p0) - (since_start() - w0) / 1000.0;
    stamp(&format!(
        "avsync 20s: worst {:.1} ms, last {:.1} ms, position vs wall clock {:+.0} ms, dropped frames {} |",
        worst * 1e3,
        num(m, "avsync") * 1e3,
        drift * 1e3,
        num(m, "frame-drop-count") - d0
    ));
    for (w, h) in [(640.0, 400.0), (520.0, 360.0), (800.0, 520.0)] {
        resize(&ctx, w, h);
        sleep(0.5);
        shot(&ctx, &format!("{w}-oynuyor"));
    }

    // The rest of the folder: the videos (video to video), then the photos (video to photo), then back (photo to video).
    let mut files = siblings(&first);
    files.retain(|f| *f != first);
    files.sort_by_key(|f| !video::is_video(f));
    files.push(first.clone());
    let mut long = None;
    for f in files {
        let name = f.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let t0 = since_start();
        let _ = open.send((f.clone(), false));
        ctx.request_repaint();
        let Some(t) = wait_shown(Some(&ctx), Some(&f), t0, 10.0) else {
            stamp(&format!("switch to {name} TIMED OUT |"));
            continue;
        };
        stamp(&format!("switch to {name}: {:.1} ms |", t - t0));
        sleep(1.2);
        shot(&ctx, &format!("800-{name}"));
        if video::is_video(&f) && num(m, "track-list/count") > 3.0 {
            resize(&ctx, 1280.0, 800.0);
            shot(&ctx, &format!("1280-{name}"));
            m.command(&["set", "aid", "2"]);
            m.command(&["set", "sid", "2"]);
            sleep(0.8);
            shot(&ctx, &format!("1280-{name}-parca2"));
            resize(&ctx, 800.0, 520.0);
        }
        if video::is_video(&f) && num(m, "duration") > 300.0 {
            m.command(&["seek", "150", "absolute+exact"]);
            sleep(0.8);
            long = Some(f.clone());
        }
    }
    if let Some(f) = long {
        let t0 = since_start();
        let _ = open.send((f.clone(), false));
        if wait_shown(Some(&ctx), Some(&f), t0, 10.0).is_some() {
            sleep(0.3);
            stamp(&format!("resumed at {:.1} (left at 150) |", num(m, "time-pos")));
            shot(&ctx, "800-devam");
        }
    }
    // A white video beside the log, if there is one: the overlays must stay readable on it.
    if let Some(white) = dir().map(|d| d.join("beyaz.mp4")).filter(|w| w.exists()) {
        let t0 = since_start();
        let _ = open.send((white.clone(), false));
        if wait_shown(Some(&ctx), Some(&white), t0, 10.0).is_some() {
            resize(&ctx, 1280.0, 800.0);
            m.command(&["seek", "3", "absolute+exact"]);
            sleep(0.8);
            shot(&ctx, "1280-beyaz");
        }
    }
    if let Some(out) = dir().map(|d| d.join("kare-testi.png")) {
        let _ = std::fs::remove_file(&out);
        let r = m.command(&["screenshot-to-file", &out.to_string_lossy(), "subtitles"]);
        stamp(&format!("screenshot-to-file {r}, written {} |", out.exists()));
    }
    measure("before close", 2.0);
    stamp("close");
    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    ctx.request_repaint();
}
