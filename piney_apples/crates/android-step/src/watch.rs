//! Where each thread is, in `watch.txt` once a second (and in the log when
//! one has stopped): a hang without a crash shows which thread
//! stopped and at which step. Each thread sets its stage ([`stage`]) and
//! counts its rounds ([`tick`]); the watcher, a thread of its own, prints
//! them.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};

/// The threads watched.
#[derive(Clone, Copy)]
pub enum Who {
    /// The drawing thread's frame loop.
    Draw = 0,
    /// The game's step loop.
    Game = 1,
    /// The mixer's output loop.
    Sound = 2,
}

const NAMES: [&str; 3] = ["draw", "game", "sound"];

static STAGE: [AtomicU32; 3] = [const { AtomicU32::new(0) }; 3];
static ROUNDS: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];
/// Each thread's stage names, by stage number.
static STAGE_NAMES: [&[&str]; 3] = [
    &["start", "poll", "wait frame", "assets", "movie draw", "batch", "gl draw", "ahead", "swap", "stats"],
    &["start", "boot", "pad", "step", "events", "sound", "send"],
    &["start", "render", "play"],
];

/// `who` is now at stage `s` (an index into its names above).
#[inline]
pub fn stage(who: Who, s: u32) {
    STAGE[who as usize].store(s, Relaxed);
}

/// `who` has finished another round.
#[inline]
pub fn tick(who: Who) {
    ROUNDS[who as usize].fetch_add(1, Relaxed);
}

/// The watcher: a thread writing `watch.txt` (beside the log) once a
/// second, each thread's stage and rounds, and a line in the log when one
/// has not moved for five seconds.
pub fn start() {
    for (i, names) in STAGE_NAMES.iter().enumerate() {
        let list: Vec<String> = names.iter().enumerate().map(|(k, n)| format!("{k} {n}")).collect();
        println!("android-step: watch.txt [{i}] = {}: stages {}", NAMES[i], list.join(", "));
    }
    let path = crate::data("watch.txt");
    let _ = std::thread::Builder::new().name("watch".into()).stack_size(128 << 10).spawn(move || {
        let t0 = std::time::Instant::now();
        let mut last = [0u64; 3];
        let mut still = [0u32; 3];
        loop {
            std::thread::sleep(std::time::Duration::from_secs(1));
            let mut line = format!("{:.0} s:", t0.elapsed().as_secs_f64());
            let mut stuck = Vec::new();
            for i in 0..3 {
                let (s, r) = (STAGE[i].load(Relaxed), ROUNDS[i].load(Relaxed));
                let stage = STAGE_NAMES[i].get(s as usize).copied().unwrap_or("?");
                line += &format!(" {} {stage} {r}", NAMES[i]);
                still[i] = if r == last[i] && r > 0 { still[i] + 1 } else { 0 };
                last[i] = r;
                if still[i] == 5 {
                    stuck.push(format!("{} at {stage}", NAMES[i]));
                }
            }
            let _ = std::fs::write(&path, line + "\n");
            if !stuck.is_empty() {
                println!("android-step: watch: no progress for 5 s: {}", stuck.join(", "));
            }
        }
    });
}
