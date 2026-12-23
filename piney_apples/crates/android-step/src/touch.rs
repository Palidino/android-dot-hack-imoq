//! On-screen controls: a PS2 pad drawn over the picture, read from the
//! touch screen into the same buttons and sticks a gamepad gives
//! ([`crate::present::poll`] puts the two together).
//!
//! Shown until a gamepad is used, and again once the screen is touched
//! (the glue's `glue_input_mode`); never with the `notouch` flag file.
//!
//! Layout, in `s` (a face button's width: about 0.45 inch, from the
//! screen's density, kept between 9% and 16% of the screen's height):
//! the two sides mirror each other: the d-pad bottom left and the face
//! buttons bottom right, each stick beside them towards the middle; L1 /
//! L2 and R1 / R2 in the top corners, L3 / R3 (the stick clicks) beside
//! them; SELECT and START at the top's middle.
//!
//! - The sticks float: a finger that comes down on its half of the screen
//!   anywhere but a button takes that side's stick, centred where it
//!   landed, until it lifts (wherever it slides); full tilt is 0.9 `s`
//!   from there. Untouched, each stick is drawn at its place above.
//! - The d-pad takes any finger over it, by its angle (eight ways), so a
//!   finger can roll between directions.
//! - A face button takes any finger within 0.75 `s` of its middle: between
//!   two neighbours, both (as on a real pad, with a thumb). The cluster's
//!   whole disc (1.8 `s` from its middle) is the buttons': a finger in
//!   the gap between them presses nothing and doesn't take the stick.
//! - Untouched controls are faint (the sticks fainter still), a held one
//!   clearer.
//!
//! The art is Kenney's Input Prompts (CC0), `port/android/art/touch/`, in
//! one atlas (`assets/touch.rgba`, 10 x 2 tiles of 128 x 128, made by
//! `build.sh`): the tile numbers below are the files' numbers.

use std::ffi::{CString, c_char, c_void};
use std::sync::Mutex;

use piney_input::Buttons;

use crate::gles::*;

unsafe extern "C" {
    fn glue_touches(out: *mut Finger, max: i32) -> i32;
    fn glue_input_mode() -> i32;
    fn glue_density() -> i32;
    fn glue_asset(name: *const c_char, len: *mut usize) -> *mut c_void;
    fn glue_free(p: *mut c_void);
}

/// A finger as the glue keeps it: its pointer id and place in the
/// window's pixels.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Finger {
    id: i32,
    x: f32,
    y: f32,
}

const TILE: usize = 128;
const ATLAS_W: usize = TILE * 10;
const ATLAS_H: usize = TILE * 2;

// Tiles: the files' numbers in port/android/art/touch/.
const T_CROSS: u32 = 0;
const T_CIRCLE: u32 = 1;
const T_SQUARE: u32 = 2;
const T_TRIANGLE: u32 = 3;
const T_DPAD: u32 = 4;
/// Up, down, left, right: the d-pad with that arm lit.
const T_DPAD_LIT: [u32; 4] = [5, 6, 7, 8];
const T_STICK_L: u32 = 9;
const T_STICK_R: u32 = 10;
const T_L1: u32 = 11;
const T_L2: u32 = 12;
const T_R1: u32 = 13;
const T_R2: u32 = 14;
const T_START: u32 = 15;
const T_SELECT: u32 = 16;
const T_L3: u32 = 17;
const T_R3: u32 = 18;
/// A ring for a stick's base, drawn here at load (no file).
const T_RING: u32 = 19;

/// How opaque the controls are, a held one, and a stick no finger has
/// (it shows where a thumb would find it, and little more).
const ALPHA: f32 = 0.3;
const ALPHA_HELD: f32 = 0.7;
const ALPHA_STICK_IDLE: f32 = 0.15;

/// A place in the layout: x from the screen's left (or right, when
/// `right`), y from the top (or bottom, when `bottom`), in `s`.
#[derive(Clone, Copy)]
struct At {
    x: f32,
    y: f32,
    right: bool,
    bottom: bool,
}

const fn at(x: f32, y: f32, right: bool, bottom: bool) -> At {
    At { x, y, right, bottom }
}

