#![windows_subsystem = "windows"]

// First, so its `t!` macro is there for every module below.
#[macro_use]
mod lang;
mod background;
mod bench;
mod edit;
mod exif;
mod home;
mod menu;
mod instance;
mod mpv;
mod register;
mod settings;
#[cfg(test)]
mod snapshots;
mod theme;
mod tools;
mod tray;
mod update;
mod video;
mod wic;

use eframe::egui::{
    self, Color32, ColorImage, CursorIcon, FontId, Frame, Key, Margin, Pos2, Rect, RichText, Sense, Stroke, StrokeKind,
    TextureHandle, TextureOptions, Vec2, pos2, vec2,
};
use eframe::glow;
use image::{DynamicImage, ImageDecoder, ImageReader, RgbaImage, imageops};
use lang::{k, t};
use settings::Settings;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock, mpsc};
use theme::{Btn, icon_button};

/// What the decoders really open (the format is read from the content); also what `register` claims. The last four
/// (`wic::EXTS`) are HEIF containers, which Windows' own decoders open, and cannot be saved to.
const EXTS: [&str; 11] = ["jpg", "jpeg", "jfif", "png", "webp", "gif", "bmp", "heic", "heif", "hif", "avif"];
/// Memory the undo history may use; the latest step is kept even past it.
const UNDO_BYTES: usize = 256 << 20;
/// How long a status message stays on screen, in seconds.
const TOAST: f64 = 4.0;
// Glyphs of Windows' own icon font (Segoe Fluent Icons), loaded as a fallback font in `theme::setup`.
const EDIT: &str = "\u{E70F}";
const ROTATE: &str = "\u{E7AD}";
const DELETE: &str = "\u{E74D}";
const BACK: &str = "\u{E72B}";
const UNDO: &str = "\u{E7A7}";
const REDO: &str = "\u{E7A6}";
const SAVE: &str = "\u{E74E}";
const CROP: &str = "\u{E7A8}";
const LIGHT: &str = "\u{E706}";
const PALETTE: &str = "\u{E790}";
const BLUR: &str = "\u{E7B3}";
const PLUS: &str = "\u{E710}";
const MINUS: &str = "\u{E738}";
const PREV: &str = "\u{E76B}";
const NEXT: &str = "\u{E76C}";
const OPEN: &str = "\u{E8E5}";
const TEXT_ICON: &str = "\u{E8D2}";
const IMAGE: &str = "\u{E91B}";
const FIT: &str = "\u{E9A6}";
const FULLSCREEN: &str = "\u{E740}";
const EXIT_FULLSCREEN: &str = "\u{E73F}";
const SETTINGS: &str = "\u{E713}";
/// Crop aspect ratios as width / height; the first two ("Serbest", "Orijinal") are worked out in `App::aspect`.
const RATIOS: [(&str, f32); 9] = [
    (k("Serbest"), 0.0),
    (k("Orijinal"), 0.0),
    (k("Kare"), 1.0),
    ("16:9", 16.0 / 9.0),
    ("9:16", 9.0 / 16.0),
    ("4:3", 4.0 / 3.0),
    ("3:4", 3.0 / 4.0),
    ("3:2", 3.0 / 2.0),
    ("2:3", 2.0 / 3.0),
];

fn main() -> eframe::Result {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let flag = args.first().and_then(|a| a.to_str());
    // For installers and scripts: no window, the exit code tells the result.
    if let Some(flag) = flag.filter(|f| matches!(*f, "--register" | "--unregister" | "--quit")) {
        let ok = match flag {
            "--register" => register::register().is_ok(),
            "--quit" => instance::quit(),
            // The background copy goes first: it would keep its tray icon, and the uninstaller could not delete the exe.
            _ => instance::quit() & register::unregister().and_then(|()| register::set_autostart(false)).is_ok(),
        };
        std::process::exit(!ok as i32);
    }
    if flag == Some("--bench-send") {
        bench::send(args.get(1).map(PathBuf::from), args.get(2).map(PathBuf::from));
    }
    // `--background`: autostart, no window until a file or the tray asks for one.
    let (edit, bench, hidden) = (flag == Some("--edit"), flag == Some("--bench"), flag == Some("--background"));
    // `--bench <file> [<out.txt>] [--script | --handoff] [setting=value ...]`, see bench.rs.
    let extra: Vec<&str> = args.iter().skip(3).filter_map(|a| a.to_str()).collect();
    let handoff = bench && extra.contains(&"--handoff");
    if bench {
        let file = args.get(1).map(PathBuf::from).filter(|_| handoff);
        bench::start(args.get(2).map(PathBuf::from), extra.contains(&"--script"), file);
    }
    // The bench's hand-off starts like `--background` and gets its file later, from a second start.
    let path = args.get((edit || bench) as usize).map(PathBuf::from).filter(|_| !hidden && !handoff && flag != Some("--updated"));
    let video = path.as_deref().is_some_and(video::is_video);
    std::panic::set_hook(Box::new(log_panic));
    // Before the Bakış folder is moved over, which brings a settings file along.
    let first = first_run(flag, settings::first_start());
    if !bench {
        settings::migrate();
    }
    let mut settings = if bench { Settings::parse(&extra.join("\n")) } else { Settings::load() };
    // Before the decoder starts: its error messages are translated on its thread.
    lang::set(settings.language);
    if hidden && !settings.keep_running {
        return Ok(());
    }
    // Every window tries to listen, so turning "Tek pencere" on works without a restart; only the first one gets the pipe.
    let mut pipe = if bench && !handoff { None } else { instance::listen() };
    // Started by `update::restart`: the version this one replaced is still on its way out, with the pipe. A user-asked
    // restart comes back visible (`--updated` alone); an automatic one hidden (`--background --updated`).
    let updated = args.iter().any(|a| a == "--updated");
    for _ in 0..60 {
        if pipe.is_some() || !updated {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
        pipe = instance::listen();
    }
    // A running rustview shows the file, or without one its window; a second background start has nothing to do.
    // Before anything else is loaded: this process ends here, the photo decodes in the other one.
    if pipe.is_none() && !bench && (hidden || settings.single_instance && instance::send(path.as_deref(), edit)) {
        return Ok(());
    }
    // So the photo decodes while Windows and OpenGL set the window up (~180 ms, see YOL-HARITASI.md).
    let loader = Loader::new();
    if let Some(path) = path.clone().filter(|_| !video) {
        loader.ask(vec![path]);
    }
    // Installed means default: registered, in the background, starting with Windows. All can be turned off in settings.
    if first {
        let _ = register::register();
        let _ = register::set_autostart(true);
        settings.keep_running = true;
        // Now, so the next start is not a first one even if this process never exits normally.
        let _ = settings.save();
    } else if !bench {
        // Off the start's path: a few registry reads, and writes only when another copy registered last.
        std::thread::spawn(register::heal);
    }
    update::set_auto(settings.auto_update);
    // Like the photo above: mpv loads and starts while the window is made. Not before the hand-off, which needs none.
    if video {
        let settings = settings.clone();
        std::thread::spawn(move || video::core(&settings).is_ok());
    }
    theme::preload();
    // An empty icon turns eframe's own off (decoding it cost ~1 ms); `background::attach` sets the exe's.
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([1100.0, 720.0])
        .with_min_inner_size([520.0, 360.0])
        .with_drag_and_drop(true)
        .with_icon(Arc::new(egui::IconData::default()));
    if settings.remember_window
        && let Some([x, y, w, h]) = settings.window
    {
        viewport = viewport.with_inner_size([w as f32, h as f32]).with_maximized(settings.maximized);
        if let Some(scale) = monitor_scale(x, y) {
            viewport = viewport.with_position([x as f32 / scale, y as f32 / scale]);
        }
    }
    let mut options = eframe::NativeOptions { viewport, ..Default::default() };
    if hidden || handoff {
        options.viewport = options.viewport.with_active(false);
    }
    if bench {
        // Off-screen, no taskbar button, no focus: nothing the user can see or lose their typing to.
        options.viewport = options.viewport.with_position([-32000.0, -32000.0]).with_taskbar(false).with_active(false);
        options.window_builder = Some(Box::new(|v| {
            bench::stamp("window");
            v
        }));
    }
    let result = eframe::run_native(
        "rustview",
        options,
        Box::new(move |cc| {
            bench::stamp("gl");
            background::attach(cc);
            if hidden || handoff {
                // eframe shows the window after its first frame, which hides it again (`App::hidden`): never seen.
                background::cloak(true);
            }
            theme::setup(&cc.egui_ctx);
            bench::stamp("theme");
            let _ = loader.ctx.set(cc.egui_ctx.clone());
            let mut app = App::new(loader);
            app.settings = settings;
            app.video.gl_proc = cc.get_proc_address.clone();
            app.owner = pipe.is_some();
            // One updater per session: the process the others hand their files to.
            if app.owner {
                update::start(&cc.egui_ctx);
            }
            app.updated = updated;
            app.inbox = if bench && !handoff { bench::inbox(&cc.egui_ctx) } else { pipe.map(|pipe| instance::serve(pipe, cc.egui_ctx.clone())) };
            bench::handoff(&cc.egui_ctx);
            (app.hidden, app.start_hidden) = (hidden || handoff, hidden || handoff);
            // The default apps page opens once the window is up, over it, the home screen saying why.
            (app.first_run, app.open_defaults) = (first && path.is_none(), first && path.is_none());
            app.record = path.clone();
            app.sync_tray(&cc.egui_ctx);
            match path {
                Some(path) if video => app.play(path),
                // Already asked for above; `poll` shows it when it is ready.
                path => app.want = path.map(|path| (path, Some(edit))),
            }
            Ok(Box::new(app))
        }),
    );
    bench::closed();
    update::restart();
    result
}

/// The user's own first start (`no_settings`: see `settings::first_start`). Never for autostart, the bench,
/// registry flags or tests, whatever the settings file says: only this start registers, autostarts and opens Settings.
/// The setup's own start at its end is one when the user has no settings yet; an upgrade keeps them, so it is not.
fn first_run(flag: Option<&str>, no_settings: bool) -> bool {
    // `--edit` comes from Explorer's Edit verb, a file from a double-click: the user started those.
    let special = flag.is_some_and(|f| f.starts_with("--") && f != "--edit");
    no_settings && !special && !cfg!(test) && !bench::on()
}

/// Appends every panic to the log.
fn log_panic(info: &std::panic::PanicHookInfo) {
    log(&info.to_string());
}

/// Appends a line to `%LOCALAPPDATA%\RustView\crash.log`; a GUI app has no console to print it to. Never in tests.
fn log(line: &str) {
    use std::io::Write;
    let Some(dir) = std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("RustView")).filter(|_| !cfg!(test)) else { return };
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let _ = std::fs::create_dir_all(&dir);
    let file = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("crash.log"));
    let _ = file.and_then(|mut f| writeln!(f, "{secs} {line}"));
}

/// Physical pixels per point of the monitor at this physical position; None when no monitor is there now (e.g. unplugged).
fn monitor_scale(x: i32, y: i32) -> Option<f32> {
    use windows::Win32::{Foundation::POINT, Graphics::Gdi::*, UI::HiDpi::*};
    let (mut dpi, mut dpi_y) = (0, 0);
    unsafe {
        // What winit does anyway when it starts, done earlier so these are real pixels, not scaled ones.
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let monitor = MonitorFromPoint(POINT { x: x + 40, y: y + 10 }, MONITOR_DEFAULTTONULL);
        GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y).ok()?;
    }
    Some(dpi as f32 / 96.0)
}

/// Decodes with the EXIF rotation applied, so phone photos are upright; why not, in the UI language.
fn decode(path: &Path) -> Result<RgbaImage, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    // A HEIF container (HEIC, AVIF) by its content, whatever its name: Windows' decoders (`wic`) take it.
    if wic::heif(&bytes) {
        return wic::decode(path);
    }
    if let Some(img) = jpeg(&bytes) {
        return Ok(img);
    }
    let decode = || -> image::ImageResult<RgbaImage> {
        let mut decoder = ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format()?.into_decoder()?;
        let orientation = decoder.orientation()?;
        let mut img = DynamicImage::from_decoder(decoder)?;
        img.apply_orientation(orientation);
        Ok(img.into_rgba8())
    };
    decode().map_err(why)
}

/// The ICC profile and EXIF of `path`, for a save to keep. The pixels were turned upright on decode, so EXIF's
/// orientation becomes "upright" too; else other viewers would turn them a second time. `no_gps`: without the place.
fn metadata(path: &Path, no_gps: bool) -> (Option<Vec<u8>>, Option<Vec<u8>>) {
    // The file may have been replaced by a broken one since it opened: a decoder panic must not lose the edits.
    std::panic::catch_unwind(|| {
        // Not one `image` reads (a HEIC): Windows' decoder gives its profile; its EXIF is not read (known gap).
        let Some(mut decoder) = decoder(path) else { return (wic::icc(path), None) };
        let exif = decoder.exif_metadata().ok().flatten().and_then(|mut exif| {
            let _ = image::metadata::Orientation::remove_from_exif_chunk(&mut exif);
            exif::drop_thumbnail(&mut exif)?;
            // A block too broken to find the place in is not kept at all.
            if no_gps {
                exif::drop_gps(&mut exif)?;
            }
            Some(exif)
        });
        // What we write is always RGB(A): a CMYK or gray profile would describe other pixels.
        let icc = decoder.icc_profile().ok().flatten().filter(|icc| icc.get(16..20) == Some(b"RGB ".as_slice()));
        (icc, exif)
    })
    .unwrap_or_default()
}

/// The decoder `image` picks for `path` by its content, headers read.
fn decoder(path: &Path) -> Option<impl ImageDecoder> {
    ImageReader::open(path).and_then(|r| r.with_guessed_format()).ok().and_then(|r| r.into_decoder().ok())
}

