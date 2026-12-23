//! Android around the game: an OpenGL ES 3 context (EGL) on the
//! NativeActivity's window, physical gamepads read as the PS2's pad, the
//! frame shown and the game's frame clock kept at the PS2's 59.94 Hz. The
//! drawing itself is [`crate::gl_draw`]'s, through [`crate::gles`].
//!
//! The window comes and goes with the app (to the launcher and back, the
//! screen off): its surface is made in [`android_step_window_ready`] and let
//! go in [`android_step_window_lost`], both called by the glue from inside
//! [`poll`] on this thread; the context, and everything on the GPU, stays.
//! While the app is away [`poll`] sleeps, so the game's thread waits too.
#![allow(unsafe_code)]

use std::ffi::{c_char, c_void};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicPtr, AtomicU32, Ordering::Relaxed};

/// The drawing size's most lines: a phone's screen is drawn smaller and
/// scaled up by the display (the game's frame is 448 lines; HD textures
/// are kept to twice that).
const MAX_LINES: i32 = 1080;
/// With this flag file the drawing is 720 lines (for slower phones).
const LINES_720: &str = "720p";

/// The splash (an asset of the APK, made by port/android/build.sh): the
/// boot art as raw RGB, [`SPLASH_W`] x [`SPLASH_H`].
const SPLASH: &std::ffi::CStr = c"splash.rgb";
const SPLASH_W: i32 = 1280;
const SPLASH_H: i32 = 720;

type EglDisplay = *mut c_void;
type EglSurface = *mut c_void;
type EglContext = *mut c_void;
type EglConfig = *mut c_void;

#[link(name = "EGL")]
unsafe extern "C" {
    fn eglGetDisplay(display: *mut c_void) -> EglDisplay;
    fn eglInitialize(display: EglDisplay, major: *mut i32, minor: *mut i32) -> u32;
    fn eglBindAPI(api: u32) -> u32;
    fn eglChooseConfig(display: EglDisplay, attribs: *const i32, configs: *mut EglConfig, size: i32, count: *mut i32) -> u32;
    fn eglGetConfigAttrib(display: EglDisplay, config: EglConfig, attribute: i32, value: *mut i32) -> u32;
    fn eglCreateWindowSurface(display: EglDisplay, config: EglConfig, window: *mut c_void, attribs: *const i32) -> EglSurface;
    fn eglCreateContext(display: EglDisplay, config: EglConfig, share: EglContext, attribs: *const i32) -> EglContext;
    fn eglMakeCurrent(display: EglDisplay, draw: EglSurface, read: EglSurface, context: EglContext) -> u32;
    fn eglSwapBuffers(display: EglDisplay, surface: EglSurface) -> u32;
    fn eglSwapInterval(display: EglDisplay, interval: i32) -> u32;
    fn eglQuerySurface(display: EglDisplay, surface: EglSurface, attribute: i32, value: *mut i32) -> u32;
    fn eglGetError() -> i32;
    fn eglDestroySurface(display: EglDisplay, surface: EglSurface) -> u32;
}

#[link(name = "android")]
unsafe extern "C" {
    fn ANativeWindow_getWidth(window: *mut c_void) -> i32;
    fn ANativeWindow_getHeight(window: *mut c_void) -> i32;
    fn ANativeWindow_setBuffersGeometry(window: *mut c_void, w: i32, h: i32, format: i32) -> i32;
}

#[link(name = "log")]
unsafe extern "C" {
    fn __android_log_write(priority: i32, tag: *const c_char, text: *const c_char) -> i32;
}

unsafe extern "C" {
    fn glue_poll(block: i32) -> i32;
    fn glue_pad_read(buttons: *mut u32, sticks: *mut f32);
    fn glue_asset(name: *const c_char, len: *mut usize) -> *mut c_void;
    fn glue_free(p: *mut c_void);
    fn glue_finish();
}

use crate::gles::*;

const GL_COLOR_BUFFER_BIT: u32 = 0x4000;

