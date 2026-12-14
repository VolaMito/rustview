//! Hand-written libmpv FFI (client API 2.x), resolved at run time with LoadLibraryExW + GetProcAddress
//! (libloading). The exe has no import of libmpv-2.dll, so it starts without the DLL and only pays for it on first use.
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::sync::OnceLock;

pub enum Handle {}
pub enum RenderCtx {}

#[repr(C)]
pub struct Event {
    pub event_id: c_int,
    pub error: c_int,
    pub reply_userdata: u64,
    pub data: *mut c_void,
}
#[repr(C)]
pub struct EventProperty {
    pub name: *const c_char,
    pub format: c_int,
    pub data: *mut c_void,
}
#[repr(C)]
pub struct RenderParam {
    pub kind: c_int,
    pub data: *mut c_void,
}
#[repr(C)]
pub struct GlInitParams {
    pub get_proc_address: unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_void,
    pub ctx: *mut c_void,
}
#[repr(C)]
pub struct GlFbo {
    pub fbo: c_int,
    pub w: c_int,
    pub h: c_int,
    pub internal_format: c_int,
}

pub const EV_SHUTDOWN: c_int = 1;
pub const EV_END_FILE: c_int = 7;
pub const EV_FILE_LOADED: c_int = 8;
pub const EV_VIDEO_RECONFIG: c_int = 17;
pub const EV_PLAYBACK_RESTART: c_int = 21;
pub const EV_PROPERTY_CHANGE: c_int = 22;
pub const FMT_STRING: c_int = 1;
pub const FMT_FLAG: c_int = 3;
pub const FMT_DOUBLE: c_int = 5;
pub const P_API_TYPE: c_int = 1;
pub const P_GL_INIT: c_int = 2;
pub const P_FBO: c_int = 3;
pub const P_FLIP_Y: c_int = 4;
pub const P_BLOCK_FOR_TARGET_TIME: c_int = 12;
pub const P_SKIP_RENDERING: c_int = 13;
pub const UPDATE_FRAME: u64 = 1;

macro_rules! api {
    ($($name:ident: fn($($arg:ty),*) $(-> $ret:ty)?;)*) => {
        pub struct Api { _lib: libloading::Library, $(pub $name: unsafe extern "C" fn($($arg),*) $(-> $ret)?,)* }
        impl Api {
            unsafe fn load(lib: libloading::Library) -> Result<Api, libloading::Error> {
                unsafe { Ok(Api { $($name: *lib.get(concat!(stringify!($name), "\0").as_bytes())?,)* _lib: lib }) }
            }
        }
    };
}

api! {
    mpv_client_api_version: fn() -> u64;
    mpv_create: fn() -> *mut Handle;
    mpv_initialize: fn(*mut Handle) -> c_int;
    mpv_set_option_string: fn(*mut Handle, *const c_char, *const c_char) -> c_int;
    mpv_command: fn(*mut Handle, *const *const c_char) -> c_int;
    mpv_command_async: fn(*mut Handle, u64, *const *const c_char) -> c_int;
    mpv_get_property_string: fn(*mut Handle, *const c_char) -> *mut c_char;
    mpv_observe_property: fn(*mut Handle, u64, *const c_char, c_int) -> c_int;
    mpv_free: fn(*mut c_void);
    mpv_wait_event: fn(*mut Handle, f64) -> *mut Event;
    mpv_error_string: fn(c_int) -> *const c_char;
    mpv_terminate_destroy: fn(*mut Handle);
    mpv_render_context_create: fn(*mut *mut RenderCtx, *mut Handle, *mut RenderParam) -> c_int;
    mpv_render_context_set_update_callback: fn(*mut RenderCtx, Option<unsafe extern "C" fn(*mut c_void)>, *mut c_void);
    mpv_render_context_update: fn(*mut RenderCtx) -> u64;
    mpv_render_context_render: fn(*mut RenderCtx, *mut RenderParam) -> c_int;
    mpv_render_context_report_swap: fn(*mut RenderCtx);
    mpv_render_context_free: fn(*mut RenderCtx);
}

static API: OnceLock<Api> = OnceLock::new();

/// Loads libmpv-2.dll from the exe's own folder (full path: never from the current directory or PATH).
pub fn load() -> Result<&'static Api, String> {
    if let Some(api) = API.get() {
        return Ok(api);
    }
    let path = std::env::current_exe().map_err(|e| e.to_string())?.with_file_name("libmpv-2.dll");
    let lib = unsafe { libloading::Library::new(&path) }.map_err(|e| format!("{}: {e}", path.display()))?;
    let api = unsafe { Api::load(lib) }.map_err(|e| e.to_string())?;
    Ok(API.get_or_init(|| api))
}

pub fn api() -> &'static Api {
    API.get().expect("libmpv not loaded")
}

pub fn err(code: c_int) -> String {
    unsafe { CStr::from_ptr((api().mpv_error_string)(code)) }.to_string_lossy().into_owned()
}

/// The core handle; libmpv's client API is thread-safe.
#[derive(Clone, Copy)]
pub struct Mpv(pub *mut Handle);
unsafe impl Send for Mpv {}
unsafe impl Sync for Mpv {}

fn cstrs(args: &[&str]) -> (Vec<CString>, Vec<*const c_char>) {
    let owned: Vec<CString> = args.iter().map(|a| CString::new(*a).unwrap()).collect();
    let mut ptrs: Vec<*const c_char> = owned.iter().map(|c| c.as_ptr()).collect();
    ptrs.push(std::ptr::null());
    (owned, ptrs)
}

impl Mpv {
    pub fn set_option(&self, k: &str, v: &str) -> c_int {
        let (k, v) = (CString::new(k).unwrap(), CString::new(v).unwrap());
        unsafe { (api().mpv_set_option_string)(self.0, k.as_ptr(), v.as_ptr()) }
    }
    /// Blocks until the core has queued the command. Not for the GL/render thread (see render.h "Threading").
    pub fn command(&self, args: &[&str]) -> c_int {
        let (_owned, ptrs) = cstrs(args);
        unsafe { (api().mpv_command)(self.0, ptrs.as_ptr()) }
    }
    /// Never blocks: the one to use from the UI thread, which is also the render thread.
    pub fn command_async(&self, args: &[&str]) -> c_int {
        let (_owned, ptrs) = cstrs(args);
        unsafe { (api().mpv_command_async)(self.0, 0, ptrs.as_ptr()) }
    }
    pub fn get(&self, name: &str) -> Option<String> {
        let name = CString::new(name).unwrap();
        let p = unsafe { (api().mpv_get_property_string)(self.0, name.as_ptr()) };
        if p.is_null() {
            return None;
        }
        let s = unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned();
        unsafe { (api().mpv_free)(p.cast()) };
        Some(s)
    }
    pub fn observe(&self, name: &str, format: c_int) {
        let name = CString::new(name).unwrap();
        unsafe { (api().mpv_observe_property)(self.0, 0, name.as_ptr(), format) };
    }
}
