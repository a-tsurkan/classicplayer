//! Minimal safe wrapper over the libmpv client and OpenGL render APIs.
//! Hand-written declarations (a small, stable subset of mpv/client.h and mpv/render*.h).

#![allow(non_camel_case_types)]

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::sync::Arc;

#[repr(C)]
pub struct mpv_handle {
    _private: [u8; 0],
}
#[repr(C)]
pub struct mpv_render_context {
    _private: [u8; 0],
}

const FORMAT_NONE: c_int = 0;
const FORMAT_STRING: c_int = 1;
const FORMAT_FLAG: c_int = 3;
const FORMAT_INT64: c_int = 4;
const FORMAT_DOUBLE: c_int = 5;

const EVENT_NONE: c_int = 0;
const EVENT_SHUTDOWN: c_int = 1;
const EVENT_END_FILE: c_int = 7;
const EVENT_FILE_LOADED: c_int = 8;
const EVENT_PROPERTY_CHANGE: c_int = 22;
const END_FILE_REASON_ERROR: c_int = 4;

const RENDER_PARAM_INVALID: c_int = 0;
const RENDER_PARAM_API_TYPE: c_int = 1;
const RENDER_PARAM_OPENGL_INIT_PARAMS: c_int = 2;
const RENDER_PARAM_OPENGL_FBO: c_int = 3;
const RENDER_PARAM_FLIP_Y: c_int = 4;

#[repr(C)]
struct mpv_event {
    event_id: c_int,
    error: c_int,
    reply_userdata: u64,
    data: *mut c_void,
}

#[repr(C)]
struct mpv_event_property {
    name: *const c_char,
    format: c_int,
    data: *mut c_void,
}

#[repr(C)]
struct mpv_event_end_file {
    reason: c_int,
    error: c_int,
    playlist_entry_id: i64,
    playlist_insert_id: i64,
    playlist_insert_num_entries: c_int,
}

#[repr(C)]
struct mpv_render_param {
    kind: c_int,
    data: *mut c_void,
}

#[repr(C)]
struct mpv_opengl_init_params {
    get_proc_address: Option<unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_void>,
    get_proc_address_ctx: *mut c_void,
}

#[repr(C)]
struct mpv_opengl_fbo {
    fbo: c_int,
    w: c_int,
    h: c_int,
    internal_format: c_int,
}

type Callback = unsafe extern "C" fn(*mut c_void);

#[link(name = "mpv")]
unsafe extern "C" {
    fn mpv_create() -> *mut mpv_handle;
    fn mpv_initialize(ctx: *mut mpv_handle) -> c_int;
    fn mpv_terminate_destroy(ctx: *mut mpv_handle);
    fn mpv_set_option_string(ctx: *mut mpv_handle, name: *const c_char, data: *const c_char) -> c_int;
    fn mpv_command(ctx: *mut mpv_handle, args: *mut *const c_char) -> c_int;
    fn mpv_command_async(ctx: *mut mpv_handle, reply_userdata: u64, args: *mut *const c_char) -> c_int;
    fn mpv_set_property_async(ctx: *mut mpv_handle, reply_userdata: u64, name: *const c_char,
                              format: c_int, data: *mut c_void) -> c_int;
    fn mpv_get_property(ctx: *mut mpv_handle, name: *const c_char, format: c_int, data: *mut c_void) -> c_int;
    fn mpv_get_property_string(ctx: *mut mpv_handle, name: *const c_char) -> *mut c_char;
    fn mpv_free(data: *mut c_void);
    fn mpv_observe_property(ctx: *mut mpv_handle, reply_userdata: u64, name: *const c_char, format: c_int) -> c_int;
    fn mpv_wait_event(ctx: *mut mpv_handle, timeout: f64) -> *mut mpv_event;
    fn mpv_set_wakeup_callback(ctx: *mut mpv_handle, cb: Option<Callback>, d: *mut c_void);
    fn mpv_error_string(error: c_int) -> *const c_char;

    fn mpv_render_context_create(res: *mut *mut mpv_render_context, mpv: *mut mpv_handle,
                                 params: *mut mpv_render_param) -> c_int;
    fn mpv_render_context_set_update_callback(ctx: *mut mpv_render_context, cb: Option<Callback>, d: *mut c_void);
    fn mpv_render_context_update(ctx: *mut mpv_render_context) -> u64;
    fn mpv_render_context_render(ctx: *mut mpv_render_context, params: *mut mpv_render_param) -> c_int;
    fn mpv_render_context_report_swap(ctx: *mut mpv_render_context);
    fn mpv_render_context_free(ctx: *mut mpv_render_context);
}