const L_STICK: At = at(4.6, 1.2, false, true);
const DPAD: At = at(2.0, 2.4, false, true);
const FACE: At = at(2.0, 2.4, true, true);
const R_STICK: At = at(4.6, 1.2, true, true);
/// Face buttons from the cluster's middle (x right, y down), in `s`.
const FACE_BUTTONS: [(f32, f32, u32, Buttons); 4] = [
    (0.0, 0.95, T_CROSS, Buttons::CROSS),
    (0.95, 0.0, T_CIRCLE, Buttons::CIRCLE),
    (-0.95, 0.0, T_SQUARE, Buttons::SQUARE),
    (0.0, -0.95, T_TRIANGLE, Buttons::TRIANGLE),
];
/// The small buttons: place, size (in `s`), tile, button.
const SMALL: [(At, f32, u32, Buttons); 8] = [
    (at(0.8, 0.7, false, false), 1.2, T_L2, Buttons::L2),
    (at(2.1, 0.7, false, false), 1.2, T_L1, Buttons::L1),
    (at(0.8, 0.7, true, false), 1.2, T_R2, Buttons::R2),
    (at(2.1, 0.7, true, false), 1.2, T_R1, Buttons::R1),
    // The stick clicks, beside L1 / R1 towards the middle (moved in no
    // further than SELECT / START allow: see `place`).
    (at(L3_X, 0.7, false, false), 1.0, T_L3, Buttons::L3),
    (at(L3_X, 0.7, true, false), 1.0, T_R3, Buttons::R3),
    // From the middle: negative x is left of it (see `place`).
    (at(-0.75, 0.6, false, false), 1.1, T_SELECT, Buttons::SELECT),
    (at(0.75, 0.6, false, false), 1.1, T_START, Buttons::START),
];
/// L3 / R3 from their edges (in `s`); nearer than this on a narrow screen.
const L3_X: f32 = 3.3;

/// SELECT and START are placed from the screen's middle.
const MIDDLE: [bool; 8] = [false, false, false, false, false, false, true, true];

/// A stick's base radius and how far its finger reaches full tilt (in
/// `s`).
const STICK_BASE: f32 = 1.15;
const STICK_FULL: f32 = 0.9;
const DPAD_SIZE: f32 = 2.4;
/// The face cluster's reach from its middle (in `s`): a button's distance
/// from it and a little more than its own reach.
const FACE_REACH: f32 = 0.95 + 0.85;

/// What the controls hold now.
#[derive(Default)]
struct State {
    /// The finger each stick took, the middle it came down at (screen
    /// heights from the top left), and its offset from there (-1..1, down
    /// positive).
    sticks: [Option<Held>; 2],
    /// The fingers down at the last read (a finger not among them is new).
    known: Vec<i32>,
    buttons: u32,
    /// The d-pad's lit arms: up, down, left, right.
    dpad: [bool; 4],
    shown: bool,
    /// The flag file looked for once.
    off: Option<bool>,
}

#[derive(Clone, Copy)]
struct Held {
    id: i32,
    centre: (f32, f32),
    offset: (f32, f32),
}

static STATE: Mutex<State> = Mutex::new(State {
    sticks: [None, None],
    known: Vec::new(),
    buttons: 0,
    dpad: [false; 4],
    shown: false,
    off: None,
});

/// A face button's width as a share of the screen's height.
fn unit(height_px: f32) -> f32 {
    // SAFETY: a read of the glue's configuration.
    let dpi = unsafe { glue_density() } as f32;
    (0.45 * dpi / height_px.max(1.0)).clamp(0.09, 0.16)
}

/// `a` on a screen `aspect` wide and 1 high, top-left origin, `s` the unit.
fn place(a: At, middle: bool, aspect: f32, s: f32) -> (f32, f32) {
    // L3 / R3 kept half a unit clear of SELECT / START (their outer edges
    // 1.3 from the middle), but never over L1 / R1.
    let a = if a.x == L3_X && !middle { At { x: L3_X.min(aspect / 2.0 / s - 2.3).max(2.95), ..a } } else { a };
    let x = if middle {
        aspect / 2.0 + a.x * s
    } else if a.right {
        aspect - a.x * s
    } else {
        a.x * s
    };
    let y = if a.bottom { 1.0 - a.y * s } else { a.y * s };
    (x, y)
}

