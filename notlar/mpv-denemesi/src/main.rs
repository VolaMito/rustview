#![windows_subsystem = "windows"]
//! libmpv render-API spike for Bakış. Usage (see README.md):
//!   mpv-spike encode <out.mp4> <W>x<H> <seconds>
//!   mpv-spike play <file> [--late] [--full] [--skip-hidden] [--log <path>] [--mpvlog <path>]
mod mpv;

use eframe::egui;
use eframe::glow::{self, HasContext};
use mpv::{Mpv, api};
use std::ffi::{CStr, c_char, c_int, c_void};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

// ---------------------------------------------------------------- log, clocks, process stats

static LOG: Mutex<String> = Mutex::new(String::new());
static LOG_PATH: OnceLock<PathBuf> = OnceLock::new();

/// Milliseconds since Windows created this process (same clock as bakis' --bench).
fn since_start() -> f64 {
    use windows::Win32::{Foundation::FILETIME, System::Threading::*};
    let [mut created, mut exited, mut kernel, mut user] = [FILETIME::default(); 4];
    let _ = unsafe { GetProcessTimes(GetCurrentProcess(), &mut created, &mut exited, &mut kernel, &mut user) };
    let created = ((created.dwHighDateTime as u64) << 32 | created.dwLowDateTime as u64) as f64 / 1e4 - 11_644_473_600_000.0;
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs_f64() * 1e3 - created
}
fn now_us() -> u64 {
    (since_start() * 1000.0) as u64
}
fn stamp(s: &str) {
    let line = format!("{:9.1} {s}\n", since_start());
    LOG.lock().unwrap().push_str(&line);
}
fn finish(code: i32) -> ! {
    stamp(&format!("exit {code}"));
    let log = LOG.lock().unwrap();
    if let Some(p) = LOG_PATH.get() {
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new().create(true).append(true).open(p).unwrap();
        let _ = f.write_all(log.as_bytes());
    }
    std::process::exit(code)
}
/// Process CPU time (user + kernel), ms.
fn cpu_ms() -> f64 {
    use windows::Win32::{Foundation::FILETIME, System::Threading::*};
    let [mut a, mut b, mut k, mut u] = [FILETIME::default(); 4];
    let _ = unsafe { GetProcessTimes(GetCurrentProcess(), &mut a, &mut b, &mut k, &mut u) };
    let t = |f: FILETIME| ((f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64) as f64 / 1e4;
    t(k) + t(u)
}
fn working_set_mb() -> f64 {
    use windows::Win32::System::{ProcessStatus::*, Threading::GetCurrentProcess};
    let mut c = PROCESS_MEMORY_COUNTERS::default();
    let _ = unsafe { GetProcessMemoryInfo(GetCurrentProcess(), &mut c, size_of::<PROCESS_MEMORY_COUNTERS>() as u32) };
    c.WorkingSetSize as f64 / 1048576.0
}

// ---------------------------------------------------------------- shared state

static RENDERS: AtomicU64 = AtomicU64::new(0); // mpv frames rendered into the FBO
static PASSES: AtomicU64 = AtomicU64::new(0); // egui ui() passes
static UPDATES: AtomicU64 = AtomicU64::new(0); // mpv update callbacks
static LOGIC_CALLS: AtomicU64 = AtomicU64::new(0);
static SKIPPED: AtomicU64 = AtomicU64::new(0); // frames skipped with SKIP_RENDERING while hidden
static LAST_RENDER_US: AtomicU64 = AtomicU64::new(0);
static LAST_RESTART_US: AtomicU64 = AtomicU64::new(0);
static FIRST_ON_SCREEN: AtomicBool = AtomicBool::new(false);
static WINDOW: AtomicIsize = AtomicIsize::new(0);

struct State {
    pos: f64,
    dur: f64,
    paused: bool,
    hwdec: String,
}
static STATE: Mutex<State> = Mutex::new(State { pos: 0.0, dur: 0.0, paused: false, hwdec: String::new() });

// ---------------------------------------------------------------- mpv setup

/// Options set before mpv_initialize. The first six are the safety list; load-* skip mpv's built-in Lua
/// scripts (each one is a thread + Lua VM at init); vo=libmpv is required for the render API.
const PLAY_OPTIONS: &[(&str, &str)] = &[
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
    ("vo", "libmpv"),
    ("hwdec", "auto-safe"),
    ("ao", "null"),
    ("mute", "yes"),
    ("keep-open", "yes"),
    // We render with BLOCK_FOR_TARGET_TIME=0, so mpv must not hand frames over early.
    ("video-timing-offset", "0"),
];

fn mpv_init(options: &[(impl AsRef<str>, impl AsRef<str>)], mpvlog: Option<&str>) -> Result<Mpv, String> {
    let t0 = since_start();
    let api = mpv::load()?;
    let t1 = since_start();
    let h = unsafe { (api.mpv_create)() };
    if h.is_null() {
        return Err("mpv_create failed".into());
    }
    let m = Mpv(h);
    let t2 = since_start();
    for (k, v) in options {
        let (k, v) = (k.as_ref(), v.as_ref());
        let r = m.set_option(k, v);
        if r < 0 {
            stamp(&format!("option {k}={v} FAILED: {}", mpv::err(r)));
        }
    }
    if let Some(p) = mpvlog {
        m.set_option("log-file", p);
    }
    let r = unsafe { (api.mpv_initialize)(h) };
    if r < 0 {
        return Err(format!("mpv_initialize: {}", mpv::err(r)));
    }
    let t3 = since_start();
    let v = unsafe { (api.mpv_client_api_version)() };
    stamp(&format!(
        "mpv ready: LoadLibrary {:.1} ms, mpv_create {:.1} ms, options+initialize {:.1} ms (client API {}.{})",
        t1 - t0,
        t2 - t1,
        t3 - t2,
        v >> 16,
        v & 0xffff
    ));
    Ok(m)
}

fn event_loop(m: Mpv) {
    let mut seen = [false; 32];
    loop {
        let e = unsafe { &*(api().mpv_wait_event)(m.0, 1.0) };
        let first = (e.event_id as usize) < 32 && !std::mem::replace(&mut seen[e.event_id as usize], true);
        match e.event_id {
            mpv::EV_SHUTDOWN => return,
            mpv::EV_FILE_LOADED if first => stamp("event file-loaded"),
            mpv::EV_VIDEO_RECONFIG if first => stamp("event video-reconfig"),
            mpv::EV_END_FILE => stamp(&format!("event end-file (error {})", e.error)),
            mpv::EV_PLAYBACK_RESTART => {
                LAST_RESTART_US.store(now_us(), Relaxed);
                if first {
                    stamp("event playback-restart");
                }
            }
            mpv::EV_PROPERTY_CHANGE => unsafe {
                let p = &*(e.data as *const mpv::EventProperty);
                if p.data.is_null() {
                    continue;
                }
                let mut s = STATE.lock().unwrap();
                match (CStr::from_ptr(p.name).to_bytes(), p.format) {
                    (b"time-pos", mpv::FMT_DOUBLE) => s.pos = *(p.data as *const f64),
                    (b"duration", mpv::FMT_DOUBLE) => s.dur = *(p.data as *const f64),
                    (b"pause", mpv::FMT_FLAG) => s.paused = *(p.data as *const c_int) != 0,
                    (b"hwdec-current", mpv::FMT_STRING) => {
                        s.hwdec = CStr::from_ptr(*(p.data as *const *const c_char)).to_string_lossy().into_owned()
                    }
                    _ => {}
                }
            },
            _ => {}
        }
    }
}

// ---------------------------------------------------------------- encode mode (test media)

fn encode(out: &str, size: &str, secs: &str) -> ! {
    let vf = format!("av://lavfi:testsrc2=size={size}:rate=30:duration={secs}");
    let af = format!("av://lavfi:sine=frequency=440:duration={secs}");
    let opts: Vec<(&str, &str)> = vec![
        ("config", "no"),
        ("terminal", "no"),
        ("o", out),
        ("ovc", "libx264"),
        ("ovcopts", "preset=veryfast,crf=20"),
        ("vf", "format=yuv420p"),
        ("oac", "aac"),
        ("audio-files", &af),
    ];
    let m = mpv_init(&opts, None).unwrap_or_else(|e| {
        stamp(&e);
        finish(1)
    });
    let r = m.command(&["loadfile", &vf]);
    stamp(&format!("encode {vf} -> {out}: loadfile {r}"));
    loop {
        let e = unsafe { &*(api().mpv_wait_event)(m.0, 10.0) };
        if e.event_id == mpv::EV_END_FILE {
            stamp(&format!("encode end-file error {}", e.error));
            break;
        }
    }
    unsafe { (api().mpv_terminate_destroy)(m.0) }; // writes the mp4 trailer
    stamp(&format!("encoded {} bytes", std::fs::metadata(out).map(|m| m.len()).unwrap_or(0)));
    finish(0)
}

// ---------------------------------------------------------------- the app

type GetProc = Arc<dyn Fn(&CStr) -> *const c_void + Send + Sync>;

unsafe extern "C" fn get_proc_address(ctx: *mut c_void, name: *const c_char) -> *mut c_void {
    unsafe { (*(ctx as *const GetProc))(CStr::from_ptr(name)) as *mut c_void }
}
/// Called on an mpv thread: only wake the UI; update/render happen on the GL thread in ui().
unsafe extern "C" fn on_mpv_update(ctx: *mut c_void) {
    UPDATES.fetch_add(1, Relaxed);
    // Not request_repaint(): a zero-delay request makes egui paint twice (context.rs "two repaints, just to
    // give some things time to settle"), i.e. 60 egui passes for 30 fps video. A non-zero delay paints once.
    unsafe { &*(ctx as *const egui::Context) }.request_repaint_after(Duration::from_nanos(1));
}

struct Video {
    mpv: Mpv,
    rc: *mut mpv::RenderCtx,
    fbo: glow::Framebuffer,
    tex: glow::Texture,
    tex_id: Option<egui::TextureId>,
    size: [i32; 2],
    rendered_once: bool,
    stamped_on_screen: bool,
    swap_pending: bool,
}

struct App {
    video: Result<Video, String>,
    skip_hidden: bool,
}

impl Video {
    fn new(cc: &eframe::CreationContext, m: Mpv, file: &str) -> Result<Video, String> {
        let gl = cc.gl.as_ref().ok_or("no glow context")?;
        let gp: GetProc = cc.get_proc_address.clone().ok_or("no get_proc_address")?;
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
        let ctx = Box::into_raw(Box::new(cc.egui_ctx.clone()));
        unsafe { (api().mpv_render_context_set_update_callback)(rc, Some(on_mpv_update), ctx.cast()) };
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
                return Err(format!("FBO incomplete {status:#x}"));
            }
            (tex, fbo)
        };
        stamp("render context + FBO created");
        for (name, fmt) in [("time-pos", mpv::FMT_DOUBLE), ("duration", mpv::FMT_DOUBLE), ("pause", mpv::FMT_FLAG), ("hwdec-current", mpv::FMT_STRING)] {
            m.observe(name, fmt);
        }
        std::thread::spawn(move || event_loop(m));
        let r = m.command_async(&["loadfile", file]);
        stamp(&format!("loadfile queued ({r})"));
        Ok(Video { mpv: m, rc, fbo, tex, tex_id: None, size: [16, 16], rendered_once: false, stamped_on_screen: false, swap_pending: false })
    }

    /// Runs on the GL thread inside ui(). Returns true if a frame was drawn into the FBO.
    fn render(&mut self, gl: &glow::Context, [w, h]: [i32; 2]) -> bool {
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
        if flags & mpv::UPDATE_FRAME == 0 && !resized {
            return false;
        }
        let mut fbo = mpv::GlFbo { fbo: self.fbo.0.get() as c_int, w, h, internal_format: glow::RGBA8 as c_int };
        // egui samples row 0 as the top of the image; GL FBOs put row 0 at the bottom.
        let mut flip: c_int = 1;
        let mut block: c_int = 0;
        let mut params = [
            mpv::RenderParam { kind: mpv::P_FBO, data: (&raw mut fbo).cast() },
            mpv::RenderParam { kind: mpv::P_FLIP_Y, data: (&raw mut flip).cast() },
            mpv::RenderParam { kind: mpv::P_BLOCK_FOR_TARGET_TIME, data: (&raw mut block).cast() },
            mpv::RenderParam { kind: 0, data: std::ptr::null_mut() },
        ];
        unsafe {
            (api().mpv_render_context_render)(self.rc, params.as_mut_ptr());
            // egui_glow re-sets blend/scissor/viewport/program/VAO/active texture before it paints, but not these:
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 4);
            gl.pixel_store_i32(glow::UNPACK_ROW_LENGTH, 0);
            gl.pixel_store_i32(glow::PACK_ALIGNMENT, 4);
            gl.bind_texture(glow::TEXTURE_2D, None);
        }
        self.swap_pending = true;
        flags & mpv::UPDATE_FRAME != 0
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        LOGIC_CALLS.fetch_add(1, Relaxed);
        // While hidden eframe calls no ui(), so no render. Option: let mpv drop frames instead of stalling on us.
        if self.skip_hidden
            && ctx.input(|i| i.viewport().visible() == Some(false))
            && let Ok(v) = &mut self.video
        {
            let flags = unsafe { (api().mpv_render_context_update)(v.rc) };
            if flags & mpv::UPDATE_FRAME != 0 {
                let mut skip: c_int = 1;
                let mut fbo = mpv::GlFbo { fbo: v.fbo.0.get() as c_int, w: v.size[0], h: v.size[1], internal_format: glow::RGBA8 as c_int };
                let mut params = [
                    mpv::RenderParam { kind: mpv::P_FBO, data: (&raw mut fbo).cast() },
                    mpv::RenderParam { kind: mpv::P_SKIP_RENDERING, data: (&raw mut skip).cast() },
                    mpv::RenderParam { kind: 0, data: std::ptr::null_mut() },
                ];
                unsafe { (api().mpv_render_context_render)(v.rc, params.as_mut_ptr()) };
                SKIPPED.fetch_add(1, Relaxed);
            }
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        PASSES.fetch_add(1, Relaxed);
        let ctx = ui.ctx().clone();
        let v = match &mut self.video {
            Ok(v) => v,
            Err(e) => {
                egui::CentralPanel::default().show(ui, |ui| ui.label(format!("Video unavailable: {e}")));
                return;
            }
        };
        // ui() of frame N starts after frame N-1 was swapped.
        if v.swap_pending {
            unsafe { (api().mpv_render_context_report_swap)(v.rc) };
            v.swap_pending = false;
        }
        if v.rendered_once && !v.stamped_on_screen {
            v.stamped_on_screen = true;
            stamp("FIRST VIDEO FRAME ON SCREEN");
            FIRST_ON_SCREEN.store(true, Relaxed);
        }
        let tex_id = *v.tex_id.get_or_insert_with(|| frame.register_native_glow_texture(v.tex));
        let (pos, dur, paused, hwdec) = {
            let s = STATE.lock().unwrap();
            (s.pos, s.dur, s.paused, s.hwdec.clone())
        };
        egui::Panel::bottom("controls").show(ui, |ui| {
            ui.horizontal(|ui| {
                if ui.button(if paused { "Play" } else { "Pause" }).clicked() {
                    v.mpv.command_async(&["cycle", "pause"]);
                }
                let mut p = pos;
                ui.spacing_mut().slider_width = 500.0;
                if ui.add(egui::Slider::new(&mut p, 0.0..=dur.max(0.1)).show_value(false)).changed() {
                    v.mpv.command_async(&["seek", &format!("{p:.3}"), "absolute+keyframes"]);
                }
                ui.label(format!("{pos:5.1} / {dur:.1} s   hwdec: {hwdec}"));
            });
        });
        egui::CentralPanel::default().frame(egui::Frame::new().fill(egui::Color32::from_rgb(40, 0, 60))).show(ui, |ui| {
            // Inset so the panel's purple shows around the video: proves position and clipping.
            let rect = ui.max_rect().shrink(20.0);
            let ppp = ctx.pixels_per_point();
            let px = [(rect.width() * ppp).round() as i32, (rect.height() * ppp).round() as i32];
            if px[0] > 0 && px[1] > 0 {
                let gl = frame.gl().unwrap().clone();
                if v.render(&gl, px) {
                    RENDERS.fetch_add(1, Relaxed);
                    LAST_RENDER_US.store(now_us(), Relaxed);
                    if !v.rendered_once {
                        v.rendered_once = true;
                        stamp("first video frame rendered into FBO");
                        ctx.request_repaint(); // so the next pass can tell it is on screen
                    }
                }
                ui.painter().image(tex_id, rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
            }
            // An egui widget drawn on top of the video.
            ui.put(egui::Rect::from_min_size(rect.min + egui::vec2(10.0, 10.0), egui::vec2(140.0, 24.0)), egui::Button::new("overlay button"));
        });
    }
}

