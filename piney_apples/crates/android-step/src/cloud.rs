//! Cross saves on Android (piney-cloud): the memory card folder kept in a
//! secret GitHub gist, shared with the Vita, Switch and PC ports
//! (docs/cross-saves.md; this is the Switch's `cloud.rs` with Android's
//! folder, and the browser and clipboard for the link).
//!
//! At boot, before the game starts ([`at_boot`]), over the splash:
//! - not linked: the player is offered the link (unless they said not to
//!   be asked again); linking shows a code to type at
//!   `github.com/login/device` (GitHub's device flow), which **Open
//!   GitHub** opens in the browser with the code on the clipboard;
//! - linked: the card is checked against the gist and synced; when both
//!   changed since the last sync, the player picks which copy to keep;
//! - SELECT (or Back) held, or a finger on the screen, as the game
//!   starts: the cross-save menu (link, unlink, play without syncing).
//!
//! While the game runs, each save is uploaded a few seconds after the
//! game's last card write ([`uploads`]), on a thread of its own; after a
//! failed upload it is tried again every minute. A refused token (expired
//! or revoked) or a failed upload pauses the game under a screen once
//! ([`take_warning`], [`warn_in_game`]), which for the token offers to
//! relink: the same account keeps its gist and the sync state.
//! The link and the sync's state are in the app's `cloud/` ([`folder`]).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use piney_cloud::github::{self, Poll};
use piney_cloud::{Api, Choice, Cloud, Error, Step};

use crate::present;
use crate::ui::{BIG_LINE, Pressed, Ui};

unsafe extern "C" {
    fn glue_open_url(url: *const std::ffi::c_char) -> i32;
    fn glue_copy_text(label: *const std::ffi::c_char, text: *const std::ffi::c_char) -> i32;
}

/// The cross saves' own folder, in the app's: `link.json` (the GitHub
/// token, scope `gist`, and the gist's id), `synced.json`, `backups/`,
/// `no-prompt`.
fn folder() -> std::path::PathBuf {
    crate::data("cloud")
}

/// How other consoles name this one's saves.
const DEVICE: &str = "Android";

/// Seconds after the game's last card write before the upload: a save
/// writes the slot, its sidecar and the index one after another.
const SETTLE: Duration = Duration::from_secs(3);

/// A network thread's stack (rustls's handshake).
const STACK: usize = 2 << 20;

fn cloud() -> Cloud {
    Cloud::new(folder(), crate::card(), DEVICE)
}

/// `page` opened in the browser and `code` put on the clipboard (to paste
/// there); false if the browser could not be opened.
fn open_github(page: &str, code: &str) -> bool {
    let (Ok(url), Ok(label), Ok(text)) =
        (std::ffi::CString::new(page), std::ffi::CString::new("GitHub code"), std::ffi::CString::new(code))
    else {
        return false;
    };
    // SAFETY: NUL-terminated strings that outlive the calls, on the glue's
    // thread.
    unsafe {
        if glue_copy_text(label.as_ptr(), text.as_ptr()) != 0 {
            println!("android-step: cloud: the code not copied");
        }
        glue_open_url(url.as_ptr()) == 0
    }
}

/// `msg` with OK.
fn tell(ui: &mut Ui, msg: &str) {
    ui.dialog(msg, &["OK"], || false);
}

/// `msg` with OK, gone by itself after `secs`.
fn note(ui: &mut Ui, msg: &str, secs: u64) {
    let until = Instant::now() + Duration::from_secs(secs);
    ui.dialog(msg, &["OK"], || Instant::now() >= until);
}

/// `msg` with Yes and No: true for Yes.
fn yes(ui: &mut Ui, msg: &str) -> bool {
    ui.dialog(msg, &["Yes", "No"], || false) == 1
}

/// `msg` with three buttons.
fn choose(ui: &mut Ui, msg: &str, labels: [&str; 3]) -> Pressed {
    ui.dialog(msg, &labels, || false)
}