/// The buttons a finger at (`x`, `y`) is on, and the d-pad's arms it lights
/// (up, down, left, right); `None` when it is on no button (the d-pad's
/// whole disc counts, its dead middle too).
fn buttons_at(x: f32, y: f32, aspect: f32, s: f32) -> Option<(u32, [bool; 4])> {
    let mut on = false;
    let mut buttons = 0u32;
    let mut dpad = [false; 4];
    let (dx0, dy0) = place(DPAD, false, aspect, s);
    let (dx, dy) = (x - dx0, y - dy0);
    let r = (dx * dx + dy * dy).sqrt();
    if r < DPAD_SIZE * 0.6 * s {
        on = true;
        if r > 0.2 * s {
            // Eight ways by the angle: 0 right, 2 down, 4 left, 6 up (y is
            // down).
            let eighth = ((dy.atan2(dx) / std::f32::consts::FRAC_PI_4).round() as i32).rem_euclid(8);
            dpad = [matches!(eighth, 5..=7), matches!(eighth, 1..=3), matches!(eighth, 3..=5), matches!(eighth, 7 | 0 | 1)];
        }
    }
    let (fx, fy) = place(FACE, false, aspect, s);
    // The cluster's whole disc is the buttons': a thumb in the gap between
    // them (or just off one) presses nothing, but doesn't take the right
    // stick either.
    if ((x - fx).powi(2) + (y - fy).powi(2)).sqrt() < FACE_REACH * s {
        on = true;
    }
    for (ox, oy, _, b) in FACE_BUTTONS {
        let (bx, by) = (fx + ox * s, fy + oy * s);
        if ((x - bx).powi(2) + (y - by).powi(2)).sqrt() < 0.75 * s {
            buttons |= b.0;
            on = true;
        }
    }
    for ((a, size, _, b), middle) in SMALL.into_iter().zip(MIDDLE) {
        let (bx, by) = place(a, middle, aspect, s);
        let half = size * 0.6 * s;
        if (x - bx).abs() < half && (y - by).abs() < half {
            buttons |= b.0;
            on = true;
        }
    }
    on.then_some((buttons, dpad))
}

/// What the touch screen holds: PS2 buttons, and each stick's (x, y) as
/// -1..1 (down positive) when a finger has it. Called once a frame, by
/// [`crate::present::poll`].
pub fn read(window: (i32, i32)) -> (u32, [Option<(f32, f32)>; 2]) {
    let mut st = STATE.lock().unwrap_or_else(|e| e.into_inner());
    if *st.off.get_or_insert_with(|| crate::data("notouch").exists()) {
        return (0, [None, None]);
    }
    // SAFETY: a read of the glue's state, on its thread.
    st.shown = unsafe { glue_input_mode() } != 1;
    let mut fingers = [Finger::default(); 10];
    // SAFETY: room for 10 is passed.
    let n = unsafe { glue_touches(fingers.as_mut_ptr(), fingers.len() as i32) }.max(0) as usize;
    let fingers = &fingers[..n];
    let (ww, wh) = (window.0.max(1) as f32, window.1.max(1) as f32);
    let aspect = ww / wh;
    let s = unit(wh);
    // Each finger at 1 = the screen's height.
    let pos = |f: &Finger| (f.x / wh, f.y / wh);

    // A stick keeps its finger while it is down.
    for held in &mut st.sticks {
        *held = held.and_then(|h| fingers.iter().find(|f| f.id == h.id).map(|f| Held { offset: tilt(h.centre, pos(f), s), ..h }));
    }
    let mut buttons = 0u32;
    let mut dpad = [false; 4];
    for f in fingers {
        if st.sticks.iter().flatten().any(|h| h.id == f.id) {
            continue;
        }
        let (x, y) = pos(f);
        let on = buttons_at(x, y, aspect, s);
        let side = usize::from(x >= aspect / 2.0);
        if on.is_none() && !st.known.contains(&f.id) && st.sticks[side].is_none() {
            // A new finger off the buttons: its side's stick, centred here.
            st.sticks[side] = Some(Held { id: f.id, centre: (x, y), offset: (0.0, 0.0) });
            continue;
        }
        if let Some((b, d)) = on {
            buttons |= b;
            for (lit, on) in dpad.iter_mut().zip(d) {
                *lit |= on;
            }
        }
    }
    st.known = fingers.iter().map(|f| f.id).collect();
    for (lit, b) in dpad.iter().zip([Buttons::UP, Buttons::DOWN, Buttons::LEFT, Buttons::RIGHT]) {
        if *lit {
            buttons |= b.0;
        }
    }
    if buttons != st.buttons {
        println!("android-step: touch: buttons {buttons:#06x}");
    }
    st.buttons = buttons;
    st.dpad = dpad;
    (buttons, st.sticks.map(|h| h.map(|h| h.offset)))
}