// EGL's numbers (EGL/egl.h).
const EGL_NONE: i32 = 0x3038;
const EGL_RED_SIZE: i32 = 0x3024;
const EGL_GREEN_SIZE: i32 = 0x3023;
const EGL_BLUE_SIZE: i32 = 0x3022;
const EGL_ALPHA_SIZE: i32 = 0x3021;
const EGL_DEPTH_SIZE: i32 = 0x3025;
const EGL_STENCIL_SIZE: i32 = 0x3026;
const EGL_RENDERABLE_TYPE: i32 = 0x3040;
const EGL_SURFACE_TYPE: i32 = 0x3033;
const EGL_WINDOW_BIT: i32 = 0x0004;
const EGL_OPENGL_ES3_BIT: i32 = 0x0040;
const EGL_OPENGL_ES_API: u32 = 0x30A0;
const EGL_CONTEXT_CLIENT_VERSION: i32 = 0x3098;
const EGL_NATIVE_VISUAL_ID: i32 = 0x302E;
const EGL_WIDTH: i32 = 0x3057;
const EGL_HEIGHT: i32 = 0x3056;

static DISPLAY: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static CONFIG: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static SURFACE: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static CONTEXT: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
/// The window the glue last gave (null while there is none).
static WINDOW: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
/// The surface's size, in pixels.
static SCREEN_W: AtomicI32 = AtomicI32::new(1280);
static SCREEN_H: AtomicI32 = AtomicI32::new(720);
/// Set when a new surface was made: the swap interval is given again.
static NEW_SURFACE: AtomicBool = AtomicBool::new(false);

/// The drawing surface's width and height.
pub fn screen() -> (i32, i32) {
    (SCREEN_W.load(Relaxed), SCREEN_H.load(Relaxed))
}

/// The log: stdout and stderr into `log.txt` in the app's folder (made new
/// each run) and to logcat (tag `android-step`), a line at a time.
pub fn log_to_file(path: &std::path::Path) {
    use std::io::{BufRead, Write};
    use std::os::fd::{FromRawFd, IntoRawFd};
    unsafe extern "C" {
        fn pipe(fds: *mut i32) -> i32;
        fn dup2(old: i32, new: i32) -> i32;
    }
    let mut file = std::fs::File::create(path).ok();
    let mut fds = [0i32; 2];
    // SAFETY: `fds` takes the pipe's two ends; 1 and 2 are the standard
    // streams, replaced by its write end.
    unsafe {
        if pipe(fds.as_mut_ptr()) != 0 {
            return;
        }
        dup2(fds[1], 1);
        dup2(fds[1], 2);
    }
    // SAFETY: the read end is ours alone from here.
    let read = unsafe { std::fs::File::from_raw_fd(fds[0]) };
    let _ = std::thread::Builder::new().name("log".into()).spawn(move || {
        let mut lines = std::io::BufReader::new(read);
        let mut line = String::new();
        while lines.read_line(&mut line).is_ok_and(|n| n > 0) {
            if let Some(f) = &mut file {
                let _ = f.write_all(line.as_bytes());
                let _ = f.flush();
            }
            if let Ok(text) = std::ffi::CString::new(line.trim_end().replace('\0', " ")) {
                // SAFETY: NUL-terminated strings that live through the call.
                unsafe { __android_log_write(4, c"android-step".as_ptr(), text.as_ptr()) };
            }
            line.clear();
        }
    });
    let _ = fds[1].into_raw_fd();
    println!("android-step: started");
}

/// The process's memory in use, and the device's, in MB.
pub fn memory() -> (u64, u64) {
    let kb = |text: &str, key: &str| -> u64 {
        text.lines()
            .find(|l| l.starts_with(key))
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|n| n.parse().ok())
            .unwrap_or(0)
    };
    let used = std::fs::read_to_string("/proc/self/status").map_or(0, |t| kb(&t, "VmRSS:"));
    let total = std::fs::read_to_string("/proc/meminfo").map_or(0, |t| kb(&t, "MemTotal:"));
    (used >> 10, total >> 10)
}

/// The glue: the activity has a window (at start, and on coming back).
/// Before [`init`] it is only kept; after, a surface is made on it.
#[unsafe(no_mangle)]
pub extern "C" fn android_step_window_ready(window: *mut c_void) {
    WINDOW.store(window, Relaxed);
    if !CONTEXT.load(Relaxed).is_null() {
        // SAFETY: EGL calls on the drawing thread (the glue calls this from
        // `poll`), with the window the glue holds until it is lost.
        unsafe { make_surface(window) };
    }
}

/// The size the window had when its surface was made.
static WINDOW_SIZE: std::sync::Mutex<(i32, i32)> = std::sync::Mutex::new((0, 0));