/// `msg` (no buttons) shown while `work` runs on a thread of its own.
fn working<T: Send + 'static>(ui: &mut Ui, msg: &str, work: impl FnOnce() -> T + Send + 'static) -> T {
    let (tx, rx) = mpsc::channel();
    let t = std::thread::Builder::new().name("cloud".into()).stack_size(STACK).spawn(move || {
        let _ = tx.send(work());
    });
    if t.is_err() {
        eprintln!("android-step: cloud: no thread");
    }
    let mut got = None;
    ui.dialog(msg, &[], || {
        if got.is_none() {
            got = rx.try_recv().ok();
        }
        got.is_some()
    });
    got.or_else(|| rx.recv().ok()).expect("the cloud thread answers")
}

/// Before the game starts: the link offer, the menu, or the sync
/// ([module docs](self)). Never fails: the game starts after it whatever
/// happened.
pub fn at_boot() {
    let c = cloud();
    let minus = present::poll_with(false).buttons.contains(piney_input::Buttons::SELECT) || !crate::touch::fingers().is_empty();
    let link = c.link();
    if link.is_none() && !minus && c.prompt_off() {
        return;
    }
    let mut ui = Ui::new();
    match link {
        None => offer(&mut ui, &c),
        Some(l) if minus => menu(&mut ui, &c, &l.login),
        Some(_) => sync(&mut ui, &c),
    }
}

const ABOUT: &str = "Cross saves keep your memory card in a secret gist on your GitHub account, so your game goes \
                     on from the Android, Vita, Switch or PC versions.";

/// Not linked: link, not now, or don't ask again.
fn offer(ui: &mut Ui, c: &Cloud) {
    let msg = format!("{ABOUT}\n\nLink a GitHub account?\n(Hold Select, or touch the screen, as the game starts to come back here.)");
    match choose(ui, &msg, ["Link GitHub", "Not now", "Don't ask again"]) {
        1 => {
            c.set_prompt_off(false);
            if link_account(ui, false) {
                sync(ui, c);
            }
        }
        3 => c.set_prompt_off(true),
        _ => {}
    }
}

/// Linked, SELECT held or the screen touched: sync and play, unlink, or play without syncing.
fn menu(ui: &mut Ui, c: &Cloud, login: &str) {
    let who = if login.is_empty() { String::new() } else { format!(" to {login}") };
    let msg = format!("Cross saves are linked{who}.");
    match choose(ui, &msg, ["Sync and play", "Unlink", "Play without syncing"]) {
        1 => sync(ui, c),
        2 => {
            let msg = "Unlink this device from GitHub? The saves here and in the gist stay as they are.\n\nTo take \
                       the app's access away on GitHub too: Settings, Applications, Authorized OAuth Apps.";
            if yes(ui, msg) {
                c.unlink();
                c.set_prompt_off(true);
                note(ui, "Unlinked.", 3);
            }
        }
        _ => {}
    }
}

