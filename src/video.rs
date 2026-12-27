//! The video player: libmpv draws into our own OpenGL texture (recipe in notlar\mpv-denemesi), shown over the whole
//! window with the controls on a gradient over it. One mpv core and one render context, reused for every video until
//! the window hides.
use super::*;
use crate::mpv::{self, Mpv, api};
use std::ffi::{CStr, c_char, c_int, c_void};
use std::time::{Duration, Instant};

pub const VIDEO_EXTS: [&str; 12] = ["mp4", "mkv", "webm", "mov", "avi", "m4v", "wmv", "flv", "ts", "mpg", "mpeg", "3gp"];
const SPEEDS: [f64; 6] = [0.5, 0.75, 1.0, 1.25, 1.5, 2.0];
/// Videos longer than this (seconds) remember where they were left.
const LONG: f64 = 300.0;
const RESUME_MAX: usize = 200;
/// The controls over the bottom of the video, and the gradient that fades in above both overlays.
pub const BOTTOM_H: f32 = 96.0;
const FADE_H: f32 = 48.0;
/// Overlay buttons: round 36 px targets 4 px apart; the play button 44 px.
const BTN: f32 = 36.0;
const GAP: f32 = 4.0;
const PLAY_D: f32 = 44.0;
/// Glyph sizes: the right-hand cluster, the transport.
const SIDE: f32 = 16.0;
const TRANSPORT: f32 = 18.0;
const HIDE_AFTER: Duration = Duration::from_millis(2500);
/// `command_async` tag of the frame screenshot, so its failure can be reported.
const SHOT: u64 = 1;
const PLAY: &str = "\u{E768}";
const PAUSE: &str = "\u{E769}";
const PREV_FILE: &str = "\u{E892}";
const NEXT_FILE: &str = "\u{E893}";
const BACK_10: &str = "\u{ED3C}";
const FORWARD_30: &str = "\u{ED3D}";
const REPEAT: &str = "\u{E8ED}";
/// Volume 1, 2 and 3 bars, and muted.
const VOLUME: [&str; 3] = ["\u{E993}", "\u{E994}", "\u{E995}"];
const MUTE: &str = "\u{E74F}";
const SUBS: &str = "\u{ED1E}";
const AUDIO: &str = "\u{E8D6}";
const MORE: &str = "\u{E712}";

pub fn is_video(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| VIDEO_EXTS.contains(&e.to_ascii_lowercase().as_str()))
}