/// A stick's tilt for a finger at `at` from the middle `centre`: -1..1 a
/// way, kept within the circle.
fn tilt(centre: (f32, f32), at: (f32, f32), s: f32) -> (f32, f32) {
    let (mut dx, mut dy) = ((at.0 - centre.0) / (STICK_FULL * s), (at.1 - centre.1) / (STICK_FULL * s));
    let len = (dx * dx + dy * dy).sqrt();
    if len > 1.0 {
        dx /= len;
        dy /= len;
    }
    (dx, dy)
}

const GL_VERTEX_SHADER: u32 = 0x8B31;
const GL_FRAGMENT_SHADER: u32 = 0x8B30;
const GL_COMPILE_STATUS: u32 = 0x8B81;
const GL_LINK_STATUS: u32 = 0x8B82;
const GL_ARRAY_BUFFER: u32 = 0x8892;
const GL_ARRAY_BUFFER_BINDING: u32 = 0x8894;
const GL_STREAM_DRAW: u32 = 0x88E0;
const GL_FLOAT: u32 = 0x1406;
const GL_UNSIGNED_BYTE: u32 = 0x1401;
const GL_TRIANGLES: u32 = 0x0004;
const GL_TEXTURE_2D: u32 = 0x0DE1;
const GL_TEXTURE0: u32 = 0x84C0;
const GL_TEXTURE_BINDING_2D: u32 = 0x8069;
const GL_ACTIVE_TEXTURE: u32 = 0x84E0;
const GL_TEXTURE_MAG_FILTER: u32 = 0x2800;
const GL_TEXTURE_MIN_FILTER: u32 = 0x2801;
const GL_TEXTURE_WRAP_S: u32 = 0x2802;
const GL_TEXTURE_WRAP_T: u32 = 0x2803;
const GL_LINEAR: i32 = 0x2601;
const GL_CLAMP_TO_EDGE: i32 = 0x812F;
const GL_RGBA: u32 = 0x1908;
const GL_UNPACK_ALIGNMENT: u32 = 0x0CF5;
const GL_BLEND: u32 = 0x0BE2;
const GL_DEPTH_TEST: u32 = 0x0B71;
const GL_STENCIL_TEST: u32 = 0x0B90;
const GL_SCISSOR_TEST: u32 = 0x0C11;
const GL_CULL_FACE: u32 = 0x0B44;
const GL_VIEWPORT: u32 = 0x0BA2;
const GL_BLEND_SRC_RGB: u32 = 0x80C9;
const GL_BLEND_DST_RGB: u32 = 0x80C8;
const GL_BLEND_SRC_ALPHA: u32 = 0x80CB;
const GL_BLEND_DST_ALPHA: u32 = 0x80CA;
const GL_ONE: u32 = 1;
const GL_ONE_MINUS_SRC_ALPHA: u32 = 0x0303;
const GL_COLOR_WRITEMASK: u32 = 0x0C23;
const A_POS: u32 = 0;
const A_UV: u32 = 1;
const A_ALPHA: u32 = 2;

const VERTEX: &str = r"
attribute vec2 a_pos;
attribute vec2 a_uv;
attribute float a_alpha;
varying vec2 v_uv;
varying float v_alpha;
void main() {
    v_uv = a_uv;
    v_alpha = a_alpha;
    gl_Position = vec4(a_pos, 0.0, 1.0);
}
";

/// The atlas is premultiplied: the colour and alpha both scaled.
const FRAGMENT: &str = r"
uniform sampler2D u_tex;
varying vec2 v_uv;
varying float v_alpha;
void main() {
    gl_FragColor = texture2D(u_tex, v_uv) * v_alpha;
}
";