/// The window's size in its own pixels (the touch screen's), which the
/// surface ([`screen`]) is scaled up to.
pub fn window_size() -> (i32, i32) {
    *WINDOW_SIZE.lock().unwrap_or_else(|e| e.into_inner())
}

/// The glue: the window may have changed size (turned, resized): when it
/// has, its surface is made again at the new size.
#[unsafe(no_mangle)]
pub extern "C" fn android_step_window_resized(window: *mut c_void) {
    if CONTEXT.load(Relaxed).is_null() || SURFACE.load(Relaxed).is_null() {
        return;
    }
    // SAFETY: the window the glue holds; the geometry back to the window's
    // own size so its size can be read (the surface is remade below or the
    // geometry set again).
    let size = unsafe {
        let mut format = 0;
        eglGetConfigAttrib(DISPLAY.load(Relaxed), CONFIG.load(Relaxed), EGL_NATIVE_VISUAL_ID, &mut format);
        ANativeWindow_setBuffersGeometry(window, 0, 0, format);
        (ANativeWindow_getWidth(window), ANativeWindow_getHeight(window))
    };
    let same = *WINDOW_SIZE.lock().unwrap_or_else(|e| e.into_inner()) == size;
    if same {
        // The same size: the surface kept, at its size again.
        let (w, h) = screen();
        // SAFETY: as above.
        unsafe {
            let mut format = 0;
            eglGetConfigAttrib(DISPLAY.load(Relaxed), CONFIG.load(Relaxed), EGL_NATIVE_VISUAL_ID, &mut format);
            ANativeWindow_setBuffersGeometry(window, w, h, format);
        }
        return;
    }
    println!("android-step: window now {} x {}", size.0, size.1);
    android_step_window_lost();
    // SAFETY: as in `android_step_window_ready`.
    unsafe { make_surface(window) };
}

/// The glue: the window is going; its surface must be let go first.
#[unsafe(no_mangle)]
pub extern "C" fn android_step_window_lost() {
    WINDOW.store(std::ptr::null_mut(), Relaxed);
    let display = DISPLAY.load(Relaxed);
    let surface = SURFACE.swap(std::ptr::null_mut(), Relaxed);
    if !surface.is_null() {
        // SAFETY: the surface `make_surface` made, on the drawing thread;
        // the context stays, current on no surface.
        unsafe {
            eglMakeCurrent(display, std::ptr::null_mut(), std::ptr::null_mut(), CONTEXT.load(Relaxed));
            eglDestroySurface(display, surface);
        }
    }
    crate::sound::set_paused(true);
}

/// A surface on `window`, at most [`MAX_LINES`] high (the display scales it
/// to the screen), made current.
unsafe fn make_surface(window: *mut c_void) {
    let display = DISPLAY.load(Relaxed);
    let config = CONFIG.load(Relaxed);
    // SAFETY: EGL and window calls with the objects `init` made and the
    // window the glue gave.
    unsafe {
        let mut format = 0;
        eglGetConfigAttrib(display, config, EGL_NATIVE_VISUAL_ID, &mut format);
        // The window's own size (a geometry set before would be read back).
        ANativeWindow_setBuffersGeometry(window, 0, 0, format);
        let (ww, wh) = (ANativeWindow_getWidth(window), ANativeWindow_getHeight(window));
        *WINDOW_SIZE.lock().unwrap_or_else(|e| e.into_inner()) = (ww, wh);
        let most = if crate::data(LINES_720).exists() { 720 } else { MAX_LINES };
        // Landscape: the height is the short side.
        let lines = wh.min(ww).min(most).max(1);
        let (w, h) = if wh <= ww {
            ((ww as i64 * lines as i64 / wh.max(1) as i64) as i32, lines)
        } else {
            (lines, (wh as i64 * lines as i64 / ww.max(1) as i64) as i32)
        };
        ANativeWindow_setBuffersGeometry(window, w, h, format);
        let surface = eglCreateWindowSurface(display, config, window, std::ptr::null());
        if surface.is_null() {
            eprintln!("android-step: eglCreateWindowSurface failed (EGL error {:#x})", eglGetError());
            return;
        }
        if eglMakeCurrent(display, surface, surface, CONTEXT.load(Relaxed)) == 0 {
            eprintln!("android-step: eglMakeCurrent failed (EGL error {:#x})", eglGetError());
        }
        let (mut sw, mut sh) = (w, h);
        eglQuerySurface(display, surface, EGL_WIDTH, &mut sw);
        eglQuerySurface(display, surface, EGL_HEIGHT, &mut sh);
        SCREEN_W.store(sw, Relaxed);
        SCREEN_H.store(sh, Relaxed);
        SURFACE.store(surface, Relaxed);
        NEW_SURFACE.store(true, Relaxed);
        println!("android-step: surface {sw} x {sh} on a {ww} x {wh} window");
    }
    crate::sound::set_paused(false);
}

