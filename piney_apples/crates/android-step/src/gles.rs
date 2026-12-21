//! Desktop OpenGL as the runner's GL files call it, on Android's OpenGL ES 3.
//!
//! The drawing code (`gl_draw`, `gl_models`, `gl_shadows`, `movie`) is the
//! Switch's, written for a compatibility-profile context: GL 1.x's fixed
//! function for the batch's triangles (client vertex arrays, `GL_MODULATE`,
//! `glAlphaFunc`, a projection matrix) and GLSL 1.20 shaders for models,
//! shadows and movies. GLES 3 has neither, so the files import their GL
//! from here instead of declaring it: most calls go straight to
//! `libGLESv3`, and the rest are kept as state and played back when a draw
//! is made with no program of the runner's bound.
//!
//! - **Fixed function.** `glEnableClientState`, `gl*Pointer`,
//!   `glMatrixMode` / `glLoadIdentity` / `glTranslatef`, `glTexEnvi`,
//!   `glAlphaFunc` and `glEnable(GL_TEXTURE_2D | GL_ALPHA_TEST)` are kept
//!   here. A `glDrawArrays` / `glDrawElements` with no program of the
//!   caller's draws with [`FFP_VERTEX`] / [`FFP_FRAGMENT`] instead: the
//!   arrays at attributes [`A_POS`]..[`A_UV`] (above any the runner's own
//!   programs use), the matrices as one uniform, the texture stage and the
//!   alpha test as uniforms.
//! - **Shaders.** A `#version 120` source becomes GLSL ES 3.00
//!   ([`translate`]): `attribute` / `varying` / `texture2D` /
//!   `gl_FragColor` by `#define`, high precision throughout.
//! - `glClearDepth` is `glClearDepthf`.
//!
//! Every function keeps the signature the files declared, so their calls
//! are unchanged. The state is the drawing thread's (the one with the
//! context); no other thread calls GL.
#![allow(unsafe_code, non_snake_case, clippy::missing_safety_doc, clippy::too_many_arguments, dead_code)]

use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::{CStr, CString, c_char, c_void};