// ---------------------------------------------------------------- measurement script (own thread, never the GL thread)

struct Sample {
    wall: f64,
    cpu: f64,
    renders: u64,
    passes: u64,
    logic: u64,
    skipped: u64,
    updates: u64,
    pos: f64,
}
fn sample() -> Sample {
    Sample {
        wall: since_start(),
        cpu: cpu_ms(),
        renders: RENDERS.load(Relaxed),
        passes: PASSES.load(Relaxed),
        logic: LOGIC_CALLS.load(Relaxed),
        skipped: SKIPPED.load(Relaxed),
        updates: UPDATES.load(Relaxed),
        pos: STATE.lock().unwrap().pos,
    }
}
fn measure(label: &str, m: Mpv, secs: f64) {
    let drops0 = m.get("frame-drop-count").unwrap_or_default();
    let a = sample();
    std::thread::sleep(Duration::from_secs_f64(secs));
    let b = sample();
    let dt = (b.wall - a.wall) / 1000.0;
    stamp(&format!(
        "[{label}] {dt:.1}s: CPU {:.1}% of one core ({:.2}% of 16 threads), renders {:.1}/s, ui passes {:.1}/s, logic {:.1}/s, skipped {:.1}/s, mpv update callbacks {:.1}/s, \
         playback rate {:.2}x (pos {:.2}->{:.2}), frame-drop-count {}->{}, vo-delayed {}, working set {:.0} MB",
        (b.cpu - a.cpu) / (b.wall - a.wall) * 100.0,
        (b.cpu - a.cpu) / (b.wall - a.wall) * 100.0 / 16.0,
        (b.renders - a.renders) as f64 / dt,
        (b.passes - a.passes) as f64 / dt,
        (b.logic - a.logic) as f64 / dt,
        (b.skipped - a.skipped) as f64 / dt,
        (b.updates - a.updates) as f64 / dt,
        (b.pos - a.pos) / dt,
        a.pos,
        b.pos,
        drops0,
        m.get("frame-drop-count").unwrap_or_default(),
        m.get("vo-delayed-frame-count").unwrap_or_default(),
        working_set_mb(),
    ));
}
fn wait_until(timeout_ms: u64, f: impl Fn() -> bool) -> bool {
    for _ in 0..timeout_ms {
        if f() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    false
}
fn screenshot(ctx: &egui::Context, name: &'static str) {
    let path = LOG_PATH.get().unwrap().with_file_name(name);
    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |img| {
        let r = image::save_buffer(&path, img.as_raw(), img.width() as u32, img.height() as u32, image::ExtendedColorType::Rgba8);
        stamp(&format!("screenshot {} ({}x{}) {r:?}", path.display(), img.width(), img.height()));
    })));
    ctx.request_repaint();
}
fn show_window(cmd: windows::Win32::UI::WindowsAndMessaging::SHOW_WINDOW_CMD) {
    use windows::Win32::{Foundation::HWND, UI::WindowsAndMessaging::ShowWindowAsync};
    let _ = unsafe { ShowWindowAsync(HWND(WINDOW.load(Relaxed) as *mut c_void), cmd) };
}
fn hidden_test(label: &str, m: Mpv, ctx: &egui::Context, hide: windows::Win32::UI::WindowsAndMessaging::SHOW_WINDOW_CMD, show: windows::Win32::UI::WindowsAndMessaging::SHOW_WINDOW_CMD) {
    show_window(hide);
    std::thread::sleep(Duration::from_millis(300));
    measure(label, m, 4.0);
    let t0 = now_us();
    show_window(show);
    let ok = wait_until(3000, || LAST_RENDER_US.load(Relaxed) > t0);
    stamp(&format!("[{label}] restored: next frame rendered after {:.1} ms (ok {ok})", (LAST_RENDER_US.load(Relaxed).saturating_sub(t0)) as f64 / 1000.0));
    measure(&format!("{label}, after restore"), m, 2.0);
    let _ = ctx;
}