/// What the info panel shows that needs the disk: the file's modified time and its EXIF facts, None for a file whose
/// EXIF we cannot read (HEIF, which Windows decodes for us). On its own thread (`App::details`), behind the same guard
/// as `metadata`.
fn details(path: &Path) -> (Option<String>, Option<exif::Facts>) {
    use std::os::windows::fs::MetadataExt;
    use std::io::Read;
    let modified = std::fs::metadata(path).ok().and_then(|m| local_time(m.last_write_time()));
    // A JPEG's EXIF is at its start: only that much is read, not all of a large photo again (over a network share).
    // Other types may keep it after the pixels (WebP), so they are read whole; their start only tells HEIF apart.
    let jpeg = path.extension().and_then(|e| e.to_str()).is_some_and(|e| ["jpg", "jpeg", "jfif"].iter().any(|j| e.eq_ignore_ascii_case(j)));
    let cut = if jpeg { 256 << 10 } else { 64 };
    let mut head = Vec::new();
    let _ = std::fs::File::open(path).and_then(|f| f.take(cut).read_to_end(&mut head));
    if wic::heif(&head) {
        return (modified, None);
    }
    let more = head.len() == cut as usize && segments_past(&head);
    let raw = std::panic::catch_unwind(|| {
        let from_head = || ImageReader::new(std::io::Cursor::new(head)).with_guessed_format().ok()?.into_decoder().ok()?.exif_metadata().ok().flatten();
        let from_head = if jpeg { from_head() } else { None };
        // Not in the first 256 KiB: the whole file only when its header segments go on past them (large APP blocks).
        from_head.or_else(|| if jpeg && !more { None } else { decoder(path)?.exif_metadata().ok().flatten() })
    })
    .ok()
    .flatten();
    (modified, Some(raw.map(|e| exif::read(&e)).unwrap_or_default()))
}

/// Whether a JPEG's header segments, walked from the start of `head`, run past its end: EXIF may come later. Not once
/// a frame (SOF) or the scan (SOS) starts, which no EXIF follows.
fn segments_past(head: &[u8]) -> bool {
    let mut at = 2;
    while let Some(&[0xFF, marker]) = head.get(at..at + 2) {
        match marker {
            0xDA | 0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF => return false,
            // Fill before a marker.
            0xFF => at += 1,
            _ => match head.get(at + 2..at + 4) {
                Some(len) => at += 2 + u16::from_be_bytes([len[0], len[1]]) as usize,
                None => return true,
            },
        }
    }
    // Out of bytes mid-marker, not at a stray byte (a broken file).
    at + 2 > head.len()
}

/// A file size as the bottom strip and the info panel show it.
fn size_text(bytes: u64) -> String {
    match bytes {
        b if b >= 1 << 30 => t!("{} GB", format!("{:.1}", b as f64 / (1 << 30) as f64)),
        b if b >= 1 << 20 => t!("{} MB", format!("{:.1}", b as f64 / (1 << 20) as f64)),
        b => t!("{} KB", b.div_ceil(1024)),
    }
}

/// A FILETIME as local time, the way the app writes dates ("5.01.2026 07:08", as `update` does).
fn local_time(filetime: u64) -> Option<String> {
    local_time_in(filetime, None)
}

/// In time zone `tz` (None: this machine's), with daylight saving as it was on that date, not as it is today
/// (`FileTimeToLocalFileTime` would put a summer photo an hour off in winter).
fn local_time_in(filetime: u64, tz: Option<&windows::Win32::System::Time::TIME_ZONE_INFORMATION>) -> Option<String> {
    use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
    let utc = FILETIME { dwLowDateTime: filetime as u32, dwHighDateTime: (filetime >> 32) as u32 };
    let (mut u, mut t) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    unsafe {
        FileTimeToSystemTime(&utc, &mut u).ok()?;
        SystemTimeToTzSpecificLocalTime(tz.map(|z| z as *const _), &u, &mut t).ok()?;
    }
    Some(format!("{}.{:02}.{} {:02}:{:02}", t.wDay, t.wMonth, t.wYear, t.wHour, t.wMinute))
}

/// An encoder that writes them; one that cannot only loses them, the save still goes ahead.
fn with_metadata<E: image::ImageEncoder>(mut encoder: E, icc: Option<Vec<u8>>, exif: Option<Vec<u8>>) -> E {
    if let Some(icc) = icc {
        let _ = encoder.set_icc_profile(icc);
    }
    if let Some(exif) = exif {
        let _ = encoder.set_exif_metadata(exif);
    }
    encoder
}

/// Color JPEGs straight to RGBA: a quarter faster than `image`'s RGB decode and conversion.
/// None leaves everything else, broken files included, to `image` and its error messages.
fn jpeg(bytes: &[u8]) -> Option<RgbaImage> {
    use image::metadata::Orientation;
    use zune_jpeg::zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions};
    let options = DecoderOptions::default().set_max_width(usize::MAX).set_max_height(usize::MAX).jpeg_set_out_colorspace(ColorSpace::RGBA);
    let mut decoder = zune_jpeg::JpegDecoder::new_with_options(ZCursor::new(bytes), options);
    decoder.decode_headers().ok()?;
    if decoder.input_colorspace()? != ColorSpace::YCbCr {
        return None;
    }
    let (w, h) = decoder.dimensions()?;
    // Past `image`'s 512 MiB limit: left to it, which refuses the file instead of aborting on the allocation.
    if w as u64 * h as u64 * 4 > 512 << 20 {
        return None;
    }
    let orientation = decoder.exif().and_then(|e| Orientation::from_exif_chunk(e)).unwrap_or(Orientation::NoTransforms);
    let mut img = DynamicImage::ImageRgba8(RgbaImage::from_raw(w as u32, h as u32, decoder.decode().ok()?)?);
    img.apply_orientation(orientation);
    Some(img.into_rgba8())
}

/// What the worker hands over: the pixels, whether all of them are opaque, the file size, and a stand-in (see `load`).
type Decoded = Result<(RgbaImage, bool, u64, Option<RgbaImage>), String>;

/// Largest side of the stand-in: sharp enough for a fit-to-window view up to QHD.
const STAND_IN: u32 = 2560;

/// Decodes on its own thread, so the window never waits for a file. Each request replaces the one before:
/// what was not started yet is dropped, the photo being decoded still comes back.
struct Loader {
    asks: mpsc::Sender<Vec<PathBuf>>,
    done: mpsc::Receiver<(PathBuf, Decoded)>,
    /// Set once the window exists, so a finished photo wakes it.
    ctx: Arc<OnceLock<egui::Context>>,
}

impl Loader {
    fn new() -> Self {
        let (asks, todo) = mpsc::channel::<Vec<PathBuf>>();
        let (results, done) = mpsc::channel();
        let ctx = Arc::new(OnceLock::<egui::Context>::new());
        let wake = Arc::clone(&ctx);
        std::thread::spawn(move || {
            while let Ok(mut queue) = todo.recv() {
                while !queue.is_empty() {
                    let path = queue.remove(0);
                    let result = load(&path, wake.get().is_none());
                    if let Some(newer) = todo.try_iter().last() {
                        // It may name this photo too, whose result is about to go out.
                        queue = newer;
                        queue.retain(|p| *p != path);
                    }
                    if results.send((path, result)).is_err() {
                        return;
                    }
                    if let Some(ctx) = wake.get() {
                        ctx.request_repaint();
                    }
                }
            }
        });
        Self { asks, done, ctx }
    }

    fn ask(&self, paths: Vec<PathBuf>) {
        let _ = self.asks.send(paths);
    }
}

/// With `early` (the window is not made yet), a large photo also gets a smaller stand-in: at startup the worker waits
/// for OpenGL anyway, and uploading the stand-in first shows the photo ~12 ms (12 MP) to ~30 ms (24 MP) sooner.
fn load(path: &Path, early: bool) -> Decoded {
    // A decoder bug in one broken file must not take the app down; the panic hook still logs it.
    let decoded = std::panic::catch_unwind(|| decode(path));
    bench::stamp("decoded");
    let img = decoded.map_err(|_| t("çözücü hata verdi").to_owned())??;
    let (w, h) = img.dimensions();
    let side = w.max(h);
    let stand_in = (early && side > STAND_IN).then(|| imageops::thumbnail(&img, w * STAND_IN / side, h * STAND_IN / side));
    let (opaque, bytes) = (opaque(&img), std::fs::metadata(path).map_or(0, |m| m.len()));
    Ok((img, opaque, bytes, stand_in))
}

/// Why a photo did not open, in the UI language (the decoders' own messages are English); Windows' file errors come
/// in Windows' language.
fn why(e: image::ImageError) -> String {
    use image::ImageError::*;
    match e {
        IoError(e) => e.to_string(),
        Unsupported(_) => t("bu dosya türü desteklenmiyor").to_owned(),
        Limits(_) => t("fotoğraf açılamayacak kadar büyük").to_owned(),
        _ => t("dosya bozuk ya da eksik").to_owned(),
    }
}

/// A photo ready to show, kept for the arrow keys.
struct Photo {
    path: PathBuf,
    img: RgbaImage,
    tex: Tex,
    bytes: u64,
}

/// Our OpenGL textures, deleted at the start of the next frame: the frame that dropped one may still draw it.
static DOOMED: Mutex<Vec<glow::Texture>> = Mutex::new(Vec::new());

enum Tex {
    /// Made by egui, where there is no OpenGL (the snapshot tests).
    Egui(TextureHandle),
    /// Made by us, see `texture`.
    Gl(egui::TextureId, glow::Texture),
}

impl Tex {
    fn id(&self) -> egui::TextureId {
        match self {
            Tex::Egui(handle) => handle.id(),
            Tex::Gl(id, _) => *id,
        }
    }
}

impl Drop for Tex {
    fn drop(&mut self) {
        if let Tex::Gl(_, tex) = self {
            DOOMED.lock().unwrap_or_else(|e| e.into_inner()).push(*tex);
        }
    }
}

fn is_image(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| EXTS.contains(&e.to_ascii_lowercase().as_str()))
}

/// The other photos and videos in the same folder, for the arrow keys.
fn siblings(path: &Path) -> Vec<PathBuf> {
    let dir = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        // Not the temp files of a photo or a cut being saved.
        .filter(|p| (is_image(p) || video::is_video(p)) && !p.file_name().unwrap_or_default().to_string_lossy().contains(".rustview-tmp."))
        .collect();
    files.sort_by(|a, b| natural(a, b));
    files
}

/// Explorer's name order: "img2" before "img10", case ignored.
fn natural(a: &Path, b: &Path) -> std::cmp::Ordering {
    let name = |p: &Path| windows::core::HSTRING::from(p.file_name().unwrap_or_default());
    unsafe { windows::Win32::UI::Shell::StrCmpLogicalW(&name(a), &name(b)) }.cmp(&0)
}

fn opaque(img: &RgbaImage) -> bool {
    img.as_raw().chunks_exact(4).all(|p| p[3] == 255)
}

/// Uploads `img` with mipmaps, for smooth zoomed-out views. egui's own textures (glTexImage2D) make the driver
/// build the mipmaps on the CPU, ~35 ms for 12 MP; with immutable storage the GPU does it in no time.
fn texture(ctx: &egui::Context, frame: &mut eframe::Frame, img: &RgbaImage, opaque: bool) -> Tex {
    use glow::HasContext;
    let max = ctx.input(|i| i.max_texture_side) as u32;
    let side = img.width().max(img.height());
    let small;
    // Larger than the GPU allows: show a reduced copy, edits still run on the full image.
    let img = if side > max {
        // At least a pixel each way: a 100000×1 strip must not become 0 high.
        let fit = |n: u32| (n as u64 * max as u64 / side as u64).max(1) as u32;
        small = imageops::thumbnail(img, fit(img.width()), fit(img.height()));
        &small
    } else {
        img
    };
    let size = [img.width() as usize, img.height() as usize];
    let storage = |gl: &&Arc<glow::Context>| (gl.version().major, gl.version().minor) >= (4, 2) || gl.supported_extensions().contains("GL_ARB_texture_storage");
    let gl = frame.gl().filter(storage).cloned();
    let Some(gl) = gl else {
        let pixels = ColorImage::from_rgba_unmultiplied(size, img.as_raw());
        return Tex::Egui(ctx.load_texture("img", pixels, TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..TextureOptions::LINEAR }));
    };
    // egui blends premultiplied colors; for opaque photos that is the same bytes, so no copy.
    let premultiplied;
    let pixels = if opaque {
        img.as_raw().as_slice()
    } else {
        premultiplied = ColorImage::from_rgba_unmultiplied(size, img.as_raw());
        premultiplied.as_raw()
    };
    let (w, h) = (img.width() as i32, img.height() as i32);
    let tex = unsafe {
        let tex = gl.create_texture().expect("OpenGL texture");
        gl.bind_texture(glow::TEXTURE_2D, Some(tex));
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::LINEAR_MIPMAP_LINEAR as i32);
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
        gl.tex_storage_2d(glow::TEXTURE_2D, 32 - w.max(h).leading_zeros() as i32, glow::RGBA8, w, h);
        gl.tex_sub_image_2d(glow::TEXTURE_2D, 0, 0, 0, w, h, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(Some(pixels)));
        gl.generate_mipmap(glow::TEXTURE_2D);
        tex
    };
    Tex::Gl(frame.register_native_glow_texture(tex), tex)
}

/// Puts the next frame of an animation into the texture `texture` made from its first: same size, never reduced
/// (`App::animate` checks), so the one texture is reused instead of a new one per frame.
fn refill(tex: &mut Tex, frame: &eframe::Frame, img: &RgbaImage) {
    use glow::HasContext;
    let pixels = ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw());
    match tex {
        Tex::Egui(handle) => handle.set(pixels, TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..TextureOptions::LINEAR }),
        Tex::Gl(_, tex) => {
            if let Some(gl) = frame.gl() {
                let (w, h) = (img.width() as i32, img.height() as i32);
                unsafe {
                    gl.bind_texture(glow::TEXTURE_2D, Some(*tex));
                    gl.tex_sub_image_2d(glow::TEXTURE_2D, 0, 0, 0, w, h, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(Some(pixels.as_raw())));
                    gl.generate_mipmap(glow::TEXTURE_2D);
                }
            }
        }
    }
}