/// The device flow: a code to type at github.com/login/device. True when
/// linked. `relink`: GitHub stopped taking this device's token; the same
/// account keeps its gist and the sync state ([`Cloud::relink`]).
fn link_account(ui: &mut Ui, relink: bool) -> bool {
    let code = match working(ui, "Asking GitHub for a code", || github::device_code(github::CLIENT_ID)) {
        Ok(code) => code,
        Err(e) => {
            tell(ui, &format!("Could not start the link: {e}.\n\nCheck this device's internet connection and try again."));
            return false;
        }
    };
    let url = code.verification_uri.clone();
    let page = url.trim_start_matches("https://").to_owned();
    let user_code = code.user_code.clone();
    let msg = format!(
        "Go to\n{BIG_LINE}{page}\nand enter this code:\n{BIG_LINE}{}\n\nOpen GitHub opens it here, with the code \
         copied to paste. Or use a phone or PC. This moves on by itself once you have authorized it (the code lasts \
         {} minutes).",
        code.user_code,
        code.expires_in / 60
    );
    // Poll on a thread until a token, a refusal, or Cancel.
    let stop = Arc::new(AtomicBool::new(false));
    let (tx, rx) = mpsc::channel::<Result<String, String>>();
    {
        let stop = stop.clone();
        let mut code = code.clone();
        let _ = std::thread::Builder::new().name("cloud-link".into()).stack_size(STACK).spawn(move || {
            let until = Instant::now() + Duration::from_secs(code.expires_in);
            while !stop.load(Ordering::Relaxed) && Instant::now() < until {
                let wait = Instant::now() + Duration::from_secs(code.interval.max(5));
                while Instant::now() < wait && !stop.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(200));
                }
                if stop.load(Ordering::Relaxed) {
                    return;
                }
                match github::poll(github::CLIENT_ID, &mut code) {
                    Ok(Poll::Waiting) => {}
                    // Offline for a moment: poll on.
                    Err(Error::Offline(e)) => eprintln!("android-step: cloud: polling: {e}"),
                    Ok(Poll::Token(t)) => {
                        let _ = tx.send(Ok(t));
                        return;
                    }
                    Ok(Poll::Refused(why)) => {
                        let _ = tx.send(Err(why));
                        return;
                    }
                    Err(e) => {
                        let _ = tx.send(Err(e.to_string()));
                        return;
                    }
                }
            }
            let _ = tx.send(Err("the code ran out of time".into()));
        });
    }
    // Open GitHub comes back to this screen; the browser takes the app
    // away meanwhile (the poll goes on).
    let mut got = None;
    loop {
        let pressed = ui.dialog(&msg, &["Open GitHub", "Cancel"], || {
            if got.is_none() {
                got = rx.try_recv().ok();
            }
            got.is_some()
        });
        if pressed == 1 && got.is_none() {
            if !open_github(&url, &user_code) {
                tell(ui, &format!("No browser could be opened. Go to {page} on a phone or PC."));
            }
            continue;
        }
        break;
    }
    stop.store(true, Ordering::Relaxed);
    let token = match got {
        Some(Ok(t)) => t,
        Some(Err(why)) => {
            tell(ui, &format!("Not linked: {why}."));
            return false;
        }
        // Cancelled.
        None => return false,
    };
    let linked = working(ui, "Linking", move || {
        let api = Api::new(token.clone());
        if relink { cloud().relink(&api, &token) } else { cloud().finish_link(&api, &token) }
    });
    match linked {
        Ok(l) => {
            println!("android-step: cloud: linked to {}", l.login);
            note(ui, &format!("Linked to {}.", l.login), 3);
            true
        }
        Err(e) => {
            tell(ui, &format!("Not linked: {e}."));
            false
        }
    }
}

/// Checks the card against the gist and syncs it, asking about conflicts.
fn sync(ui: &mut Ui, c: &Cloud) {
    let Some(link) = c.link() else { return };
    let token = link.token.clone();
    let check = working(ui, "Checking cross saves on GitHub", move || cloud().check(&Api::new(token)));
    let check = match check {
        Ok(check) => check,
        Err(Error::Unauthorized) => {
            let msg = "GitHub no longer accepts this device's sign-in (it expired or was revoked), so saves made \
                       here stay on this device.\n\nRelink now? Your saves on GitHub are found again; nothing is lost.";
            if yes(ui, msg) {
                if link_account(ui, true) {
                    sync(ui, c);
                }
            } else {
                note(ui, "Cross saves are paused until you relink.\n(Hold Select, or touch the screen, as the game starts.)", 4);
            }
            return;
        }
        Err(e) => {
            println!("android-step: cloud: check: {e}");
            let why = if matches!(e, Error::Offline(_)) { "Is this device online?".to_owned() } else { short(&e.to_string()) };
            note(ui, &format!("Cross saves: could not reach GitHub. {why}\n\nPlaying with this device's saves; they \
                               upload once it is back online."), 5);
            return;
        }
    };
    // Conflicts first, on this thread (each a screen).
    let mut answers = Vec::new();
    for v in check.conflicts() {
        let msg = piney_cloud::conflict_text(v, &crate::card(), "this device", tz_offset());
        println!("android-step: cloud: conflict: {}", msg.replace('\n', " | "));
        let a = match choose(ui, &msg, ["Use GitHub's", "Keep this device's", "Decide later"]) {
            1 => Choice::TakeGist,
            2 => Choice::KeepHere,
            _ => Choice::Skip,
        };
        let kept = match a {
            Choice::TakeGist => "Using GitHub's. This device's old saves are backed up in the app's\ncloud/backups folder.",
            Choice::KeepHere => "Keeping this device's. GitHub's copy stays in the gist's history.",
            Choice::Skip => "Nothing changed. You'll be asked again next start.",
        };
        note(ui, &format!("{}: {kept}", piney_cloud::title(&v.dir)), 4);
        answers.push((v.dir.clone(), a));
    }
    if check.volumes.iter().all(|v| v.step == Step::Same) {
        println!("android-step: cloud: in sync");
        return;
    }
    let token = link.token.clone();
    let report = working(ui, "Syncing cross saves", move || {
        let mut answer = |v: &piney_cloud::Volume| answers.iter().find(|(d, _)| *d == v.dir).map_or(Choice::Skip, |a| a.1);
        cloud().apply(&Api::new(token), &check, &mut answer)
    });
    match report {
        Ok(r) => {
            let said = r.said();
            println!("android-step: cloud: {}", if said.is_empty() { "nothing moved" } else { &said });
            if !r.downloaded.is_empty() {
                note(ui, &format!("Cross saves: {said}"), 3);
            }
        }
        Err(e) => {
            println!("android-step: cloud: sync: {e}");
            note(ui, &format!("Cross saves: {e}.\n\nThey will sync next time."), 5);
        }
    }
}