/// `libGLESv3` itself.
mod real {
    use std::ffi::{c_char, c_void};
    #[link(name = "GLESv3")]
    unsafe extern "C" {
        pub fn glActiveTexture(unit: u32);
        pub fn glAttachShader(program: u32, shader: u32);
        pub fn glBindAttribLocation(program: u32, index: u32, name: *const c_char);
        pub fn glBindBuffer(target: u32, id: u32);
        pub fn glBindFramebuffer(target: u32, id: u32);
        pub fn glBindTexture(target: u32, id: u32);
        pub fn glBlendColor(r: f32, g: f32, b: f32, a: f32);
        pub fn glBlendEquation(mode: u32);
        pub fn glBlendFuncSeparate(src_rgb: u32, dst_rgb: u32, src_alpha: u32, dst_alpha: u32);
        pub fn glBlitFramebuffer(
            sx0: i32,
            sy0: i32,
            sx1: i32,
            sy1: i32,
            dx0: i32,
            dy0: i32,
            dx1: i32,
            dy1: i32,
            mask: u32,
            filter: u32,
        );
        pub fn glBufferData(target: u32, size: isize, data: *const c_void, usage: u32);
        pub fn glClear(mask: u32);
        pub fn glClearColor(r: f32, g: f32, b: f32, a: f32);
        pub fn glClearDepthf(d: f32);
        pub fn glClearStencil(s: i32);
        pub fn glColorMask(r: u8, g: u8, b: u8, a: u8);
        pub fn glCompileShader(shader: u32);
        pub fn glCompressedTexImage2D(
            target: u32,
            level: i32,
            internal: u32,
            w: i32,
            h: i32,
            border: i32,
            size: i32,
            data: *const c_void,
        );
        pub fn glCreateProgram() -> u32;
        pub fn glCreateShader(kind: u32) -> u32;
        pub fn glDeleteBuffers(n: i32, ids: *const u32);
        pub fn glDeleteTextures(n: i32, ids: *const u32);
        pub fn glDepthFunc(func: u32);
        pub fn glDepthMask(flag: u8);
        pub fn glDisable(cap: u32);
        pub fn glDisableVertexAttribArray(index: u32);
        pub fn glDrawArrays(mode: u32, first: i32, count: i32);
        pub fn glDrawElements(mode: u32, count: i32, ty: u32, indices: *const c_void);
        pub fn glEnable(cap: u32);
        pub fn glEnableVertexAttribArray(index: u32);
        pub fn glFinish();
        pub fn glFrontFace(mode: u32);
        pub fn glFramebufferTexture2D(target: u32, attachment: u32, textarget: u32, texture: u32, level: i32);
        pub fn glGenBuffers(n: i32, ids: *mut u32);
        pub fn glGenFramebuffers(n: i32, ids: *mut u32);
        pub fn glGenTextures(n: i32, ids: *mut u32);
        pub fn glGetError() -> u32;
        pub fn glGetIntegerv(pname: u32, out: *mut i32);
        pub fn glGetProgramInfoLog(program: u32, max: i32, len: *mut i32, log: *mut c_char);
        pub fn glGetProgramiv(program: u32, pname: u32, out: *mut i32);
        pub fn glGetShaderInfoLog(shader: u32, max: i32, len: *mut i32, log: *mut c_char);
        pub fn glGetShaderiv(shader: u32, pname: u32, out: *mut i32);
        pub fn glGetString(name: u32) -> *const u8;
        pub fn glGetUniformLocation(program: u32, name: *const c_char) -> i32;
        pub fn glLinkProgram(program: u32);
        pub fn glPixelStorei(pname: u32, param: i32);
        pub fn glReadPixels(x: i32, y: i32, w: i32, h: i32, format: u32, ty: u32, out: *mut c_void);
        pub fn glScissor(x: i32, y: i32, w: i32, h: i32);
        pub fn glShaderSource(shader: u32, count: i32, strings: *const *const c_char, lengths: *const i32);
        pub fn glStencilFunc(func: u32, reference: i32, mask: u32);
        pub fn glStencilMask(mask: u32);
        pub fn glStencilOp(sfail: u32, dpfail: u32, dppass: u32);
        pub fn glStencilOpSeparate(face: u32, sfail: u32, dpfail: u32, dppass: u32);
        pub fn glTexImage2D(
            target: u32,
            level: i32,
            internal: i32,
            w: i32,
            h: i32,
            border: i32,
            format: u32,
            ty: u32,
            data: *const c_void,
        );
        pub fn glTexParameteri(target: u32, pname: u32, param: i32);
        pub fn glTexSubImage2D(
            target: u32,
            level: i32,
            x: i32,
            y: i32,
            w: i32,
            h: i32,
            format: u32,
            ty: u32,
            data: *const c_void,
        );
        pub fn glUniform1f(loc: i32, v: f32);
        pub fn glUniform1i(loc: i32, v: i32);
        pub fn glUniform2f(loc: i32, a: f32, b: f32);
        pub fn glUniform3fv(loc: i32, count: i32, v: *const f32);
        pub fn glUniform4f(loc: i32, a: f32, b: f32, c: f32, d: f32);
        pub fn glUniform4fv(loc: i32, count: i32, v: *const f32);
        pub fn glUniformMatrix3fv(loc: i32, count: i32, transpose: u8, v: *const f32);
        pub fn glUniformMatrix4fv(loc: i32, count: i32, transpose: u8, v: *const f32);
        pub fn glUseProgram(program: u32);
        pub fn glVertexAttrib4f(index: u32, x: f32, y: f32, z: f32, w: f32);
        pub fn glVertexAttribPointer(index: u32, size: i32, ty: u32, normalized: u8, stride: i32, ptr: *const c_void);
        pub fn glViewport(x: i32, y: i32, w: i32, h: i32);
    }
}