#[derive(Debug, Clone)]
pub enum PropValue {
    None,
    Flag(bool),
    Int(i64),
    Double(f64),
    #[allow(dead_code)]
    Str(String),
}

impl PropValue {
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            PropValue::Double(v) => Some(*v),
            PropValue::Int(v) => Some(*v as f64),
            _ => None,
        }
    }
    pub fn as_bool(&self) -> bool {
        matches!(self, PropValue::Flag(true))
    }
    pub fn as_i64(&self) -> Option<i64> {
        match self {
            PropValue::Int(v) => Some(*v),
            PropValue::Double(v) => Some(*v as i64),
            _ => None,
        }
    }
}

#[derive(Debug)]
pub enum Event {
    PropertyChange { name: String, value: PropValue },
    FileLoaded,
    EndFile { error: Option<String> },
    Shutdown,
}

pub enum Format {
    None,
    Flag,
    Int,
    Double,
}

fn cstring(s: &str) -> CString {
    CString::new(s.replace('\0', "")).unwrap_or_default()
}

/// Owned mpv client handle. All mpv client API functions are thread-safe.
pub struct Mpv {
    handle: *mut mpv_handle,
}

unsafe impl Send for Mpv {}
unsafe impl Sync for Mpv {}

impl Mpv {
    pub fn new(options: &[(&str, &str)]) -> Result<Self, String> {
        let handle = unsafe { mpv_create() };
        if handle.is_null() {
            return Err("mpv_create failed".into());
        }
        for (name, value) in options {
            let (n, v) = (cstring(name), cstring(value));
            unsafe { mpv_set_option_string(handle, n.as_ptr(), v.as_ptr()) };
        }
        let status = unsafe { mpv_initialize(handle) };
        if status < 0 {
            unsafe { mpv_terminate_destroy(handle) };
            return Err(format!("mpv_initialize failed: {}", error_string(status)));
        }
        Ok(Self { handle })
    }

    fn with_args<R>(args: &[&str], f: impl FnOnce(*mut *const c_char) -> R) -> R {
        let owned: Vec<CString> = args.iter().map(|a| cstring(a)).collect();
        let mut pointers: Vec<*const c_char> = owned.iter().map(|c| c.as_ptr()).collect();
        pointers.push(std::ptr::null());
        f(pointers.as_mut_ptr())
    }

    /// Synchronous command; returns mpv's status code (< 0 on error).
    pub fn command(&self, args: &[&str]) -> i32 {
        Self::with_args(args, |p| unsafe { mpv_command(self.handle, p) })
    }

    /// Fire-and-forget command: the UI never waits for the core.
    pub fn command_async(&self, args: &[&str]) {
        Self::with_args(args, |p| unsafe { mpv_command_async(self.handle, 0, p) });
    }

    pub fn set_str(&self, name: &str, value: &str) {
        let (n, v) = (cstring(name), cstring(value));
        let mut ptr = v.as_ptr();
        unsafe { mpv_set_property_async(self.handle, 0, n.as_ptr(), FORMAT_STRING, &mut ptr as *mut _ as *mut c_void) };
    }

    pub fn set_f64(&self, name: &str, value: f64) {
        let n = cstring(name);
        let mut v = value;
        unsafe { mpv_set_property_async(self.handle, 0, n.as_ptr(), FORMAT_DOUBLE, &mut v as *mut _ as *mut c_void) };
    }

    pub fn set_flag(&self, name: &str, value: bool) {
        let n = cstring(name);
        let mut v: c_int = value as c_int;
        unsafe { mpv_set_property_async(self.handle, 0, n.as_ptr(), FORMAT_FLAG, &mut v as *mut _ as *mut c_void) };
    }