/// "1:05" or "1:02:03".
pub fn clock(secs: f64) -> String {
    let s = if secs.is_finite() { secs.max(0.0) as u64 } else { 0 };
    let (h, m, s) = (s / 3600, s / 60 % 60, s % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}

/// What mpv reports (written by the event thread), copied for the UI at the start of each frame.
#[derive(Clone, Default)]
pub struct State {
    pub pos: f64,
    pub dur: f64,
    pub paused: bool,
    pub eof: bool,
    pub volume: f64,
    pub mute: bool,
    pub speed: f64,
    pub tracks: Vec<Track>,
    /// The current file has started playing (its frames are the ones to show).
    pub loaded: bool,
    /// Files mpv has closed so far (`EV_END_FILE`): a deleted video waits for the next one.
    pub ends: u64,
    /// A message for the status line.
    pub note: Option<String>,
    /// Why the current file did not play, shown on the canvas instead of a frame.
    pub failed: Option<String>,
}

#[derive(Clone, Default)]
pub struct Track {
    pub id: i64,
    pub sub: bool,
    pub name: String,
    pub on: bool,
}

type GetProc = Arc<dyn Fn(&CStr) -> *const c_void + Send + Sync>;

/// Everything the app keeps about videos.
#[derive(Default)]
pub struct Video {
    pub player: Option<Player>,
    /// Why videos cannot play (libmpv-2.dll missing or failing to load).
    err: Option<String>,
    pub state: State,
    /// The video waiting for the player to exist.
    load: Option<PathBuf>,
    /// The current file's first frame was on screen when this frame started.
    pub shown: bool,
    /// Last mouse or key activity, for hiding the overlays.
    pub(super) moved: Option<Instant>,
    awake: bool,
    /// The right-hand time shows the length instead of the time left.
    total: bool,
    /// Loop the current file (mpv `loop-file`).
    repeat: bool,
    /// The volume popup is open, and until when (egui time) it stays without the pointer near.
    vol_open: bool,
    vol_until: f64,
    /// A video being deleted: it goes to the Recycle Bin once mpv has closed it (`ends` passed this count) or after 3 s.
    deleting: Option<(PathBuf, u64, Instant)>,
    /// The marked start and end of a cut (I, O), in the order they were set.
    pub(super) cut: [Option<f64>; 2],
    /// A cut being saved. Kept when the player goes: the cut has a core of its own.
    pub(super) cutting: Option<Cutting>,
    /// From the creation context: mpv's render context needs it.
    pub gl_proc: Option<GetProc>,
}

pub(super) struct Cutting {
    cancel: Arc<AtomicBool>,
    /// The span is read and the file is being written and checked: mpv's write cannot be stopped midway.
    pub(super) writing: Arc<AtomicBool>,
    /// The thread's messages; it drops the sender when it is done.
    news: mpsc::Receiver<String>,
    /// When the last message came.
    pub(super) heard: Instant,
    src: PathBuf,
    span: [f64; 2],
}

/// A hidden window's update restart waits for a cut until it has been silent this long.
pub(super) const STUCK: Duration = Duration::from_secs(600);

/// The core: made on a thread at startup when a video was opened (`main`), otherwise on first use; destroyed
/// when the window hides (`Player::close`), made again by the next video.
static CORE: Mutex<Option<Result<Mpv, String>>> = Mutex::new(None);

pub fn core(s: &Settings) -> Result<Mpv, String> {
    let mut core = CORE.lock().unwrap_or_else(|e| e.into_inner());
    core.get_or_insert_with(|| {
        let r = Mpv::new(&options(s));
        bench::stamp("mpv ready");
        r
    })
    .clone()
}

/// The core if it was made, for the bench script.
pub fn made() -> Option<Mpv> {
    CORE.lock().unwrap_or_else(|e| e.into_inner()).as_ref()?.as_ref().ok().copied()
}

/// Every core of ours: no user config, scripts, youtube-dl, key bindings or on-screen controller (we are the UI),
/// none of mpv's built-in Lua scripts (each is a thread and a Lua VM at startup).
const QUIET: [(&str, &str); 13] = [
    ("config", "no"),
    ("terminal", "no"),
    ("ytdl", "no"),
    ("load-scripts", "no"),
    ("input-default-bindings", "no"),
    ("osc", "no"),
    ("load-stats-overlay", "no"),
    ("load-console", "no"),
    ("load-auto-profiles", "no"),
    ("load-select", "no"),
    ("load-commands", "no"),
    ("load-context-menu", "no"),
    ("load-positioning", "no"),
];

fn options(s: &Settings) -> Vec<(&'static str, String)> {
    let fixed = [
        ("osd-level", "0"),
        ("osd-bar", "no"),
        ("vo", "libmpv"),
        ("keep-open", "yes"),
        // We render with BLOCK_FOR_TARGET_TIME=0, so mpv must not hand frames over early.
        ("video-timing-offset", "0"),
        ("volume-max", "100"),
        ("sub-auto", "fuzzy"),
    ];
    let mut o: Vec<(&str, String)> = QUIET.iter().chain(&fixed).map(|&(k, v)| (k, v.to_owned())).collect();
    // Subtitles in the UI language first; those that are not UTF-8 are read in its usual .srt encoding. Windows Turkish
    // differs from Western European (cp1252) only in letters the others that use it here never do.
    let (slang, codepage) = match lang::current() {
        lang::Lang::Tr => ("tr,tur", "cp1254"),
        lang::Lang::En => ("en,eng", "cp1254"),
        lang::Lang::De => ("de,ger,deu", "cp1254"),
        lang::Lang::Es => ("es,spa", "cp1254"),
        lang::Lang::Fr => ("fr,fre,fra", "cp1254"),
        lang::Lang::Pt => ("pt,por", "cp1254"),
        lang::Lang::Ru => ("ru,rus", "cp1251"),
        lang::Lang::Zh => ("zh,chi,zho", "gb18030"),
        lang::Lang::Ja => ("ja,jpn", "cp932"),
        lang::Lang::Ko => ("ko,kor", "cp949"),
    };
    o.push(("slang", slang.to_owned()));
    o.push(("sub-codepage", codepage.to_owned()));
    o.push(("hwdec", if s.video_hwdec { "auto-safe" } else { "no" }.to_owned()));
    if !s.video_hwdec {
        // Skips the GPU interop setup (~90 ms of CUDA init in the render context).
        o.push(("gpu-hwdec-interop", "no".to_owned()));
    }
    o.push(("volume", s.volume.to_string()));
    if bench::on() {
        o.push(("mute", "yes".to_owned()));
    }
    o
}

/// mpv's render context and our texture it draws into.
pub struct Player {
    mpv: Mpv,
    rc: *mut mpv::RenderCtx,
    fbo: glow::Framebuffer,
    tex: glow::Texture,
    id: egui::TextureId,
    size: [i32; 2],
    swap: bool,
    state: Arc<Mutex<State>>,
    /// A frame of the current file is in `tex`.
    drawn: bool,
    stamped: bool,
    /// The event thread is done (it destroys the core).
    done: mpsc::Receiver<()>,
}

unsafe extern "C" fn get_proc_address(ctx: *mut c_void, name: *const c_char) -> *mut c_void {
    unsafe { (*(ctx as *const GetProc))(CStr::from_ptr(name)) as *mut c_void }
}

/// Called on an mpv thread: only wakes the UI, which renders in `ui()`.
unsafe extern "C" fn on_update(ctx: *mut c_void) {
    // Not request_repaint(): a zero delay makes egui paint twice per video frame.
    unsafe { &*(ctx as *const egui::Context) }.request_repaint_after(Duration::from_nanos(1));
}

impl Player {
    fn new(ctx: &egui::Context, frame: &mut eframe::Frame, gp: GetProc, m: Mpv) -> Result<Player, String> {
        use glow::HasContext;
        let gl = frame.gl().ok_or(t("OpenGL yok"))?.clone();
        // shortcut: both boxes are leaked (a few bytes each time the window hides after a video); free them in `close` if that ever adds up.
        let mut init = mpv::GlInitParams { get_proc_address, ctx: Box::into_raw(Box::new(gp)).cast() };
        let mut params = [
            mpv::RenderParam { kind: mpv::P_API_TYPE, data: c"opengl".as_ptr() as *mut c_void },
            mpv::RenderParam { kind: mpv::P_GL_INIT, data: (&raw mut init).cast() },
            mpv::RenderParam { kind: 0, data: std::ptr::null_mut() },
        ];
        let mut rc = std::ptr::null_mut();
        let r = unsafe { (api().mpv_render_context_create)(&mut rc, m.0, params.as_mut_ptr()) };
        if r < 0 {
            return Err(format!("mpv_render_context_create: {}", mpv::err(r)));
        }
        bench::stamp("render context");
        let wake = Box::into_raw(Box::new(ctx.clone()));
        unsafe { (api().mpv_render_context_set_update_callback)(rc, Some(on_update), wake.cast()) };
        let (tex, fbo) = unsafe {
            let tex = gl.create_texture()?;
            gl.bind_texture(glow::TEXTURE_2D, Some(tex));
            // Without these the texture has mipmap filtering, is incomplete and samples black.
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::LINEAR as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
            gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, 16, 16, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
            let fbo = gl.create_framebuffer()?;
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
            gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(tex), 0);
            let status = gl.check_framebuffer_status(glow::FRAMEBUFFER);
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            gl.bind_texture(glow::TEXTURE_2D, None);
            if status != glow::FRAMEBUFFER_COMPLETE {
                return Err(format!("FBO {status:#x}"));
            }
            (tex, fbo)
        };
        let id = frame.register_native_glow_texture(tex);
        let state = Arc::new(Mutex::new(State::default()));
        for (name, format) in [
            ("time-pos", mpv::FMT_DOUBLE),
            ("duration", mpv::FMT_DOUBLE),
            ("pause", mpv::FMT_FLAG),
            ("eof-reached", mpv::FMT_FLAG),
            ("volume", mpv::FMT_DOUBLE),
            ("mute", mpv::FMT_FLAG),
            ("speed", mpv::FMT_DOUBLE),
            // No value: the event thread reads the parts it needs.
            ("track-list", mpv::FMT_NONE),
        ] {
            m.observe(name, format);
        }
        let (tx, done) = mpsc::channel();
        let (st, ctx) = (Arc::clone(&state), ctx.clone());
        std::thread::spawn(move || events(m, st, ctx, tx));
        Ok(Player { mpv: m, rc, fbo, tex, id, size: [16, 16], swap: false, state, drawn: false, stamped: false, done })
    }

    /// Runs on the GL thread inside `ui()`: draws mpv's next frame into the texture, at `w`×`h` pixels.
    fn render(&mut self, gl: &glow::Context, [w, h]: [i32; 2], loaded: bool) {
        use glow::HasContext;
        let flags = unsafe { (api().mpv_render_context_update)(self.rc) };
        let resized = self.size != [w, h];
        if resized {
            unsafe {
                gl.bind_texture(glow::TEXTURE_2D, Some(self.tex));
                gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, w, h, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
                gl.bind_texture(glow::TEXTURE_2D, None);
            }
            self.size = [w, h];
        }
        // Once loaded, the frame mpv holds is the new file's even if it came before we heard (a paused start).
        if flags & mpv::UPDATE_FRAME == 0 && !resized && (self.drawn || !loaded) {
            return;
        }
        let mut fbo = mpv::GlFbo { fbo: self.fbo.0.get() as c_int, w, h, internal_format: glow::RGBA8 as c_int };
        // No flip: with FLIP_Y=1 (the spike's choice) the picture and subtitles came out upside down in egui.
        let (mut flip, mut block): (c_int, c_int) = (0, 0);
        let mut params = [
            mpv::RenderParam { kind: mpv::P_FBO, data: (&raw mut fbo).cast() },
            mpv::RenderParam { kind: mpv::P_FLIP_Y, data: (&raw mut flip).cast() },
            mpv::RenderParam { kind: mpv::P_BLOCK_FOR_TARGET_TIME, data: (&raw mut block).cast() },
            mpv::RenderParam { kind: 0, data: std::ptr::null_mut() },
        ];
        unsafe {
            (api().mpv_render_context_render)(self.rc, params.as_mut_ptr());
            // egui_glow re-sets blend, scissor, viewport, program, VAO and active texture before it paints, but not these.
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 4);
            gl.pixel_store_i32(glow::UNPACK_ROW_LENGTH, 0);
            gl.pixel_store_i32(glow::PACK_ALIGNMENT, 4);
            gl.bind_texture(glow::TEXTURE_2D, None);
        }
        self.swap = true;
        self.drawn |= loaded;
    }

    /// Frees the render context first (render.h requires it before the core goes), then lets the event thread
    /// destroy the core. On the GL thread, on exit or hiding; gives up waiting after 3 s rather than hang.
    fn close(self, gl: &glow::Context) {
        use glow::HasContext;
        unsafe {
            (api().mpv_render_context_free)(self.rc);
            gl.delete_framebuffer(self.fbo);
            gl.delete_texture(self.tex);
        }
        self.mpv.command_async(0, &["quit"]);
        let _ = self.done.recv_timeout(Duration::from_secs(3));
        *CORE.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

/// The event thread: keeps `state` up to date and wakes the UI. Ends, destroying the core, when mpv shuts down.
fn events(m: Mpv, state: Arc<Mutex<State>>, ctx: egui::Context, done: mpsc::Sender<()>) {
    loop {
        let e = unsafe { &*(api().mpv_wait_event)(m.0, -1.0) };
        // Read before locking: the UI must never wait on mpv.
        let tracks = (e.event_id == mpv::EV_PROPERTY_CHANGE
            && unsafe { CStr::from_ptr((*(e.data as *const mpv::EventProperty)).name) }.to_bytes() == b"track-list")
            .then(|| tracks(m));
        let mut wake = Duration::from_nanos(1);
        let mut s = state.lock().unwrap_or_else(|e| e.into_inner());
        match e.event_id {
            mpv::EV_SHUTDOWN => break,
            mpv::EV_START_FILE => (s.loaded, s.failed) = (false, None),
            mpv::EV_PLAYBACK_RESTART => s.loaded = true,
            mpv::EV_END_FILE => {
                // Sent after mpv closed the file, so it may be deleted now.
                (s.loaded, s.ends) = (false, s.ends + 1);
                let end = unsafe { &*(e.data as *const mpv::EventEndFile) };
                if end.reason == mpv::END_FILE_ERROR {
                    let why = match end.error {
                        -13 => t("dosya bulunamadı, bozuk ya da okunamıyor").to_owned(),
                        -16 => t("dosyada oynatılacak görüntü ya da ses yok").to_owned(),
                        -17 => t("bu dosya biçimi tanınmadı").to_owned(),
                        code => mpv::err(code),
                    };
                    s.note = Some(t!("Video açılamadı: {}", why));
                    s.failed = Some(why);
                }
            }
            mpv::EV_COMMAND_REPLY if e.reply_userdata == SHOT && e.error < 0 => {
                s.note = Some(t!("Kare kaydedilemedi: {}", mpv::err(e.error)));
            }
            mpv::EV_PROPERTY_CHANGE => unsafe {
                let p = &*(e.data as *const mpv::EventProperty);
                let (flag, num) = (|| *(p.data as *const c_int) != 0, || *(p.data as *const f64));
                match (CStr::from_ptr(p.name).to_bytes(), p.format) {
                    (b"track-list", _) => s.tracks = tracks.unwrap_or_default(),
                    (b"time-pos", mpv::FMT_DOUBLE) => {
                        s.pos = num();
                        // Video frames repaint anyway; this only keeps the clock moving for audio-only files.
                        wake = Duration::from_millis(250);
                    }
                    (b"duration", mpv::FMT_DOUBLE) => s.dur = num(),
                    (b"volume", mpv::FMT_DOUBLE) => s.volume = num(),
                    (b"speed", mpv::FMT_DOUBLE) => s.speed = num(),
                    (b"pause", mpv::FMT_FLAG) => s.paused = flag(),
                    (b"eof-reached", mpv::FMT_FLAG) => s.eof = flag(),
                    (b"mute", mpv::FMT_FLAG) => s.mute = flag(),
                    _ => continue,
                }
            },
            _ => continue,
        }
        drop(s);
        ctx.request_repaint_after(wake);
    }
    unsafe { (api().mpv_terminate_destroy)(m.0) };
    let _ = done.send(());
}

/// The audio and subtitle tracks of the current file.
fn tracks(m: Mpv) -> Vec<Track> {
    let n: usize = m.get("track-list/count").and_then(|c| c.parse().ok()).unwrap_or(0);
    (0..n)
        .filter_map(|i| {
            let get = |key: &str| m.get(&format!("track-list/{i}/{key}")).unwrap_or_default();
            let kind = get("type");
            if kind != "sub" && kind != "audio" {
                return None;
            }
            let (id, title, lang) = (get("id").parse().unwrap_or(0), get("title"), get("lang"));
            let name = if !title.is_empty() { title } else if !lang.is_empty() { lang } else { t!("Parça {}", id) };
            Some(Track { id, sub: kind == "sub", name, on: get("selected") == "yes" })
        })
        .collect()
}

/// `%APPDATA%\RustView\konumlar.txt`: one `<seconds>\t<path>` line per video, the most recently left first.
fn resume_file() -> Option<PathBuf> {
    Some(settings::data_dir()?.join("konumlar.txt"))
}

fn recall(text: &str, path: &str) -> Option<f64> {
    text.lines().find_map(|line| line.split_once('\t').filter(|(_, p)| *p == path)?.0.parse().ok())
}

/// The file with `path` moved to the top at `pos`, or dropped when None; at most `RESUME_MAX` lines.
fn remember(text: &str, path: &str, pos: Option<f64>) -> String {
    let others = text.lines().filter(|l| l.split_once('\t').is_some_and(|(_, p)| p != path)).map(str::to_owned);
    pos.map(|s| format!("{s:.1}\t{path}")).into_iter().chain(others).take(RESUME_MAX).map(|l| l + "\n").collect()
}

fn key(path: &Path) -> String {
    std::path::absolute(path).unwrap_or_else(|_| path.to_owned()).to_string_lossy().into_owned()
}

/// `<video name> <label>.<ext>` beside the video, numbered when taken.
fn beside(video: &Path, label: &str, ext: &str) -> PathBuf {
    let stem = video.file_stem().unwrap_or_default().to_string_lossy();
    let base = format!("{stem} {label}");
    let dir = video.parent().unwrap_or(Path::new("."));
    let name = |n: u32| dir.join(if n == 1 { format!("{base}.{ext}") } else { format!("{base} ({n}).{ext}") });
    (1..).map(name).find(|p| !p.exists()).unwrap_or_else(|| name(1))
}

/// A time as a file name can hold it: "1.23", "1.02.03".
fn stamp(secs: f64) -> String {
    clock(secs).replace(':', ".")
}

/// `<video name> 1.23.png`.
fn frame_name(video: &Path, pos: f64) -> PathBuf {
    beside(video, &stamp(pos), "png")
}

/// The two marks in order, when both are set and apart.
fn span([a, b]: [Option<f64>; 2]) -> Option<[f64; 2]> {
    let (a, b) = (a?, b?);
    (a != b).then(|| [a.min(b), a.max(b)])
}

/// A cut keeps the source's container when it is one most players read; anything else goes into Matroska, which
/// takes every codec.
fn cut_ext(video: &Path) -> String {
    let ext = video.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase();
    if ["mp4", "mkv", "webm", "mov"].contains(&ext.as_str()) { ext } else { "mkv".to_owned() }
}

fn cut_label([a, b]: [f64; 2]) -> String {
    format!("{}-{}", stamp(a), stamp(b))
}

/// Where a cut is written before it is checked and named, one per container it may try (see `cut_with`). The folder
/// listing skips these names.
fn cut_tmps(src: &Path, span: [f64; 2]) -> Vec<PathBuf> {
    let (dir, stem, label) = (src.parent().unwrap_or(Path::new(".")), src.file_stem().unwrap_or_default().to_string_lossy(), cut_label(span));
    let ext = cut_ext(src);
    let exts = if ext == "mkv" { vec![ext] } else { vec![ext, "mkv".to_owned()] };
    exts.iter().map(|ext| dir.join(format!("{stem} {label}.rustview-tmp.{ext}"))).collect()
}

/// How far the cache got from `a` to `b`, 0..=1 (it starts at the keyframe before `a`).
fn filled(t: f64, [a, b]: [f64; 2]) -> f64 {
    ((t - a) / (b - a)).clamp(0.0, 1.0)
}

/// Bytes a cut takes on each of its two disks (the cache, then the file): the span's share of the source, a tenth more.
/// None without a length (then the check after the write is what catches a full disk).
fn need(size: u64, [a, b]: [f64; 2], dur: Option<f64>) -> Option<u64> {
    dur.filter(|d| *d > 0.0).map(|d| (size as f64 * ((b.min(d) - a) / d).clamp(0.0, 1.0) * 1.1) as u64)
}

/// What a cut needing `n` bytes misses, given the cache's and the folder's (volume, free bytes): None when both fit.
fn short(n: u64, (cache, cache_free): (String, u64), (dir, dir_free): (String, u64)) -> Option<u64> {
    if cache == dir { (cache_free < 2 * n).then_some(2 * n) } else { (cache_free < n || dir_free < n).then_some(n) }
}

/// The volume holding `dir` and the bytes free there for this user.
fn disk(dir: &Path) -> Option<(String, u64)> {
    use windows::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetVolumePathNameW};
    let name = windows::core::HSTRING::from(dir);
    let (mut volume, mut free) = ([0u16; 261], 0u64);
    unsafe { GetVolumePathNameW(&name, &mut volume).ok()? };
    unsafe { GetDiskFreeSpaceExW(&name, Some(&mut free), None, None).ok()? };
    let len = volume.iter().position(|&c| c == 0).unwrap_or(volume.len());
    Some((String::from_utf16_lossy(&volume[..len]).to_lowercase(), free))
}