// The enums this file looks at.
const GL_TEXTURE_2D: u32 = 0x0DE1;
const GL_ALPHA_TEST: u32 = 0x0BC0;
const GL_VERTEX_ARRAY: u32 = 0x8074;
const GL_COLOR_ARRAY: u32 = 0x8076;
const GL_TEXTURE_COORD_ARRAY: u32 = 0x8078;
const GL_ARRAY_BUFFER: u32 = 0x8892;
const GL_MODELVIEW: u32 = 0x1700;
const GL_PROJECTION: u32 = 0x1701;
const GL_TEXTURE_ENV_MODE: u32 = 0x2200;
const GL_MODULATE: i32 = 0x2100;
const GL_REPLACE: i32 = 0x1E01;
const GL_DECAL: i32 = 0x2101;
const GL_FLOAT: u32 = 0x1406;
const GL_VERTEX_SHADER: u32 = 0x8B31;
const GL_COMPILE_STATUS: u32 = 0x8B81;
const GL_LINK_STATUS: u32 = 0x8B82;
const GL_EXTENSIONS: u32 = 0x1F03;
const GL_NEVER: u32 = 0x0200;
const GL_LESS: u32 = 0x0201;
const GL_EQUAL: u32 = 0x0202;
const GL_LEQUAL: u32 = 0x0203;
const GL_GREATER: u32 = 0x0204;
const GL_NOTEQUAL: u32 = 0x0205;
const GL_GEQUAL: u32 = 0x0206;
const GL_ALWAYS: u32 = 0x0207;

/// The fixed-function program's attributes: past the runner's own (0-5).
const A_POS: u32 = 13;
const A_COLOUR: u32 = 14;
const A_UV: u32 = 15;

/// GL 1.x's transform, texture stage and alpha test, for the batch's
/// triangles: positions are clip-space already (the batch's), moved by the
/// projection's half-pixel translation.
const FFP_VERTEX: &str = "#version 300 es
precision highp float;
in vec4 a_pos;
in vec4 a_colour;
in vec4 a_uv;
uniform mat4 u_mvp;
out vec4 v_colour;
out vec2 v_uv;
void main() {
    gl_Position = u_mvp * a_pos;
    v_colour = a_colour;
    v_uv = a_uv.xy;
}
";

/// `u_stage`: x the texture stage (0 none, 1 GL_MODULATE, 2 GL_REPLACE,
/// 3 GL_DECAL); y the alpha test's compare (0 off, then GL_NEVER..GL_ALWAYS
/// as 1..8), z its reference in 0..255. The compare is made on 8-bit
/// values, as the GS makes it (GL's float compare can miss an equality).
const FFP_FRAGMENT: &str = "#version 300 es
precision highp float;
uniform sampler2D u_tex;
uniform vec4 u_stage;
in vec4 v_colour;
in vec2 v_uv;
out vec4 o_colour;
void main() {
    vec4 c = v_colour;
    if (u_stage.x > 0.5) {
        vec4 t = texture(u_tex, v_uv);
        if (u_stage.x < 1.5) {
            c = c * t;
        } else if (u_stage.x < 2.5) {
            c = t;
        } else {
            c = vec4(mix(c.rgb, t.rgb, t.a), c.a);
        }
    }
    float m = u_stage.y;
    if (m > 0.5) {
        float a = floor(clamp(c.a, 0.0, 1.0) * 255.0 + 0.5);
        float r = u_stage.z;
        bool pass;
        if (m < 1.5) { pass = false; }
        else if (m < 2.5) { pass = a < r; }
        else if (m < 3.5) { pass = a == r; }
        else if (m < 4.5) { pass = a <= r; }
        else if (m < 5.5) { pass = a > r; }
        else if (m < 6.5) { pass = a != r; }
        else if (m < 7.5) { pass = a >= r; }
        else { pass = true; }
        if (!pass) {
            discard;
        }
    }
    o_colour = c;
}
";

/// One client array as `gl*Pointer` gave it, with the buffer bound then.
#[derive(Clone, Copy, PartialEq)]
struct Array {
    on: bool,
    size: i32,
    ty: u32,
    stride: i32,
    ptr: usize,
    buffer: u32,
}

impl Default for Array {
    fn default() -> Self {
        Array { on: false, size: 4, ty: GL_FLOAT, stride: 0, ptr: 0, buffer: 0 }
    }
}

type Mat4 = [f32; 16];
const IDENTITY: Mat4 = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];

/// Column-major `a * b`.
fn mul(a: &Mat4, b: &Mat4) -> Mat4 {
    let mut m = [0.0; 16];
    for c in 0..4 {
        for r in 0..4 {
            m[c * 4 + r] = (0..4).map(|k| a[k * 4 + r] * b[c * 4 + k]).sum();
        }
    }
    m
}

struct Ffp {
    program: u32,
    mvp: i32,
    stage: i32,
    tex: i32,
}