/// The GL ES 3 context, current on a surface on the activity's window. A
/// failure here is reported in the log and ends the app.
pub fn init() {
    // SAFETY: EGL calls on this thread, which keeps the context; every
    // pointer passed lives through its call.
    unsafe {
        let display = eglGetDisplay(std::ptr::null_mut());
        if display.is_null() || eglInitialize(display, std::ptr::null_mut(), std::ptr::null_mut()) == 0 {
            egl_failed("eglInitialize");
        }
        if eglBindAPI(EGL_OPENGL_ES_API) == 0 {
            egl_failed("eglBindAPI(OpenGL ES)");
        }
        let attribs = [
            EGL_RENDERABLE_TYPE,
            EGL_OPENGL_ES3_BIT,
            EGL_SURFACE_TYPE,
            EGL_WINDOW_BIT,
            EGL_RED_SIZE,
            8,
            EGL_GREEN_SIZE,
            8,
            EGL_BLUE_SIZE,
            8,
            EGL_ALPHA_SIZE,
            8,
            EGL_DEPTH_SIZE,
            24,
            EGL_STENCIL_SIZE,
            8,
            EGL_NONE,
        ];
        let mut config = std::ptr::null_mut();
        let mut count = 0;
        if eglChooseConfig(display, attribs.as_ptr(), &mut config, 1, &mut count) == 0 || count == 0 {
            egl_failed("eglChooseConfig");
        }
        let version = [EGL_CONTEXT_CLIENT_VERSION, 3, EGL_NONE];
        let context = eglCreateContext(display, config, std::ptr::null_mut(), version.as_ptr());
        if context.is_null() {
            egl_failed("eglCreateContext");
        }
        DISPLAY.store(display, Relaxed);
        CONFIG.store(config, Relaxed);
        CONTEXT.store(context, Relaxed);
        let window = WINDOW.load(Relaxed);
        if window.is_null() {
            eprintln!("android-step: no window at start");
            std::process::exit(1);
        }
        make_surface(window);
        let text = |name: u32| {
            let s = glGetString(name);
            if s.is_null() { String::new() } else { std::ffi::CStr::from_ptr(s.cast()).to_string_lossy().into_owned() }
        };
        // GL_VENDOR, GL_RENDERER, GL_VERSION, GL_SHADING_LANGUAGE_VERSION.
        println!(
            "android-step: GL {} / {} / {} / GLSL {}; S3TC {}",
            text(0x1F00),
            text(0x1F01),
            text(0x1F02),
            text(0x8B8C),
            has_s3tc()
        );
        let mut vectors = 0;
        glGetIntegerv(0x8DFB, &mut vectors);
        println!("android-step: vertex uniform vectors {vectors}");
    }
}

fn egl_failed(what: &str) -> ! {
    // SAFETY: a plain EGL call.
    let e = unsafe { eglGetError() };
    eprintln!("android-step: {what} failed (EGL error {e:#x})");
    std::process::exit(1);
}

/// The splash ([`SPLASH`]) over the whole screen, shown until the game's
/// first frame (and under the cross saves' screens, [`splash_rgb`]); not
/// shown if the asset is missing or the wrong size.
pub fn splash() {
    let mut len = 0;
    // SAFETY: the glue reads the asset into a buffer of `len` bytes, freed
    // below.
    let rgb = unsafe {
        let p = glue_asset(SPLASH.as_ptr(), &mut len);
        if p.is_null() {
            return;
        }
        let v = std::slice::from_raw_parts(p.cast::<u8>(), len).to_vec();
        glue_free(p);
        v
    };
    if rgb.len() != (PICTURE_W * PICTURE_H * 3) as usize {
        return;
    }
    show(&rgb);
    *SPLASH_RGB.lock().unwrap_or_else(|e| e.into_inner()) = Some(rgb);
}