/// The program, atlas and vertex buffer, made at the first draw; `None`
/// inside when they could not be.
struct Gl {
    program: u32,
    texture: u32,
    buffer: u32,
}

static GL: Mutex<Option<Option<Gl>>> = Mutex::new(None);

/// The atlas from the APK, premultiplied, with the ring drawn in.
fn atlas() -> Option<Vec<u8>> {
    let mut len = 0;
    // SAFETY: the glue reads the asset into a buffer of `len` bytes, freed
    // below.
    let mut rgba = unsafe {
        let p = glue_asset(c"touch.rgba".as_ptr(), &mut len);
        if p.is_null() {
            return None;
        }
        let v = std::slice::from_raw_parts(p.cast::<u8>(), len).to_vec();
        glue_free(p);
        v
    };
    if rgba.len() != ATLAS_W * ATLAS_H * 4 {
        return None;
    }
    // Tiles past the files' (ffmpeg's tile fills them black): clear, and
    // the ring in the first.
    let first_free = T_RING as usize;
    for tile in first_free..20 {
        let (tx, ty) = (tile % 10 * TILE, tile / 10 * TILE);
        for y in 0..TILE {
            for x in 0..TILE {
                let o = ((ty + y) * ATLAS_W + tx + x) * 4;
                if tile == first_free {
                    // A soft dark disc with a white rim.
                    let (dx, dy) = (x as f32 + 0.5 - 64.0, y as f32 + 0.5 - 64.0);
                    let r = (dx * dx + dy * dy).sqrt();
                    let disc = (62.0 - r).clamp(0.0, 1.0);
                    let rim = (1.0 - ((r - 58.0).abs() - 3.0).max(0.0)).clamp(0.0, 1.0);
                    let a = disc * 0.35 + rim * 0.65;
                    let white = if a > 0.0 { rim * 0.65 / a } else { 0.0 };
                    let c = (white * 255.0) as u8;
                    rgba[o..o + 4].copy_from_slice(&[c, c, c, (a * 255.0) as u8]);
                    continue;
                }
                rgba[o..o + 4].copy_from_slice(&[0, 0, 0, 0]);
            }
        }
    }
    for px in rgba.chunks_exact_mut(4) {
        let a = u16::from(px[3]);
        for c in &mut px[..3] {
            *c = ((u16::from(*c) * a + 127) / 255) as u8;
        }
    }
    Some(rgba)
}

unsafe fn make() -> Result<Gl, String> {
    let rgba = atlas().ok_or("no touch.rgba in the APK")?;
    // SAFETY: GL calls on the drawing thread with data that outlives them.
    unsafe {
        let compile = |kind: u32, src: &str| -> Result<u32, String> {
            let sh = glCreateShader(kind);
            let text = CString::new(format!("#version 120\n{src}")).map_err(|e| e.to_string())?;
            let ptr = text.as_ptr();
            glShaderSource(sh, 1, &ptr, std::ptr::null());
            glCompileShader(sh);
            let mut ok = 0;
            glGetShaderiv(sh, GL_COMPILE_STATUS, &mut ok);
            if ok == 0 {
                return Err(format!("shader {kind:#x} did not compile"));
            }
            Ok(sh)
        };
        let (vs, fs) = (compile(GL_VERTEX_SHADER, VERTEX)?, compile(GL_FRAGMENT_SHADER, FRAGMENT)?);
        let program = glCreateProgram();
        glAttachShader(program, vs);
        glAttachShader(program, fs);
        glBindAttribLocation(program, A_POS, c"a_pos".as_ptr());
        glBindAttribLocation(program, A_UV, c"a_uv".as_ptr());
        glBindAttribLocation(program, A_ALPHA, c"a_alpha".as_ptr());
        glLinkProgram(program);
        let mut ok = 0;
        glGetProgramiv(program, GL_LINK_STATUS, &mut ok);
        if ok == 0 {
            return Err("link failed".into());
        }
        let mut texture = 0;
        glGenTextures(1, &mut texture);
        glBindTexture(GL_TEXTURE_2D, texture);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE);
        glPixelStorei(GL_UNPACK_ALIGNMENT, 4);
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as i32, ATLAS_W as i32, ATLAS_H as i32, 0, GL_RGBA, GL_UNSIGNED_BYTE, rgba.as_ptr().cast());
        let mut buffer = 0;
        glGenBuffers(1, &mut buffer);
        Ok(Gl { program, texture, buffer })
    }
}