/// A problem the game is paused to show ([`warn_in_game`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Warn {
    /// GitHub turned the token down: relink.
    Relink,
    /// The upload failed (no connection, or GitHub's answer).
    Failed(String),
}

/// The warning waiting for the drawing thread ([`take_warning`]).
static WARNING: Mutex<Option<Warn>> = Mutex::new(None);

/// The player said not to be warned again until the next start.
static QUIET: AtomicBool = AtomicBool::new(false);

/// A failed upload was warned about: not again until one goes through.
static FAILED_TOLD: AtomicBool = AtomicBool::new(false);

/// When there (its text `relink` or `offline`), that warning 20 s into the
/// game ([`uploads`]): a test of the screens.
fn test_warning() -> std::path::PathBuf {
    crate::data("cloudwarn")
}

/// Seconds between tries after a failed upload (back online, it goes up by
/// itself).
const RETRY: Duration = Duration::from_secs(60);

fn warn(w: Warn) {
    if !QUIET.load(Ordering::Relaxed) {
        *WARNING.lock().unwrap_or_else(|e| e.into_inner()) = Some(w);
    }
}

/// A warning to show, if any (the drawing thread pauses the game for it).
pub fn take_warning() -> Option<Warn> {
    WARNING.lock().unwrap_or_else(|e| e.into_inner()).take()
}

/// `e` cut short for a screen.
fn short(e: &str) -> String {
    if e.len() <= 70 {
        return e.to_owned();
    }
    let mut end = 67;
    while !e.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}...", &e[..end])
}

/// The device's time zone now, in seconds from UTC (bionic's `tm_gmtoff`).
fn tz_offset() -> Option<i64> {
    #[repr(C)]
    struct Tm {
        ints: [i32; 9],
        gmtoff: std::ffi::c_long,
        zone: *const std::ffi::c_char,
    }
    unsafe extern "C" {
        fn time(t: *mut i64) -> i64;
        fn localtime_r(t: *const i64, out: *mut Tm) -> *mut Tm;
    }
    // SAFETY: `tm` is bionic's struct tm; localtime_r fills it.
    unsafe {
        let now = time(std::ptr::null_mut());
        let mut tm: Tm = std::mem::zeroed();
        (!localtime_r(&now, &mut tm).is_null()).then_some(tm.gmtoff as i64)
    }
}

/// While the game is paused (the drawing thread holds its frames, the
/// sound silent, the game's last picture `under` the screen, as
/// [`present::screen_picture`] gives it): what went wrong, and for a
/// refused token, relinking.
pub fn warn_in_game(w: Warn, under: Vec<u8>) {
    let mut ui = Ui::over(under);
    warn_on(&mut ui, w);
}