/// A picture's size for [`show`]: the splash's.
pub const PICTURE_W: i32 = SPLASH_W;
pub const PICTURE_H: i32 = SPLASH_H;

/// The splash's RGB, kept for the cross saves' screens until
/// [`splash_done`].
static SPLASH_RGB: std::sync::Mutex<Option<Vec<u8>>> = std::sync::Mutex::new(None);

/// [`show`]'s texture (0 until the first).
static PICTURE: AtomicU32 = AtomicU32::new(0);

/// The splash's RGB ([`PICTURE_W`] x [`PICTURE_H`]), while it is kept.
pub fn splash_rgb() -> Option<Vec<u8>> {
    SPLASH_RGB.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// The splash again, over the last screen [`show`]n (the cross saves' or
/// the game picker's), while the port data is made or the game boots.
pub fn splash_again() {
    if let Some(rgb) = splash_rgb() {
        show(&rgb);
    }
}

/// The screen as drawn so far (RGBA rows bottom up, the window's size, as
/// `Renderer::read` gives them) as a [`show`] picture: its middle at
/// 16:9, scaled to [`PICTURE_W`] x [`PICTURE_H`] RGB, top row first.
pub fn screen_picture(px: &[u8], sw: i32, sh: i32) -> Vec<u8> {
    let (sw, sh) = (sw.max(1) as usize, sh.max(1) as usize);
    let (pw, ph) = (PICTURE_W as usize, PICTURE_H as usize);
    // The widest 16:9 part of the screen.
    let (cw, ch) = if sw * ph >= sh * pw { (sh * pw / ph, sh) } else { (sw, sw * ph / pw) };
    let (x0, y0) = ((sw - cw) / 2, (sh - ch) / 2);
    let mut out = vec![0u8; pw * ph * 3];
    if px.len() < sw * sh * 4 {
        return out;
    }
    for y in 0..ph {
        // Rows bottom up in `px`.
        let sy = sh - 1 - (y0 + y * ch / ph);
        for x in 0..pw {
            let i = (sy * sw + x0 + x * cw / pw) * 4;
            out[(y * pw + x) * 3..][..3].copy_from_slice(&px[i..i + 3]);
        }
    }
    out
}

/// The splash and [`show`]'s texture let go of: the game draws from here on.
pub fn splash_done() {
    SPLASH_RGB.lock().unwrap_or_else(|e| e.into_inner()).take();
    let tex = PICTURE.swap(0, Relaxed);
    if tex != 0 {
        // SAFETY: a GL call on the drawing thread; nothing draws with it now.
        unsafe { glDeleteTextures(1, &tex) };
    }
}

/// Where a [`show`]n picture lies on the screen: its left, top, width and
/// height as shares of the screen's (16:9 fitted inside, centred).
pub fn picture_rect() -> (f32, f32, f32, f32) {
    let (sw, sh) = screen();
    let k = (PICTURE_W as f32 / PICTURE_H as f32) / (sw as f32 / sh.max(1) as f32);
    let (x, y) = if k <= 1.0 { (k, 1.0) } else { (1.0, 1.0 / k) };
    ((1.0 - x) / 2.0, (1.0 - y) / 2.0, x, y)
}

/// `rgb` (raw RGB, [`PICTURE_W`] x [`PICTURE_H`]) fitted to the screen,
/// then the swap; [`show_again`] draws it again.
pub fn show(rgb: &[u8]) {
    debug_assert_eq!(rgb.len(), (PICTURE_W * PICTURE_H * 3) as usize);
    const GL_TEXTURE_2D: u32 = 0x0DE1;
    const GL_RGB: u32 = 0x1907;
    const GL_UNSIGNED_BYTE: u32 = 0x1401;
    const GL_LINEAR: i32 = 0x2601;
    const GL_TEXTURE_MIN_FILTER: u32 = 0x2801;
    const GL_TEXTURE_MAG_FILTER: u32 = 0x2800;
    const GL_UNPACK_ALIGNMENT: u32 = 0x0CF5;
    // SAFETY: GL calls on the drawing thread; glTexImage2D copies the
    // texels.
    unsafe {
        let mut tex = PICTURE.load(Relaxed);
        if tex == 0 {
            glGenTextures(1, &mut tex);
            PICTURE.store(tex, Relaxed);
        }
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR);
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RGB as i32, PICTURE_W, PICTURE_H, 0, GL_RGB, GL_UNSIGNED_BYTE, rgb.as_ptr().cast());
        glPixelStorei(GL_UNPACK_ALIGNMENT, 4);
        glBindTexture(GL_TEXTURE_2D, 0);
    }
    show_again();
}