/// Types that may hold an animation; anything else (every JPEG) never starts a frame decode.
fn animatable(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| ["gif", "webp", "png"].iter().any(|a| e.eq_ignore_ascii_case(a)))
}

/// All frames of an animated GIF, WebP or PNG and how long each shows (ms); None for a still one (a single frame,
/// or no animation in the header) or once `stop` is set.
fn frames(path: &Path, stop: &AtomicBool) -> Option<(Vec<RgbaImage>, Vec<u32>)> {
    use image::{AnimationDecoder, codecs};
    let file = std::io::BufReader::new(std::fs::File::open(path).ok()?);
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    let all = match ext.as_str() {
        "gif" => checked(codecs::gif::GifDecoder::new(file).ok()?)?.into_frames(),
        "webp" => checked(codecs::webp::WebPDecoder::new(file).ok()?).filter(|d| d.has_animation())?.into_frames(),
        "png" => {
            let png = codecs::png::PngDecoder::with_limits(file, image::Limits::default()).ok()?;
            checked(png).filter(|d| d.is_apng().unwrap_or(false))?.apng().ok()?.into_frames()
        }
        _ => return None,
    };
    let (mut imgs, mut delays, mut bytes) = (Vec::new(), Vec::new(), 0);
    for f in all {
        let Ok(f) = f else { break };
        if stop.load(Relaxed) {
            return None;
        }
        let (n, d) = f.delay().numer_denom_ms();
        let img = f.into_buffer();
        bytes += img.as_raw().len();
        // shortcut: frames past 256 MB are dropped and what was decoded loops; stream frames if long animations matter.
        if bytes > UNDO_BYTES && !imgs.is_empty() {
            break;
        }
        // Shorter than 20 ms means "as fast as possible", which browsers show at 100 ms.
        delays.push(Some(n / d.max(1)).filter(|&ms| ms >= 20).unwrap_or(100));
        imgs.push(img);
    }
    (imgs.len() > 1).then_some((imgs, delays))
}

/// An animation decoder with `image`'s memory limits, which stop a frame claiming a size past the canvas from being
/// allocated (a crafted GIF would abort the process). None for a canvas where two frames alone pass the frames' cap,
/// or one EXIF turns: `decode` turns the first frame, the rest would play unturned.
fn checked<D: ImageDecoder>(mut d: D) -> Option<D> {
    d.set_limits(image::Limits::default()).ok()?;
    let (w, h) = d.dimensions();
    let upright = d.orientation().ok()? == image::metadata::Orientation::NoTransforms;
    (upright && (w as u64 * h as u64).saturating_mul(8) <= UNDO_BYTES as u64).then_some(d)
}

/// The frame shown `t` ms into a looping animation with these delays, and the ms until the next one.
fn frame_at(delays: &[u32], t: u64) -> (usize, u64) {
    let mut t = t % delays.iter().map(|&d| d as u64).sum::<u64>().max(1);
    for (i, &d) in delays.iter().enumerate() {
        if t < d as u64 {
            return (i, d as u64 - t);
        }
        t -= d as u64;
    }
    (0, 100)
}

/// The shown file's animation: the first frame is the photo `decode` gave, as for any file; the rest come from
/// their own thread once it is on screen (`App::animate`).
struct Anim {
    path: PathBuf,
    rx: mpsc::Receiver<(Vec<RgbaImage>, Vec<u32>)>,
    stop: Arc<AtomicBool>,
    frames: Vec<RgbaImage>,
    delays: Vec<u32>,
    /// egui time the first frame (re)started, and the frame in `App::tex`.
    start: f64,
    shown: usize,
}

impl Anim {
    fn start(path: PathBuf, ctx: egui::Context) -> Self {
        let (tx, rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let (file, halt) = (path.clone(), Arc::clone(&stop));
        std::thread::spawn(move || {
            if let Some(found) = frames(&file, &halt) {
                let _ = tx.send(found);
            }
            // Before the wake-up, so that frame sees the end: a still file ends its `Anim` there.
            drop(tx);
            ctx.request_repaint();
        });
        Self { path, rx, stop, frames: Vec::new(), delays: Vec::new(), start: 0.0, shown: 0 }
    }
}

impl Drop for Anim {
    fn drop(&mut self) {
        self.stop.store(true, Relaxed);
    }
}

/// A native Yes/No question; true only for Yes. Our own labels: Windows' would be in its language, not the app's.
fn confirm(title: &str, text: String) -> bool {
    let dialog = rfd::MessageDialog::new().set_level(rfd::MessageLevel::Warning).set_title(title).set_description(text);
    let buttons = rfd::MessageButtons::OkCancelCustom(t("Evet").to_owned(), t("Hayır").to_owned());
    dialog.set_buttons(buttons).show() == rfd::MessageDialogResult::Custom(t("Evet").to_owned())
}

fn fullscreen(ctx: &egui::Context) -> bool {
    ctx.input(|i| i.viewport().fullscreen.unwrap_or(false)) || bench::fullscreen()
}

#[derive(PartialEq, Clone, Copy)]
enum Tab {
    Crop,
    Light,
    Filter,
    Blur,
    Add,
}

/// Settings shown live on a small copy, applied to the full image by "Uygula", a tab change or the next edit.
#[derive(Clone, Copy, PartialEq, Default)]
struct Look {
    adj: edit::Adjust,
    sharp: f32,
    filter: Option<usize>,
    angle: f32,
}

impl Look {
    fn apply(&self, img: &mut RgbaImage, strength: f32) {
        if self.angle != 0.0 {
            *img = edit::straighten(img, self.angle);
        }
        if self.adj != edit::Adjust::default() {
            self.adj.apply(img);
        }
        if let Some(i) = self.filter {
            edit::apply_filter(img, i, strength);
        }
        if self.sharp > 0.0 {
            edit::sharpen(img, self.sharp);
        }
    }
}

struct App {
    path: Option<PathBuf>,
    /// The images in `path`'s folder, and the folder and its modification time when it was listed.
    files: Vec<PathBuf>,
    listed: Option<(PathBuf, Option<std::time::SystemTime>)>,
    img: Option<RgbaImage>,
    undo: Vec<RgbaImage>,
    /// Undone images; undo moves them here, so together they stay within the undo cap.
    redo: Vec<RgbaImage>,
    /// Rebuilt from `img` whenever it is None.
    tex: Option<Tex>,
    /// The shown GIF, WebP or PNG's frames while they decode and once it is animated.
    anim: Option<Anim>,
    /// Small copy of `img` and its texture with `look` applied, shown while `look` is not applied yet.
    thumb: Option<RgbaImage>,
    preview: Option<Tex>,
    loader: Loader,
    /// The photo being decoded to be shown next, and whether to open (true) or close the edit panel with it.
    want: Option<(PathBuf, Option<bool>)>,
    /// Decoded neighbors of the shown photo (see `request`).
    cache: Vec<Photo>,
    /// A photo was shown this frame; the next one lists its folder and preloads its neighbors.
    settled: bool,
    /// `tex` is the startup stand-in (see `load`); the next frame replaces it with the full photo.
    stand_in: bool,
    zoom: f32,
    pan: Vec2,
    fit: bool,
    anchor: Pos2,
    /// In image pixels.
    sel: Option<Rect>,
    /// Sides of the selection the current drag moves (left, top, right, bottom); all four move it, none draws a new one.
    grab: [bool; 4],
    /// The edit panel is open.
    panel: bool,
    tab: Tab,
    /// Size of the opened file on disk.
    bytes: u64,
    look: Look,
    /// Filter strength, 0..=1.
    strength: f32,
    /// Index into `RATIOS`.
    ratio: usize,
    /// The image size the resize fields were filled in for, and the size typed.
    resize: Option<([u32; 2], [u32; 2])>,
    lock: bool,
    blur: f32,
    /// Mosaic block size in pixels.
    block: f32,
    text: String,
    color: [u8; 3],
    status: String,
    settings: Settings,
    /// The settings page is shown instead of the viewer.
    page: bool,
    /// Files other starts handed over (see `instance`); the next frame opens `pending`, once the window is in front.
    inbox: Option<std::sync::mpsc::Receiver<instance::Request>>,
    pending: Option<instance::Request>,
    /// Wheel notches not yet turned into a photo change, for touchpads that send fractions.
    wheel: f32,
    video: video::Video,
    /// This process got the pipe: other starts hand it their files, and it is the one that runs in the background.
    owner: bool,
    /// The window is hidden in the background (src/background.rs); `start_hidden` hides it after eframe's first frame.
    hidden: bool,
    start_hidden: bool,
    /// When to give the hidden process's memory back (`hidden_frame`).
    trim: Option<std::time::Instant>,
    /// Exit instead of hiding (the tray's "Çıkış").
    quit: bool,
    tray: Option<tray::Tray>,
    /// The home screen's logo, recent files and which main types open with rustview, read when it is first drawn.
    logo: Option<TextureHandle>,
    recent: Option<Vec<PathBuf>>,
    defaults: Option<Vec<bool>>,
    /// A file the user opened (not stepped to), added to the recent list once it is shown.
    record: Option<PathBuf>,
    /// The user's first start (`first_run`): the default apps page opens once, the home screen says why.
    first_run: bool,
    open_defaults: bool,
    /// The window had the focus last frame: coming back from Windows Settings reads the defaults again.
    focused: bool,
    /// The theme the window's title bar was last colored for (`theme::chrome`).
    chrome: Option<bool>,
    /// The status message on screen as a toast and when it appeared (egui time).
    toast: Option<(String, f64)>,
    /// The filter tab's previews of the photo, the first unfiltered; rebuilt whenever `thumb` is.
    swatches: Option<Vec<TextureHandle>>,
    /// The settings page shown, and the text searched for across all of them.
    section: usize,
    query: String,
    /// Started by the updater's restart: the first time the window shows, a toast says so.
    updated: bool,
    /// The "update ready" toast was shown.
    told: bool,
    /// The info panel is open (I), and what it shows of the file it was read for: its modified time and EXIF facts,
    /// filled in by their own thread (`menu::details_panel`).
    details: bool,
    facts: Option<(PathBuf, Arc<OnceLock<(Option<String>, Option<exif::Facts>)>>)>,
    /// How setting the wallpaper or printing went: their threads send on a clone of the sender.
    news: (mpsc::Sender<String>, mpsc::Receiver<String>),
    /// While the right-click menu is open: the file shown when it opened.
    menu_for: Option<Option<PathBuf>>,
}

impl App {
    fn new(loader: Loader) -> Self {
        Self {
            path: None,
            files: Vec::new(),
            listed: None,
            img: None,
            undo: Vec::new(),
            redo: Vec::new(),
            tex: None,
            anim: None,
            thumb: None,
            preview: None,
            loader,
            want: None,
            cache: Vec::new(),
            settled: false,
            stand_in: false,
            zoom: 1.0,
            pan: Vec2::ZERO,
            fit: true,
            anchor: Pos2::ZERO,
            sel: None,
            grab: [false; 4],
            panel: false,
            tab: Tab::Crop,
            bytes: 0,
            look: Look::default(),
            strength: 1.0,
            ratio: 0,
            resize: None,
            lock: true,
            blur: 8.0,
            block: 16.0,
            text: String::new(),
            color: [255, 255, 255],
            status: String::new(),
            settings: Settings::default(),
            page: false,
            inbox: None,
            pending: None,
            wheel: 0.0,
            video: video::Video::default(),
            owner: false,
            hidden: false,
            start_hidden: false,
            trim: None,
            quit: false,
            tray: None,
            logo: None,
            recent: None,
            defaults: None,
            record: None,
            first_run: false,
            open_defaults: false,
            focused: false,
            chrome: None,
            toast: None,
            swatches: None,
            section: 0,
            query: String::new(),
            updated: false,
            told: false,
            details: false,
            facts: None,
            news: mpsc::channel(),
            menu_for: None,
        }
    }

    /// Shows `path` at once if it is preloaded, otherwise once the worker has decoded it (`poll`).
    /// `edit` opens (true) or closes (false) the edit panel with it; None leaves the panel as it is.
    fn open(&mut self, path: PathBuf, edit: Option<bool>) {
        self.status.clear();
        if video::is_video(&path) {
            self.want = None;
            return self.play(path);
        }
        if let Some(i) = self.cache.iter().position(|p| p.path == path) {
            self.want = None;
            let photo = self.cache.swap_remove(i);
            return self.install(photo, edit);
        }
        self.want = Some((path, edit));
        self.request();
    }

    /// The decoded photo replaces the shown file.
    fn install(&mut self, photo: Photo, edit: Option<bool>) {
        self.stop_video();
        self.unshow();
        (self.path, self.img, self.tex, self.bytes) = (Some(photo.path), Some(photo.img), Some(photo.tex), photo.bytes);
        if let Some(edit) = edit {
            self.panel = edit;
        }
    }

    /// Puts the shown file away for the next one: an unedited photo stays ready among the neighbors, a video
    /// remembers where it was left.
    fn unshow(&mut self) {
        self.leave_video();
        // The frames go; a texture showing a later one is not kept for the neighbors, whose texture is the first.
        self.stop_anim();
        let stand_in = std::mem::take(&mut self.stand_in);
        if self.undo.is_empty()
            && !stand_in
            && let (Some(path), Some(img), Some(tex)) = (self.path.take(), self.img.take(), self.tex.take())
        {
            self.cache.push(Photo { path, img, tex, bytes: self.bytes });
        }
        (self.path, self.img, self.tex) = (None, None, None);
        self.undo.clear();
        self.redo.clear();
        (self.thumb, self.preview, self.sel, self.swatches, self.facts) = (None, None, None, None, None);
        (self.fit, self.look, self.page) = (true, Look::default(), false);
        self.settled = true;
        if let Some(ctx) = self.loader.ctx.get() {
            ctx.request_repaint();
        }
    }