#[derive(Default)]
struct State {
    vertex: Array,
    colour: Array,
    uv: Array,
    /// The arrays as last given to the fixed-function attributes, and
    /// whether those are on.
    applied: Option<(Array, Array, Array)>,
    attributes_on: bool,
    projection: Option<Mat4>,
    modelview: Option<Mat4>,
    projection_mode: bool,
    texture_2d: bool,
    alpha_test: bool,
    alpha: (u32, f32),
    env_mode: i32,
    /// The caller's program, and the one GL has.
    program: u32,
    bound: u32,
    array_buffer: u32,
    ffp: Option<Option<Ffp>>,
    /// The fixed-function uniforms last set.
    last_mvp: Option<Mat4>,
    last_stage: Option<[f32; 4]>,
    /// Shader kinds by id, for [`translate`].
    shaders: HashMap<u32, u32>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State { env_mode: GL_MODULATE, ..State::default() });
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with(|s| f(&mut s.borrow_mut()))
}

/// Whether the GPU takes S3TC (DXT) textures: the HD packs' format.
pub fn has_s3tc() -> bool {
    // SAFETY: a GL query on the drawing thread.
    let ext = unsafe { real::glGetString(GL_EXTENSIONS) };
    if ext.is_null() {
        return false;
    }
    // SAFETY: GL's extension string is NUL-terminated.
    let ext = unsafe { CStr::from_ptr(ext.cast()) }.to_string_lossy();
    ext.split_whitespace().any(|e| e.ends_with("texture_compression_s3tc"))
}

/// A `#version 120` source as GLSL ES 3.00; any other as it is. The
/// built-ins ES 3.00 dropped are renamed in the text (a macro may not be
/// named `gl_*`).
fn translate(kind: u32, src: &str) -> String {
    let Some(body) = src.strip_prefix("#version 120\n") else { return src.to_string() };
    let head = "#version 300 es\nprecision highp float;\nprecision highp int;\n";
    if kind == GL_VERTEX_SHADER {
        format!("{head}#define attribute in\n#define varying out\n{body}")
    } else {
        let body = body.replace("gl_FragColor", "o_fragColour").replace("texture2D(", "texture(");
        format!("{head}out vec4 o_fragColour;\n#define varying in\n{body}")
    }
}

/// The fixed-function program, built at its first draw.
unsafe fn ffp(s: &mut State) -> Option<&Ffp> {
    if s.ffp.is_none() {
        // SAFETY: GL calls on the drawing thread.
        let built = unsafe { build_ffp() };
        if let Err(e) = &built {
            eprintln!("android-step: fixed-function shader: {e}");
        }
        s.ffp = Some(built.ok());
    }
    s.ffp.as_ref().and_then(Option::as_ref)
}

unsafe fn build_ffp() -> Result<Ffp, String> {
    // SAFETY: GL calls with strings that outlive them.
    unsafe {
        let compile = |kind: u32, src: &str| -> Result<u32, String> {
            let id = real::glCreateShader(kind);
            let text = CString::new(src).map_err(|e| e.to_string())?;
            let p = text.as_ptr();
            real::glShaderSource(id, 1, &p, std::ptr::null());
            real::glCompileShader(id);
            let mut ok = 0;
            real::glGetShaderiv(id, GL_COMPILE_STATUS, &mut ok);
            if ok == 0 {
                return Err(info_log(id, false));
            }
            Ok(id)
        };
        let vs = compile(GL_VERTEX_SHADER, FFP_VERTEX)?;
        let fs = compile(0x8B30, FFP_FRAGMENT)?;
        let program = real::glCreateProgram();
        real::glAttachShader(program, vs);
        real::glAttachShader(program, fs);
        real::glBindAttribLocation(program, A_POS, c"a_pos".as_ptr());
        real::glBindAttribLocation(program, A_COLOUR, c"a_colour".as_ptr());
        real::glBindAttribLocation(program, A_UV, c"a_uv".as_ptr());
        real::glLinkProgram(program);
        let mut ok = 0;
        real::glGetProgramiv(program, GL_LINK_STATUS, &mut ok);
        if ok == 0 {
            return Err(info_log(program, true));
        }
        let u = |n: &CStr| real::glGetUniformLocation(program, n.as_ptr());
        let f = Ffp { program, mvp: u(c"u_mvp"), stage: u(c"u_stage"), tex: u(c"u_tex") };
        real::glUseProgram(program);
        real::glUniform1i(f.tex, 0);
        Ok(f)
    }
}

