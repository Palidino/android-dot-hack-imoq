//! The game's sound on Android: piney-audio's mixer (the PS2's SPU2,
//! synthesizer and sequencers, 48 kHz stereo) rendered by a thread of its
//! own, a grain at a time, into an AAudio stream (blocking writes; the
//! stream asks the system for low latency). The game's thread hands the
//! mixer each frame's sound events ([`piney_game::handle`]) and its frame
//! ([`piney_audio::Audio::frame`]).
//!
//! The consoles pin each thread to a core; Android's scheduler places
//! them, so here the mixer only asks for the audio priority.
#![allow(unsafe_code)]

use std::ffi::c_void;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use piney_audio::Audio;

#[link(name = "aaudio")]
unsafe extern "C" {
    fn AAudio_createStreamBuilder(builder: *mut *mut c_void) -> i32;
    fn AAudioStreamBuilder_setFormat(builder: *mut c_void, format: i32);
    fn AAudioStreamBuilder_setChannelCount(builder: *mut c_void, count: i32);
    fn AAudioStreamBuilder_setSampleRate(builder: *mut c_void, rate: i32);
    fn AAudioStreamBuilder_setPerformanceMode(builder: *mut c_void, mode: i32);
    fn AAudioStreamBuilder_setUsage(builder: *mut c_void, usage: i32);
    fn AAudioStreamBuilder_setBufferCapacityInFrames(builder: *mut c_void, frames: i32);
    fn AAudioStreamBuilder_openStream(builder: *mut c_void, stream: *mut *mut c_void) -> i32;
    fn AAudioStreamBuilder_delete(builder: *mut c_void) -> i32;
    fn AAudioStream_requestStart(stream: *mut c_void) -> i32;
    fn AAudioStream_requestPause(stream: *mut c_void) -> i32;
    fn AAudioStream_close(stream: *mut c_void) -> i32;
    fn AAudioStream_write(stream: *mut c_void, buffer: *const c_void, frames: i32, timeout_ns: i64) -> i32;
    fn AAudioStream_getSampleRate(stream: *mut c_void) -> i32;
    fn AAudioStream_getFramesPerBurst(stream: *mut c_void) -> i32;
    fn AAudioStream_setBufferSizeInFrames(stream: *mut c_void, frames: i32) -> i32;
}

unsafe extern "C" {
    fn setpriority(which: i32, who: u32, prio: i32) -> i32;
    fn gettid() -> i32;
}

const AAUDIO_FORMAT_PCM_I16: i32 = 1;
const AAUDIO_PERFORMANCE_MODE_LOW_LATENCY: i32 = 12;
const AAUDIO_USAGE_GAME: i32 = 14;
const AAUDIO_ERROR_DISCONNECTED: i32 = -899;

/// Samples a channel rendered and written at a time: 10.7 ms at 48 kHz.
const GRAIN: usize = 512;
/// Samples rendered under one lock of the mixer: the game's thread, handing
/// it events, waits at most this long.
const CHUNK: usize = 64;
/// What the stream holds ahead (frames): four grains, 43 ms.
const AHEAD: i32 = 4 * GRAIN as i32;

/// Set while the app is away: the stream paused, the mixer waiting.
static PAUSED: AtomicBool = AtomicBool::new(false);

/// The mixer playing, and what its thread has spent.
pub struct Sound {
    pub audio: Arc<Audio>,
    /// Nanoseconds rendering, and samples rendered (a channel), since
    /// [`Sound::take`].
    mix_ns: Arc<AtomicU64>,
    samples: Arc<AtomicU64>,
}

/// Set while the game is paused under a screen (a cross-save warning): the
/// stream paused, the mixer where it was.
static HELD: AtomicBool = AtomicBool::new(false);

/// The game paused under a screen, or going on ([`crate::cloud`]).
pub fn hold(held: bool) {
    HELD.store(held, Ordering::Relaxed);
}

/// The app has gone away or come back ([`crate::present`]).
pub fn set_paused(paused: bool) {
    PAUSED.store(paused, Ordering::Relaxed);
}

/// The calling thread's nice value (lower runs first; -16 is Android's
/// audio priority, -19 its urgent audio). Refusals are ignored.
fn nice(prio: i32) {
    // SAFETY: plain syscalls on this thread.
    unsafe {
        setpriority(0, gettid() as u32, prio);
    }
}

/// The movie decoder's thread: as the game's.
pub fn on_core_2() {
    nice(-4);
}

/// The game's thread ([`crate::game`]): above the default.
pub fn on_game_core() {
    nice(-4);
}

/// The movie decoder's slice helper.
pub fn slice_helper() {
    nice(-2);
}

/// `Audio::headless` on a thread of its own, to join once the game has
/// booted.
pub fn load(disc: &'static str) -> std::thread::JoinHandle<Result<Audio, String>> {
    std::thread::Builder::new()
        .name("sound-load".into())
        .stack_size(1 << 20)
        .spawn(move || {
            let t = std::time::Instant::now();
            let a = Audio::headless(disc).map_err(|e| e.to_string());
            // BGM.BIN tracks and movie sound read as they play, not whole
            // (as on the consoles; save states, which need them whole, are
            // window-only).
            if let Ok(a) = &a {
                a.set_streamed(true);
            }
            println!("android-step: sound banks loaded in {:.0} ms", t.elapsed().as_secs_f64() * 1e3);
            a
        })
        .expect("sound-load thread")
}