    /// Takes what the worker finished: the wanted photo is shown, a neighbor gets its texture now, so stepping to it is instant.
    fn poll(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        while let Ok((path, result)) = self.loader.done.try_recv() {
            let wanted = self.want.as_ref().is_some_and(|(p, _)| *p == path);
            match result {
                Err(e) if wanted => {
                    self.want = None;
                    let name = path.file_name().unwrap_or_default().to_string_lossy();
                    self.status = t!("\"{}\" açılamadı: {}", name, e);
                }
                Ok((img, opaque, bytes, stand_in))
                    if wanted || stand_in.is_none() && self.neighbors().contains(&path) && !self.cache.iter().any(|c| c.path == path) =>
                {
                    let photo = Photo { tex: texture(ctx, frame, stand_in.as_ref().unwrap_or(&img), opaque), path, img, bytes };
                    if !wanted {
                        self.cache.push(photo);
                    } else if let Some((_, edit)) = self.want.take()
                        // Asked again: edits may have been made while it decoded.
                        && self.leave()
                    {
                        self.install(photo, edit);
                        self.stand_in = stand_in.is_some();
                    }
                }
                // Not wanted any more: another photo was asked for since.
                _ => {}
            }
        }
    }

    /// Shows the animation's frame for now and wakes for the next; nothing for a still photo. Editing works on the
    /// first frame, so meanwhile it stands there and plays from the start again after.
    fn animate(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        let Some(a) = &mut self.anim else { return };
        let now = ctx.input(|i| i.time);
        if a.frames.is_empty() {
            match a.rx.try_recv() {
                Ok((frames, delays)) => (a.frames, a.delays, a.start) = (frames, delays, now),
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.anim = None;
                    return;
                }
            }
        }
        // Not this file's (it was deleted), or frames the texture cannot take as they are: the first frame stays.
        let max = ctx.input(|i| i.max_texture_side) as u32;
        let fits = |img: &RgbaImage| self.img.as_ref().is_some_and(|i| i.dimensions() == img.dimensions() && i.width().max(i.height()) <= max);
        if self.path.as_ref() != Some(&a.path) || !fits(&a.frames[0]) {
            return self.stop_anim();
        }
        if self.panel || !self.undo.is_empty() || self.look != Look::default() {
            a.start = now;
            if std::mem::take(&mut a.shown) != 0 {
                self.tex = None;
            }
            return;
        }
        let (i, left) = frame_at(&a.delays, ((now - a.start) * 1000.0) as u64);
        if i != a.shown {
            match &mut self.tex {
                Some(tex) => refill(tex, frame, &a.frames[i]),
                None => self.tex = Some(texture(ctx, frame, &a.frames[i], false)),
            }
            a.shown = i;
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(left));
    }

    /// Ends the animation; a texture showing a later frame than the first is rebuilt from `img` (the first, or the
    /// edited image: editing holds the animation at the first frame).
    fn stop_anim(&mut self) {
        if self.anim.take().is_some_and(|a| a.shown != 0) {
            self.tex = None;
        }
    }

    /// The photos either side of the wanted or shown one, which preloading keeps ready.
    fn neighbors(&self) -> Vec<PathBuf> {
        let at = self.want.as_ref().map(|(p, _)| p).or(self.path.as_ref());
        let (n, i) = (self.files.len(), at.and_then(|at| self.files.iter().position(|f| f == at)));
        match i {
            Some(i) if self.settings.preload && n > 1 => {
                let (next, prev) = (&self.files[(i + 1) % n], &self.files[(i + n - 1) % n]);
                if next == prev { vec![next.clone()] } else { vec![next.clone(), prev.clone()] }
            }
            _ => Vec::new(),
        }
    }

    /// Drops the cached photos that are no longer neighbors and sends the worker what is still missing:
    /// the wanted photo first, then the neighbors. Replaces its previous list, so stale work is skipped.
    fn request(&mut self) {
        let mut near = self.neighbors();
        self.cache.retain(|p| near.contains(&p.path));
        // The shown photo joins the neighbors by itself when the wanted one replaces it. Videos are not preloaded.
        near.retain(|p| !self.cache.iter().any(|c| c.path == *p) && Some(p) != self.path.as_ref() && is_image(p));
        let want = self.want.as_ref().map(|(p, _)| p.clone());
        self.loader.ask(want.into_iter().chain(near).collect());
    }

    /// Lists the folder again only when it is another one or changed since (a file added, deleted or renamed).
    fn list(&mut self) {
        let Some(path) = &self.path else { return };
        let dir = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
        let now = Some((dir.to_path_buf(), std::fs::metadata(dir).and_then(|m| m.modified()).ok()));
        if self.listed != now {
            self.files = siblings(path);
            self.listed = now;
        }
    }

    fn pick(&mut self) {
        let all: Vec<&str> = EXTS.iter().chain(&video::VIDEO_EXTS).copied().collect();
        let dialog = rfd::FileDialog::new().add_filter(t("Resim ve video"), &all).add_filter(t("Resim"), &EXTS).add_filter(t("Video"), &video::VIDEO_EXTS);
        if let Some(path) = dialog.pick_file()
            && self.leave()
        {
            self.record = Some(path.clone());
            self.open(path, None);
        }
    }

    fn modified(&self) -> bool {
        !self.undo.is_empty() || self.look != Look::default()
    }

    /// May the image be left? Unapplied slider values were never edits and are dropped;
    /// real edits ask: save a copy, throw them away, or stay (false).
    fn leave(&mut self) -> bool {
        if self.undo.is_empty() {
            return true;
        }
        let (copy, discard) = (t("Kopya olarak kaydet"), t("Vazgeç"));
        let buttons = rfd::MessageButtons::YesNoCancelCustom(copy.to_owned(), discard.to_owned(), t("İptal").to_owned());
        let name = self.path.as_ref().and_then(|p| p.file_name()).unwrap_or_default().to_string_lossy();
        let text = t!("\"{}\" üzerindeki düzenlemeler kaydedilmedi. Vazgeçersen kaybolurlar.", name);
        let dialog = rfd::MessageDialog::new().set_level(rfd::MessageLevel::Warning).set_title(t("Kaydedilmemiş değişiklik"));
        match dialog.set_description(text).set_buttons(buttons).show() {
            rfd::MessageDialogResult::Custom(c) if c == discard => true,
            rfd::MessageDialogResult::Custom(c) if c == copy => {
                self.save_as(false);
                // Saving clears the undo steps; still there means the save was cancelled or failed.
                self.undo.is_empty()
            }
            _ => false,
        }
    }

    fn step(&mut self, delta: isize) {
        self.list();
        // From the photo still decoding, if any, so quick presses walk on instead of repeating one step.
        let at = self.want.as_ref().map(|(p, _)| p).or(self.path.as_ref());
        let Some(i) = self.files.iter().position(|f| Some(f) == at) else { return };
        // Picked before asking, so saving a copy (which changes `path`) still moves on from this photo.
        let next = self.files[(i as isize + delta).rem_euclid(self.files.len() as isize) as usize].clone();
        if self.files.len() > 1 && self.leave() {
            self.open(next, None);
        }
    }

    /// Applies the pending look first, so every edit works on what the screen shows.
    fn edit(&mut self, f: impl FnOnce(&mut RgbaImage)) {
        self.apply_look();
        self.change(f);
    }

    /// One undo step.
    fn change(&mut self, f: impl FnOnce(&mut RgbaImage)) {
        let Some(img) = &mut self.img else { return };
        self.undo.push(img.clone());
        // shortcut: full copies, so a 24 MP photo keeps 2 steps; store diffs or tiles if deeper undo matters.
        while self.undo.len() > 1 && self.undo.iter().map(|i| i.as_raw().len()).sum::<usize>() > UNDO_BYTES {
            self.undo.remove(0);
        }
        self.redo.clear();
        f(img);
        (self.tex, self.thumb, self.preview, self.swatches) = (None, None, None, None);
        self.status.clear();
    }

    fn apply_look(&mut self) {
        let (look, strength) = (std::mem::take(&mut self.look), self.strength);
        if look == Look::default() {
            return;
        }
        let before = self.img.as_ref().map_or(1, |i| i.width());
        self.change(|img| look.apply(img, strength));
        // Straightening shrinks the image: keep the selection over the same part of it.
        if let (Some(s), Some(img)) = (&mut self.sel, &self.img) {
            let k = img.width() as f32 / before as f32;
            *s = Rect::from_min_max(s.min * k, s.max * k);
        }
    }

    /// An edit that changes the image size, so the selection no longer fits.
    fn reshape(&mut self, f: impl FnOnce(&RgbaImage) -> RgbaImage) {
        self.edit(|img| *img = f(img));
        self.sel = None;
    }

    /// Undo (`back`) or redo.
    fn history(&mut self, back: bool) {
        let (from, to) = if back { (&mut self.undo, &mut self.redo) } else { (&mut self.redo, &mut self.undo) };
        if let Some(img) = from.pop()
            && let Some(current) = self.img.replace(img)
        {
            to.push(current);
            (self.tex, self.thumb, self.preview, self.sel, self.swatches) = (None, None, None, None, None);
        }
    }

    /// The selection as x, y, width, height inside the image.
    fn sel_px(&self) -> Option<[u32; 4]> {
        let (s, img) = (self.sel?, self.img.as_ref()?);
        let (x, y) = (s.min.x.round() as u32, s.min.y.round() as u32);
        let w = (s.max.x.round() as u32).min(img.width()).saturating_sub(x);
        let h = (s.max.y.round() as u32).min(img.height()).saturating_sub(y);
        (w > 1 && h > 1).then_some([x, y, w, h])
    }

    /// The chosen crop ratio (width / height) for an image of `size`; None when free.
    fn aspect(&self, size: Vec2) -> Option<f32> {
        match self.ratio {
            0 => None,
            1 => Some(size.x / size.y),
            i => Some(RATIOS[i].1),
        }
    }

    /// Asks where, then writes a copy; `no_gps` ("Konumsuz kopya kaydet") leaves the place out of its EXIF.
    fn save_as(&mut self, no_gps: bool) {
        let Some(path) = &self.path else { return };
        // HEIC and the like are only read: their copy is a JPEG.
        let ext = if wic::wanted(path) { "jpg" } else { path.extension().and_then(|e| e.to_str()).unwrap_or("png") };
        let stem = path.file_stem().unwrap_or_default().to_string_lossy();
        let name = if no_gps { t!("{}-konumsuz", stem) } else { t!("{}-düzenli", stem) };
        let writable: Vec<&str> = EXTS.into_iter().filter(|e| !wic::EXTS.contains(e)).collect();
        let mut dialog = rfd::FileDialog::new().set_file_name(format!("{name}.{ext}")).add_filter(t("Resim"), &writable);
        if let Some(dir) = path.parent() {
            dialog = dialog.set_directory(dir);
        }
        if let Some(out) = dialog.save_file() {
            self.write(out, no_gps);
        }
    }

    /// Overwrites the opened file, after asking.
    fn save(&mut self) {
        let Some(path) = self.path.clone() else { return };
        // Not a type we can write: the edits go to a copy instead of a save that would fail.
        if wic::wanted(&path) {
            return self.save_as(false);
        }
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        // Its frames may still be decoding: a still file's `anim` ends within a frame of being shown.
        let animated = if self.anim.as_ref().is_some_and(|a| a.path == path) { t("\nBu hareketli bir resim: kaydedince yalnız ilk kare kalır.") } else { "" };
        if confirm(t("Kaydet"), t!("\"{}\" dosyasının üzerine yazılsın mı? Önceki hâli geri getirilemez.", name) + animated) {
            self.write(path, false);
        }
    }

    fn write(&mut self, out: PathBuf, no_gps: bool) {
        self.apply_look();
        let (Some(img), quality) = (&self.img, self.settings.jpeg_quality) else { return };
        let ext = out.extension().and_then(|e| e.to_str()).unwrap_or("png").to_owned();
        // Encode into a temporary file first, so a failed save never leaves the target half written.
        let tmp = out.with_extension(format!("rustview-tmp.{ext}"));
        // Read from the original only now, so opening a photo never pays for it.
        let (icc, exif) = self.path.as_deref().map(|p| metadata(p, no_gps)).unwrap_or_default();
        let create = || std::fs::File::create(&tmp).map(std::io::BufWriter::new).map_err(image::ImageError::IoError);
        let result = match ext.to_ascii_lowercase().as_str() {
            "jpg" | "jpeg" | "jfif" => create().and_then(|file| {
                use image::buffer::ConvertBuffer;
                // The crate's default quality (75) is visibly lossy; JPEG also has no alpha.
                // EXIF must fit one APP1 segment (as from a JPEG it does); past it the encoder writes a wrong length.
                let exif = exif.filter(|e| e.len() <= 65_527);
                let encoder = with_metadata(image::codecs::jpeg::JpegEncoder::new_with_quality(file, quality), icc, exif);
                ConvertBuffer::<image::RgbImage>::convert(img).write_with_encoder(encoder)
            }),
            "png" => create().and_then(|file| img.write_with_encoder(with_metadata(image::codecs::png::PngEncoder::new(file), icc, exif))),
            "webp" => create().and_then(|file| img.write_with_encoder(with_metadata(image::codecs::webp::WebPEncoder::new_lossless(file), icc, exif))),
            // BMP and GIF carry neither.
            _ => img.save(&tmp),
        };
        match result.and_then(|()| std::fs::rename(&tmp, &out).map_err(image::ImageError::IoError)) {
            Ok(()) => {
                self.status = t!("Kaydedildi: {}", out.display());
                // A preloaded copy of the overwritten file would show the old pixels.
                self.cache.retain(|p| p.path != out);
                // The file is the edited still now; its old frames would play again once the undo steps are gone.
                self.stop_anim();
                // The info panel reads the new file's time and EXIF.
                self.facts = None;
                self.bytes = std::fs::metadata(&out).map_or(0, |m| m.len());
                self.path = Some(out);
                self.list();
                self.undo.clear();
                self.redo.clear();
            }
            Err(e) => {
                let _ = std::fs::remove_file(&tmp);
                let e = if let image::ImageError::Unsupported(_) = e { t!(".{} türü desteklenmiyor", ext) } else { e.to_string() };
                self.status = t!("Kaydedilemedi: {}", e);
            }
        }
    }

