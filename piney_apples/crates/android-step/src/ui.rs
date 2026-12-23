//! Message screens before the game starts (the cross saves', [`crate::cloud`]),
//! or over the paused game (a cross-save warning),
//! the Switch's (switch-step's ui.rs): a NativeActivity has no views of
//! its own, so these are drawn here. A panel of text in the system's font
//! (`/system/fonts`, rasterized by fontdue) and a row of buttons over the
//! darkened splash, composed on the CPU and shown as one picture
//! ([`present::show`], fitted to the screen). A button is tapped, or
//! chosen with left / right (the D-pad or the left stick) and pressed
//! with A; B (or Back) backs out.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use fontdue::{Font, FontSettings, Metrics};
use piney_input::Buttons;

use crate::present::{self, PICTURE_H, PICTURE_W};

/// The button a screen ended with: 1 for the first, 2 the second, 3 the
/// third; 0 for none (B, or closed by its caller).
pub type Pressed = i32;

const W: usize = PICTURE_W as usize;
const H: usize = PICTURE_H as usize;

/// Text sizes, in pixels.
const TEXT: f32 = 27.0;
const BIG: f32 = 54.0;
const LABEL: f32 = 26.0;
const HINT: f32 = 20.0;

const PANEL_W: usize = 940;
const PAD: usize = 44;
const BUTTON_H: usize = 58;

type Rgb = [u8; 3];
const BACKDROP: Rgb = [13, 13, 20];
const PANEL: Rgb = [24, 26, 35];
const BORDER: Rgb = [84, 96, 128];
const INK: Rgb = [236, 238, 244];
const DIM_INK: Rgb = [150, 156, 172];
const BUTTON: Rgb = [46, 49, 62];
const CHOSEN: Rgb = [48, 104, 200];

/// A line of the message to draw larger: it starts with this (the link's
/// code).
pub const BIG_LINE: char = '\u{1}';

/// The font, its glyphs as drawn, and the picture under the panel.
pub struct Ui {
    font: Option<Font>,
    glyphs: HashMap<(char, u32), (Metrics, Vec<u8>)>,
    base: Vec<u8>,
    /// The buttons as last drawn: left, top, width, height in the
    /// picture's pixels (for taps).
    rects: Vec<(usize, usize, usize, usize)>,
}

impl Ui {
    /// The system's font and the splash, darkened (a flat colour without
    /// one).
    pub fn new() -> Ui {
        let font = system_font().and_then(|bytes| match Font::from_bytes(bytes, FontSettings::default()) {
            Ok(f) => Some(f),
            Err(e) => {
                println!("android-step: ui: the system font: {e}");
                None
            }
        });
        let base = match present::splash_rgb() {
            Some(mut rgb) => {
                for v in &mut rgb {
                    *v = (u16::from(*v) * 3 / 10) as u8;
                }
                rgb
            }
            None => BACKDROP.repeat(W * H),
        };
        Ui { font, glyphs: HashMap::new(), base, rects: Vec::new() }
    }

    /// The screens drawn over `picture` (RGB, [`PICTURE_W`] x
    /// [`PICTURE_H`]: the game's, paused), darkened.
    pub fn over(mut picture: Vec<u8>) -> Ui {
        let mut ui = Ui::new();
        if picture.len() == W * H * 3 {
            for v in &mut picture {
                *v = (u16::from(*v) * 4 / 10) as u8;
            }
            ui.base = picture;
        }
        ui
    }

    fn glyph(&mut self, c: char, px: f32) -> &(Metrics, Vec<u8>) {
        let font = self.font.as_ref().expect("glyphs only with a font");
        self.glyphs.entry((c, px.to_bits())).or_insert_with(|| font.rasterize(c, px))
    }

    fn width(&mut self, s: &str, px: f32) -> f32 {
        let Some(font) = &self.font else { return 0.0 };
        s.chars().map(|c| font.metrics(c, px).advance_width).sum()
    }

    fn line_height(&self, px: f32) -> f32 {
        self.font.as_ref().and_then(|f| f.horizontal_line_metrics(px)).map_or(px * 1.3, |m| m.new_line_size)
    }

    fn ascent(&self, px: f32) -> f32 {
        self.font.as_ref().and_then(|f| f.horizontal_line_metrics(px)).map_or(px, |m| m.ascent)
    }