unsafe fn info_log(id: u32, program: bool) -> String {
    let mut buf = vec![0 as c_char; 4096];
    let mut len = 0;
    // SAFETY: the buffer's length is passed.
    unsafe {
        if program {
            real::glGetProgramInfoLog(id, buf.len() as i32, &mut len, buf.as_mut_ptr());
        } else {
            real::glGetShaderInfoLog(id, buf.len() as i32, &mut len, buf.as_mut_ptr());
        }
    }
    buf.truncate(len.max(0) as usize);
    String::from_utf8_lossy(&buf.iter().map(|&c| c as u8).collect::<Vec<_>>()).into_owned()
}

/// The fixed-function attributes off (before a draw of the caller's own
/// program, which must not fetch them).
unsafe fn attributes_off(s: &mut State) {
    if s.attributes_on {
        // SAFETY: GL calls on the drawing thread.
        unsafe {
            for a in [A_POS, A_COLOUR, A_UV] {
                real::glDisableVertexAttribArray(a);
            }
        }
        s.attributes_on = false;
        s.applied = None;
    }
}

/// GL set for a fixed-function draw: false when there is nothing to draw
/// with (no vertex array, or the program did not build).
unsafe fn prepare(s: &mut State) -> bool {
    if !s.vertex.on {
        return false;
    }
    // SAFETY: GL calls on the drawing thread; the arrays' pointers are the
    // caller's, live through its draw as in desktop GL.
    unsafe {
        let Some(f) = ffp(s) else { return false };
        let (program, mvp_loc, stage_loc) = (f.program, f.mvp, f.stage);
        if s.bound != program {
            real::glUseProgram(program);
            s.bound = program;
        }
        let arrays = (s.vertex, s.colour, s.uv);
        if s.applied != Some(arrays) || !s.attributes_on {
            let mut buffer = s.array_buffer;
            for (loc, a) in [(A_POS, s.vertex), (A_COLOUR, s.colour), (A_UV, s.uv)] {
                if a.on {
                    if buffer != a.buffer {
                        real::glBindBuffer(GL_ARRAY_BUFFER, a.buffer);
                        buffer = a.buffer;
                    }
                    real::glVertexAttribPointer(loc, a.size, a.ty, u8::from(a.ty != GL_FLOAT), a.stride, a.ptr as *const c_void);
                    real::glEnableVertexAttribArray(loc);
                } else {
                    real::glDisableVertexAttribArray(loc);
                    // GL 1.x's current colour and texture coordinate.
                    if loc == A_COLOUR {
                        real::glVertexAttrib4f(loc, 1.0, 1.0, 1.0, 1.0);
                    } else {
                        real::glVertexAttrib4f(loc, 0.0, 0.0, 0.0, 1.0);
                    }
                }
            }
            if buffer != s.array_buffer {
                real::glBindBuffer(GL_ARRAY_BUFFER, s.array_buffer);
            }
            s.applied = Some(arrays);
            s.attributes_on = true;
        }
        let mvp = mul(&s.projection.unwrap_or(IDENTITY), &s.modelview.unwrap_or(IDENTITY));
        if s.last_mvp != Some(mvp) {
            real::glUniformMatrix4fv(mvp_loc, 1, 0, mvp.as_ptr());
            s.last_mvp = Some(mvp);
        }
        let tex = if !s.texture_2d {
            0.0
        } else {
            match s.env_mode {
                GL_REPLACE => 2.0,
                GL_DECAL => 3.0,
                _ => 1.0,
            }
        };
        let (func, reference) = if s.alpha_test { s.alpha } else { (GL_ALWAYS, 0.0) };
        let compare = if s.alpha_test && func != GL_ALWAYS { (func - GL_NEVER + 1) as f32 } else { 0.0 };
        let stage = [tex, compare, (reference.clamp(0.0, 1.0) * 255.0).round(), 0.0];
        if s.last_stage != Some(stage) {
            real::glUniform4fv(stage_loc, 1, stage.as_ptr());
            s.last_stage = Some(stage);
        }
    }
    true
}

/// Before a draw of the caller's own program: it bound, our attributes off.
unsafe fn own_program(s: &mut State) {
    // SAFETY: GL calls on the drawing thread.
    unsafe {
        attributes_off(s);
        if s.bound != s.program {
            real::glUseProgram(s.program);
            s.bound = s.program;
        }
    }
}