    fn copy(&mut self, ctx: &egui::Context) {
        self.apply_look();
        let Some(img) = &self.img else { return };
        let size = [img.width() as usize, img.height() as usize];
        ctx.copy_image(ColorImage::from_rgba_unmultiplied(size, img.as_raw()));
        self.status = t("Panoya kopyalandı").to_owned();
    }

    /// Moves the file to the Recycle Bin, after asking, and shows the next image.
    fn delete(&mut self) {
        let Some(path) = self.path.clone() else { return };
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let edited = !self.undo.is_empty();
        let lost = if edited { t("\nKaydedilmemiş değişiklikler de kaybolur.") } else { "" };
        // The file can come back from the Recycle Bin, unsaved edits cannot: those always ask.
        if (self.settings.confirm_delete || edited) && !confirm(t("Sil"), t!("\"{}\" Geri Dönüşüm Kutusu'na taşınsın mı?{}", name, lost)) {
            return;
        }
        if self.on_video() && self.video.player.is_some() {
            // mpv has the file open: it stops first, and `video_frame` calls `trash` once mpv has let go.
            return self.video.delete_after_stop(path);
        }
        self.trash(path);
    }

    /// Moves `path` to the Recycle Bin and, if it is the one shown, shows the next file instead.
    fn trash(&mut self, path: PathBuf) {
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let shown = self.path.as_ref() == Some(&path);
        if let Err(e) = trash::delete(&path) {
            self.status = t!("Silinemedi: {}", e);
            // A video was stopped for this: it plays on.
            if shown && self.on_video() {
                self.play(path);
            }
            return;
        }
        let i = self.files.iter().position(|f| *f == path).unwrap_or(0);
        self.files.retain(|f| *f != path);
        self.cache.retain(|c| c.path != path);
        if shown {
            // Nothing of it is kept: not among the neighbors, and its edits were confirmed lost.
            (self.path, self.img, self.tex, self.want) = (None, None, None, None);
            self.undo.clear();
            self.redo.clear();
            if let Some(next) = self.files.get(i.min(self.files.len().saturating_sub(1))) {
                self.open(next.clone(), None);
            }
        }
        if self.status.is_empty() {
            self.status = t!("Geri Dönüşüm Kutusu'na taşındı: {}", name);
        }
    }

    fn keys(&mut self, ctx: &egui::Context) {
        let typing = ctx.egui_wants_keyboard_input();
        let pressed = |key| ctx.input(|i| i.key_pressed(key));
        let (command, shift) = ctx.input(|i| (i.modifiers.command, i.modifiers.shift));
        // egui turns Ctrl+C into a Copy event rather than a key press.
        let copy = ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Copy)));
        // The settings page only knows Esc: Delete or the arrows must not act on a photo nobody sees.
        if self.page {
            self.page = !pressed(Key::Escape);
        } else if command && pressed(Key::O) {
            self.pick();
        } else if command && pressed(Key::S) && self.img.is_some() {
            self.save_as(false);
        } else if command && pressed(Key::P) && self.img.is_some() {
            self.print(ctx);
        } else if command && !typing && (pressed(Key::Y) || shift && pressed(Key::Z)) {
            self.history(false);
        } else if command && !typing && pressed(Key::Z) {
            self.history(true);
        } else if copy && !typing {
            self.copy(ctx);
        } else if pressed(Key::F11) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(!fullscreen(ctx)));
        } else if !typing && !command && !(self.on_video() && self.video_keys(ctx)) {
            if pressed(Key::ArrowLeft) || pressed(Key::PageUp) {
                self.step(-1);
            } else if pressed(Key::ArrowRight) || pressed(Key::PageDown) {
                self.step(1);
            } else if pressed(Key::Escape) {
                if fullscreen(ctx) {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
                } else {
                    self.sel = None;
                }
            } else if pressed(Key::F) {
                self.fit = true;
            } else if pressed(Key::E) && self.img.is_some() {
                self.panel = !self.panel;
            } else if pressed(Key::I) && self.img.is_some() && !self.panel {
                self.details = !self.details;
            } else if pressed(Key::Delete) && !self.panel && (self.img.is_some() || self.on_video()) {
                self.delete();
            }
        }
    }

    /// Top bar: tools on the left, the file name in the middle, settings, fullscreen and Save on the right.
    fn bar(&mut self, ui: &mut egui::Ui) {
        let rect = ui.max_rect();
        let (has_img, video) = (self.img.is_some(), self.on_video());
        let ctx = ui.ctx().clone();
        let p = theme::pal(ui);
        let groups = ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            let (undo, redo) = (!self.undo.is_empty(), !self.redo.is_empty());
            if self.panel {
                if icon_button(ui, BACK, t("Düzenlemeden çık (E)")) {
                    self.panel = false;
                }
                ui.add_space(theme::S);
                theme::divider(ui);
                ui.add_space(theme::S);
            } else {
                // Editing is for photos only.
                if !video && ui.add_enabled(has_img, Btn::secondary(EDIT, t("Düzenle"))).on_hover_text(t("Düzenle (E)")).clicked() {
                    self.panel = true;
                }
                if !video {
                    ui.add_space(theme::S);
                    theme::divider(ui);
                    ui.add_space(theme::S);
                }
                if icon_button(ui, OPEN, t("Aç (Ctrl+O)")) {
                    self.pick();
                }
                if has_img && icon_button(ui, ROTATE, t("Sağa döndür")) {
                    self.reshape(|img| imageops::rotate90(img));
                }
                if has_img && icon_button(ui, DELETE, t("Geri Dönüşüm Kutusu'na taşı (Delete)")) {
                    self.delete();
                }
                let tip = t("Bilgi (I)");
                if has_img && ui.add(Btn::icon(menu::INFO, tip).tint(self.details.then_some(p.accent))).on_hover_text(tip).clicked() {
                    self.details = !self.details;
                }
            }
            // While editing both always show; in the viewer only once the rotate button has made an edit.
            let (undo_tip, redo_tip) = (t("Geri al (Ctrl+Z)"), t("Yinele (Ctrl+Y)"));
            if (self.panel || undo) && ui.add_enabled(undo, Btn::icon(UNDO, undo_tip)).on_hover_text(undo_tip).clicked() {
                self.history(true);
            }
            if (self.panel || redo) && ui.add_enabled(redo, Btn::icon(REDO, redo_tip)).on_hover_text(redo_tip).clicked() {
                self.history(false);
            }
            let left = ui.cursor().min.x;
            let right = ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if has_img {
                    let save = ui.add(Btn::primary(SAVE, t("Kaydet")).trail(theme::CHEVRON));
                    let modified = self.modified();
                    let choice = egui::Popup::menu(&save).show(|ui| {
                        // Wide enough that the shortcuts stand apart from the longest label.
                        ui.set_min_width(240.0);
                        let over = ui.add_enabled_ui(modified, |ui| theme::menu_item(ui, t("Kaydet (üzerine yaz)"), None, ""));
                        [
                            over.inner.on_disabled_hover_text(t("Değişiklik yok")).clicked(),
                            theme::menu_item(ui, t("Farklı kaydet…"), None, t("Ctrl+S")).clicked(),
                            theme::menu_item(ui, t("Panoya kopyala"), None, t("Ctrl+C")).clicked(),
                        ]
                    });
                    match choice.map(|c| c.inner) {
                        Some([true, _, _]) => self.save(),
                        Some([_, true, _]) => self.save_as(false),
                        Some([_, _, true]) => self.copy(&ctx),
                        _ => {}
                    }
                    ui.add_space(theme::S);
                    theme::divider(ui);
                    ui.add_space(theme::S);
                }
                let full = fullscreen(&ctx);
                // A video has its own in the control strip.
                if !video && icon_button(ui, if full { EXIT_FULLSCREEN } else { FULLSCREEN }, t("Tam ekran (F11)")) {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(!full));
                }
                if !self.panel && icon_button(ui, SETTINGS, t("Ayarlar")) {
                    self.page = true;
                    self.status.clear();
                }
            });
            (left, right.response.rect.left())
        });
        let (left, right) = groups.inner;
        // A video's title is in its controls at the bottom.
        if video {
            return;
        }
        let name = self.path.as_ref().and_then(|p| p.file_name()).unwrap_or_default().to_string_lossy().into_owned();
        // Centered in the window but cut with "…" before it reaches either button group.
        let room = 2.0 * (rect.center().x - left).min(right - rect.center().x) - 2.0 * theme::L;
        let mut job = egui::text::LayoutJob::simple_singleline(name, theme::semibold(13.0), p.text);
        job.wrap = egui::text::TextWrapping::truncate_at_width(room.max(0.0));
        let galley = ui.painter().layout_job(job);
        ui.painter().galley(rect.center() - galley.size() / 2.0, galley, p.text);
    }

    /// Bottom strip: file facts on the left, the zoom pill on the right.
    fn info(&mut self, ui: &mut egui::Ui) {
        let p = theme::pal(ui);
        ui.horizontal_centered(|ui| {
            if let (Some(img), Some(path)) = (&self.img, &self.path) {
                let kind = path.extension().unwrap_or_default().to_string_lossy().to_uppercase();
                let size = size_text(self.bytes);
                let frames = self.anim.as_ref().filter(|a| a.frames.len() > 1).map_or(String::new(), |a| format!("   ·   {}", t!("{} kare", a.frames.len())));
                let facts = format!("{kind}   ·   {} × {}   ·   {size}{frames}", img.width(), img.height());
                ui.add(egui::Label::new(RichText::new(facts).color(p.text2).size(12.0)).truncate());
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if self.img.is_none() {
                    return;
                }
                if icon_button(ui, FIT, t("Sığdır (F)")) {
                    self.fit = true;
                }
                ui.add_space(theme::XS);
                // One pill: out, the zoom, in.
                theme::inset(&p, p.control).corner_radius(theme::R_SMALL).show(ui, |ui| {
                    ui.set_height(theme::HIT);
                    ui.spacing_mut().item_spacing.x = 0.0;
                    for (icon, tip, factor) in [(PLUS, t("Yakınlaştır"), 1.25), (MINUS, t("Uzaklaştır"), 0.8)] {
                        if icon == MINUS {
                            let (pre, post) = lang::percent();
                            let zoom = format!("{pre}{:.0}{post}", self.zoom * 100.0);
                            ui.add_sized([48.0, theme::HIT], egui::Label::new(RichText::new(zoom).color(p.text2).size(12.0)));
                        }
                        if icon_button(ui, icon, tip) {
                            (self.zoom, self.fit) = ((self.zoom * factor).clamp(0.02, 40.0), false);
                        }
                    }
                });
            });
        });
    }

    /// Previous/next buttons that fade in when the pointer comes near the canvas' left or right edge.
    fn arrows(&mut self, ui: &mut egui::Ui, rect: Rect) {
        if self.files.len() < 2 {
            return;
        }
        let pointer = ui.input(|i| i.pointer.hover_pos()).filter(|p| rect.contains(*p));
        for (x, icon, name, delta) in [(rect.left() + 36.0, PREV, t("Önceki"), -1), (rect.right() - 36.0, NEXT, t("Sonraki"), 1)] {
            let near = pointer.is_some_and(|p| (p.x - x).abs() < 96.0);
            let t = ui.ctx().animate_bool_responsive(ui.scope_id().with(name), near);
            if theme::edge_button(ui, pos2(x, rect.center().y), icon, name, t).is_some_and(|r| r.clicked()) {
                self.step(delta);
            }
        }
    }

    fn canvas(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let rect = ui.available_rect_before_wrap();
        let resp = ui.allocate_rect(rect, Sense::click_and_drag());
        let painter = ui.painter_at(rect);
        // Empty while a photo decodes; with nothing to show the home screen is drawn instead (`ui`).
        let Some(img) = &self.img else { return };
        let size = vec2(img.width() as f32, img.height() as f32);
        let ctx = ui.ctx().clone();
        let looking = self.look != Look::default();
        if looking && self.preview.is_none() {
            // shortcut: the preview is at most 1600 px wide, so zooming in while sliding looks soft until "Uygula".
            let k = (1600.0 / size.max_elem()).min(1.0);
            let (w, h) = (((size.x * k) as u32).max(1), ((size.y * k) as u32).max(1));
            let thumb = self.thumb.get_or_insert_with(|| imageops::thumbnail(img, w, h));
            let mut shown = thumb.clone();
            self.look.apply(&mut shown, self.strength);
            self.preview = Some(texture(&ctx, frame, &shown, opaque(&shown)));
        }
        let tex = match &self.preview {
            Some(preview) if looking => preview.id(),
            _ => self.tex.get_or_insert_with(|| texture(&ctx, frame, img, opaque(img))).id(),
        };

        if self.fit {
            let room = rect.size() - Vec2::splat(24.0);
            self.zoom = (room.x / size.x).min(room.y / size.y).clamp(0.02, 1.0);
            self.pan = Vec2::ZERO;
        }
        // Without wheel zoom the wheel browses (Ctrl+wheel still zooms, egui turns it into `zoom_delta`); editing always zooms.
        let browse = !self.settings.wheel_zoom && !self.panel;
        let mut wheel_step = 0;
        if let Some(pointer) = resp.hover_pos() {
            let factor = ui.input(|i| if browse { 1.0 } else { (i.smooth_scroll_delta.y * 0.004).exp() } * i.zoom_delta());
            if browse {
                self.wheel += ui.input(|i| {
                    let notches = |e: &egui::Event| match e {
                        egui::Event::MouseWheel { unit, delta, modifiers, .. } if !modifiers.command => {
                            delta.y / if *unit == egui::MouseWheelUnit::Point { 50.0 } else { 1.0 }
                        }
                        _ => 0.0,
                    };
                    i.events.iter().map(notches).sum::<f32>()
                });
                if self.wheel.abs() >= 1.0 {
                    // Wheel down (negative) is the next photo.
                    wheel_step = if self.wheel < 0.0 { 1 } else { -1 };
                    self.wheel = 0.0;
                }
            }
            if factor != 1.0 {
                let old = self.zoom;
                self.zoom = (old * factor).clamp(0.02, 40.0);
                // Keep the pixel under the cursor where it is.
                self.pan += (pointer - (rect.center() + self.pan)) * (1.0 - self.zoom / old);
                self.fit = false;
            }
        }
        if resp.double_clicked() {
            self.fit = !self.fit;
            (self.zoom, self.pan) = (1.0, Vec2::ZERO);
        }
        let zoom = self.zoom;
        let origin = rect.center() + self.pan - size * zoom / 2.0;
        let to_img = |p: Pos2| ((p - origin) / zoom).to_pos2().clamp(Pos2::ZERO, size.to_pos2());
        let to_screen = |s: Rect| Rect::from_min_max(origin + s.min.to_vec2() * zoom, origin + s.max.to_vec2() * zoom);
        let full = Rect::from_min_size(Pos2::ZERO, size);
        // The crop tab frames the whole photo until its corners or edges are dragged.
        let shown = self.sel.or((self.panel && self.tab == Tab::Crop).then_some(full));
        let has_sel = self.sel.is_some();
        let grab_at = |p: Pos2| {
            let Some(s) = shown.map(to_screen) else { return [false; 4] };
            // A third of the size at most, so opposite sides of a small selection never both match.
            let (rx, ry) = ((s.width() / 3.0).min(10.0), (s.height() / 3.0).min(10.0));
            let (in_x, in_y) = (p.x > s.min.x - rx && p.x < s.max.x + rx, p.y > s.min.y - ry && p.y < s.max.y + ry);
            let near = |a: f32, b: f32, r: f32| (a - b).abs() < r;
            let g = [
                near(p.x, s.min.x, rx) && in_y,
                near(p.y, s.min.y, ry) && in_x,
                near(p.x, s.max.x, rx) && in_y,
                near(p.y, s.max.y, ry) && in_x,
            ];
            if g == [false; 4] && has_sel && s.contains(p) { [true; 4] } else { g }
        };
        // While editing the left button edits the selection; any other drag moves the photo.
        let primary = egui::PointerButton::Primary;
        if self.panel && (resp.drag_started_by(primary) || resp.dragged_by(primary)) {
            if resp.drag_started_by(primary)
                && let Some(p) = ui.input(|i| i.pointer.press_origin())
            {
                (self.grab, self.anchor) = (grab_at(p), to_img(p));
            }
            if let Some(p) = resp.interact_pointer_pos() {
                let (q, a) = (to_img(p), self.anchor);
                let mut s = shown.unwrap_or(full);
                let g = match self.grab {
                    [true, true, true, true] => {
                        let d = (resp.drag_delta() / zoom).max(-s.min.to_vec2()).min(size - s.max.to_vec2());
                        s = s.translate(d);
                        self.grab
                    }
                    [false, false, false, false] => {
                        s = Rect::from_two_pos(a, q);
                        [q.x < a.x, q.y < a.y, q.x >= a.x, q.y >= a.y]
                    }
                    g => {
                        if g[0] {
                            s.min.x = q.x.min(s.max.x - 1.0);
                        }
                        if g[1] {
                            s.min.y = q.y.min(s.max.y - 1.0);
                        }
                        if g[2] {
                            s.max.x = q.x.max(s.min.x + 1.0);
                        }
                        if g[3] {
                            s.max.y = q.y.max(s.min.y + 1.0);
                        }
                        g
                    }
                };
                if let Some(r) = self.aspect(size)
                    && g != [true; 4]
                {
                    if g[0] || g[2] {
                        let h = s.width() / r;
                        if g[1] { s.min.y = s.max.y - h } else { s.max.y = s.min.y + h }
                    } else {
                        s.max.x = s.min.x + s.height() * r;
                    }
                }
                // Past the photo's edge the selection stops instead of losing its ratio.
                if full.expand(0.5).contains_rect(s) {
                    self.sel = Some(s);
                }
            }
        } else if resp.dragged() {
            self.pan += resp.drag_delta();
            self.fit = false;
        }
        if self.panel
            && let Some(p) = resp.hover_pos()
        {
            let g = if resp.dragged_by(primary) { self.grab } else { grab_at(p) };
            ui.ctx().set_cursor_icon(match g {
                [true, true, true, true] => CursorIcon::Move,
                [true, true, _, _] | [_, _, true, true] => CursorIcon::ResizeNwSe,
                [true, _, _, true] | [_, true, true, _] => CursorIcon::ResizeNeSw,
                [true, _, _, _] | [_, _, true, _] => CursorIcon::ResizeHorizontal,
                [_, true, _, _] | [_, _, _, true] => CursorIcon::ResizeVertical,
                _ => CursorIcon::Crosshair,
            });
        }

        let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        painter.image(tex, Rect::from_min_size(origin, size * zoom), whole, Color32::WHITE);
        let shown = if self.panel { self.sel.or(shown) } else { self.sel };
        if let Some(s) = shown.map(to_screen) {
            let shade = Color32::from_black_alpha(130);
            // Only the photo outside the selection is dimmed; the empty canvas keeps the bars' color.
            let r = to_screen(full);
            painter.rect_filled(Rect::from_min_max(r.min, pos2(r.max.x, s.min.y)), 0, shade);
            painter.rect_filled(Rect::from_min_max(pos2(r.min.x, s.max.y), r.max), 0, shade);
            painter.rect_filled(Rect::from_min_max(pos2(r.min.x, s.min.y), s.left_bottom()), 0, shade);
            painter.rect_filled(Rect::from_min_max(s.right_top(), pos2(r.max.x, s.max.y)), 0, shade);
            painter.rect_stroke(s, 0, Stroke::new(1.5, Color32::WHITE), StrokeKind::Outside);
            if self.panel {
                for p in [
                    s.left_top(),
                    s.center_top(),
                    s.right_top(),
                    s.left_center(),
                    s.right_center(),
                    s.left_bottom(),
                    s.center_bottom(),
                    s.right_bottom(),
                ] {
                    painter.rect_filled(Rect::from_center_size(p, vec2(8.0, 8.0)), 2, Color32::WHITE);
                }
            }
        }
        // The text as "Yazıyı ekle" would draw it, so its place, size and color can be judged first.
        if self.panel
            && self.tab == Tab::Add
            && !self.text.is_empty()
            && let (Some(s), Some(font)) = (self.sel, edit::font())
        {
            use ab_glyph::Font;
            // egui sizes text by the em square, ab_glyph by ascent minus descent.
            let em = s.height() * zoom * font.units_per_em().unwrap_or(1.0) / font.height_unscaled();
            let [r, g, b] = self.color;
            // Laid out once at a fixed size and scaled, so dragging the selection does not fill the font atlas.
            let galley = painter.layout_no_wrap(self.text.clone(), FontId::proportional(64.0), Color32::from_rgb(r, g, b));
            let mut text = egui::Shape::galley(Pos2::ZERO, galley, Color32::WHITE);
            text.transform(egui::emath::TSTransform::new(to_screen(s).min.to_vec2(), em / 64.0));
            painter.add(text);
        }

        if !self.panel {
            self.arrows(ui, rect);
            // While editing the right button pans instead.
            self.file_menu(&resp);
        }
        // Last, so this frame was drawn with the image it measured.
        if wheel_step != 0 {
            self.step(wheel_step);
        }
    }
}