    /// `text` at `px`, its first line's top at (`x`, `y`).
    fn text(&mut self, img: &mut [u8], s: &str, px: f32, x: f32, y: f32, ink: Rgb) {
        if self.font.is_none() {
            return;
        }
        let base = y + self.ascent(px);
        let mut pen = x;
        for c in s.chars() {
            let (m, cov) = self.glyph(c, px).clone();
            let gx = (pen + m.xmin as f32).round() as isize;
            let gy = (base - m.ymin as f32 - m.height as f32).round() as isize;
            for row in 0..m.height {
                for col in 0..m.width {
                    let a = u16::from(cov[row * m.width + col]);
                    if a == 0 {
                        continue;
                    }
                    let (px_x, px_y) = (gx + col as isize, gy + row as isize);
                    if px_x < 0 || px_y < 0 || px_x >= W as isize || px_y >= H as isize {
                        continue;
                    }
                    let i = (px_y as usize * W + px_x as usize) * 3;
                    for k in 0..3 {
                        let d = u16::from(img[i + k]);
                        img[i + k] = ((d * (255 - a) + u16::from(ink[k]) * a) / 255) as u8;
                    }
                }
            }
            pen += m.advance_width;
        }
    }

    /// The message's lines wrapped to `width` (`(line, big)`).
    fn wrap(&mut self, msg: &str, width: f32) -> Vec<(String, bool)> {
        let mut lines = Vec::new();
        for para in msg.split('\n') {
            if let Some(big) = para.strip_prefix(BIG_LINE) {
                lines.push((big.to_owned(), true));
                continue;
            }
            let mut line = String::new();
            for word in para.split(' ') {
                let tried = if line.is_empty() { word.to_owned() } else { format!("{line} {word}") };
                if !line.is_empty() && self.width(&tried, TEXT) > width {
                    lines.push((std::mem::take(&mut line), false));
                    line = word.to_owned();
                } else {
                    line = tried;
                }
            }
            lines.push((line, false));
        }
        lines
    }

    /// The screen: the message, the buttons (`chosen` lit) and a hint line.
    fn compose(&mut self, msg: &str, buttons: &[&str], chosen: usize, hint: &str) -> Vec<u8> {
        let mut img = self.base.clone();
        let inner = (PANEL_W - 2 * PAD) as f32;
        let lines = self.wrap(msg, inner);
        let (lh, big_lh) = (self.line_height(TEXT), self.line_height(BIG));
        let text_h: f32 = lines.iter().map(|(_, big)| if *big { big_lh } else { lh }).sum();
        let buttons_h = if buttons.is_empty() { 0.0 } else { 28.0 + BUTTON_H as f32 };
        let hint_h = if hint.is_empty() { 0.0 } else { 18.0 + self.line_height(HINT) };
        let panel_h = ((2 * PAD) as f32 + text_h + buttons_h + hint_h).min((H - 40) as f32) as usize;
        let (x0, y0) = ((W - PANEL_W) / 2, (H - panel_h) / 2);
        fill(&mut img, x0 - 2, y0 - 2, PANEL_W + 4, panel_h + 4, BORDER);
        fill(&mut img, x0, y0, PANEL_W, panel_h, PANEL);
        let mut y = (y0 + PAD) as f32;
        for (line, big) in &lines {
            if *big {
                let w = self.width(line, BIG);
                self.text(&mut img, line, BIG, x0 as f32 + (PANEL_W as f32 - w) / 2.0, y, INK);
                y += big_lh;
            } else {
                self.text(&mut img, line, TEXT, (x0 + PAD) as f32, y, INK);
                y += lh;
            }
        }
        self.rects.clear();
        if !buttons.is_empty() {
            y += 28.0;
            let widths: Vec<usize> = buttons.iter().map(|b| (self.width(b, LABEL) as usize + 56).max(190)).collect();
            let gap = 20;
            let row = widths.iter().sum::<usize>() + gap * (buttons.len() - 1);
            let mut bx = (W - row) / 2;
            for (i, (label, bw)) in buttons.iter().zip(&widths).enumerate() {
                let by = y as usize;
                if i == chosen {
                    fill(&mut img, bx - 3, by - 3, bw + 6, BUTTON_H + 6, INK);
                }
                fill(&mut img, bx, by, *bw, BUTTON_H, if i == chosen { CHOSEN } else { BUTTON });
                self.rects.push((bx, by, *bw, BUTTON_H));
                let lw = self.width(label, LABEL);
                let ty = by as f32 + (BUTTON_H as f32 - self.line_height(LABEL)) / 2.0;
                self.text(&mut img, label, LABEL, bx as f32 + (*bw as f32 - lw) / 2.0, ty, INK);
                bx += bw + gap;
            }
            y += BUTTON_H as f32;
        }
        if !hint.is_empty() {
            y += 18.0;
            let w = self.width(hint, HINT);
            self.text(&mut img, hint, HINT, x0 as f32 + (PANEL_W as f32 - w) / 2.0, y, DIM_INK);
        }
        img
    }

    /// The button under a place on the screen (shares of its width and
    /// height), if any.
    fn button_at(&self, x: f32, y: f32) -> Option<usize> {
        let (l, t, w, h) = present::picture_rect();
        let (px, py) = ((x - l) / w * W as f32, (y - t) / h * H as f32);
        // A finger's slop: a little outside a button still counts.
        let slop = 12.0;
        self.rects.iter().position(|&(bx, by, bw, bh)| {
            px >= bx as f32 - slop && px < (bx + bw) as f32 + slop && py >= by as f32 - slop && py < (by + bh) as f32 + slop
        })
    }