// The fixed-function calls.

pub unsafe fn glEnableClientState(array: u32) {
    client_state(array, true);
}

pub unsafe fn glDisableClientState(array: u32) {
    client_state(array, false);
}

fn client_state(array: u32, on: bool) {
    with(|s| match array {
        GL_VERTEX_ARRAY => s.vertex.on = on,
        GL_COLOR_ARRAY => s.colour.on = on,
        GL_TEXTURE_COORD_ARRAY => s.uv.on = on,
        _ => {}
    });
}

fn pointer(which: u32, size: i32, ty: u32, stride: i32, ptr: *const c_void) {
    with(|s| {
        let buffer = s.array_buffer;
        let a = match which {
            GL_VERTEX_ARRAY => &mut s.vertex,
            GL_COLOR_ARRAY => &mut s.colour,
            _ => &mut s.uv,
        };
        *a = Array { on: a.on, size, ty, stride, ptr: ptr as usize, buffer };
    });
}

pub unsafe fn glVertexPointer(size: i32, ty: u32, stride: i32, ptr: *const c_void) {
    pointer(GL_VERTEX_ARRAY, size, ty, stride, ptr);
}

pub unsafe fn glColorPointer(size: i32, ty: u32, stride: i32, ptr: *const c_void) {
    pointer(GL_COLOR_ARRAY, size, ty, stride, ptr);
}

pub unsafe fn glTexCoordPointer(size: i32, ty: u32, stride: i32, ptr: *const c_void) {
    pointer(GL_TEXTURE_COORD_ARRAY, size, ty, stride, ptr);
}

pub unsafe fn glMatrixMode(mode: u32) {
    with(|s| s.projection_mode = mode == GL_PROJECTION);
    let _ = GL_MODELVIEW;
}

fn current(s: &mut State) -> &mut Option<Mat4> {
    if s.projection_mode { &mut s.projection } else { &mut s.modelview }
}

pub unsafe fn glLoadIdentity() {
    with(|s| *current(s) = None);
}

pub unsafe fn glTranslatef(x: f32, y: f32, z: f32) {
    with(|s| {
        let m = current(s);
        let mut t = IDENTITY;
        (t[12], t[13], t[14]) = (x, y, z);
        *m = Some(mul(&m.unwrap_or(IDENTITY), &t));
    });
}

pub unsafe fn glTexEnvi(_target: u32, pname: u32, param: i32) {
    if pname == GL_TEXTURE_ENV_MODE {
        with(|s| s.env_mode = param);
    }
}

pub unsafe fn glAlphaFunc(func: u32, reference: f32) {
    with(|s| s.alpha = (func, reference));
}

pub unsafe fn glEnable(cap: u32) {
    match cap {
        GL_TEXTURE_2D => with(|s| s.texture_2d = true),
        GL_ALPHA_TEST => with(|s| s.alpha_test = true),
        // SAFETY: a plain GL call.
        _ => unsafe { real::glEnable(cap) },
    }
}

pub unsafe fn glDisable(cap: u32) {
    match cap {
        GL_TEXTURE_2D => with(|s| s.texture_2d = false),
        GL_ALPHA_TEST => with(|s| s.alpha_test = false),
        // SAFETY: a plain GL call.
        _ => unsafe { real::glDisable(cap) },
    }
}

/// The caller's program now (0: fixed function), to put back after a
/// draw of another's.
pub fn current_program() -> u32 {
    with(|s| s.program)
}

pub unsafe fn glUseProgram(program: u32) {
    with(|s| s.program = program);
}

pub unsafe fn glBindBuffer(target: u32, id: u32) {
    if target == GL_ARRAY_BUFFER {
        with(|s| s.array_buffer = id);
    }
    // SAFETY: a plain GL call.
    unsafe { real::glBindBuffer(target, id) }
}

pub unsafe fn glDrawArrays(mode: u32, first: i32, count: i32) {
    with(|s| {
        // SAFETY: GL calls on the drawing thread.
        unsafe {
            if s.program == 0 {
                if prepare(s) {
                    real::glDrawArrays(mode, first, count);
                }
            } else {
                own_program(s);
                real::glDrawArrays(mode, first, count);
            }
        }
    });
}

