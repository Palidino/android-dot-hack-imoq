//! The C glue (glue/): the NDK's android_native_app_glue, which runs the
//! NativeActivity's thread and event loop, and android_glue.c, which hands
//! the window and the gamepads to Rust. Compiled by the `cc` crate with
//! the NDK's clang (`CC_aarch64_linux_android`, set by
//! port/android/build.sh).

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=glue");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("android") {
        return;
    }
    cc::Build::new()
        .file("glue/android_native_app_glue.c")
        .file("glue/android_glue.c")
        .include("glue")
        // Its entry is exported from Rust (main.rs), which a cdylib's
        // export list keeps: the C one renamed and called from there.
        .define("ANativeActivity_onCreate", "glue_ANativeActivity_onCreate")
        .flag("-Wall")
        .flag("-Wno-unused-parameter")
        .compile("android_glue");
    for lib in ["android", "log", "EGL", "GLESv3", "aaudio", "m"] {
        println!("cargo:rustc-link-lib={lib}");
    }
    // 16 KB pages (Android 15 devices may use them; the emulator's image
    // does).
    println!("cargo:rustc-link-arg=-Wl,-z,max-page-size=16384");
}