fn script(m: Mpv, ctx: egui::Context, full: bool) {
    wait_until(20_000, || FIRST_ON_SCREEN.load(Relaxed));
    if !full {
        std::thread::sleep(Duration::from_millis(300));
        stamp(&format!("hwdec-current {:?}", m.get("hwdec-current")));
        finish(0)
    }
    use windows::Win32::UI::WindowsAndMessaging::*;
    screenshot(&ctx, "shot-first.png");
    std::thread::sleep(Duration::from_millis(1500));
    for p in ["hwdec-current", "hwdec-interop", "video-codec", "width", "height", "video-params/pixelformat", "video-params/hw-pixelformat", "current-vo", "current-ao", "display-fps", "container-fps"] {
        stamp(&format!("property {p} = {:?}", m.get(p)));
    }
    for p in ["ytdl", "load-scripts", "input-default-bindings", "osc", "config", "terminal", "mute", "ao", "vo", "hwdec"] {
        stamp(&format!("option readback {p} = {:?}", m.get(&format!("options/{p}"))));
    }
    measure("playing", m, 5.0);
    screenshot(&ctx, "shot-playing.png");
    std::thread::sleep(Duration::from_millis(500));
    for (target, mode) in [("15", "absolute+keyframes"), ("4", "absolute+keyframes"), ("12.5", "absolute+exact"), ("3.3", "absolute+exact")] {
        let t0 = now_us();
        m.command(&["seek", target, mode]);
        let t1 = now_us();
        wait_until(5000, || LAST_RESTART_US.load(Relaxed) > t0);
        let tr = LAST_RESTART_US.load(Relaxed);
        wait_until(5000, || LAST_RENDER_US.load(Relaxed) > tr);
        let tf = LAST_RENDER_US.load(Relaxed);
        stamp(&format!(
            "seek {target} {mode}: command returned {:.1} ms, playback-restart {:.1} ms, next frame rendered {:.1} ms",
            (t1 - t0) as f64 / 1e3,
            tr.saturating_sub(t0) as f64 / 1e3,
            tf.saturating_sub(t0) as f64 / 1e3
        ));
        std::thread::sleep(Duration::from_millis(700));
    }
    m.command(&["set", "pause", "yes"]);
    std::thread::sleep(Duration::from_millis(500));
    measure("paused", m, 4.0);
    m.command(&["set", "pause", "no"]);
    std::thread::sleep(Duration::from_millis(500));
    hidden_test("minimized", m, &ctx, SW_SHOWMINNOACTIVE, SW_SHOWNOACTIVATE);
    hidden_test("hidden (SW_HIDE)", m, &ctx, SW_HIDE, SW_SHOWNA);
    screenshot(&ctx, "shot-restored.png");
    std::thread::sleep(Duration::from_millis(800));
    finish(0)
}