fn warn_on(ui: &mut Ui, w: Warn) {
    match w {
        Warn::Relink => {
            let msg = "Cross saves: GitHub no longer accepts this device's sign-in (it expired or was revoked), so \
                       your last save is only on this device.\n\nThe game is paused. Relink now?\n(No: no more \
                       warnings until the game restarts.)";
            if yes(ui, msg) {
                if link_account(ui, true) {
                    let report = working(ui, "Uploading your saves", || match cloud().link() {
                        Some(l) => cloud().push(&Api::new(l.token)),
                        None => Err(Error::Other("not linked".into())),
                    });
                    match report {
                        Ok(r) => {
                            println!("android-step: cloud: relinked; {}", r.said());
                            note(ui, "Relinked. Your saves are up to date on GitHub.", 3);
                        }
                        Err(e) => tell(
                            ui,
                            &format!(
                                "Relinked, but the upload failed: {}.\n\nIt is tried again after your next save.",
                                short(&e.to_string())
                            ),
                        ),
                    }
                }
            } else {
                QUIET.store(true, Ordering::Relaxed);
            }
        }
        Warn::Failed(why) => {
            let msg = format!(
                "Cross saves: your last save could not reach GitHub ({why}). It is kept on this device.\n\nThe \
                 game is paused. Try again now?\n(No: it keeps trying every minute, with no more warnings until \
                 the game restarts.)"
            );
            if yes(ui, &msg) {
                let report = working(ui, "Uploading your saves", || match cloud().link() {
                    Some(l) => cloud().push(&Api::new(l.token)),
                    None => Err(Error::Other("not linked".into())),
                });
                match report {
                    Ok(r) => {
                        FAILED_TOLD.store(false, Ordering::Relaxed);
                        println!("android-step: cloud: tried again; {}", r.said());
                        note(ui, "Uploaded. Your saves are up to date on GitHub.", 3);
                    }
                    Err(Error::Unauthorized) => warn_on(ui, Warn::Relink),
                    Err(e) => tell(
                        ui,
                        &format!(
                            "Still could not reach GitHub ({}).\n\nIt keeps trying every minute while you play.",
                            short(&e.to_string())
                        ),
                    ),
                }
            } else {
                QUIET.store(true, Ordering::Relaxed);
            }
        }
    }
}

/// While the game runs: uploads each save [`SETTLE`] after the game's last
/// card write, when linked; after a failed upload, tries again every
/// [`RETRY`]. A refused token or a failure is shown in the game once
/// ([`take_warning`]). Downloads and conflicts wait for the next boot.
pub fn uploads() {
    if let Ok(kind) = std::fs::read_to_string(test_warning()) {
        let _ = std::thread::Builder::new().name("cloud-test".into()).spawn(move || {
            std::thread::sleep(Duration::from_secs(20));
            warn(if kind.trim() == "relink" { Warn::Relink } else { Warn::Failed("no connection?".into()) });
        });
    }
    let _ = std::thread::Builder::new().name("cloud-uploads".into()).stack_size(STACK).spawn(|| {
        let writes = || piney_desktop::card::WRITES.load(Ordering::Relaxed);
        let mut seen = writes();
        let mut since: Option<Instant> = None;
        let mut retry: Option<Instant> = None;
        loop {
            std::thread::sleep(Duration::from_millis(500));
            let now = writes();
            if now != seen {
                seen = now;
                since = Some(Instant::now());
                continue;
            }
            let saved = since.is_some_and(|t| t.elapsed() >= SETTLE);
            let again = retry.is_some_and(|t| t.elapsed() >= RETRY);
            if !saved && !again {
                continue;
            }
            if saved {
                since = None;
            }
            retry = None;
            let c = cloud();
            let Some(l) = c.link() else { continue };
            let t = Instant::now();
            match c.push(&Api::new(l.token)) {
                Ok(r) => {
                    FAILED_TOLD.store(false, Ordering::Relaxed);
                    if r.uploaded.is_empty() {
                        println!("android-step: cloud: saved; nothing to upload");
                    } else {
                        println!("android-step: cloud: {} ({:.1} s)", r.said(), t.elapsed().as_secs_f64());
                    }
                }
                // Not tried again until relinked.
                Err(Error::Unauthorized) => {
                    println!("android-step: cloud: upload: GitHub refused the token");
                    if saved {
                        warn(Warn::Relink);
                    }
                }
                Err(e) => {
                    println!("android-step: cloud: upload: {e}");
                    retry = Some(Instant::now());
                    if !FAILED_TOLD.swap(true, Ordering::Relaxed) {
                        let why =
                            if matches!(e, Error::Offline(_)) { "no connection?".to_owned() } else { short(&e.to_string()) };
                        warn(Warn::Failed(why));
                    }
                }
            }
        }
    });
}