/// The last [`show`]n picture drawn again and swapped (nothing while the
/// app has no surface); a refresh's wait at most.
pub fn show_again() {
    const GL_TEXTURE_2D: u32 = 0x0DE1;
    const GL_FLOAT: u32 = 0x1406;
    const GL_TEXTURE_ENV: u32 = 0x2300;
    const GL_TEXTURE_ENV_MODE: u32 = 0x2200;
    const GL_REPLACE: i32 = 0x1E01;
    const GL_MODULATE: i32 = 0x2100;
    const GL_VERTEX_ARRAY: u32 = 0x8074;
    const GL_TEXTURE_COORD_ARRAY: u32 = 0x8078;
    const GL_TRIANGLE_STRIP: u32 = 0x0005;
    const GL_PROJECTION: u32 = 0x1701;
    const GL_MODELVIEW: u32 = 0x1700;
    const GL_DEPTH_TEST: u32 = 0x0B71;
    const GL_SCISSOR_TEST: u32 = 0x0C11;
    const GL_BLEND: u32 = 0x0BE2;
    const GL_ALPHA_TEST: u32 = 0x0BC0;
    let tex = PICTURE.load(Relaxed);
    let surface = SURFACE.load(Relaxed);
    if tex == 0 || surface.is_null() {
        std::thread::sleep(std::time::Duration::from_millis(16));
        return;
    }
    let (sw, sh) = screen();
    let (l, t, w, h) = picture_rect();
    // Clip-space corners; the texture's first row is the picture's top.
    let (x0, x1, y0, y1) = (l * 2.0 - 1.0, (l + w) * 2.0 - 1.0, 1.0 - t * 2.0, 1.0 - (t + h) * 2.0);
    let pos: [f32; 8] = [x0, y0, x1, y0, x0, y1, x1, y1];
    let uv: [f32; 8] = [0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 1.0];
    // SAFETY: GL calls on the drawing thread; the pointers outlive the
    // draw.
    unsafe {
        glBindTexture(GL_TEXTURE_2D, tex);
        glViewport(0, 0, sw, sh);
        glMatrixMode(GL_PROJECTION);
        glLoadIdentity();
        glMatrixMode(GL_MODELVIEW);
        glLoadIdentity();
        for cap in [GL_DEPTH_TEST, GL_SCISSOR_TEST, GL_BLEND, GL_ALPHA_TEST] {
            glDisable(cap);
        }
        glClearColor(0.0, 0.0, 0.0, 1.0);
        glClear(GL_COLOR_BUFFER_BIT);
        glEnable(GL_TEXTURE_2D);
        glTexEnvi(GL_TEXTURE_ENV, GL_TEXTURE_ENV_MODE, GL_REPLACE);
        glEnableClientState(GL_VERTEX_ARRAY);
        glEnableClientState(GL_TEXTURE_COORD_ARRAY);
        glVertexPointer(2, GL_FLOAT, 0, pos.as_ptr().cast());
        glTexCoordPointer(2, GL_FLOAT, 0, uv.as_ptr().cast());
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
        glDisableClientState(GL_VERTEX_ARRAY);
        glDisableClientState(GL_TEXTURE_COORD_ARRAY);
        glDisable(GL_TEXTURE_2D);
        glTexEnvi(GL_TEXTURE_ENV, GL_TEXTURE_ENV_MODE, GL_MODULATE);
        glBindTexture(GL_TEXTURE_2D, 0);
        if NEW_SURFACE.swap(false, Relaxed) {
            eglSwapInterval(DISPLAY.load(Relaxed), 1);
        }
        eglSwapBuffers(DISPLAY.load(Relaxed), surface);
    }
}

// The glue's pad bits (glue/android_glue.c), by position: A the bottom
// face button.
const PAD_A: u32 = 1 << 0;
const PAD_B: u32 = 1 << 1;
const PAD_X: u32 = 1 << 2;
const PAD_Y: u32 = 1 << 3;
const PAD_L1: u32 = 1 << 4;
const PAD_R1: u32 = 1 << 5;
const PAD_L2: u32 = 1 << 6;
const PAD_R2: u32 = 1 << 7;
const PAD_L3: u32 = 1 << 8;
const PAD_R3: u32 = 1 << 9;
const PAD_START: u32 = 1 << 10;
const PAD_SELECT: u32 = 1 << 11;
const PAD_UP: u32 = 1 << 12;
const PAD_DOWN: u32 = 1 << 13;
const PAD_LEFT: u32 = 1 << 14;
const PAD_RIGHT: u32 = 1 << 15;