    pub fn get_str(&self, name: &str) -> Option<String> {
        let n = cstring(name);
        let ptr = unsafe { mpv_get_property_string(self.handle, n.as_ptr()) };
        if ptr.is_null() {
            return None;
        }
        let s = unsafe { CStr::from_ptr(ptr) }.to_string_lossy().into_owned();
        unsafe { mpv_free(ptr as *mut c_void) };
        Some(s)
    }

    pub fn get_i64(&self, name: &str) -> Option<i64> {
        let n = cstring(name);
        let mut v: i64 = 0;
        let ok = unsafe { mpv_get_property(self.handle, n.as_ptr(), FORMAT_INT64, &mut v as *mut _ as *mut c_void) };
        (ok >= 0).then_some(v)
    }

    pub fn get_f64(&self, name: &str) -> Option<f64> {
        let n = cstring(name);
        let mut v: f64 = 0.0;
        let ok = unsafe { mpv_get_property(self.handle, n.as_ptr(), FORMAT_DOUBLE, &mut v as *mut _ as *mut c_void) };
        (ok >= 0).then_some(v)
    }

    pub fn get_flag(&self, name: &str) -> Option<bool> {
        let n = cstring(name);
        let mut v: c_int = 0;
        let ok = unsafe { mpv_get_property(self.handle, n.as_ptr(), FORMAT_FLAG, &mut v as *mut _ as *mut c_void) };
        (ok >= 0).then_some(v != 0)
    }

    pub fn observe(&self, name: &str, format: Format) {
        let n = cstring(name);
        let f = match format {
            Format::None => FORMAT_NONE,
            Format::Flag => FORMAT_FLAG,
            Format::Int => FORMAT_INT64,
            Format::Double => FORMAT_DOUBLE,
        };
        unsafe { mpv_observe_property(self.handle, 0, n.as_ptr(), f) };
    }

    /// Non-blocking: returns the next pending event, if any.
    pub fn poll_event(&self) -> Option<Event> {
        self.wait_event(0.0)
    }

    /// Waits up to `timeout` seconds for the next event of interest.
    pub fn wait_event(&self, timeout: f64) -> Option<Event> {
        loop {
            let event = unsafe { &*mpv_wait_event(self.handle, timeout) };
            match event.event_id {
                EVENT_NONE => return None,
                EVENT_SHUTDOWN => return Some(Event::Shutdown),
                EVENT_FILE_LOADED => return Some(Event::FileLoaded),
                EVENT_END_FILE => {
                    let end = unsafe { &*(event.data as *const mpv_event_end_file) };
                    let error = (end.reason == END_FILE_REASON_ERROR).then(|| error_string(end.error));
                    return Some(Event::EndFile { error });
                }
                EVENT_PROPERTY_CHANGE => {
                    let prop = unsafe { &*(event.data as *const mpv_event_property) };
                    let name = unsafe { CStr::from_ptr(prop.name) }.to_string_lossy().into_owned();
                    let value = unsafe {
                        match prop.format {
                            FORMAT_FLAG if !prop.data.is_null() => PropValue::Flag(*(prop.data as *const c_int) != 0),
                            FORMAT_INT64 if !prop.data.is_null() => PropValue::Int(*(prop.data as *const i64)),
                            FORMAT_DOUBLE if !prop.data.is_null() => PropValue::Double(*(prop.data as *const f64)),
                            FORMAT_STRING if !prop.data.is_null() => PropValue::Str(
                                CStr::from_ptr(*(prop.data as *const *const c_char)).to_string_lossy().into_owned(),
                            ),
                            _ => PropValue::None,
                        }
                    };
                    return Some(Event::PropertyChange { name, value });
                }
                _ => continue,
            }
        }
    }

    /// `callback` runs on an mpv thread whenever new events are queued.
    pub fn set_wakeup_callback(&self, callback: impl Fn() + Send + Sync + 'static) {
        let boxed: Box<Box<dyn Fn() + Send + Sync>> = Box::new(Box::new(callback));
        unsafe { mpv_set_wakeup_callback(self.handle, Some(trampoline), Box::into_raw(boxed) as *mut c_void) };
    }