/// Whether a written cut of `[a, b]` is whole: as long as the span up to the source's end, less a second.
fn whole(got: Option<f64>, [a, b]: [f64; 2], src_dur: Option<f64>) -> bool {
    got.is_some_and(|got| got >= b.min(src_dur.unwrap_or(b)) - a - 1.0)
}

/// `command_async` tag of the cut's write.
const DUMP: u64 = 1;
/// Without the cache growing this long, the cut gives up.
const STALL: Duration = Duration::from_secs(15);
/// The longest a file may take to open (a sleeping disk, a slow share).
const LOAD: Duration = Duration::from_secs(60);

/// Saves `span` of `src` beside it without re-encoding: a hidden core of its own (no window, no sound, no decoding
/// for the screen) reads the span into its disk cache, then writes the cache out (`dump-cache`). Blocks: run it on a
/// thread. `progress` gets the share read so far, then None while writing. Ok(None): cancelled, nothing left behind.
fn cut(src: &Path, span: [f64; 2], aid: &str, sid: &str, cancel: &AtomicBool, progress: impl FnMut(Option<f64>)) -> Result<Option<PathBuf>, String> {
    let size = std::fs::metadata(src).map_err(|e| e.to_string())?.len();
    // A temp file left by a cut that died goes; making ours now reports a folder we cannot write to (Windows' own
    // words) before the whole span is read.
    let tmps = cut_tmps(src, span);
    for tmp in &tmps {
        let _ = std::fs::remove_file(tmp);
    }
    std::fs::File::create(&tmps[0]).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&tmps[0]);
    let cache = std::env::temp_dir();
    let own = [
        ("vo", "null".to_owned()),
        ("ao", "null".to_owned()),
        ("hwdec", "no".to_owned()),
        ("pause", "yes".to_owned()),
        ("sub-auto", "no".to_owned()),
        ("cache", "yes".to_owned()),
        ("cache-on-disk", "yes".to_owned()),
        ("demuxer-cache-dir", cache.to_string_lossy().into_owned()),
        // Only a cap, never reached: the span is at most the whole file plus mpv's per-packet bookkeeping. The packets
        // go to disk, not memory.
        ("demuxer-max-bytes", (2 * size + (64 << 20)).to_string()),
        ("cache-secs", (span[1] - span[0] + 5.0).to_string()),
    ];
    let options: Vec<(&str, String)> = QUIET.iter().map(|&(k, v)| (k, v.to_owned())).chain(own).collect();
    let m = Mpv::new(&options)?;
    let r = cut_with(m, src, size, span, aid, sid, cancel, progress);
    unsafe { (api().mpv_terminate_destroy)(m.0) };
    // A temp file mpv still held (a check cancelled or timed out while opening it) can go only now.
    if !matches!(r, Ok(Some(_))) {
        for tmp in &tmps {
            let _ = std::fs::remove_file(tmp);
        }
    }
    r
}

#[allow(clippy::too_many_arguments)]
fn cut_with(m: Mpv, src: &Path, size: u64, [a, b]: [f64; 2], aid: &str, sid: &str, cancel: &AtomicBool, mut progress: impl FnMut(Option<f64>)) -> Result<Option<PathBuf>, String> {
    // A negative start counts from the end.
    let r = m.command(&["loadfile", &src.to_string_lossy(), "replace", "-1", &format!("start={},aid={aid},sid={sid}", a.max(0.0))]);
    if r < 0 {
        return Err(mpv::err(r));
    }
    let (mut restarted, mut grew, mut dur) = (false, (f64::NEG_INFINITY, Instant::now()), None);
    loop {
        if cancel.load(Relaxed) {
            return Ok(None);
        }
        let e = unsafe { &*(api().mpv_wait_event)(m.0, 0.1) };
        match e.event_id {
            mpv::EV_PLAYBACK_RESTART => {
                if !restarted {
                    dur = m.get("duration").and_then(|d| d.parse::<f64>().ok());
                    let dir = src.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
                    if let (Some(n), Some(cache), Some(here)) = (need(size, [a, b], dur), disk(&std::env::temp_dir()), disk(dir))
                        && let Some(want) = short(n, cache, here)
                    {
                        return Err(t!("diskte yeterli yer yok ({} gerekli)", size_text(want)));
                    }
                }
                // Opening (a sleeping disk, a slow share) is not a stall.
                (restarted, grew.1) = (true, Instant::now());
            }
            mpv::EV_END_FILE | mpv::EV_SHUTDOWN => {
                let code = if e.event_id == mpv::EV_END_FILE { unsafe { (*(e.data as *const mpv::EventEndFile)).error } } else { 0 };
                return Err(if code < 0 { mpv::err(code) } else { t("video okunamadı").to_owned() });
            }
            _ => {}
        }
        // Read until the cache holds `b` or stops reading (the file ended, or the read-ahead is met).
        let end = restarted.then(|| m.get("demuxer-cache-time")?.parse::<f64>().ok()).flatten();
        if let Some(end) = end {
            if end >= b || m.get("demuxer-cache-idle").as_deref() == Some("yes") {
                break;
            }
            progress(Some(filled(end, [a, b])));
            if end > grew.0 {
                grew = (end, Instant::now());
            }
        }
        if grew.1.elapsed() > if restarted { STALL } else { LOAD } {
            return Err(t("video okunamadı").to_owned());
        }
    }
    progress(None);
    let mut why = String::new();
    // A container that cannot hold these codecs (H.264 in WebM, say) fails to start writing: then Matroska.
    for tmp in cut_tmps(src, [a, b]) {
        let r = m.command_async(DUMP, &["dump-cache", &a.to_string(), &b.to_string(), &tmp.to_string_lossy()]);
        if r < 0 {
            why = mpv::err(r);
            continue;
        }
        let mut aborted = false;
        let reply = loop {
            let e = unsafe { &*(api().mpv_wait_event)(m.0, 0.1) };
            if e.event_id == mpv::EV_COMMAND_REPLY && e.reply_userdata == DUMP {
                break e.error;
            }
            if cancel.load(Relaxed) && !std::mem::replace(&mut aborted, true) {
                unsafe { (api().mpv_abort_async_command)(m.0, DUMP) };
            }
        };
        // dump-cache only logs a failed write (a full disk, say) and still succeeds: the file is opened to see it whole.
        let checked = reply >= 0 && !cancel.load(Relaxed) && std::fs::metadata(&tmp).is_ok_and(|f| f.len() > 0) && whole(length(m, &tmp, cancel), [a, b], dur);
        if checked && !cancel.load(Relaxed) {
            let r = settle(&tmp, src, &cut_label([a, b]));
            if r.is_err() {
                let _ = std::fs::remove_file(&tmp);
            }
            return r.map(Some);
        }
        let _ = std::fs::remove_file(&tmp);
        if cancel.load(Relaxed) {
            return Ok(None);
        }
        if reply >= 0 {
            return Err(t("yazılan dosya eksik").to_owned());
        }
        why = mpv::err(reply);
    }
    Err(why)
}

/// The length of `file` opened on `m` without a cache, None when it does not open. A file that opened is let go
/// again (so it can be renamed); one still opening on cancel or timeout only when the core is destroyed (`cut`).
fn length(m: Mpv, file: &Path, cancel: &AtomicBool) -> Option<f64> {
    if m.command(&["loadfile", &file.to_string_lossy(), "replace", "-1", "cache=no"]) < 0 {
        return None;
    }
    let (until, mut started) = (Instant::now() + LOAD, false);
    while Instant::now() < until && !cancel.load(Relaxed) {
        // The span's own END_FILE comes before this file's START_FILE.
        match unsafe { (*(api().mpv_wait_event)(m.0, 0.1)).event_id } {
            mpv::EV_START_FILE => started = true,
            mpv::EV_END_FILE if started => return None,
            mpv::EV_PLAYBACK_RESTART if started => {
                let got = m.get("duration").and_then(|d| d.parse().ok());
                m.command(&["stop"]);
                let until = Instant::now() + Duration::from_secs(5);
                while Instant::now() < until && unsafe { (*(api().mpv_wait_event)(m.0, 0.1)).event_id } != mpv::EV_END_FILE {}
                return got;
            }
            mpv::EV_SHUTDOWN => return None,
            _ => {}
        }
    }
    None
}

/// Gives the checked cut its name beside the source, never over a file that appeared since `beside` looked.
fn settle(tmp: &Path, src: &Path, label: &str) -> Result<PathBuf, String> {
    use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, ERROR_FILE_EXISTS, ERROR_SHARING_VIOLATION};
    use windows::Win32::Storage::FileSystem::{MOVE_FILE_FLAGS, MoveFileExW};
    let ext = tmp.extension().unwrap_or_default().to_string_lossy();
    let (mut why, mut busy) = (String::new(), 0);
    for _ in 0..15 {
        let out = beside(src, label, &ext);
        // Without MOVEFILE_REPLACE_EXISTING: a name taken in between fails instead of being replaced.
        let r = unsafe { MoveFileExW(&windows::core::HSTRING::from(tmp), &windows::core::HSTRING::from(out.as_path()), MOVE_FILE_FLAGS(0)) };
        let Err(e) = r else { return Ok(out) };
        let is = |code: windows::Win32::Foundation::WIN32_ERROR| e.code() == code.to_hresult();
        why = e.message();
        if is(ERROR_ALREADY_EXISTS) || is(ERROR_FILE_EXISTS) {
            continue;
        }
        // Explorer's thumbnailer or an antivirus may hold the fresh file for a moment.
        if (is(ERROR_SHARING_VIOLATION) || is(ERROR_ACCESS_DENIED)) && busy < 5 {
            busy += 1;
            std::thread::sleep(Duration::from_millis(200));
            continue;
        }
        break;
    }
    Err(why)
}

impl Video {
    /// Sends an mpv command without waiting (the only kind allowed on the GL thread); nothing without a player.
    pub fn send(&self, args: &[&str]) {
        if let Some(p) = &self.player {
            p.mpv.command_async(0, args);
        }
    }

    fn toggle_pause(&self) {
        if self.state.eof {
            // At the end (keep-open) play starts over.
            self.send(&["seek", "0", "absolute"]);
            self.send(&["set", "pause", "no"]);
        } else {
            self.send(&["cycle", "pause"]);
        }
    }

    fn set_volume(&self, v: f64) {
        self.send(&["set", "volume", &format!("{:.0}", v.clamp(0.0, 100.0))]);
    }