/// A card's heading: semibold, with an optional icon.
fn title(ui: &mut egui::Ui, icon: &str, text: &str) {
    let p = theme::pal(ui);
    ui.horizontal(|ui| {
        if !icon.is_empty() {
            ui.label(RichText::new(icon).size(14.0).color(p.text2));
        }
        ui.label(RichText::new(text).font(theme::semibold(14.0)).color(p.text));
    });
}

fn hint(ui: &mut egui::Ui, text: &str) {
    ui.add(egui::Label::new(RichText::new(text).color(theme::pal(ui).text2).size(12.0)).wrap());
}

/// A card filling the width, for the edit panel.
fn panel_card<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let p = theme::pal(ui);
    theme::card(&p)
        .inner_margin(Margin::same(theme::M as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// Name on the left, value on the right, the slider on its own full-width line. Double-click resets it to 0.
fn slider(ui: &mut egui::Ui, name: &str, value: &mut f32, range: std::ops::RangeInclusive<f32>, show: impl Fn(f32) -> String) {
    let p = theme::pal(ui);
    // Name and track tight together; the usual gap only after the track.
    let gap = std::mem::replace(&mut ui.spacing_mut().item_spacing.y, 0.0);
    let label = ui.horizontal(|ui| {
        let label = ui.label(RichText::new(name).color(p.text));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.label(RichText::new(show(*value)).color(p.text2).size(12.0)));
        label
    });
    let reset = 0.0f32.clamp(*range.start(), *range.end());
    // The name label is the slider's accessible name, for screen readers.
    let resp = theme::slider(ui, value, range, ui.available_width(), Some(reset as f64), true).labelled_by(label.inner.id);
    ui.spacing_mut().item_spacing.y = gap;
    if resp.double_clicked() {
        *value = reset;
    }
}

/// Equal-width buttons in `n` columns; returns the index clicked. With `on` they are a pick-one choice.
fn grid<'a>(ui: &mut egui::Ui, n: usize, names: impl IntoIterator<Item = &'a str>, on: Option<usize>) -> Option<usize> {
    let mut clicked = None;
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing = vec2(theme::XS + 2.0, theme::XS + 2.0);
        ui.columns(n, |cols| {
            for (i, name) in names.into_iter().enumerate() {
                cols[i % n].vertical_centered_justified(|ui| {
                    let kind = on.map_or(theme::Kind::Secondary, |on| theme::Kind::Chip(i == on));
                    if ui.add(Btn::new(kind, "", name)).clicked() {
                        clicked = Some(i);
                    }
                });
            }
        });
    });
    clicked
}