pub unsafe fn glDrawElements(mode: u32, count: i32, ty: u32, indices: *const c_void) {
    with(|s| {
        // SAFETY: as in glDrawArrays; `indices` is the caller's.
        unsafe {
            if s.program == 0 {
                if prepare(s) {
                    real::glDrawElements(mode, count, ty, indices);
                }
            } else {
                own_program(s);
                real::glDrawElements(mode, count, ty, indices);
            }
        }
    });
}

/// Uniforms go to the caller's program: bound first.
fn bind_own() {
    // SAFETY: GL calls on the drawing thread.
    with(|s| unsafe {
        if s.bound != s.program && s.program != 0 {
            real::glUseProgram(s.program);
            s.bound = s.program;
        }
    });
}

pub unsafe fn glUniform1f(loc: i32, v: f32) {
    bind_own();
    // SAFETY: a plain GL call.
    unsafe { real::glUniform1f(loc, v) }
}

pub unsafe fn glUniform1i(loc: i32, v: i32) {
    bind_own();
    // SAFETY: a plain GL call.
    unsafe { real::glUniform1i(loc, v) }
}

pub unsafe fn glUniform2f(loc: i32, a: f32, b: f32) {
    bind_own();
    // SAFETY: a plain GL call.
    unsafe { real::glUniform2f(loc, a, b) }
}

pub unsafe fn glUniform3fv(loc: i32, count: i32, v: *const f32) {
    bind_own();
    // SAFETY: the caller's values.
    unsafe { real::glUniform3fv(loc, count, v) }
}

pub unsafe fn glUniform4f(loc: i32, a: f32, b: f32, c: f32, d: f32) {
    bind_own();
    // SAFETY: a plain GL call.
    unsafe { real::glUniform4f(loc, a, b, c, d) }
}

pub unsafe fn glUniform4fv(loc: i32, count: i32, v: *const f32) {
    bind_own();
    // SAFETY: the caller's values.
    unsafe { real::glUniform4fv(loc, count, v) }
}

pub unsafe fn glUniformMatrix3fv(loc: i32, count: i32, transpose: u8, v: *const f32) {
    bind_own();
    // SAFETY: the caller's values.
    unsafe { real::glUniformMatrix3fv(loc, count, transpose, v) }
}

pub unsafe fn glUniformMatrix4fv(loc: i32, count: i32, transpose: u8, v: *const f32) {
    bind_own();
    // SAFETY: the caller's values.
    unsafe { real::glUniformMatrix4fv(loc, count, transpose, v) }
}

pub unsafe fn glVertexAttribPointer(index: u32, size: i32, ty: u32, normalized: u8, stride: i32, ptr: *const c_void) {
    // SAFETY: the caller's pointer, used at its draw.
    unsafe { real::glVertexAttribPointer(index, size, ty, normalized, stride, ptr) }
}

pub unsafe fn glClearDepth(d: f64) {
    // SAFETY: a plain GL call.
    unsafe { real::glClearDepthf(d as f32) }
}

pub unsafe fn glCreateShader(kind: u32) -> u32 {
    // SAFETY: a plain GL call.
    let id = unsafe { real::glCreateShader(kind) };
    with(|s| s.shaders.insert(id, kind));
    id
}

pub unsafe fn glShaderSource(shader: u32, count: i32, strings: *const *const c_char, lengths: *const i32) {
    let kind = with(|s| s.shaders.get(&shader).copied().unwrap_or(GL_VERTEX_SHADER));
    // SAFETY: GL's contract: `count` strings, NUL-terminated where no
    // lengths are given.
    unsafe {
        let mut src = String::new();
        for i in 0..count.max(0) as usize {
            let p = *strings.add(i);
            let bytes = if lengths.is_null() || *lengths.add(i) < 0 {
                CStr::from_ptr(p).to_bytes()
            } else {
                std::slice::from_raw_parts(p.cast::<u8>(), *lengths.add(i) as usize)
            };
            src.push_str(&String::from_utf8_lossy(bytes));
        }
        let text = CString::new(translate(kind, &src)).unwrap_or_default();
        let p = text.as_ptr();
        real::glShaderSource(shader, 1, &p, std::ptr::null());
    }
}

/// The compare's GL enum is checked against the ones GL 1.x had.
#[allow(dead_code)]
const _COMPARES: [u32; 8] = [GL_NEVER, GL_LESS, GL_EQUAL, GL_LEQUAL, GL_GREATER, GL_NOTEQUAL, GL_GEQUAL, GL_ALWAYS];