    fn toggle_repeat(&mut self) {
        self.repeat = !self.repeat;
        self.send(&["set", "loop-file", if self.repeat { "inf" } else { "no" }]);
    }

    /// Stops playback so mpv lets go of `path`; `video_frame` then sends it to the Recycle Bin.
    pub(super) fn delete_after_stop(&mut self, path: PathBuf) {
        // No resume position is written for a file about to be gone (see `leave_video`).
        self.state.loaded = false;
        self.deleting = Some((path, self.state.ends, Instant::now()));
        self.send(&["stop"]);
    }
}

/// "1×", "1,25×": Turkish decimals.
fn speed_label(speed: f64) -> String {
    format!("{speed}×").replace('.', ",")
}

/// The big round play/pause button: a light disc in a thin accent ring.
fn play_button(ui: &mut egui::Ui, center: Pos2, playing: bool) -> egui::Response {
    let p = theme::pal(ui);
    let (glyph, tip) = if playing { (PAUSE, t("Duraklat (Boşluk)")) } else { (PLAY, t("Oynat (Boşluk)")) };
    let resp = ui.interact(Rect::from_center_size(center, Vec2::splat(PLAY_D)), ui.scope_id().with("play"), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tip));
    let h = ui.ctx().animate_bool_responsive(resp.id.with("hover"), resp.hovered());
    let fill = if resp.is_pointer_button_down_on() { Color32::from_gray(200) } else { Color32::WHITE.lerp_to_gamma(Color32::from_gray(222), h) };
    let painter = ui.painter();
    painter.circle_stroke(center, PLAY_D / 2.0 - 1.0, Stroke::new(2.0, p.accent));
    painter.circle_filled(center, PLAY_D / 2.0 - 4.0, fill);
    // The triangle's weight sits left of its box: nudged right, it looks centered.
    let nudge = if playing { 0.0 } else { 1.5 };
    painter.text(center + vec2(nudge, 0.0), egui::Align2::CENTER_CENTER, glyph, FontId::proportional(TRANSPORT), Color32::from_gray(20));
    if resp.has_focus() {
        painter.circle_stroke(center, PLAY_D / 2.0 + 2.0, Stroke::new(2.0, p.text));
    }
    resp.on_hover_text(tip)
}

/// What a control of the overlay asked for, done once drawing is over.
#[derive(Clone, Copy, PartialEq)]
enum Act {
    Prev,
    Next,
    Back,
    Forward,
    Repeat,
    Shot,
    Rotate,
    Reveal,
    Delete,
    AddSubs,
    MarkStart,
    MarkEnd,
    Cut,
    ClearMarks,
}

fn toggle_fullscreen(ctx: &egui::Context) {
    ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(!fullscreen(ctx)));
}

/// Lets the display sleep again unless `on` (playing). Per thread: always called from the UI thread.
fn keep_awake(on: bool) {
    use windows::Win32::System::Power::*;
    let flags = if on { ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED } else { ES_CONTINUOUS };
    unsafe { SetThreadExecutionState(flags) };
}

impl App {
    pub(super) fn on_video(&self) -> bool {
        self.img.is_none() && self.path.as_deref().is_some_and(is_video)
    }

    /// Shows the video at `path` instead of the current file.
    pub(super) fn play(&mut self, path: PathBuf) {
        self.unshow();
        self.panel = false;
        self.path = Some(path.clone());
        self.video.load = Some(path);
        self.video.shown = false;
    }

    /// Before the shown video is replaced: remembers where a long one was left, or forgets it when watched to the end.
    pub(super) fn leave_video(&mut self) {
        let (s, Some(path)) = (&self.video.state, self.path.as_deref()) else { return };
        if !self.on_video() || !self.settings.video_resume || s.dur <= LONG || !s.loaded {
            return;
        }
        let Some(file) = resume_file() else { return };
        let pos = (s.pos > 10.0 && s.pos < s.dur - 20.0).then_some(s.pos);
        let text = std::fs::read_to_string(&file).unwrap_or_default();
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(file, remember(&text, &key(path), pos));
    }

    /// Stops a playing video when a photo replaces it.
    pub(super) fn stop_video(&mut self) {
        if self.on_video() {
            self.leave_video();
            self.video.send(&["stop"]);
            self.video.state.loaded = false;
        }
    }

    /// First in every frame: makes the player when a video waits for it, starts that video,
    /// takes in what mpv reported and keeps the display awake while a video plays.
    pub(super) fn video_frame(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        let v = &mut self.video;
        if v.load.is_some()
            && v.player.is_none()
            && v.err.is_none()
            && let Some(gp) = v.gl_proc.clone()
        {
            let made = core(&self.settings).and_then(|m| Player::new(ctx, frame, gp, m));
            match made {
                Ok(p) => v.player = Some(p),
                Err(e) => v.err = Some(e),
            }
        }
        let Some(p) = &mut v.player else { return };
        if std::mem::take(&mut p.swap) {
            unsafe { (api().mpv_render_context_report_swap)(p.rc) };
        }
        if let Some(path) = v.load.take() {
            let mut opts = format!("sid={}", if self.settings.video_subs { "auto" } else { "no" });
            let resume = resume_file().and_then(|f| std::fs::read_to_string(f).ok()).and_then(|t| recall(&t, &key(&path)));
            if let Some(pos) = resume.filter(|_| self.settings.video_resume) {
                opts += &format!(",start={pos}");
                self.status = t!("Kaldığın yerden devam ediliyor: {}", clock(pos));
            }
            p.state.lock().unwrap_or_else(|e| e.into_inner()).loaded = false;
            (p.drawn, p.stamped) = (false, false);
            // A new file plays even if the last one was paused, and upright even if the last one was turned.
            p.mpv.command_async(0, &["set", "pause", "no"]);
            p.mpv.command_async(0, &["set", "video-rotate", "0"]);
            // The last file's cut marks and their preview loop do not apply to this one.
            p.mpv.command_async(0, &["set", "ab-loop-a", "no"]);
            p.mpv.command_async(0, &["set", "ab-loop-b", "no"]);
            v.cut = [None; 2];
            p.mpv.command_async(0, &["loadfile", &path.to_string_lossy(), "replace", "-1", &opts]);
        }
        {
            let mut s = p.state.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(note) = s.note.take() {
                self.status = note;
            }
            v.state = s.clone();
        }
        v.shown = p.drawn;
        if p.drawn && !std::mem::replace(&mut p.stamped, true) {
            bench::stamp("first video frame");
        }
        if bench::on() {
            // What the track menus would show: a(udio)/s(ub) id, * when selected.
            let tracks = v.state.tracks.iter().map(|t| format!(" {}{}{}", if t.sub { 's' } else { 'a' }, t.id, if t.on { "*" } else { "" }));
            bench::changed(format!("tracks{} |", tracks.collect::<String>()));
        }
        let on = self.img.is_none() && self.path.as_deref().is_some_and(is_video) && !v.state.paused && !v.state.eof;
        if on != v.awake {
            v.awake = on;
            keep_awake(on);
        }
        if let Some((_, ends, since)) = &v.deleting
            && (v.state.ends > *ends || since.elapsed() > Duration::from_secs(3))
            && let Some((path, ..)) = v.deleting.take()
        {
            self.trash(path);
        }
    }

    /// Whether the overlays show: always while paused, loading, pointed at or with a popup open; while playing until
    /// 2.5 s pass without mouse or key activity, then they hide with the cursor (in a window too, not only fullscreen).
    pub(super) fn bars_shown(&mut self, ctx: &egui::Context) -> bool {
        let screen = ctx.content_rect();
        let now = Instant::now();
        let moved = *self.video.moved.get_or_insert(now);
        let over = ctx.pointer_hover_pos().is_some_and(|p| p.y < screen.top() + theme::BAR || p.y > screen.bottom() - BOTTOM_H);
        let active = ctx.input(|i| {
            i.pointer.delta() != Vec2::ZERO || i.pointer.any_down() || i.events.iter().any(|e| matches!(e, egui::Event::Key { pressed: true, .. }))
        });
        let v = &self.video;
        let still = v.state.paused || v.state.eof || !v.shown || v.err.is_some();
        if active || over || still || v.vol_open || egui::Popup::is_any_open(ctx) || bench::poked() {
            self.video.moved = Some(now);
            return true;
        }
        let left = HIDE_AFTER.saturating_sub(now - moved);
        if left.is_zero() {
            ctx.set_cursor_icon(CursorIcon::None);
            return false;
        }
        ctx.request_repaint_after(left);
        true
    }