impl eframe::App for App {
    // Runs before every `ui`, and alone while the window is hidden (eframe then runs no `ui`).
    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        let actions: Vec<tray::Action> = self.tray.as_ref().map(|t| t.1.try_iter().collect()).unwrap_or_default();
        for action in actions {
            if action == tray::Action::Quit {
                self.quit = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            } else {
                self.reveal(ctx);
                self.page |= action == tray::Action::Settings;
            }
        }
        // `--quit` (setup, uninstall): exits like the tray's "Çıkış", unsaved edits asked about below.
        if self.owner && instance::quit_asked() {
            self.quit = true;
            if !self.hidden {
                self.reveal(ctx);
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        // Here, not in `ui`: a cut saving on its own thread goes on while the window is hidden.
        self.cut_news();
        // A new exe is in place: hidden (nothing is open) this process restarts into it; visible, a button does, and
        // until it is clicked the toast says so once.
        if update::ready() && self.owner && !self.quit {
            let asked = update::wants_restart();
            // Not under a cut still saving in the background (the restart would cancel it), unless the cut is stuck
            // reading. A write is silent until it ends, however long it takes on a slow disk.
            let free = self.video.cutting.as_ref().is_none_or(|c| !c.writing.load(Relaxed) && c.heard.elapsed() > video::STUCK);
            if self.hidden && free || asked {
                update::restart_later(asked);
                self.quit = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            } else {
                if self.hidden {
                    // A stuck cut sends nothing that would wake us to look again.
                    ctx.request_repaint_after(video::STUCK);
                }
                if !std::mem::replace(&mut self.told, true) {
                    self.status = t("Güncelleme hazır, bir sonraki açılışta kullanılacak").to_owned();
                }
            }
        }
        // Here, not in `ui`: a minimized or covered window gets no `ui`, and its close (tray "Çıkış") went through
        // without asking about unsaved edits. The question is a system dialog, so it needs no frame of ours.
        if ctx.input(|i| i.viewport().close_requested()) {
            if !self.leave() {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                // A cancelled "Çıkış" must not turn the next close of the window into an exit, nor a cancelled
                // "Yeniden başlat" any later exit into a relaunch.
                self.quit = false;
                update::disarm();
            } else if self.owner && self.settings.keep_running && !self.quit {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.hide(ctx, frame);
            } else {
                // The window really closes: files sent from here on open their own window.
                instance::closing();
            }
        }
        // A photo still decoding when the window hid lands here, and hidden there is no `ui` (`poll`) to take it.
        if self.hidden {
            while self.loader.done.try_recv().is_ok() {}
        }
        self.trim();
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.video_frame(&ctx, frame);
        let shown = if self.on_video() { self.video.shown } else { self.tex.is_some() };
        bench::frame(&ctx, self.path.as_deref().filter(|_| shown), self.stand_in);
        if let Some(gl) = frame.gl() {
            use glow::HasContext;
            for tex in DOOMED.lock().unwrap_or_else(|e| e.into_inner()).drain(..) {
                unsafe { gl.delete_texture(tex) };
            }
        }
        // Once the new photo is on screen: listing a big folder takes a few ms, and the neighbors wait for the folder.
        if std::mem::take(&mut self.settled) {
            if std::mem::take(&mut self.stand_in) {
                self.tex = None;
            }
            self.list();
            self.request();
            if let Some(path) = self.path.as_ref().filter(|p| animatable(p)) {
                self.anim = Some(Anim::start(path.clone(), ctx.clone()));
            }
            if let Some(path) = self.record.take()
                && self.path.as_ref() == Some(&path)
            {
                home::remember(&path);
            }
        }
        self.poll(&ctx, frame);
        self.animate(&ctx, frame);
        // The toast shows one message: the latest.
        if let Some(said) = self.news.1.try_iter().last() {
            self.status = said;
        }
        if std::mem::take(&mut self.start_hidden) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            // Started with Windows: the start-up memory goes back too.
            self.trim_later(&ctx);
        }
        let focused = ctx.input(|i| i.viewport().focused == Some(true));
        if focused && !self.focused {
            // Back from Windows Settings, maybe with new defaults.
            self.defaults = None;
        }
        self.focused = focused;
        if self.open_defaults && !self.hidden {
            if ctx.cumulative_frame_nr() > 1 {
                self.open_defaults = false;
                register::open_default_apps();
            } else {
                ctx.request_repaint();
            }
        }
        if let Some(path) = ctx.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_path_buf()))
            && self.leave()
        {
            self.record = Some(path.clone());
            self.open(path, None);
        }
        if let Some((path, edit)) = self.inbox.as_ref().and_then(|rx| rx.try_recv().ok()) {
            let was_hidden = self.hidden;
            self.reveal(&ctx);
            if path.as_os_str().is_empty() {
                // A start without a file: the window is all it wanted.
            } else if was_hidden {
                // Nothing open to ask about, so no frame to wait for: the photo starts decoding now.
                self.record = Some(path.clone());
                self.open(path, Some(edit));
            } else {
                self.pending = Some((path, edit));
                ctx.request_repaint();
            }
        } else if let Some((path, edit)) = self.pending.take()
            && self.leave()
        {
            self.record = Some(path.clone());
            self.open(path, Some(edit));
        }
        let p = theme::pal(ui);
        if self.hidden {
            // The frame that hides: the window never comes back showing the last file.
            egui::CentralPanel::default().frame(Frame::new().fill(p.window)).show(ui, |_| {});
            return;
        }
        if std::mem::take(&mut self.updated) {
            self.status = t!("rustview {} sürümüne güncellendi.", env!("CARGO_PKG_VERSION"));
        }
        // The chosen theme; "Sistem" follows Windows (egui hears when it changes). The title bar follows the theme.
        let want = match self.settings.theme {
            settings::Theme::System => egui::ThemePreference::System,
            settings::Theme::Dark => egui::ThemePreference::Dark,
            settings::Theme::Light => egui::ThemePreference::Light,
        };
        if ctx.options(|o| o.theme_preference) != want {
            ctx.set_theme(want);
            ctx.request_repaint();
        }
        if self.chrome != Some(p.dark) {
            self.chrome = Some(p.dark);
            theme::chrome(p.dark);
            bench::stamp("chrome");
        }
        // Kept up to date here, written on exit: only the unmaximized rectangle, so un-maximizing after a maximized start has a size to return to.
        let ppp = ctx.pixels_per_point();
        ctx.input(|i| {
            let v = i.viewport();
            if v.minimized != Some(true) && v.fullscreen != Some(true) {
                self.settings.maximized = v.maximized == Some(true);
                if let (false, Some(outer), Some(inner)) = (self.settings.maximized, v.outer_rect, v.inner_rect) {
                    let (x, y) = ((outer.min.x * ppp).round() as i32, (outer.min.y * ppp).round() as i32);
                    self.settings.window = Some([x, y, inner.width().round() as i32, inner.height().round() as i32]);
                }
            }
        });
        self.keys(&ctx);
        let bar = |id| {
            let frame = Frame::new().fill(p.window).inner_margin(Margin::symmetric(theme::S as i8, 0));
            egui::Panel::top(id).exact_size(theme::BAR).show_separator_line(false).frame(frame)
        };
        // The window color around an inset panel, RustyFiles' content area.
        let around = |right: i8, bottom: i8| Frame::new().fill(p.window).inner_margin(Margin { left: 8, right, top: 0, bottom });
        let video = self.on_video();
        let mut lift = theme::XL;
        if self.page {
            bar("bar").show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    if icon_button(ui, BACK, t("Geri (Esc)")) {
                        self.page = false;
                    }
                    ui.add_space(theme::XS);
                    ui.label(RichText::new(t("Ayarlar")).font(theme::semibold(14.0)).color(p.text));
                });
            });
            self.settings_page(ui);
        } else if self.img.is_none() && self.want.is_none() && !video {
            // Nothing open and nothing on its way.
            egui::CentralPanel::default().frame(Frame::new().fill(p.window).inner_margin(Margin::same(8))).show(ui, |ui| {
                theme::inset(&p, p.content).show(ui, |ui| {
                    ui.set_min_size(ui.available_size());
                    self.home(ui);
                });
            });
        } else if video {
            // The video fills the window; its bars float over it and hide while it plays (`bars_shown`).
            let shown = self.bars_shown(&ctx);
            let fade = if ctx.global_style().animation_time > 0.0 { 0.15 } else { 0.0 };
            let t = ctx.animate_bool_with_time(egui::Id::unique("video bars"), shown, fade);
            egui::CentralPanel::default().frame(Frame::new().fill(Color32::BLACK)).show(ui, |ui| self.video_canvas(ui, frame));
            if t > 0.0 {
                self.video_overlay(&ctx, t);
                lift = video::BOTTOM_H + theme::S;
            }
        } else {
            bar("bar").show(ui, |ui| self.bar(ui));
            let strip = Frame::new().fill(p.window).inner_margin(Margin::symmetric(theme::M as i8, 0));
            egui::Panel::bottom("info").show_separator_line(false).exact_size(theme::BAR).frame(strip).show(ui, |ui| self.info(ui));
            lift = theme::BAR + theme::L;
            let panel = self.panel && self.img.is_some();
            if panel {
                egui::Panel::right("tools")
                    .exact_size(320.0)
                    .resizable(false)
                    .show_separator_line(false)
                    .frame(Frame::new().fill(p.window).inner_margin(Margin { left: 8, right: 8, top: 0, bottom: 0 }))
                    .show(ui, |ui| self.tools(ui));
            }
            // The info panel, in the viewer only: editing has its own.
            let details = self.details && !panel && self.img.is_some();
            if details {
                egui::Panel::right("details")
                    .exact_size(300.0)
                    .resizable(false)
                    .show_separator_line(false)
                    .frame(Frame::new().fill(p.window).inner_margin(Margin { left: 8, right: 8, top: 0, bottom: 0 }))
                    .show(ui, |ui| self.details_panel(ui));
            }
            let canvas = if self.settings.black_canvas { Color32::BLACK } else { p.content };
            egui::CentralPanel::default().frame(around(if panel || details { 0 } else { 8 }, 0)).show(ui, |ui| {
                let rect = ui.available_rect_before_wrap();
                ui.painter().rect_filled(rect, theme::R, canvas);
                self.canvas(ui, frame);
                theme::round_off(ui.painter(), rect, &p);
            });
        }
        self.show_toast(&ctx, lift);
    }

    fn on_exit(&mut self, gl: Option<&eframe::glow::Context>) {
        instance::closing();
        self.tray = None;
        self.close_video(gl);
        self.end_cut();
        // shortcut: last writer wins when two windows (single instance off) change settings; merge on save if that bites.
        if !bench::on() {
            let _ = self.settings.save();
        }
    }
}

impl App {
    /// The status message as a toast that fades after `TOAST` seconds; then the status is cleared.
    fn show_toast(&mut self, ctx: &egui::Context, lift: f32) {
        if self.status.is_empty() {
            self.toast = None;
            return;
        }
        let now = ctx.input(|i| i.time);
        let since = match &self.toast {
            Some((text, since)) if *text == self.status => *since,
            _ => self.toast.insert((self.status.clone(), now)).1,
        };
        let age = now - since;
        if age >= TOAST {
            (self.toast, self.status) = (None, String::new());
            return;
        }
        theme::toast(ctx, &self.status, age, TOAST, lift);
        // Frames only while it fades in or out; one wake-up in between.
        let fade = ctx.global_style().animation_time as f64;
        let rest = TOAST - 2.0 * fade - age;
        if age < fade || rest <= 0.0 {
            ctx.request_repaint();
        } else {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(rest));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folder_order_is_natural() {
        let mut files = ["img10.jpg", "b.png", "img2.jpg", "Img1.jpg", "a 2.jpg", "a 10.jpg"].map(PathBuf::from);
        files.sort_by(|a, b| natural(a, b));
        assert_eq!(files, ["a 2.jpg", "a 10.jpg", "b.png", "Img1.jpg", "img2.jpg", "img10.jpg"].map(PathBuf::from));
    }

    /// A fresh folder under %TEMP% for one test.
    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("rustview-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn jpeg_fast_path_matches_image_and_turns_by_exif() {
        let mut bytes = Vec::new();
        let src = image::RgbImage::from_fn(20, 10, |x, y| image::Rgb([x as u8 * 12, y as u8 * 25, 90]));
        src.write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::Jpeg).unwrap();
        // An EXIF block right after the start marker, little-endian, one entry: orientation 6 (turn 90° clockwise).
        let exif = b"\xFF\xE1\x00\x22Exif\0\0II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0";
        bytes.splice(2..2, exif.iter().copied());
        let fast = jpeg(&bytes).expect("a color JPEG takes the fast path");
        assert_eq!(fast.dimensions(), (10, 20));
        let mut decoder = ImageReader::new(std::io::Cursor::new(&bytes)).with_guessed_format().unwrap().into_decoder().unwrap();
        let orientation = decoder.orientation().unwrap();
        let mut slow = DynamicImage::from_decoder(decoder).unwrap();
        slow.apply_orientation(orientation);
        assert!(fast == slow.into_rgba8(), "same pixels as the image crate");
        assert!(jpeg(b"\x89PNG\r\n").is_none() && jpeg(&bytes[..40]).is_none());
    }