/// The controls drawn over the frame (if shown), on a surface `screen`
/// pixels: called just before the swap. GL's state is as it was after.
pub fn draw(screen: (i32, i32)) {
    let st = STATE.lock().unwrap_or_else(|e| e.into_inner());
    if !st.shown || st.off == Some(true) {
        return;
    }
    let mut gl = GL.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: on the drawing thread, which holds the context.
    let made = gl.get_or_insert_with(|| match unsafe { make() } {
        Ok(g) => {
            println!("android-step: on-screen controls ready");
            Some(g)
        }
        Err(e) => {
            println!("android-step: on-screen controls off: {e}");
            None
        }
    });
    let Some(g) = made.as_ref() else { return };

    let (sw, sh) = (screen.0.max(1) as f32, screen.1.max(1) as f32);
    let aspect = sw / sh;
    let s = unit(sh * window_scale());
    // Quads: middle (x, y in screen heights from the top-left), size (in
    // screen heights), tile, alpha.
    let mut quads: Vec<((f32, f32), f32, u32, f32)> = Vec::new();
    let held = |b: Buttons| if st.buttons & b.0 != 0 { ALPHA_HELD } else { ALPHA };
    for (i, (centre, tile)) in [(L_STICK, T_STICK_L), (R_STICK, T_STICK_R)].into_iter().enumerate() {
        let (cx, cy) = st.sticks[i].map_or_else(|| place(centre, false, aspect, s), |h| h.centre);
        let ring = if st.sticks[i].is_some() { ALPHA } else { ALPHA_STICK_IDLE };
        quads.push(((cx, cy), STICK_BASE * 2.0 * s, T_RING, ring));
        let (ox, oy, a) = st.sticks[i].map_or((0.0, 0.0, ALPHA_STICK_IDLE), |h| (h.offset.0, h.offset.1, ALPHA_HELD));
        quads.push(((cx + ox * STICK_FULL * s, cy + oy * STICK_FULL * s), 1.2 * s, tile, a));
    }
    let dpad = place(DPAD, false, aspect, s);
    let any = st.dpad.iter().any(|d| *d);
    quads.push((dpad, DPAD_SIZE * s, T_DPAD, if any { ALPHA_HELD } else { ALPHA }));
    for (lit, tile) in st.dpad.iter().zip(T_DPAD_LIT) {
        if *lit {
            quads.push((dpad, DPAD_SIZE * s, tile, ALPHA_HELD));
        }
    }
    let (fx, fy) = place(FACE, false, aspect, s);
    for (ox, oy, tile, b) in FACE_BUTTONS {
        quads.push(((fx + ox * s, fy + oy * s), 1.05 * s, tile, held(b)));
    }
    for ((a, size, tile, b), middle) in SMALL.into_iter().zip(MIDDLE) {
        quads.push((place(a, middle, aspect, s), size * s, tile, held(b)));
    }

    // Clip space; the tile's texels (half a texel in, against bleeding).
    let mut v: Vec<f32> = Vec::with_capacity(quads.len() * 30);
    for ((cx, cy), size, tile, alpha) in quads {
        let (x0, x1) = ((cx - size / 2.0) / aspect * 2.0 - 1.0, (cx + size / 2.0) / aspect * 2.0 - 1.0);
        let (y0, y1) = (1.0 - (cy - size / 2.0) * 2.0, 1.0 - (cy + size / 2.0) * 2.0);
        let (tx, ty) = ((tile % 10) as f32 * TILE as f32, (tile / 10) as f32 * TILE as f32);
        let (u0, u1) = ((tx + 0.5) / ATLAS_W as f32, (tx + TILE as f32 - 0.5) / ATLAS_W as f32);
        let (t0, t1) = ((ty + 0.5) / ATLAS_H as f32, (ty + TILE as f32 - 0.5) / ATLAS_H as f32);
        for (x, y, u, t) in [(x0, y0, u0, t0), (x1, y0, u1, t0), (x0, y1, u0, t1), (x1, y0, u1, t0), (x1, y1, u1, t1), (x0, y1, u0, t1)] {
            v.extend_from_slice(&[x, y, u, t, alpha]);
        }
    }

    // SAFETY: GL calls on the drawing thread; `v` outlives the upload.
    unsafe {
        // What the frame's drawing left, put back after.
        let get = |p: u32| {
            let mut x = [0i32; 4];
            glGetIntegerv(p, x.as_mut_ptr());
            x
        };
        let caps = [GL_BLEND, GL_DEPTH_TEST, GL_STENCIL_TEST, GL_SCISSOR_TEST, GL_CULL_FACE].map(|c| (c, get(c)[0] != 0));
        let viewport = get(GL_VIEWPORT);
        let blend = [GL_BLEND_SRC_RGB, GL_BLEND_DST_RGB, GL_BLEND_SRC_ALPHA, GL_BLEND_DST_ALPHA].map(|p| get(p)[0] as u32);
        let mask = get(GL_COLOR_WRITEMASK);
        let active = get(GL_ACTIVE_TEXTURE)[0] as u32;
        glActiveTexture(GL_TEXTURE0);
        let bound = get(GL_TEXTURE_BINDING_2D)[0] as u32;
        let array = get(GL_ARRAY_BUFFER_BINDING)[0] as u32;
        let program = current_program();

        for (c, _) in caps {
            glDisable(c);
        }
        glEnable(GL_BLEND);
        glBlendFuncSeparate(GL_ONE, GL_ONE_MINUS_SRC_ALPHA, GL_ONE, GL_ONE_MINUS_SRC_ALPHA);
        glColorMask(1, 1, 1, 1);
        glViewport(0, 0, screen.0, screen.1);
        glBindTexture(GL_TEXTURE_2D, g.texture);
        glUseProgram(g.program);
        glBindBuffer(GL_ARRAY_BUFFER, g.buffer);
        glBufferData(GL_ARRAY_BUFFER, size_of_val(v.as_slice()) as isize, v.as_ptr().cast(), GL_STREAM_DRAW);
        for (a, size, at) in [(A_POS, 2, 0usize), (A_UV, 2, 8), (A_ALPHA, 1, 16)] {
            glEnableVertexAttribArray(a);
            glVertexAttribPointer(a, size, GL_FLOAT, 0, 20, at as *const c_void);
        }
        glDrawArrays(GL_TRIANGLES, 0, (v.len() / 5) as i32);
        for a in [A_POS, A_UV, A_ALPHA] {
            glDisableVertexAttribArray(a);
        }

        glBindBuffer(GL_ARRAY_BUFFER, array);
        glUseProgram(program);
        glBindTexture(GL_TEXTURE_2D, bound);
        glActiveTexture(active);
        glColorMask(mask[0] as u8, mask[1] as u8, mask[2] as u8, mask[3] as u8);
        glBlendFuncSeparate(blend[0], blend[1], blend[2], blend[3]);
        glViewport(viewport[0], viewport[1], viewport[2], viewport[3]);
        for (c, on) in caps {
            if on {
                glEnable(c);
            } else {
                glDisable(c);
            }
        }
    }
}

/// The window's pixels to one of the surface's (the surface is made at
/// most 1080 high and scaled up): the density is the window's.
fn window_scale() -> f32 {
    let (_, wh) = crate::present::window_size();
    let (_, sh) = crate::present::screen();
    if wh > 0 && sh > 0 { wh as f32 / sh as f32 } else { 1.0 }
}

/// The fingers on the screen now: pointer id, and place as shares of the
/// screen's width and height (for the cross saves' screens, which take
/// taps themselves).
pub fn fingers() -> Vec<(i32, f32, f32)> {
    let mut fingers = [Finger::default(); 10];
    // SAFETY: room for 10 is passed.
    let n = unsafe { glue_touches(fingers.as_mut_ptr(), fingers.len() as i32) }.max(0) as usize;
    let (ww, wh) = crate::present::window_size();
    let (ww, wh) = (ww.max(1) as f32, wh.max(1) as f32);
    fingers[..n].iter().map(|f| (f.id, f.x / ww, f.y / wh)).collect()
}