    pub fn raw(&self) -> *mut mpv_handle {
        self.handle
    }
}

impl Drop for Mpv {
    fn drop(&mut self) {
        unsafe { mpv_terminate_destroy(self.handle) };
    }
}

unsafe extern "C" fn trampoline(data: *mut c_void) {
    if data.is_null() {
        return;
    }
    let callback = unsafe { &*(data as *const Box<dyn Fn() + Send + Sync>) };
    callback();
}

pub fn error_string(code: i32) -> String {
    unsafe { CStr::from_ptr(mpv_error_string(code)) }.to_string_lossy().into_owned()
}

pub type ProcAddress = Arc<dyn Fn(&CStr) -> *const c_void + Send + Sync>;

unsafe extern "C" fn get_proc_address(ctx: *mut c_void, name: *const c_char) -> *mut c_void {
    if ctx.is_null() || name.is_null() {
        return std::ptr::null_mut();
    }
    let loader = unsafe { &*(ctx as *const ProcAddress) };
    loader(unsafe { CStr::from_ptr(name) }) as *mut c_void
}

/// OpenGL render context. Must be created, used and dropped with the GL context current.
pub struct RenderContext {
    ctx: *mut mpv_render_context,
    _loader: Box<ProcAddress>,
}

unsafe impl Send for RenderContext {}
unsafe impl Sync for RenderContext {}

impl RenderContext {
    pub fn new(mpv: &Mpv, loader: ProcAddress) -> Result<Self, String> {
        let loader = Box::new(loader);
        let mut init = mpv_opengl_init_params {
            get_proc_address: Some(get_proc_address),
            get_proc_address_ctx: &*loader as *const ProcAddress as *mut c_void,
        };
        let api = cstring("opengl");
        let mut params = [
            mpv_render_param { kind: RENDER_PARAM_API_TYPE, data: api.as_ptr() as *mut c_void },
            mpv_render_param { kind: RENDER_PARAM_OPENGL_INIT_PARAMS, data: &mut init as *mut _ as *mut c_void },
            mpv_render_param { kind: RENDER_PARAM_INVALID, data: std::ptr::null_mut() },
        ];
        let mut ctx = std::ptr::null_mut();
        let status = unsafe { mpv_render_context_create(&mut ctx, mpv.raw(), params.as_mut_ptr()) };
        if status < 0 {
            return Err(format!("mpv_render_context_create failed: {}", error_string(status)));
        }
        Ok(Self { ctx, _loader: loader })
    }

    /// `callback` runs on an mpv thread when a new frame should be drawn.
    pub fn set_update_callback(&self, callback: impl Fn() + Send + Sync + 'static) {
        let boxed: Box<Box<dyn Fn() + Send + Sync>> = Box::new(Box::new(callback));
        unsafe { mpv_render_context_set_update_callback(self.ctx, Some(trampoline), Box::into_raw(boxed) as *mut c_void) };
    }

    pub fn render(&self, fbo: i32, width: i32, height: i32, flip_y: bool) {
        unsafe { mpv_render_context_update(self.ctx) };
        let mut target = mpv_opengl_fbo { fbo, w: width, h: height, internal_format: 0 };
        let mut flip: c_int = flip_y as c_int;
        let mut params = [
            mpv_render_param { kind: RENDER_PARAM_OPENGL_FBO, data: &mut target as *mut _ as *mut c_void },
            mpv_render_param { kind: RENDER_PARAM_FLIP_Y, data: &mut flip as *mut _ as *mut c_void },
            mpv_render_param { kind: RENDER_PARAM_INVALID, data: std::ptr::null_mut() },
        ];
        unsafe { mpv_render_context_render(self.ctx, params.as_mut_ptr()) };
    }

    #[allow(dead_code)]
    pub fn report_swap(&self) {
        unsafe { mpv_render_context_report_swap(self.ctx) };
    }
}

impl Drop for RenderContext {
    fn drop(&mut self) {
        unsafe {
            mpv_render_context_set_update_callback(self.ctx, None, std::ptr::null_mut());
            mpv_render_context_free(self.ctx);
        }
    }
}