    #[test]
    fn save_keeps_exif_upright() {
        let dir = folder("exif");
        let mut bytes = Vec::new();
        let src = image::RgbImage::from_fn(20, 10, |x, y| image::Rgb([x as u8 * 12, y as u8 * 25, 90]));
        src.write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::Jpeg).unwrap();
        // Little-endian EXIF, two entries: orientation 6 (turn 90° clockwise) and Software "rv1"; then the link to an
        // (empty) IFD1 at 38, where a thumbnail would be.
        let exif = b"\xFF\xE1\x00\x34Exif\0\0II*\0\x08\0\0\0\x02\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\x31\x01\x02\0\x04\0\0\0rv1\0\x26\0\0\0\0\0\0\0\0\0";
        bytes.splice(2..2, exif.iter().copied());
        let path = dir.join("a.jpg");
        std::fs::write(&path, &bytes).unwrap();
        let upright = decode(&path).unwrap();
        assert_eq!(upright.dimensions(), (10, 20));
        let mut app = App::new(Loader::new());
        (app.path, app.img) = (Some(path), Some(upright.clone()));
        // JPEG, then PNG from that JPEG.
        for name in ["b.jpg", "c.png"] {
            app.write(dir.join(name), false);
            assert_eq!(app.path, Some(dir.join(name)), "{}", app.status);
            let mut decoder = ImageReader::open(dir.join(name)).unwrap().with_guessed_format().unwrap().into_decoder().unwrap();
            let exif = decoder.exif_metadata().unwrap().expect("EXIF kept");
            assert!(exif.windows(4).any(|w| w == b"rv1\0"), "{name}: the other tag kept");
            assert_eq!(image::metadata::Orientation::from_exif_chunk(&exif), Some(image::metadata::Orientation::NoTransforms), "{name}");
            assert_eq!(exif[34..38], [0; 4], "{name}: no link to the old thumbnail");
            let saved = decode(&dir.join(name)).unwrap();
            assert_eq!(saved.dimensions(), (10, 20), "{name}: not turned again");
            let close = saved.pixels().zip(upright.pixels()).all(|(a, b)| a.0.iter().zip(b.0).all(|(x, y)| x.abs_diff(y) < 40));
            assert!(close, "{name}: same pixels");
        }
        // The info panel reads the same block: no camera facts in it, but the file's time.
        let (modified, facts) = details(&dir.join("b.jpg"));
        assert!(modified.is_some_and(|m| m.contains(':')) && facts == Some(exif::Facts::default()));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_content_picks_the_decoder_not_the_name() {
        let dir = folder("sniff");
        let mut bytes = Vec::new();
        image::RgbImage::from_pixel(20, 10, image::Rgb([200, 30, 30])).write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::Jpeg).unwrap();
        // Orientation 6 (turn 90° clockwise), as in `jpeg_fast_path_matches_image_and_turns_by_exif`.
        bytes.splice(2..2, b"\xFF\xE1\x00\x22Exif\0\0II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0".iter().copied());
        std::fs::write(dir.join("a.heic"), &bytes).unwrap();
        let Ok((img, ..)) = load(&dir.join("a.heic"), false) else { panic!("a JPEG named .heic opens") };
        assert_eq!(img.dimensions(), (10, 20), "turned by its EXIF");
        std::fs::write(dir.join("b.jpg"), b"not an image at all").unwrap();
        assert_eq!(load(&dir.join("b.jpg"), false).err().as_deref(), Some(t("bu dosya türü desteklenmiyor")));
        // An MP4 has an `ftyp` box too, but no HEIF brand: not sent to Windows' HEIF decoder ("install …").
        std::fs::write(dir.join("c.jpg"), b"\0\0\0\x18ftypisom\0\0\x02\0isomiso2\0\0\0\x08free").unwrap();
        assert_eq!(load(&dir.join("c.jpg"), false).err().as_deref(), Some(t("bu dosya türü desteklenmiyor")));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn copy_without_location_keeps_the_camera() {
        let dir = folder("gps");
        let mut bytes = Vec::new();
        image::RgbImage::from_pixel(8, 8, image::Rgb([90, 90, 90])).write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::Jpeg).unwrap();
        // Little-endian: IFD0 with Make "Abc" and the GPS pointer (38); the GPS directory, latitude 41 and longitude 29.
        let deg = |d: u32| [d, 1, 0, 1, 0, 1].iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>();
        let ifd0 = b"II*\0\x08\0\0\0\x02\0\x0F\x01\x02\0\x04\0\0\0Abc\0\x25\x88\x04\0\x01\0\0\0\x26\0\0\0\0\0\0\0";
        let gps = b"\x02\0\x02\0\x05\0\x03\0\0\0\x44\0\0\0\x04\0\x05\0\x03\0\0\0\x5C\0\0\0\0\0\0\0";
        let tiff = [&ifd0[..], &gps[..], &deg(41), &deg(29)].concat();
        let app1 = [&b"\xFF\xE1"[..], &(tiff.len() as u16 + 8).to_be_bytes(), b"Exif\0\0", &tiff].concat();
        bytes.splice(2..2, app1);
        let src = dir.join("a.jpg");
        std::fs::write(&src, &bytes).unwrap();
        let facts = |name: &str| details(&dir.join(name)).1.unwrap();
        assert_eq!(facts("a.jpg").gps, Some((41.0, 29.0)));
        let mut app = App::new(Loader::new());
        for (name, no_gps) in [("kept.jpg", false), ("gone.jpg", true), ("gone.png", true)] {
            (app.path, app.img) = (Some(src.clone()), Some(decode(&src).unwrap()));
            app.write(dir.join(name), no_gps);
            assert_eq!(app.path, Some(dir.join(name)), "{}", app.status);
            let f = facts(name);
            assert_eq!((f.gps.is_some(), f.camera.as_deref()), (!no_gps, Some("Abc")), "{name}");
        }
        // A GPS pointer that cannot be read (UNDEFINED): the copy without location keeps no EXIF at all.
        let at = bytes.windows(4).position(|w| w == b"\x25\x88\x04\0").unwrap();
        bytes[at + 2] = 7;
        let src = dir.join("b.jpg");
        std::fs::write(&src, &bytes).unwrap();
        (app.path, app.img) = (Some(src.clone()), Some(decode(&src).unwrap()));
        app.write(dir.join("b-gone.jpg"), true);
        assert_eq!(facts("b-gone.jpg"), exif::Facts::default());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn info_panel_reads_a_large_jpegs_exif_from_its_start() {
        let dir = folder("exif-head");
        let mut bytes = Vec::new();
        let mut seed = 1u32;
        let noise = image::RgbImage::from_fn(1200, 1200, |_, _| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            image::Rgb((seed >> 8).to_le_bytes()[..3].try_into().unwrap())
        });
        noise.write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::Jpeg).unwrap();
        // Without EXIF, its frame starts inside the first 256 KiB: no second, whole read.
        assert!(bytes.len() > 300 << 10 && !segments_past(&bytes[..256 << 10]));
        // EXIF with one entry, Make "Abc", right after the start marker.
        let exif = b"\xFF\xE1\x00\x22Exif\0\0II*\0\x08\0\0\0\x01\0\x0F\x01\x02\0\x04\0\0\0Abc\0\0\0\0\0";
        bytes.splice(2..2, exif.iter().copied());
        assert!(bytes.len() > 512 << 10, "past what is read");
        std::fs::write(dir.join("a.jpg"), &bytes).unwrap();
        let camera = |name: &str| details(&dir.join(name)).1.and_then(|f| f.camera);
        assert_eq!(camera("a.jpg").as_deref(), Some("Abc"));
        // After 320 KiB of other APP segments, past the cut: read from the whole file.
        let filler: Vec<u8> = (0..5).flat_map(|_| [&[0xFF, 0xEF, 0xFF, 0xFF][..], &[0; 0xFFFD]].concat()).collect();
        bytes.splice(2..2, filler);
        assert!(segments_past(&bytes[..256 << 10]));
        assert!(segments_past(&bytes[..2 + 0x10001]) && !segments_past(b"\xFF\xD8\0\0"), "cut right after a segment; a broken file");
        std::fs::write(dir.join("b.jpg"), &bytes).unwrap();
        assert_eq!(camera("b.jpg").as_deref(), Some("Abc"));
        // A HEIC, whatever its name: its EXIF is not read, which the panel says instead of "none".
        std::fs::write(dir.join("c.png"), b"\0\0\0\x18ftypheic\0\0\0\0mif1heic....").unwrap();
        assert_eq!(details(&dir.join("c.png")).1, None);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn file_times_keep_the_daylight_saving_of_their_date() {
        use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
        use windows::Win32::System::Time::{SystemTimeToFileTime, TIME_ZONE_INFORMATION};
        let filetime = |month: u16| {
            let utc = SYSTEMTIME { wYear: 2026, wMonth: month, wDay: 15, wHour: 12, ..Default::default() };
            let mut ft = FILETIME::default();
            unsafe { SystemTimeToFileTime(&utc, &mut ft) }.unwrap();
            (ft.dwHighDateTime as u64) << 32 | ft.dwLowDateTime as u64
        };
        // Central Europe, not the machine's zone: UTC+1, and +2 from the last Sunday of March to that of October.
        let cet = TIME_ZONE_INFORMATION {
            Bias: -60,
            DaylightBias: -60,
            StandardDate: SYSTEMTIME { wMonth: 10, wDay: 5, wHour: 3, ..Default::default() },
            DaylightDate: SYSTEMTIME { wMonth: 3, wDay: 5, wHour: 2, ..Default::default() },
            ..Default::default()
        };
        assert_eq!(local_time_in(filetime(7), Some(&cet)).as_deref(), Some("15.07.2026 14:00"));
        assert_eq!(local_time_in(filetime(1), Some(&cet)).as_deref(), Some("15.01.2026 13:00"));
    }

    #[test]
    fn animated_gif_gives_its_frames_and_delays() {
        use image::{Delay, Frame, codecs::gif::GifEncoder};
        let dir = folder("gif");
        let path = dir.join("a.gif");
        let colors = [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255]];
        let parts = colors.iter().zip([50, 10, 200]).map(|(c, ms)| Frame::from_parts(RgbaImage::from_pixel(8, 6, image::Rgba(*c)), 0, 0, Delay::from_numer_denom_ms(ms, 1)));
        GifEncoder::new(std::fs::File::create(&path).unwrap()).encode_frames(parts).unwrap();
        let (imgs, delays) = frames(&path, &AtomicBool::new(false)).expect("three frames");
        assert_eq!(imgs.len(), 3);
        assert_eq!(delays, [50, 100, 200], "10 ms is shown as 100 ms");
        assert!(imgs[0] == decode(&path).unwrap(), "the first frame is the photo the viewer shows");
        assert!(imgs[0].pixels().all(|p| p[0] > 200 && p[1] < 50 && p[2] < 50 && p[3] == 255));
        assert!(frames(&path, &AtomicBool::new(true)).is_none(), "stopped");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn still_files_are_not_animated() {
        let dir = folder("still");
        assert!(!animatable(Path::new("a.jpg")) && !animatable(Path::new("a.jpeg")) && animatable(Path::new("A.GIF")) && animatable(Path::new("a.webp")));
        for name in ["a.png", "a.gif", "a.webp"] {
            RgbaImage::from_pixel(4, 4, image::Rgba([1, 2, 3, 255])).save(dir.join(name)).unwrap();
            assert!(frames(&dir.join(name), &AtomicBool::new(false)).is_none(), "{name}");
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn huge_gif_frames_are_refused_not_allocated() {
        let dir = folder("huge-gif");
        // A 1×1 canvas with a 1×1 frame (so `decode` takes it), then a frame claiming 12000×12000 (576 MB).
        let frame = |w: &[u8; 4]| [&[0x2C, 0, 0, 0, 0][..], w, &[0, 2, 2, 0x44, 1, 0]].concat();
        let gif = [&b"GIF89a\x01\0\x01\0\x80\0\0\0\0\0\xFF\xFF\xFF"[..], &frame(b"\x01\0\x01\0"), &frame(b"\xE0\x2E\xE0\x2E"), b";"].concat();
        let path = dir.join("a.gif");
        std::fs::write(&path, &gif).unwrap();
        assert_eq!(decode(&path).unwrap().dimensions(), (1, 1));
        assert!(frames(&path, &AtomicBool::new(false)).is_none());
        let decoder = checked(image::codecs::gif::GifDecoder::new(std::io::Cursor::new(&gif)).unwrap()).unwrap();
        let second = image::AnimationDecoder::into_frames(decoder).nth(1).unwrap();
        assert!(matches!(second, Err(image::ImageError::Limits(_))), "refused before allocating");
        // A 6000×6000 canvas: two frames alone pass the cap, so it is not animated at all.
        let big = [&gif[..6], b"\x70\x17\x70\x17", &gif[10..]].concat();
        assert!(checked(image::codecs::gif::GifDecoder::new(std::io::Cursor::new(&big)).unwrap()).is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn saving_ends_the_animation() {
        let dir = folder("save-anim");
        let path = dir.join("a.gif");
        let ctx = egui::Context::default();
        let mut app = App::new(Loader::new());
        let img = RgbaImage::from_pixel(4, 4, image::Rgba([9, 9, 9, 255]));
        let tex = Tex::Egui(ctx.load_texture("t", ColorImage::from_rgba_unmultiplied([4, 4], img.as_raw()), TextureOptions::LINEAR));
        let (_, rx) = mpsc::channel();
        let anim = Anim { path: path.clone(), rx, stop: Arc::default(), frames: vec![img.clone(); 3], delays: vec![100; 3], start: 0.0, shown: 2 };
        (app.path, app.img, app.tex, app.anim) = (Some(path.clone()), Some(img), Some(tex), Some(anim));
        app.facts = Some((path.clone(), Arc::default()));
        app.write(path.clone(), false);
        assert!(path.exists(), "{}", app.status);
        assert!(app.anim.is_none() && app.tex.is_none(), "the old frames no longer play, the texture comes from `img`");
        assert!(app.facts.is_none(), "the info panel reads the saved file again");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn animation_frame_at_a_time() {
        let delays = [50, 100, 200];
        for (t, want) in [(0, (0, 50)), (49, (0, 1)), (50, (1, 100)), (349, (2, 1)), (350, (0, 50)), (400, (1, 100))] {
            assert_eq!(frame_at(&delays, t), want, "{t} ms");
        }
    }

    #[test]
    fn newer_request_replaces_older() {
        let dir = folder("loader");
        let [big, b, c] = ["big.png", "b.png", "c.png"].map(|n| dir.join(n));
        // Big enough to still be decoding when the second list arrives.
        RgbaImage::from_fn(3000, 3000, |x, y| image::Rgba([x as u8, y as u8, 0, 255])).save(&big).unwrap();
        RgbaImage::new(4, 4).save(&b).unwrap();
        RgbaImage::from_pixel(5, 4, image::Rgba([1, 2, 3, 255])).save(&c).unwrap();
        let loader = Loader::new();
        loader.ask(vec![big.clone(), b.clone(), c.clone()]);
        loader.ask(vec![c.clone(), big.clone(), dir.join("yok.jpg")]);
        let wait = std::time::Duration::from_secs(10);
        let got: Vec<_> = (0..3).map(|_| loader.done.recv_timeout(wait).unwrap()).collect();
        let order: Vec<_> = got.iter().map(|(p, _)| p.file_name().unwrap().to_str().unwrap()).collect();
        assert_eq!(order, ["big.png", "c.png", "yok.jpg"], "b dropped, big not decoded twice");
        let Ok((img, opaque, bytes, stand_in)) = &got[1].1 else { panic!("c decodes") };
        assert!(img.dimensions() == (5, 4) && *opaque && *bytes > 0 && stand_in.is_none());
        let Ok((_, _, _, Some(stand_in))) = &got[0].1 else { panic!("the first large photo gets a stand-in") };
        assert_eq!(stand_in.dimensions(), (STAND_IN, STAND_IN));
        assert!(got[2].1.is_err());
        assert!(loader.done.recv_timeout(std::time::Duration::from_millis(300)).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn arrows_show_preloaded_neighbors_at_once() {
        let dir = folder("arrows");
        let files: Vec<PathBuf> = (1..=4).map(|i| dir.join(format!("{i}.png"))).collect();
        for (i, f) in files.iter().enumerate() {
            RgbaImage::new(10 + i as u32, 10).save(f).unwrap();
        }
        let mut h = egui_kittest::Harness::builder().build_eframe(|cc| {
            theme::setup(&cc.egui_ctx);
            let app = App::new(Loader::new());
            let _ = app.loader.ctx.set(cc.egui_ctx.clone());
            app
        });
        let wait = |h: &mut egui_kittest::Harness<App>, done: &dyn Fn(&App) -> bool| {
            for _ in 0..500 {
                h.step();
                if done(h.state()) {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            panic!("timed out");
        };
        let cached = |a: &App, i: &[usize]| i.iter().all(|&i| a.cache.iter().any(|p| p.path == files[i])) && a.cache.len() == i.len();
        h.state_mut().open(files[0].clone(), None);
        wait(&mut h, &|a| a.img.as_ref().is_some_and(|i| i.width() == 10) && cached(a, &[1, 3]));
        h.state_mut().step(1);
        // No frame in between: the preloaded photo is there at once.
        assert_eq!(h.state().img.as_ref().map(|i| i.width()), Some(11));
        // 1 stays (it is a neighbor now), 4 is dropped, 3 is decoded.
        wait(&mut h, &|a| cached(a, &[0, 2]));
        h.state_mut().settings.preload = false;
        h.state_mut().step(-1);
        assert_eq!(h.state().img.as_ref().map(|i| i.width()), Some(10));
        wait(&mut h, &|a| a.cache.is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn first_run_never_from_bench_background_or_tests() {
        for flag in ["--bench", "--bench-send", "--background", "--register", "--unregister", "--quit"] {
            assert!(!first_run(Some(flag), true), "{flag}");
        }
        // Even a plain start or a double-click with no settings file: test builds never register or open Settings.
        assert!(!first_run(None, true) && !first_run(Some(r"C:\a.jpg"), true) && !first_run(Some("--edit"), true));
        assert!(!settings::first_start(), "tests have no settings file to miss");
    }

    #[test]
    fn task_dialog_links() {
        // Keeps rfd's TaskDialogIndirect import in this binary, which then only starts if build.rs embedded the Common Controls 6 manifest.
        std::hint::black_box(rfd::MessageDialog::show as fn(_) -> _);
    }
}