// Straight through.

macro_rules! through {
    ($( fn $name:ident ( $( $arg:ident : $ty:ty ),* ) $( -> $ret:ty )? ; )*) => {
        $(
            #[inline]
            pub unsafe fn $name( $( $arg : $ty ),* ) $( -> $ret )? {
                // SAFETY: the caller's, as for the GL call itself.
                unsafe { real::$name( $( $arg ),* ) }
            }
        )*
    };
}

through! {
    fn glActiveTexture(unit: u32);
    fn glAttachShader(program: u32, shader: u32);
    fn glBindAttribLocation(program: u32, index: u32, name: *const c_char);
    fn glBindFramebuffer(target: u32, id: u32);
    fn glBindTexture(target: u32, id: u32);
    fn glBlendColor(r: f32, g: f32, b: f32, a: f32);
    fn glBlendEquation(mode: u32);
    fn glBlendFuncSeparate(src_rgb: u32, dst_rgb: u32, src_alpha: u32, dst_alpha: u32);
    fn glBlitFramebuffer(sx0: i32, sy0: i32, sx1: i32, sy1: i32, dx0: i32, dy0: i32, dx1: i32, dy1: i32, mask: u32, filter: u32);
    fn glBufferData(target: u32, size: isize, data: *const c_void, usage: u32);
    fn glClear(mask: u32);
    fn glClearColor(r: f32, g: f32, b: f32, a: f32);
    fn glClearStencil(s: i32);
    fn glColorMask(r: u8, g: u8, b: u8, a: u8);
    fn glCompileShader(shader: u32);
    fn glCompressedTexImage2D(target: u32, level: i32, internal: u32, w: i32, h: i32, border: i32, size: i32, data: *const c_void);
    fn glCreateProgram() -> u32;
    fn glDeleteBuffers(n: i32, ids: *const u32);
    fn glDeleteTextures(n: i32, ids: *const u32);
    fn glDepthFunc(func: u32);
    fn glDepthMask(flag: u8);
    fn glDisableVertexAttribArray(index: u32);
    fn glEnableVertexAttribArray(index: u32);
    fn glFinish();
    fn glFrontFace(mode: u32);
    fn glFramebufferTexture2D(target: u32, attachment: u32, textarget: u32, texture: u32, level: i32);
    fn glGenBuffers(n: i32, ids: *mut u32);
    fn glGenFramebuffers(n: i32, ids: *mut u32);
    fn glGenTextures(n: i32, ids: *mut u32);
    fn glGetError() -> u32;
    fn glGetIntegerv(pname: u32, out: *mut i32);
    fn glGetProgramInfoLog(program: u32, max: i32, len: *mut i32, log: *mut c_char);
    fn glGetProgramiv(program: u32, pname: u32, out: *mut i32);
    fn glGetShaderInfoLog(shader: u32, max: i32, len: *mut i32, log: *mut c_char);
    fn glGetShaderiv(shader: u32, pname: u32, out: *mut i32);
    fn glGetString(name: u32) -> *const u8;
    fn glGetUniformLocation(program: u32, name: *const c_char) -> i32;
    fn glLinkProgram(program: u32);
    fn glPixelStorei(pname: u32, param: i32);
    fn glReadPixels(x: i32, y: i32, w: i32, h: i32, format: u32, ty: u32, out: *mut c_void);
    fn glScissor(x: i32, y: i32, w: i32, h: i32);
    fn glStencilFunc(func: u32, reference: i32, mask: u32);
    fn glStencilMask(mask: u32);
    fn glStencilOp(sfail: u32, dpfail: u32, dppass: u32);
    fn glStencilOpSeparate(face: u32, sfail: u32, dpfail: u32, dppass: u32);
    fn glTexImage2D(target: u32, level: i32, internal: i32, w: i32, h: i32, border: i32, format: u32, ty: u32, data: *const c_void);
    fn glTexParameteri(target: u32, pname: u32, param: i32);
    fn glTexSubImage2D(target: u32, level: i32, x: i32, y: i32, w: i32, h: i32, format: u32, ty: u32, data: *const c_void);
    fn glViewport(x: i32, y: i32, w: i32, h: i32);
}