/// Each pad button and the PS2 button it is, by position: the bottom face
/// button Cross, the right Circle, the left Square, the top Triangle; the
/// bumpers L1 / R1, the triggers L2 / R2, the stick clicks L3 / R3.
const MAP: [(u32, piney_input::Buttons); 16] = {
    use piney_input::Buttons as P;
    [
        (PAD_A, P::CROSS),
        (PAD_B, P::CIRCLE),
        (PAD_X, P::SQUARE),
        (PAD_Y, P::TRIANGLE),
        (PAD_L1, P::L1),
        (PAD_R1, P::R1),
        (PAD_L2, P::L2),
        (PAD_R2, P::R2),
        (PAD_L3, P::L3),
        (PAD_R3, P::R3),
        (PAD_START, P::START),
        (PAD_SELECT, P::SELECT),
        (PAD_UP, P::UP),
        (PAD_DOWN, P::DOWN),
        (PAD_LEFT, P::LEFT),
        (PAD_RIGHT, P::RIGHT),
    ]
};

/// A stick axis (-1..1, down positive, as Android gives it) as the PS2's
/// byte (0..255, 128 the middle, up 0).
fn axis(v: f32) -> u8 {
    ((v.clamp(-1.0, 1.0) * 127.5) + 128.0).clamp(0.0, 255.0) as u8
}

/// A stick (x, y) moved from its round range out to a square one: a pad's
/// stick at full tilt lies on a circle, a diagonal reaching only ~71% on
/// each axis, where the PS2's reaches nearly the corner. The game reads
/// each axis, so a full diagonal walked instead of running. The direction
/// is kept; the length along it becomes the larger axis's.
fn squared(x: f32, y: f32) -> (f32, f32) {
    let m = x.abs().max(y.abs());
    if m == 0.0 {
        return (0.0, 0.0);
    }
    let k = (x * x + y * y).sqrt() / m;
    ((x * k).clamp(-1.0, 1.0), (y * k).clamp(-1.0, 1.0))
}

/// The sticks' positions in the log when one leaves or comes back to the
/// middle, or turns to another eighth: to check them by hand.
fn sticks_changed(lx: u8, ly: u8, rx: u8, ry: u8) {
    let zone = |x: u8, y: u8| {
        let (dx, dy) = (i32::from(x) - 128, i32::from(y) - 128);
        if dx * dx + dy * dy < 48 * 48 { 8 } else { (((dy as f32).atan2(dx as f32) / std::f32::consts::FRAC_PI_4).round() as i32).rem_euclid(8) as u32 }
    };
    static LAST: AtomicU32 = AtomicU32::new(8 << 4 | 8);
    let now = zone(lx, ly) << 4 | zone(rx, ry);
    if LAST.swap(now, Relaxed) != now {
        println!("android-step: sticks: left ({lx}, {ly}) right ({rx}, {ry})");
    }
}

/// The activity's events handled; while the app is away (no window, or
/// paused) this sleeps until it is back. Ends the app when the system asks.
pub fn idle() {
    // SAFETY: the glue's loop, on its thread (this one).
    if unsafe { glue_poll(1) } != 0 {
        quit();
    }
}

/// The pad as the PS2's (every connected pad's buttons together). Also
/// where the activity's events are handled ([`idle`]).
pub fn poll() -> piney_input::Raw {
    poll_with(true)
}