// ---------------------------------------------------------------- main

fn main() {
    stamp("main");
    let args: Vec<String> = std::env::args().collect();
    let flag = |f: &str| args.iter().any(|a| a == f);
    let value = |f: &str| args.iter().position(|a| a == f).and_then(|i| args.get(i + 1)).cloned();
    LOG_PATH.set(PathBuf::from(value("--log").unwrap_or("spike-log.txt".into()))).unwrap();
    stamp(&format!("args {:?}", &args[1..]));
    let timeout = if args.get(1).map(String::as_str) == Some("encode") { 600 } else { 60 };
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(timeout));
        stamp("HARD TIMEOUT");
        finish(3)
    });
    match args.get(1).map(String::as_str) {
        Some("encode") if args.len() >= 5 => encode(&args[2], &args[3], &args[4]),
        Some("play") if args.len() >= 3 => {}
        _ => finish(1),
    }
    let file = args[2].clone();
    let (late, full, skip_hidden) = (flag("--late"), flag("--full"), flag("--skip-hidden"));
    let mpvlog = value("--mpvlog");
    // --opt k=v (repeatable) appends to / overrides PLAY_OPTIONS, for experiments.
    let mut options: Vec<(String, String)> = PLAY_OPTIONS.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    for (i, a) in args.iter().enumerate() {
        if a == "--opt" && let Some((k, v)) = args.get(i + 1).and_then(|s| s.split_once('=')) {
            options.push((k.into(), v.into()));
        }
    }
    let options2 = options.clone();
    // Early mode: DLL load + mpv_create + mpv_initialize run while eframe creates the window and GL context.
    // loadfile has to wait for the render context (render.h: create it before playback starts).
    // cuInit costs ~90 ms and mpv's CUDA interop pays it inside mpv_render_context_create on the GL thread.
    // It is process-wide, so doing it here, in parallel with window creation, makes mpv's call cheap.
    if flag("--prewarm-cuda") {
        std::thread::spawn(|| {
            let t = since_start();
            use libloading::os::windows::{LOAD_LIBRARY_SEARCH_SYSTEM32, Library};
            let r = unsafe { Library::load_with_flags("nvcuda.dll", LOAD_LIBRARY_SEARCH_SYSTEM32) }.and_then(|lib| unsafe {
                let init = lib.get::<unsafe extern "system" fn(u32) -> i32>(b"cuInit\0")?;
                let r = init(0);
                std::mem::forget(lib); // keep it loaded for mpv
                Ok(r)
            });
            stamp(&format!("cuda prewarm: cuInit -> {r:?} in {:.1} ms", since_start() - t));
        });
    }
    let early = (!late).then(|| {
        let mpvlog = mpvlog.clone();
        std::thread::spawn(move || mpv_init(&options2, mpvlog.as_deref()))
    });
    let viewport = egui::ViewportBuilder::default()
        .with_inner_size([960.0, 600.0])
        .with_position([-32000.0, -32000.0])
        .with_taskbar(false)
        .with_active(false);
    let r = eframe::run_native(
        "mpv-spike",
        eframe::NativeOptions { viewport, ..Default::default() },
        Box::new(move |cc| {
            stamp("window + GL context ready (creator called)");
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            if let Ok(h) = cc.window_handle()
                && let RawWindowHandle::Win32(w) = h.as_raw()
            {
                WINDOW.store(w.hwnd.get(), Relaxed);
            }
            let m = match early {
                Some(t) => {
                    let w = since_start();
                    let m = t.join().unwrap();
                    stamp(&format!("joined mpv init thread (waited {:.1} ms)", since_start() - w));
                    m
                }
                None => mpv_init(&options, mpvlog.as_deref()),
            };
            let video = m.and_then(|m| {
                let ctx = cc.egui_ctx.clone();
                std::thread::spawn(move || script(m, ctx, full));
                Video::new(cc, m, &file)
            });
            if let Err(e) = &video {
                stamp(&format!("VIDEO UNAVAILABLE: {e}"));
                std::thread::spawn(|| {
                    std::thread::sleep(Duration::from_secs(2));
                    finish(4)
                });
            }
            Ok(Box::new(App { video, skip_hidden }))
        }),
    );
    stamp(&format!("run_native returned {:?}", r.err()));
    finish(1)
}