    /// Shows `msg` with `buttons` and waits, a frame at a time, until one
    /// is tapped or pressed (A), B or Back is, or `done` says to close the
    /// screen. With no buttons only `done` ends it.
    pub fn dialog(&mut self, msg: &str, buttons: &[&str], done: impl FnMut() -> bool) -> Pressed {
        self.dialog_from(msg, buttons, 0, done)
    }

    /// [`Ui::dialog`], with button `first` (from 0) chosen at the start.
    pub fn dialog_from(&mut self, msg: &str, buttons: &[&str], first: usize, mut done: impl FnMut() -> bool) -> Pressed {
        let hint = match buttons.len() {
            0 => String::new(),
            1 => format!("Tap {} (or press A)", buttons[0]),
            _ => "Tap a button, or Left / Right and A     B: back".to_owned(),
        };
        let mut chosen = first.min(buttons.len().saturating_sub(1));
        // Buttons already down when the screen opens (the last screen's A)
        // count only once let go of; fingers already down, likewise.
        let mut held = present::poll_with(false).buttons;
        let mut fingers: Vec<(i32, f32, f32)> = crate::touch::fingers();
        let stale: Vec<i32> = fingers.iter().map(|f| f.0).collect();
        let mut drawn = None;
        let mut dots = 0usize;
        let mut ticked = Instant::now();
        loop {
            // A waiting screen's dots, so it doesn't look stuck.
            if buttons.is_empty() && ticked.elapsed() >= Duration::from_millis(400) {
                ticked = Instant::now();
                dots = (dots + 1) % 4;
            }
            let state = (chosen, dots);
            if drawn != Some(state) {
                let shown = if buttons.is_empty() { format!("{msg}{}", ".".repeat(dots)) } else { msg.to_owned() };
                let img = self.compose(&shown, buttons, chosen, &hint);
                present::show(&img);
                drawn = Some(state);
            } else {
                present::show_again();
            }
            if done() {
                return 0;
            }
            let raw = present::poll_with(false);
            // Taps: a finger that lifts over the button it is over.
            let now_fingers = crate::touch::fingers();
            for &(id, x, y) in &fingers {
                if stale.contains(&id) || now_fingers.iter().any(|f| f.0 == id) {
                    continue;
                }
                if let Some(i) = self.button_at(x, y) {
                    return i as Pressed + 1;
                }
            }
            for &(id, x, y) in &now_fingers {
                if !stale.contains(&id) {
                    if let Some(i) = self.button_at(x, y) {
                        chosen = i;
                    }
                }
            }
            fingers = now_fingers;
            let mut now = raw.buttons;
            if raw.lx < 64 {
                now = Buttons(now.0 | Buttons::LEFT.0);
            } else if raw.lx > 192 {
                now = Buttons(now.0 | Buttons::RIGHT.0);
            }
            let down = Buttons(now.0 & !held.0);
            held = now;
            if buttons.is_empty() {
                continue;
            }
            if down.contains(Buttons::LEFT) {
                chosen = chosen.saturating_sub(1);
            }
            if down.contains(Buttons::RIGHT) {
                chosen = (chosen + 1).min(buttons.len() - 1);
            }
            // A is the PS2's cross, B its circle (present's map, by
            // position); Back comes as SELECT.
            if down.contains(Buttons::CROSS) {
                return chosen as Pressed + 1;
            }
            if down.contains(Buttons::CIRCLE) || down.contains(Buttons::SELECT) {
                return 0;
            }
        }
    }
}

/// The game can't start: `msg` with a Quit button, until it is tapped or
/// pressed (or B or Back is), or the system closes the app. The reason is
/// in the log too.
pub fn fatal(msg: &str) -> ! {
    use std::io::Write;
    let _ = std::io::stdout().flush();
    let _ = std::io::stderr().flush();
    let mut ui = Ui::new();
    ui.dialog(msg, &["Quit"], || false);
    present::quit()
}

/// A rectangle of `rgb`.
fn fill(img: &mut [u8], x: usize, y: usize, w: usize, h: usize, rgb: Rgb) {
    for row in y..(y + h).min(H) {
        for col in x..(x + w).min(W) {
            let i = (row * W + col) * 3;
            img[i..i + 3].copy_from_slice(&rgb);
        }
    }
}

/// The system's font: Roboto (or what an older or vendor's Android has).
fn system_font() -> Option<Vec<u8>> {
    for name in ["Roboto-Regular.ttf", "RobotoStatic-Regular.ttf", "NotoSans-Regular.ttf", "DroidSans.ttf"] {
        let path = std::path::Path::new("/system/fonts").join(name);
        if let Ok(bytes) = std::fs::read(&path) {
            println!("android-step: ui: font {}", path.display());
            return Some(bytes);
        }
    }
    println!("android-step: ui: no system font");
    None
}