/// [`poll`], with the on-screen controls' buttons and sticks or without
/// (the cross saves' screens read taps themselves, [`crate::ui`]).
pub fn poll_with(touch: bool) -> piney_input::Raw {
    idle();
    let mut held = 0u32;
    let mut sticks = [0f32; 4];
    // SAFETY: both are written by the call.
    unsafe { glue_pad_read(&mut held, sticks.as_mut_ptr()) };
    let mut buttons = 0u32;
    for (n, p) in MAP {
        if held & n != 0 {
            buttons |= p.0;
        }
    }
    // The on-screen controls: their buttons with the pad's, and a stick a
    // finger holds over the pad's.
    let (touched, touch_sticks) = if touch { crate::touch::read(window_size()) } else { (0, [None, None]) };
    buttons |= touched;
    for (i, t) in touch_sticks.into_iter().enumerate() {
        if let Some((x, y)) = t {
            sticks[2 * i] = x;
            sticks[2 * i + 1] = y;
        }
    }
    let (l, r) = (squared(sticks[0], sticks[1]), squared(sticks[2], sticks[3]));
    let (lx, ly, rx, ry) = (axis(l.0), axis(l.1), axis(r.0), axis(r.1));
    sticks_changed(lx, ly, rx, ry);
    piney_input::Raw { buttons: piney_input::Buttons(buttons), analog: true, lx, ly, rx, ry, pressure: None }
}

/// Back to the launcher: the activity finished, and the process with it.
pub fn quit() -> ! {
    use std::io::Write;
    println!("android-step: quit");
    let _ = std::io::stdout().flush();
    // SAFETY: a plain call on the glue's thread.
    unsafe { glue_finish() };
    // Give the log's thread a moment with the last lines.
    std::thread::sleep(std::time::Duration::from_millis(50));
    std::process::exit(0)
}

/// Where the game's 4:3 picture goes: the screen's full height, centred.
pub fn view() -> crate::gl_draw::Viewport {
    let (sw, sh) = screen();
    let w = (sh as f32 * 4.0 / 3.0).round() as i32;
    if w <= sw {
        crate::gl_draw::Viewport { x: (sw - w) / 2, y: 0, w, h: sh, wide: None }
    } else {
        // A screen narrower than 4:3: the full width.
        let h = (sw as f32 * 3.0 / 4.0).round() as i32;
        crate::gl_draw::Viewport { x: 0, y: (sh - h) / 2, w: sw, h, wide: None }
    }
}

/// With this flag file in the app's folder, the wide picture goes no
/// wider than 16:9 (the Switch's and Vita's screens), centred, black
/// beyond. Without it, it spans the whole screen, however wide: Mac Anu, a
/// field, the opening cutscene and the title were checked at 2.1:1.
fn widest_16x9() -> std::path::PathBuf {
    crate::data("16x9")
}

/// [`view`] across the screen ([`crate::gl_draw::Viewport::wide`]), or up
/// to 16:9 with [`widest_16x9`].
pub fn wide_view() -> crate::gl_draw::Viewport {
    let (sw, _) = screen();
    let v = view();
    let w = if widest_16x9().exists() { sw.min((v.h as f32 * 16.0 / 9.0).round() as i32) } else { sw };
    crate::gl_draw::Viewport { wide: Some((w, v.h)), ..v }
}

/// When the last frame was due to be shown.
static DUE: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);

/// The frame shown, `rate` PS2 fields after the last
/// (`ccSystem::frameRate`: 1, a game frame every 1/59.94 s; 2, every
/// other). Phones' screens run at 60, 90 or 120 Hz, so the game's clock is
/// kept here (a sleep to the frame's time, then the swap at the display's
/// next refresh) rather than by the swap interval, as the consoles do.
pub fn swap(rate: u32) {
    let display = DISPLAY.load(Relaxed);
    let surface = SURFACE.load(Relaxed);
    if surface.is_null() {
        return;
    }
    let period = std::time::Duration::from_secs_f64(f64::from(rate.max(1)) / 59.94);
    {
        let mut due = DUE.lock().unwrap_or_else(|e| e.into_inner());
        let now = std::time::Instant::now();
        let next = match *due {
            // Behind by more than a frame (a hitch, the app away): the
            // clock starts again from now.
            Some(d) if d + period + period > now => d + period,
            _ => now,
        };
        // Up to a refresh early (8 ms at 120 Hz): the swap waits for it.
        let early = std::time::Duration::from_millis(4);
        if next > now + early {
            std::thread::sleep(next - now - early);
        }
        *due = Some(next);
    }
    // SAFETY: EGL calls on the drawing thread, which holds the context.
    unsafe {
        if NEW_SURFACE.swap(false, Relaxed) {
            eglSwapInterval(display, 1);
        }
        crate::touch::draw(screen());
        eglSwapBuffers(display, surface);
    }
}

/// Waits for the GPU's work so far.
pub fn finish() {
    // SAFETY: a GL call on the drawing thread, which holds the context.
    unsafe { glFinish() }
}