/// An AAudio output stream, 48 kHz stereo 16-bit, started.
fn open() -> Result<*mut c_void, String> {
    // SAFETY: AAudio calls with the builder and stream they make.
    unsafe {
        let mut builder = std::ptr::null_mut();
        let rc = AAudio_createStreamBuilder(&mut builder);
        if rc != 0 {
            return Err(format!("AAudio builder: {rc}"));
        }
        AAudioStreamBuilder_setFormat(builder, AAUDIO_FORMAT_PCM_I16);
        AAudioStreamBuilder_setChannelCount(builder, 2);
        AAudioStreamBuilder_setSampleRate(builder, 48_000);
        AAudioStreamBuilder_setPerformanceMode(builder, AAUDIO_PERFORMANCE_MODE_LOW_LATENCY);
        AAudioStreamBuilder_setUsage(builder, AAUDIO_USAGE_GAME);
        AAudioStreamBuilder_setBufferCapacityInFrames(builder, 4 * AHEAD);
        let mut stream = std::ptr::null_mut();
        let rc = AAudioStreamBuilder_openStream(builder, &mut stream);
        AAudioStreamBuilder_delete(builder);
        if rc != 0 {
            return Err(format!("AAudio stream: {rc}"));
        }
        let rate = AAudioStream_getSampleRate(stream);
        if rate != 48_000 {
            AAudioStream_close(stream);
            return Err(format!("AAudio gave {rate} Hz, not 48000"));
        }
        let burst = AAudioStream_getFramesPerBurst(stream);
        let size = AAudioStream_setBufferSizeInFrames(stream, AHEAD.max(2 * burst));
        println!("android-step: AAudio 48 kHz, burst {burst} frames, buffer {size}");
        let rc = AAudioStream_requestStart(stream);
        if rc != 0 {
            AAudioStream_close(stream);
            return Err(format!("AAudio start: {rc}"));
        }
        Ok(stream)
    }
}

/// The stream as a value a thread may hold.
struct Stream(*mut c_void);
// SAFETY: the stream is used only by the mixer's thread once moved there.
unsafe impl Send for Stream {}

impl Sound {
    /// The stream opened and the thread started rendering `audio`.
    pub fn start(audio: Audio) -> Result<Sound, String> {
        let first = Stream(open()?);
        let audio = Arc::new(audio);
        let (mix_ns, samples) = (Arc::new(AtomicU64::new(0)), Arc::new(AtomicU64::new(0)));
        let (a, m, n) = (audio.clone(), mix_ns.clone(), samples.clone());
        std::thread::Builder::new()
            .name("sound".into())
            .stack_size(256 << 10)
            .spawn(move || {
                let mut stream = first;
                nice(-16);
                let mut buf = [0i16; 2 * GRAIN];
                let mut paused = false;
                loop {
                    if PAUSED.load(Ordering::Relaxed) || HELD.load(Ordering::Relaxed) {
                        if !paused {
                            // SAFETY: the stream this thread holds.
                            unsafe { AAudioStream_requestPause(stream.0) };
                            paused = true;
                        }
                        std::thread::sleep(std::time::Duration::from_millis(20));
                        continue;
                    }
                    if paused {
                        // SAFETY: as above.
                        unsafe { AAudioStream_requestStart(stream.0) };
                        paused = false;
                    }
                    crate::watch::stage(crate::watch::Who::Sound, 1);
                    let t = std::time::Instant::now();
                    for part in buf.chunks_mut(2 * CHUNK) {
                        a.render(part);
                    }
                    m.fetch_add(t.elapsed().as_nanos() as u64, Ordering::Relaxed);
                    n.fetch_add(GRAIN as u64, Ordering::Relaxed);
                    crate::watch::stage(crate::watch::Who::Sound, 2);
                    let mut done = 0;
                    while done < GRAIN {
                        // SAFETY: `buf` holds GRAIN stereo frames; the write
                        // takes those from `done` on, waiting up to 100 ms
                        // for room.
                        let rc = unsafe {
                            AAudioStream_write(stream.0, buf.as_ptr().add(2 * done).cast(), (GRAIN - done) as i32, 100_000_000)
                        };
                        if rc == AAUDIO_ERROR_DISCONNECTED {
                            // The output changed (headphones, Bluetooth):
                            // a stream on the new one.
                            // SAFETY: the old stream, closed once.
                            unsafe { AAudioStream_close(stream.0) };
                            match open() {
                                Ok(s) => stream = Stream(s),
                                Err(e) => {
                                    println!("android-step: sound stopped: {e}");
                                    return;
                                }
                            }
                            break;
                        }
                        if rc < 0 || PAUSED.load(Ordering::Relaxed) {
                            break;
                        }
                        done += rc as usize;
                    }
                    crate::watch::tick(crate::watch::Who::Sound);
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Sound { audio, mix_ns, samples })
    }

    /// The mixer's share of its core since the last call (rendering time
    /// over the sound's own length), and the seconds of sound rendered.
    pub fn take(&self) -> (f64, f64) {
        let ns = self.mix_ns.swap(0, Ordering::Relaxed) as f64;
        let secs = self.samples.swap(0, Ordering::Relaxed) as f64 / 48_000.0;
        (if secs > 0.0 { ns / 1e9 / secs } else { 0.0 }, secs)
    }
}