    /// The top bar and the controls, each on a dark gradient over the video, faded in by `t` (0..=1). Dark in both
    /// themes: they sit on the picture, not on the window.
    pub(super) fn video_overlay(&mut self, ctx: &egui::Context, t: f32) {
        let screen = ctx.content_rect();
        let dark = ctx.style_of(egui::Theme::Dark);
        let top = Rect::from_min_size(screen.min, vec2(screen.width(), theme::BAR));
        let bottom = Rect::from_min_max(pos2(screen.left(), screen.bottom() - BOTTOM_H), screen.max);
        // Without mpv there is nothing to control; the canvas says why.
        let parts = if self.video.err.is_some() { 1 } else { 2 };
        for (id, rect) in [("ust", top), ("alt", bottom)].into_iter().take(parts) {
            egui::Area::new(egui::Id::unique(("video overlay", id))).fixed_pos(rect.min).order(egui::Order::Middle).show(ctx, |ui| {
                ui.set_style(dark.clone());
                ui.multiply_opacity(t);
                // The whole band, so a click between buttons does not reach the video under it.
                ui.set_min_size(rect.size());
                if id == "ust" {
                    theme::scrim(ui.painter(), rect.with_max_y(rect.bottom() + FADE_H), &[(0.0, 0.55), (0.35, 0.42), (0.7, 0.14), (1.0, 0.0)]);
                    ui.scope_builder(egui::UiBuilder::new().max_rect(rect.shrink2(vec2(theme::S, 0.0))), |ui| self.bar(ui));
                } else {
                    // Opaque enough under the time labels that white text keeps 5:1 on a white frame.
                    let stops = [(0.0, 0.0), (0.2, 0.12), (0.36, 0.5), (0.48, 0.68), (1.0, 0.8)];
                    theme::scrim(ui.painter(), rect.with_min_y(rect.top() - FADE_H), &stops);
                    ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| self.video_strip(ui));
                }
            });
        }
    }

    /// Two rows, as Windows' Media Player: elapsed time, the seek line and the time left (click: the length); then the
    /// title on the left, the transport centered on the window, and tracks, volume, speed, fullscreen and more on the right.
    /// As the window narrows the title shortens, then speed, the skip buttons, repeat and previous/next drop out, in
    /// that order, so nothing overlaps (`level`); the keys still do what the dropped buttons did.
    pub(super) fn video_strip(&mut self, ui: &mut egui::Ui) {
        let st = self.video.state.clone();
        let ctx = ui.ctx().clone();
        let p = theme::pal(ui);
        let r = ui.max_rect();
        let (left, right, cx) = (r.left() + theme::L, r.right() - theme::L, r.center().x);
        let small = FontId::proportional(12.0);

        // Both times in cells as wide as the longest they can get, so the line does not jump.
        let y = r.top() + 20.0;
        let zeros = |s: String| s.replace(|c: char| c.is_ascii_digit(), "0");
        let cell = ui.painter().layout_no_wrap(zeros(format!("−{}", clock(st.dur))), small.clone(), p.text).size().x;
        ui.painter().text(pos2(left, y), egui::Align2::LEFT_CENTER, clock(st.pos), small.clone(), p.text);
        let total = self.video.total;
        let end = if total { clock(st.dur) } else { format!("−{}", clock(st.dur - st.pos)) };
        let end_rect = Rect::from_min_max(pos2(right - cell, y - 12.0), pos2(right, y + 12.0));
        let resp = ui.interact(end_rect.expand(4.0), ui.scope_id().with("end"), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &end));
        ui.painter().text(pos2(right, y), egui::Align2::RIGHT_CENTER, &end, small, if resp.hovered() { p.accent } else { p.text });
        if resp.on_hover_text(if total { t("Kalan süreyi göster") } else { t("Toplam süreyi göster") }).clicked() {
            self.video.total = !total;
        }
        self.seek_bar(ui, Rect::from_x_y_ranges(left + cell + theme::M..=right - cell - theme::M, y - 10.0..=y + 10.0), &st);

        let y = r.bottom() - 34.0;
        let speed = speed_label(st.speed);
        let speed_w = ui.painter().layout_no_wrap(speed.clone(), FontId::proportional(14.0), p.text).size().x + 2.0 * theme::M;
        let audio = st.tracks.iter().filter(|t| !t.sub).count() > 1;
        // Subtitles, volume, fullscreen and more always; audio with a choice; speed until level 1.
        let right_w = |level: usize| (4 + audio as usize) as f32 * (BTN + GAP) - GAP + if level < 1 { speed_w + GAP } else { 0.0 };
        // Transport slots left and right of play: skips until level 2, repeat until 3, previous/next until 4.
        let slots = |level: usize| {
            let (skip, files, repeat) = ((level < 2) as usize, (level < 4) as usize, (level < 3) as usize);
            (skip + files, skip + files + repeat)
        };
        let slot = |i: usize| PLAY_D / 2.0 + 2.0 * GAP + BTN / 2.0 + i as f32 * (BTN + GAP);
        let reach = |n: usize| if n == 0 { PLAY_D / 2.0 } else { slot(n - 1) + BTN / 2.0 };
        let level = (0..4).find(|&l| cx + reach(slots(l).1) + theme::XL <= right - right_w(l)).unwrap_or(4);

        // The title in what is left on the left, dropped when too short to read.
        let room = cx - reach(slots(level).0) - theme::XL - left;
        let name = self.path.as_deref().and_then(Path::file_stem).unwrap_or_default().to_string_lossy().into_owned();
        if room >= 48.0 {
            let mut job = egui::text::LayoutJob::simple_singleline(name.clone(), FontId::proportional(14.0), p.text);
            job.wrap = egui::text::TextWrapping::truncate_at_width(room);
            let galley = ui.painter().layout_job(job);
            let rect = Rect::from_min_size(pos2(left, y - galley.size().y / 2.0), galley.size());
            ui.painter().galley(rect.min, galley.clone(), p.text);
            if galley.elided {
                ui.interact(rect, ui.scope_id().with("title"), Sense::hover()).on_hover_text(&name);
            }
        }

        let button = |ui: &mut egui::Ui, x: f32, glyph: &str, tip: &str, px: f32, on: bool, enabled: bool| {
            let tint = on.then_some(p.accent);
            ui.put(Rect::from_center_size(pos2(x, y), Vec2::splat(BTN)), |ui: &mut egui::Ui| {
                ui.add_enabled(enabled, Btn::icon(glyph, tip).size(BTN).glyph(px).tint(tint))
            })
        };
        let mut act = None;
        let (skip, files, repeat) = (level < 2, level < 4, level < 3);
        let many = self.files.len() > 1;
        let lone = t("Klasörde başka fotoğraf ya da video yok");
        let back = [(skip, BACK_10, t("10 sn geri (J)"), Act::Back), (files, PREV_FILE, t("Önceki dosya (PageUp)"), Act::Prev)];
        let ahead = [
            (skip, FORWARD_30, t("30 sn ileri (L)"), Act::Forward),
            (files, NEXT_FILE, t("Sonraki dosya (PageDown)"), Act::Next),
            (repeat, REPEAT, if self.video.repeat { t("Tekrarı kapat") } else { t("Tekrarla") }, Act::Repeat),
        ];
        for (side, slots) in [(-1.0, &back[..]), (1.0, &ahead[..])] {
            for (i, &(_, glyph, tip, a)) in slots.iter().filter(|s| s.0).enumerate() {
                let enabled = many || !matches!(a, Act::Prev | Act::Next);
                let on = a == Act::Repeat && self.video.repeat;
                if button(ui, cx + side * slot(i), glyph, tip, TRANSPORT, on, enabled).on_hover_text(tip).on_disabled_hover_text(lone).clicked() {
                    act = Some(a);
                }
            }
        }
        if play_button(ui, pos2(cx, y), !(st.paused || st.eof)).clicked() {
            self.video.toggle_pause();
        }

        // The right-hand cluster, from the right edge leftwards.
        let mut x = right - BTN / 2.0;
        let mut next = |w: f32| {
            let c = x + BTN / 2.0 - w / 2.0;
            x -= w + GAP;
            c
        };
        let more = button(ui, next(BTN), MORE, t("Diğer"), SIDE, false, true).on_hover_text(t("Diğer"));
        if bench::wants("more") {
            egui::Popup::open_id(&ctx, egui::Popup::default_response_id(&more));
        } else if bench::wants("bars") {
            egui::Popup::close_id(&ctx, egui::Popup::default_response_id(&more));
        }
        let v = &mut self.video;
        // In the smallest windows the menu is taller than the room above its button: it scrolls there.
        let room = (y - BTN / 2.0 - GAP - ctx.content_rect().top() - 2.0 * theme::L).max(120.0);
        egui::Popup::menu(&more).gap(GAP).show(|ui| {
            egui::ScrollArea::vertical().max_height(room).show(ui, |ui| {
                ui.set_min_width(240.0);
                if level >= 1 {
                    // The speed button dropped out of the bar: its choices come here.
                    let mut i = SPEEDS.iter().position(|s| (s - st.speed).abs() < 0.01).unwrap_or(2);
                    let items: Vec<String> = SPEEDS.iter().map(|s| speed_label(*s)).collect();
                    let items: Vec<(&str, &str)> = items.iter().map(|s| ("", s.as_str())).collect();
                    if theme::segmented(ui, ui.available_width(), &items, &mut i, false) {
                        v.send(&["set", "speed", &SPEEDS[i].to_string()]);
                    }
                }
                if level >= 3 && theme::menu_item(ui, t("Tekrarla"), Some(v.repeat), "").clicked() {
                    act = Some(Act::Repeat);
                }
                for (label, key, a) in [(t("Kareyi kaydet"), "S", Act::Shot), (t("Videoyu döndür"), "", Act::Rotate), (t("Klasörde göster"), "", Act::Reveal)] {
                    if theme::menu_item(ui, label, None, key).clicked() {
                        act = Some(a);
                    }
                }
                ui.separator();
                let running = v.cutting.is_some();
                let writing = v.cutting.as_ref().is_some_and(|c| c.writing.load(Relaxed));
                let save = if writing { t("Kesit yazılıyor…") } else if running { t("Kesiti iptal et") } else { t("Kesiti kaydet") };
                let items = [
                    (t("Başlangıcı işaretle"), "I", Act::MarkStart, true),
                    (t("Bitişi işaretle"), "O", Act::MarkEnd, true),
                    (save, "", Act::Cut, !writing && (running || span(v.cut).is_some())),
                    (t("İşaretleri temizle"), "", Act::ClearMarks, v.cut != [None; 2]),
                ];
                // The rows are as wide as their ui's content so far: each child ui starts as wide as the menu.
                let width = ui.min_rect().width();
                for (label, key, a, enabled) in items {
                    let row = ui.add_enabled_ui(enabled, |ui| {
                        ui.set_min_width(width);
                        theme::menu_item(ui, label, None, key)
                    });
                    if row.inner.clicked() {
                        act = Some(a);
                    }
                }
                ui.separator();
                if theme::danger_item(ui, t("Sil"), t("Delete")).clicked() {
                    act = Some(Act::Delete);
                }
            });
        });
        let full = fullscreen(&ctx);
        let tip = if full { t("Tam ekrandan çık (F)") } else { t("Tam ekran (F)") };
        if button(ui, next(BTN), if full { EXIT_FULLSCREEN } else { FULLSCREEN }, tip, SIDE, false, true).on_hover_text(tip).clicked() {
            toggle_fullscreen(&ctx);
        }
        if level < 1 {
            let rect = Rect::from_center_size(pos2(next(speed_w), y), vec2(speed_w, BTN));
            let speed = ui.put(rect, Btn::new(theme::Kind::Ghost, "", &speed).size(BTN)).on_hover_text(t("Oynatma hızı ([ ve ])"));
            egui::Popup::menu(&speed).gap(GAP).show(|ui| {
                ui.set_min_width(120.0);
                for s in SPEEDS {
                    if theme::menu_item(ui, &speed_label(s), Some((s - st.speed).abs() < 0.01), "").clicked() {
                        v.send(&["set", "speed", &s.to_string()]);
                    }
                }
            });
        }
        let vol = Rect::from_center_size(pos2(next(BTN), y), Vec2::splat(BTN));
        for sub in [false, true] {
            let tracks: Vec<&Track> = st.tracks.iter().filter(|t| t.sub == sub).collect();
            if !sub && !audio {
                continue;
            }
            let (glyph, tip) = if sub { (SUBS, t("Altyazı")) } else { (AUDIO, t("Ses parçası")) };
            let button = button(ui, next(BTN), glyph, tip, SIDE, false, true).on_hover_text(tip);
            egui::Popup::menu(&button).gap(GAP).show(|ui| {
                ui.set_min_width(200.0);
                let prop = if sub { "sid" } else { "aid" };
                if sub && theme::menu_item(ui, t("Kapalı"), Some(!tracks.iter().any(|t| t.on)), "").clicked() {
                    v.send(&["set", prop, "no"]);
                }
                for t in &tracks {
                    if theme::menu_item(ui, &t.name, Some(t.on), "").clicked() {
                        v.send(&["set", prop, &t.id.to_string()]);
                    }
                }
                if sub {
                    ui.separator();
                    if theme::menu_item(ui, t("Dosyadan ekle…"), None, "").clicked() {
                        act = Some(Act::AddSubs);
                    }
                }
            });
        }
        self.volume(ui, vol, &st);

        match act {
            Some(Act::Prev) => self.step(-1),
            Some(Act::Next) => self.step(1),
            Some(Act::Back) => self.video.send(&["seek", "-10", "relative+exact"]),
            Some(Act::Forward) => self.video.send(&["seek", "30", "relative+exact"]),
            Some(Act::Repeat) => self.video.toggle_repeat(),
            Some(Act::Shot) => self.save_frame(),
            Some(Act::Rotate) => self.video.send(&["cycle-values", "video-rotate", "90", "180", "270", "0"]),
            Some(Act::Reveal) => {
                if let Some(path) = &self.path {
                    menu::reveal(path);
                }
            }
            Some(Act::Delete) => self.delete(),
            Some(Act::AddSubs) => self.add_subtitles(),
            Some(Act::MarkStart) => self.mark(0),
            Some(Act::MarkEnd) => self.mark(1),
            Some(Act::Cut) => self.save_cut(&ctx),
            Some(Act::ClearMarks) => self.clear_marks(),
            None => {}
        }
    }

    /// A thin line, the played part in the accent color, a round thumb. Hovering shows the time under the pointer;
    /// dragging seeks to keyframes (fast enough to follow the mouse), letting go or a click to the exact frame.
    fn seek_bar(&self, ui: &mut egui::Ui, rect: Rect, st: &State) {
        let p = theme::pal(ui);
        let resp = ui.interact(rect, ui.scope_id().with("seek"), Sense::click_and_drag());
        let dur = st.dur.max(0.0);
        let (x0, x1) = (rect.left(), rect.right());
        let at = |x: f32| egui::remap_clamp(x, x0..=x1, 0.0..=dur as f32) as f64;
        let mut pos = st.pos.clamp(0.0, dur);
        if let Some(pointer) = resp.interact_pointer_pos() {
            pos = at(pointer.x);
        }
        if resp.dragged() && ui.input(|i| i.pointer.delta().x != 0.0) {
            self.video.send(&["seek", &format!("{pos:.3}"), "absolute+keyframes"]);
        }
        if resp.drag_stopped() || resp.clicked() {
            self.video.send(&["seek", &format!("{pos:.3}"), "absolute+exact"]);
        }
        resp.widget_info(|| egui::WidgetInfo::slider(true, pos, t("Konum")));
        let h = ui.ctx().animate_bool_responsive(resp.id.with("hover"), resp.hovered() || resp.dragged());
        let (y, half) = (rect.center().y, 1.0 + h);
        let at_x = |secs: f64| if dur > 0.0 { egui::remap_clamp(secs as f32, 0.0..=dur as f32, x0..=x1) } else { x0 };
        let x = at_x(pos);
        let painter = ui.painter();
        painter.rect_filled(Rect::from_x_y_ranges(x0..=x1, y - half..=y + half), half, Color32::from_white_alpha(80));
        // The cut's marks: a band between them under the played part, a tick at each.
        if let Some([a, b]) = span(self.video.cut) {
            painter.rect_filled(Rect::from_x_y_ranges(at_x(a)..=at_x(b), y - half - 2.0..=y + half + 2.0), 2.0, p.accent.gamma_multiply(0.45));
        }
        for mark in self.video.cut.into_iter().flatten() {
            painter.rect_filled(Rect::from_center_size(pos2(at_x(mark), y), vec2(2.0, 14.0)), 1.0, Color32::WHITE);
        }
        painter.rect_filled(Rect::from_x_y_ranges(x0..=x, y - half..=y + half), half, p.accent);
        painter.circle_filled(pos2(x, y), 6.0 + h, Color32::WHITE);
        painter.circle_filled(pos2(x, y), 3.5 + h, p.accent);
        if resp.has_focus() {
            painter.circle_stroke(pos2(x, y), 10.0, Stroke::new(2.0, p.accent));
        }
        // The time under the pointer, above the line.
        if let Some(at_x) = resp.hover_pos().map(|p| p.x) {
            let painter = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("seek time")));
            let galley = painter.layout_no_wrap(clock(at(at_x)), FontId::proportional(12.0), p.text);
            let tip = Rect::from_center_size(pos2(at_x, rect.top() - 14.0), galley.size() + vec2(16.0, 8.0));
            painter.rect(tip, theme::R_SMALL, p.card, Stroke::new(1.0, p.border), StrokeKind::Inside);
            painter.galley(tip.center() - galley.size() / 2.0, galley, p.text);
        }
    }

    /// The volume icon (its bars follow the level; a click mutes) and, while the pointer is on it or near, a small
    /// slider above it.
    fn volume(&mut self, ui: &mut egui::Ui, rect: Rect, st: &State) {
        let p = theme::pal(ui);
        let glyph = if st.mute || st.volume <= 0.0 { MUTE } else { VOLUME[((st.volume / 34.0) as usize).min(2)] };
        let tip = if st.mute { t("Sesi aç (M)") } else { t("Sesi kapat (M)") };
        let resp = ui.put(rect, Btn::icon(glyph, tip).size(BTN).glyph(SIDE));
        if resp.clicked() {
            self.video.send(&["cycle", "mute"]);
        }
        let ctx = ui.ctx().clone();
        let id = egui::Id::unique("volume popup");
        let now = ctx.input(|i| i.time);
        let near = ctx.pointer_hover_pos().is_some_and(|at| ctx.memory(|m| m.area_rect(id)).is_some_and(|r| r.expand(GAP * 2.0).contains(at)));
        let v = &mut self.video;
        // Held open while its slider is dragged, even past its edge.
        let dragging = v.vol_open && ctx.input(|i| i.pointer.primary_down());
        if resp.hovered() || near || dragging || bench::wants("volume") {
            v.vol_until = now + 0.4;
        } else if now < v.vol_until {
            ctx.request_repaint_after(Duration::from_secs_f64(v.vol_until - now));
        }
        v.vol_open = now < v.vol_until;
        if !v.vol_open {
            return;
        }
        egui::Area::new(id)
            .order(egui::Order::Foreground)
            .pivot(egui::Align2::CENTER_BOTTOM)
            .fixed_pos(rect.center_top() - vec2(0.0, GAP))
            .show(&ctx, |ui| {
                ui.set_style(ctx.style_of(egui::Theme::Dark));
                Frame::popup(ui.style()).inner_margin(Margin { left: 12, right: 8, top: 4, bottom: 4 }).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let mut vol = st.volume;
                        if theme::slider(ui, &mut vol, 0.0..=100.0, 120.0, None, true).accessible_name(t("Ses düzeyi")).changed() {
                            v.set_volume(vol);
                        }
                        ui.add_sized([28.0, 24.0], egui::Label::new(RichText::new(format!("{vol:.0}")).color(p.text).size(12.0)));
                    });
                });
            });
    }

    /// Picks a subtitle file and turns it on.
    fn add_subtitles(&mut self) {
        let mut dialog = rfd::FileDialog::new().add_filter(t("Altyazı"), &["srt", "ass", "ssa", "vtt", "sub", "sup"]);
        if let Some(dir) = self.path.as_deref().and_then(Path::parent) {
            dialog = dialog.set_directory(dir);
        }
        if let Some(file) = dialog.pick_file() {
            self.video.send(&["sub-add", &file.to_string_lossy(), "select"]);
        }
    }

    /// The video scaled to fit the window (mpv keeps its aspect and fills the rest black). Click pauses, double-click
    /// goes fullscreen, the wheel sets the volume.
    pub(super) fn video_canvas(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let rect = ui.available_rect_before_wrap();
        let resp = ui.allocate_rect(rect, Sense::click());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0, Color32::BLACK);
        let ppp = ui.ctx().pixels_per_point();
        let px = [(rect.width() * ppp).round() as i32, (rect.height() * ppp).round() as i32];
        let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        let loaded = self.video.state.loaded;
        // Two centered lines; always on black, so always light text.
        let message = |text: &str, detail: &str| {
            let p = theme::of(true);
            let wrap = |text: &str, font, color| {
                let mut job = egui::text::LayoutJob::simple(text.to_owned(), font, color, (rect.width() - 2.0 * theme::XL).max(100.0));
                job.halign = egui::Align::Center;
                painter.layout_job(job)
            };
            let (a, b) = (wrap(text, FontId::proportional(16.0), p.text), wrap(detail, FontId::proportional(12.0), p.text2));
            let at = rect.center() - vec2(0.0, (a.size().y + theme::S + b.size().y) / 2.0);
            painter.galley(at, a.clone(), p.text);
            painter.galley(at + vec2(0.0, a.size().y + theme::S), b, p.text2);
        };
        match (&mut self.video.player, &self.video.err, frame.gl()) {
            (Some(p), _, Some(gl)) => {
                if px[0] > 0 && px[1] > 0 {
                    p.render(gl, px, loaded);
                }
                if p.drawn {
                    painter.image(p.id, rect, whole, Color32::WHITE);
                } else if let Some(why) = &self.video.state.failed {
                    let mut c = why.chars();
                    let why: String = c.next().into_iter().flat_map(char::to_uppercase).chain(c).collect();
                    message(t("Bu video açılamadı"), &t!("{}. Oklarla başka bir dosyaya geçebilir ya da yenisini açabilirsin.", why));
                }
            }
            (None, Some(e), _) => {
                message(t("Video oynatılamıyor: libmpv-2.dll yüklenemedi. Fotoğraflar çalışmaya devam eder."), e);
            }
            // No OpenGL (the snapshot tests): a white stand-in for the frame, the hardest case for the overlays.
            _ => {
                let frame = Rect::from_center_size(rect.center(), vec2(16.0, 9.0) * (rect.width() / 16.0).min(rect.height() / 9.0));
                painter.rect_filled(frame, 0, Color32::from_gray(236));
                painter.text(frame.center(), egui::Align2::CENTER_CENTER, t("video karesi"), FontId::proportional(16.0), theme::of(false).text2);
            }
        }
        let ctx = ui.ctx().clone();
        // A double-click is two clicks: the pause toggles twice and stays as it was.
        if resp.clicked() {
            self.video.toggle_pause();
        }
        if resp.double_clicked() {
            toggle_fullscreen(&ctx);
        }
        if resp.hovered() {
            let notches: f32 = ui.input(|i| {
                let notches = |e: &egui::Event| match e {
                    egui::Event::MouseWheel { unit, delta, .. } => delta.y / if *unit == egui::MouseWheelUnit::Point { 50.0 } else { 1.0 },
                    _ => 0.0,
                };
                i.events.iter().map(notches).sum()
            });
            if notches != 0.0 {
                self.video.set_volume(self.video.state.volume + 5.0 * notches as f64);
            }
        }
        self.file_menu(&resp);
    }

    /// Keys while a video is shown and nothing has keyboard focus. True when one was used.
    pub(super) fn video_keys(&mut self, ctx: &egui::Context) -> bool {
        let pressed = |key| ctx.input(|i| i.key_pressed(key));
        let (v, st) = (&self.video, &self.video.state);
        let jump = if ctx.input(|i| i.modifiers.shift) { 30 } else { 5 };
        if pressed(Key::Space) || pressed(Key::K) {
            v.toggle_pause();
        } else if pressed(Key::ArrowLeft) || pressed(Key::ArrowRight) {
            let by = if pressed(Key::ArrowLeft) { -jump } else { jump };
            v.send(&["seek", &by.to_string(), "relative+exact"]);
        } else if pressed(Key::J) || pressed(Key::L) {
            // As the skip buttons; the arrows stay 5 s, the film-watcher's step.
            v.send(&["seek", if pressed(Key::J) { "-10" } else { "30" }, "relative+exact"]);
        } else if pressed(Key::ArrowUp) || pressed(Key::ArrowDown) {
            v.set_volume(st.volume + if pressed(Key::ArrowUp) { 5.0 } else { -5.0 });
        } else if pressed(Key::M) {
            v.send(&["cycle", "mute"]);
        } else if pressed(Key::F) {
            toggle_fullscreen(ctx);
        } else if pressed(Key::Escape) && fullscreen(ctx) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
        } else if (pressed(Key::Comma) || pressed(Key::Period)) && st.paused {
            v.send(&[if pressed(Key::Comma) { "frame-back-step" } else { "frame-step" }]);
        } else if pressed(Key::OpenBracket) || pressed(Key::CloseBracket) {
            let i = SPEEDS.iter().position(|s| *s >= st.speed - 0.01).unwrap_or(2);
            let i = if pressed(Key::OpenBracket) { i.saturating_sub(1) } else { (i + 1).min(SPEEDS.len() - 1) };
            v.send(&["set", "speed", &SPEEDS[i].to_string()]);
        } else if pressed(Key::S) {
            self.save_frame();
        } else if pressed(Key::I) || pressed(Key::O) {
            self.mark(pressed(Key::O) as usize);
        } else {
            return false;
        }
        true
    }

    /// Marks the start (0) or the end (1) of a cut where the video is; with both marked the span loops as a preview.
    fn mark(&mut self, end: usize) {
        // Right after a file switch `pos` is still the last video's.
        if !self.video.state.loaded || self.video.load.is_some() {
            return;
        }
        let pos = self.video.state.pos;
        self.video.cut[end] = Some(pos);
        self.status = if end == 0 { t!("Başlangıç: {}", clock(pos)) } else { t!("Bitiş: {}", clock(pos)) };
        let [a, b] = span(self.video.cut).map(|s| s.map(|t| t.to_string())).unwrap_or(["no".to_owned(), "no".to_owned()]);
        self.video.send(&["set", "ab-loop-a", &a]);
        self.video.send(&["set", "ab-loop-b", &b]);
    }

    fn clear_marks(&mut self) {
        self.video.cut = [None; 2];
        self.video.send(&["set", "ab-loop-a", "no"]);
        self.video.send(&["set", "ab-loop-b", "no"]);
    }

    /// Starts saving the marked span on its own thread (`cut`), or cancels the one running.
    pub(super) fn save_cut(&mut self, ctx: &egui::Context) {
        if let Some(c) = &self.video.cutting {
            // A write runs to its end inside mpv: the menus show "Kesit yazılıyor…" instead of a cancel then.
            if !c.writing.load(Relaxed) {
                c.cancel.store(true, Relaxed);
            }
            return;
        }
        let (Some(span), Some(src)) = (span(self.video.cut), self.path.clone()) else {
            self.status = t("Önce başlangıcı ve bitişi işaretle (I, O)").to_owned();
            return;
        };
        // The tracks the player plays; ids of tracks inside the file are the same in the cut's core.
        let on = |sub: bool| self.video.state.tracks.iter().find(|t| t.sub == sub && t.on).map(|t| t.id.to_string());
        let (aid, sid) = (on(false).unwrap_or("auto".to_owned()), on(true).unwrap_or("no".to_owned()));
        let (cancel, writing, (tx, rx), ctx) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)), mpsc::channel(), ctx.clone());
        let (stop, wrote, file) = (Arc::clone(&cancel), Arc::clone(&writing), src.clone());
        std::thread::spawn(move || {
            let say = |text: String| {
                let _ = tx.send(text);
                ctx.request_repaint();
            };
            let mut last = String::new();
            let done = cut(&file, span, &aid, &sid, &stop, |p| {
                let text = match p {
                    Some(p) => t!("Kesit hazırlanıyor… %{}", (p * 100.0) as u32),
                    None => {
                        wrote.store(true, Relaxed);
                        t("Kesit yazılıyor…").to_owned()
                    }
                };
                if text != last {
                    say(text.clone());
                    last = text;
                }
            });
            let name = |out: &Path| out.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let _ = tx.send(match done {
                Ok(Some(out)) => t!("Kesit kaydedildi: {}. Yeniden kodlanmadığı için önceki anahtar kareden başlar, birkaç saniye uzun olabilir.", name(&out)),
                Ok(None) => t("Kesit iptal edildi").to_owned(),
                Err(e) => t!("Kesit kaydedilemedi: {}", e),
            });
            // Closed before the wake-up: woken earlier, the UI could find the channel empty but open and, hidden, sleep on.
            drop(tx);
            ctx.request_repaint();
        });
        self.video.cutting = Some(Cutting { cancel, writing, news: rx, heard: Instant::now(), src, span });
    }

    /// Takes the running cut's messages into the status line; once it is done, the folder is listed anew (its file
    /// joins the arrow keys).
    pub(super) fn cut_news(&mut self) {
        let Some(c) = &mut self.video.cutting else { return };
        loop {
            match c.news.try_recv() {
                Ok(text) => (self.status, c.heard) = (text, Instant::now()),
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => {
                    (self.video.cutting, self.listed) = (None, None);
                    return;
                }
            }
        }
    }

    /// Saves the frame on screen as a PNG beside the video, never over an existing file.
    pub(super) fn save_frame(&mut self) {
        let Some(path) = &self.path else { return };
        let out = frame_name(path, self.video.state.pos);
        if let Some(p) = &self.video.player {
            p.mpv.command_async(SHOT, &["screenshot-to-file", &out.to_string_lossy(), "subtitles"]);
            self.status = t!("Kare kaydedildi: {}", out.file_name().unwrap_or_default().to_string_lossy());
        }
    }

    /// On the way out or when the window hides, on the GL thread: the player and its core are freed.
    pub(super) fn close_video(&mut self, gl: Option<&glow::Context>) {
        self.leave_video();
        if let (Some(p), Some(gl)) = (self.video.player.take(), gl) {
            self.settings.volume = self.video.state.volume.round().clamp(0.0, 100.0) as u8;
            p.close(gl);
        }
        // A confirmed delete still waiting for mpv to let go: the player is gone now, so the file can go too.
        if let Some((path, ..)) = self.video.deleting.take() {
            let _ = trash::delete(path);
        }
        // `video_frame` stops looking once the player is gone, so the display may sleep from here.
        if self.video.awake {
            keep_awake(false);
        }
        let v = &mut self.video;
        *v = Video { err: v.err.take(), gl_proc: v.gl_proc.take(), cutting: v.cutting.take(), ..Default::default() };
    }

    /// On exit: a running cut is cancelled and given time to remove its file and core, so no half-written file is left
    /// when the process ends under it: 3 s while reading, up to a minute while writing (mpv's write cannot be
    /// interrupted). Still not done, its temp file is removed if Windows lets it go.
    pub(super) fn end_cut(&mut self) {
        let Some(c) = self.video.cutting.take() else { return };
        c.cancel.store(true, Relaxed);
        let started = Instant::now();
        loop {
            match c.news.recv_timeout(Duration::from_millis(100)) {
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
                _ if started.elapsed() > Duration::from_secs(if c.writing.load(Relaxed) { 60 } else { 3 }) => break,
                _ => {}
            }
        }
        for tmp in cut_tmps(&c.src, c.span) {
            let _ = std::fs::remove_file(tmp);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extensions_are_classified() {
        for name in ["a.mp4", "b.MKV", "c d.WebM", "e.3gp", "f.mpeg"] {
            assert!(is_video(Path::new(name)) && !is_image(Path::new(name)), "{name}");
        }
        for name in ["a.jpg", "b.PNG", "noext", "mp4", "a.mp4.txt"] {
            assert!(!is_video(Path::new(name)), "{name}");
        }
    }

    #[test]
    fn clock_formats() {
        assert_eq!(clock(0.0), "0:00");
        assert_eq!(clock(65.9), "1:05");
        assert_eq!(clock(3723.0), "1:02:03");
        assert_eq!(clock(-3.0), "0:00");
        assert_eq!(clock(f64::NAN), "0:00");
    }

    #[test]
    fn resume_list_moves_to_top_drops_and_caps() {
        let text = remember("", r"C:\a.mkv", Some(125.04));
        assert_eq!(text, "125.0\tC:\\a.mkv\n");
        let text = remember(&text, r"C:\b b.mp4", Some(400.0));
        assert_eq!(recall(&text, r"C:\a.mkv"), Some(125.0));
        assert_eq!(recall(&text, r"C:\b b.mp4"), Some(400.0));
        assert_eq!(text.lines().next(), Some("400.0\tC:\\b b.mp4"));
        let text = remember(&text, r"C:\a.mkv", None);
        assert_eq!((recall(&text, r"C:\a.mkv"), text.lines().count()), (None, 1));
        assert_eq!(recall("garbage\nx\tC:\\a.mkv\n\n", r"C:\a.mkv"), None);
        let mut text = String::new();
        for i in 0..250 {
            text = remember(&text, &format!(r"C:\{i}.mp4"), Some(i as f64 + 20.0));
        }
        assert_eq!(text.lines().count(), RESUME_MAX);
        assert_eq!(recall(&text, r"C:\249.mp4"), Some(269.0));
        assert_eq!(recall(&text, r"C:\49.mp4"), None, "the oldest go first");
    }

    #[test]
    fn frame_names_never_overwrite() {
        let dir = std::env::temp_dir().join(format!("rustview-frames-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let video = dir.join("tatil.mp4");
        let first = frame_name(&video, 83.4);
        assert_eq!(first, dir.join("tatil 1.23.png"));
        std::fs::write(&first, b"x").unwrap();
        assert_eq!(frame_name(&video, 83.9), dir.join("tatil 1.23 (2).png"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn cut_names_marks_and_progress() {
        assert_eq!(beside(Path::new(r"C:\v\yaz.MOV"), &format!("{}-{}", stamp(83.4), stamp(3723.0)), &cut_ext(Path::new("yaz.MOV"))), PathBuf::from(r"C:\v\yaz 1.23-1.02.03.mov"));
        for (name, ext) in [("a.mp4", "mp4"), ("a.MKV", "mkv"), ("a.webm", "webm"), ("a.avi", "mkv"), ("a.ts", "mkv"), ("a", "mkv")] {
            assert_eq!(cut_ext(Path::new(name)), ext, "{name}");
        }
        assert_eq!(span([Some(9.0), Some(4.0)]), Some([4.0, 9.0]));
        assert_eq!(span([Some(4.0), Some(9.0)]), Some([4.0, 9.0]));
        assert_eq!(span([Some(4.0), None]), None);
        assert_eq!(span([Some(4.0), Some(4.0)]), None);
        assert_eq!(filled(3.0, [4.0, 9.0]), 0.0, "the keyframe before the start");
        assert_eq!(filled(6.5, [4.0, 9.0]), 0.5);
        assert_eq!(filled(12.0, [4.0, 9.0]), 1.0);
    }

    #[test]
    fn cut_space_length_and_temp_names() {
        let gb = 1u64 << 30;
        assert_eq!(need(gb, [10.0, 35.0], Some(100.0)), Some((gb as f64 * 0.25 * 1.1) as u64));
        assert_eq!(need(gb, [90.0, 500.0], Some(100.0)), Some((gb as f64 * 0.1 * 1.1) as u64), "up to the end");
        assert_eq!(need(gb, [10.0, 35.0], None), None, "length unknown: not checked");
        let at = |volume: &str, free: u64| (volume.to_owned(), free);
        assert_eq!(short(100, at("c:\\", 150), at("c:\\", 150)), Some(200), "one disk holds cache and file");
        assert_eq!(short(100, at("c:\\", 200), at("c:\\", 200)), None);
        assert_eq!(short(100, at("c:\\", 150), at("d:\\", 100)), None);
        assert_eq!(short(100, at("c:\\", 150), at("d:\\", 99)), Some(100));
        assert_eq!(short(100, at("c:\\", 99), at("d:\\", 150)), Some(100));
        assert!(disk(&std::env::temp_dir()).is_some_and(|(volume, free)| volume.ends_with('\\') && free > 0));

        assert!(whole(Some(4.3), [2.5, 6.5], Some(10.0)));
        assert!(whole(Some(3.1), [2.5, 6.5], Some(10.0)), "a second of slack");
        assert!(!whole(Some(2.9), [2.5, 6.5], Some(10.0)));
        assert!(whole(Some(2.6), [7.0, 20.0], Some(10.0)), "a span past the end");
        assert!(!whole(Some(2.6), [7.0, 20.0], None));
        assert!(!whole(None, [2.5, 6.5], Some(10.0)), "it did not open");

        let tmp = |name: &str| PathBuf::from(format!(r"C:\v\yaz 1.23-1.02.03.rustview-tmp.{name}"));
        assert_eq!(cut_tmps(Path::new(r"C:\v\yaz.webm"), [83.4, 3723.0]), [tmp("webm"), tmp("mkv")]);
        assert_eq!(cut_tmps(Path::new(r"C:\v\yaz.avi"), [83.4, 3723.0]), [tmp("mkv")]);
    }

    #[test]
    fn listing_skips_temp_files() {
        let dir = std::env::temp_dir().join(format!("rustview-liste-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for name in ["a.jpg", "a.rustview-tmp.jpg", "v.mp4", "v 0.02-0.06.rustview-tmp.mp4", "v 0.02-0.06.rustview-tmp.mkv"] {
            std::fs::write(dir.join(name), b"x").unwrap();
        }
        assert_eq!(siblings(&dir.join("a.jpg")), [dir.join("a.jpg"), dir.join("v.mp4")]);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_checked_cut_never_lands_on_a_taken_name() {
        let dir = std::env::temp_dir().join(format!("rustview-ad-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (src, tmp) = (dir.join("v.mp4"), dir.join("v 0.02-0.06.rustview-tmp.mp4"));
        std::fs::write(dir.join("v 0.02-0.06.mp4"), b"first").unwrap();
        std::fs::write(&tmp, b"cut").unwrap();
        assert_eq!(settle(&tmp, &src, "0.02-0.06"), Ok(dir.join("v 0.02-0.06 (2).mp4")));
        assert_eq!(std::fs::read(dir.join("v 0.02-0.06 (2).mp4")).unwrap(), b"cut");
        assert_eq!(std::fs::read(dir.join("v 0.02-0.06.mp4")).unwrap(), b"first");
        assert!(!tmp.exists());
        // Gone meanwhile: Windows' own words, not a raw HRESULT.
        let why = settle(&tmp, &src, "0.02-0.06").unwrap_err();
        assert!(!why.is_empty() && !why.contains("os error"), "{why}");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Puts libmpv-2.dll next to the test exe (target\<profile>\deps), where `mpv::load` looks.
    fn dll_here() {
        let here = std::env::current_exe().unwrap().with_file_name("libmpv-2.dll");
        if !here.exists() {
            let src = Path::new(env!("CARGO_MANIFEST_DIR")).join(r"vendor\libmpv-2.dll");
            std::fs::hard_link(&src, &here).or_else(|_| std::fs::copy(&src, &here).map(drop)).unwrap();
        }
    }

    /// A headless core: never a window or a sound.
    fn headless(extra: &[(&'static str, &str)]) -> Mpv {
        let o = QUIET.iter().chain(&[("vo", "null"), ("ao", "null")]).chain(extra).map(|&(k, v)| (k, v.to_owned()));
        Mpv::new(&o.collect::<Vec<_>>()).unwrap()
    }

    fn wait_for(m: Mpv, id: c_int) -> bool {
        let until = Instant::now() + Duration::from_secs(60);
        while Instant::now() < until {
            let e = unsafe { &*(api().mpv_wait_event)(m.0, 1.0) };
            if e.event_id == id {
                return true;
            }
        }
        false
    }

    /// A test video from mpv's encoder (no ffmpeg): a test picture with a keyframe each second and a sine tone.
    fn encode(out: &Path, secs: u32, size: &str) {
        let audio = format!("av://lavfi:sine=frequency=440:duration={secs}");
        let file = out.to_string_lossy();
        let m = headless(&[("o", &file), ("ovc", "libx264"), ("ovcopts", "g=30,preset=ultrafast"), ("vf", "format=yuv420p"), ("oac", "aac"), ("audio-files", &audio)]);
        m.command(&["loadfile", &format!("av://lavfi:testsrc2=size={size}:rate=30:duration={secs}")]);
        assert!(wait_for(m, mpv::EV_END_FILE));
        // Writes the trailer.
        unsafe { (api().mpv_terminate_destroy)(m.0) };
        assert!(std::fs::metadata(out).unwrap().len() > 0);
    }

    /// Length, track types and the video's rotation of a file, read by a headless core.
    fn probe(path: &Path) -> (f64, Vec<String>, String) {
        let m = headless(&[("pause", "yes")]);
        m.command(&["loadfile", &path.to_string_lossy()]);
        assert!(wait_for(m, mpv::EV_PLAYBACK_RESTART), "{}", path.display());
        let n: usize = m.get("track-list/count").unwrap().parse().unwrap();
        let kinds = (0..n).map(|i| m.get(&format!("track-list/{i}/type")).unwrap()).collect();
        let rotate = format!("demux {:?}, params {:?}", m.get("track-list/0/demux-rotation"), m.get("video-params/rotate"));
        let dur = m.get("duration").unwrap().parse().unwrap();
        unsafe { (api().mpv_terminate_destroy)(m.0) };
        (dur, kinds, rotate)
    }

    /// Turns the first video track of an mp4 by 90° in its `tkhd` matrix, as phones store portrait videos.
    fn rotate_mp4(path: &Path) {
        let mut b = std::fs::read(path).unwrap();
        let mut at = 0;
        while let Some(i) = b[at..].windows(4).position(|w| w == b"tkhd").map(|i| i + at) {
            // Version 0: the matrix 40 bytes after the type, width and height after it.
            let m = i + 4 + 4 + 20 + 8 + 8;
            if b[m + 36..m + 44] != [0; 8] {
                let turned: [u32; 9] = [0, 0x0001_0000, 0, 0xFFFF_0000, 0, 0, 0, 0, 0x4000_0000];
                for (k, v) in turned.iter().enumerate() {
                    b[m + 4 * k..m + 4 * k + 4].copy_from_slice(&v.to_be_bytes());
                }
                break;
            }
            at = i + 4;
        }
        std::fs::write(path, b).unwrap();
    }

    fn temp_files() -> std::collections::HashSet<std::ffi::OsString> {
        std::fs::read_dir(std::env::temp_dir()).unwrap().flatten().map(|e| e.file_name()).collect()
    }

    /// Run with `cargo test --release -- --ignored cut_probe --nocapture`: needs vendor\libmpv-2.dll.
    #[test]
    #[ignore]
    fn cut_probe() {
        dll_here();
        let dir = std::env::temp_dir().join(format!("rustview-kesit-ç-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("kaynak ş.mp4");
        encode(&src, 10, "320x240");
        let (dur, kinds, rotate) = probe(&src);
        println!("source: {dur:.2} s, {kinds:?}, rotation {rotate}");

        let before = temp_files();
        let mut seen = Vec::new();
        let started = Instant::now();
        let out = cut(&src, [2.5, 6.5], "auto", "no", &AtomicBool::new(false), |p| seen.push(p)).unwrap().unwrap();
        println!("cut in {:?}, progress {seen:?}", started.elapsed());
        assert_eq!(out, dir.join("kaynak ş 0.02-0.06.mp4"));
        assert_eq!(seen.last(), Some(&None), "writing comes last");
        let (dur, kinds, _) = probe(&out);
        println!("cut: {dur:.2} s, {kinds:?}");
        assert!((4.0..=5.5).contains(&dur), "{dur}");
        assert!(kinds.iter().any(|k| k == "video") && kinds.iter().any(|k| k == "audio"), "{kinds:?}");
        let left: Vec<_> = temp_files().difference(&before).cloned().collect();
        println!("new in %TEMP% after the cut: {left:?}");
        assert!(std::fs::read_dir(&dir).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().contains("rustview-tmp")));

        // The check before the rename: the cut is whole, the same file with its last third cut off is not.
        let (src_dur, no) = (probe(&src).0, AtomicBool::new(false));
        let short_copy = dir.join("kısa.mp4");
        let bytes = std::fs::read(&out).unwrap();
        std::fs::write(&short_copy, &bytes[..bytes.len() * 2 / 3]).unwrap();
        let m = headless(&[("pause", "yes")]);
        let (good, bad) = (length(m, &out, &no), length(m, &short_copy, &no));
        unsafe { (api().mpv_terminate_destroy)(m.0) };
        println!("length of the cut {good:?}, of its first two thirds {bad:?}");
        assert!(whole(good, [2.5, 6.5], Some(src_dur)), "{good:?}");
        assert!(!whole(bad, [2.5, 6.5], Some(src_dur)), "{bad:?}");
        std::fs::remove_file(&short_copy).unwrap();

        // The same cut again: numbered, never over the first; a temp file a dead cut left is cleared.
        let stale = cut_tmps(&src, [2.5, 6.5]).remove(0);
        std::fs::write(&stale, b"half").unwrap();
        let again = cut(&src, [2.5, 6.5], "auto", "no", &AtomicBool::new(false), |_| {}).unwrap().unwrap();
        assert_eq!(again, dir.join("kaynak ş 0.02-0.06 (2).mp4"));
        assert!(!stale.exists());

        // H.264 cannot go into WebM: the cut falls back to Matroska.
        let webm = dir.join("h264.webm");
        std::fs::copy(&src, &webm).unwrap();
        let out = cut(&webm, [2.5, 6.5], "auto", "no", &AtomicBool::new(false), |_| {}).unwrap().unwrap();
        assert_eq!(out, dir.join("h264 0.02-0.06.mkv"));
        let (dur, kinds, _) = probe(&out);
        println!("webm -> mkv: {dur:.2} s, {kinds:?}");
        assert!((4.0..=5.5).contains(&dur) && kinds.len() >= 2, "{dur} {kinds:?}");

        // A portrait phone video: is the rotation kept?
        let turned = dir.join("dik.mp4");
        std::fs::copy(&src, &turned).unwrap();
        rotate_mp4(&turned);
        println!("rotated source: {}", probe(&turned).2);
        let out = cut(&turned, [2.5, 6.5], "auto", "no", &AtomicBool::new(false), |_| {}).unwrap().unwrap();
        println!("rotated cut: {}", probe(&out).2);

        // Cancelled at once: nothing written.
        let before: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name()).collect();
        assert_eq!(cut(&src, [2.5, 6.5], "auto", "no", &AtomicBool::new(true), |_| {}), Ok(None));
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), before.len());
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A longer cut, for the process's memory and the time it takes: `-- --ignored cut_memory --nocapture`.
    #[test]
    #[ignore]
    fn cut_memory() {
        dll_here();
        let dir = std::env::temp_dir().join(format!("rustview-kesit-uzun-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("uzun.mkv");
        let started = Instant::now();
        encode(&src, 240, "1280x720");
        println!("encoded {} MB in {:?}; working set {:.0} MB", std::fs::metadata(&src).unwrap().len() >> 20, started.elapsed(), bench::working_set_mb());
        let before = temp_files();
        let (started, mut peak, mut calls) = (Instant::now(), 0f64, 0);
        let out = cut(&src, [10.0, 230.0], "auto", "no", &AtomicBool::new(false), |p| {
            peak = peak.max(bench::working_set_mb());
            calls += 1;
            if p.is_none() {
                println!("in %TEMP% while writing: {:?}", temp_files().difference(&before).collect::<Vec<_>>());
            }
        });
        let out = out.unwrap().unwrap();
        println!("cut {} MB in {:?}, {calls} progress calls; peak working set {peak:.0} MB, after {:.0} MB", std::fs::metadata(&out).unwrap().len() >> 20, started.elapsed(), bench::working_set_mb());
        let (dur, kinds, _) = probe(&out);
        println!("cut: {dur:.2} s, {kinds:?}");
        assert!((219.0..=223.0).contains(&dur), "{dur}");
        // Cancelled once writing has begun: the write is aborted and its file removed.
        let files = std::fs::read_dir(&dir).unwrap().count();
        let cancel = AtomicBool::new(false);
        let started = Instant::now();
        let r = cut(&src, [10.0, 230.0], "auto", "no", &cancel, |p| cancel.store(p.is_none(), Relaxed));
        println!("cancelled while writing after {:?}: {r:?}", started.elapsed());
        assert_eq!(r, Ok(None));
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), files);
        println!("new in %TEMP%: {:?}", temp_files().difference(&before).collect::<Vec<_>>());
        let _ = std::fs::remove_dir_all(dir);
    }
}
