# Touch controls' art

From Kenney's **Input Prompts** pack, *PlayStation Series*, `Double` (128 x
128 PNG): <https://kenney.nl/assets/input-prompts>, by Kenney
(www.kenney.nl), released under CC0 (public domain).

Only the images the on-screen controls draw are kept, renamed; the number
is each one's place in the atlas `port/android/build.sh` makes
(`assets/touch.rgba`, 10 x 2 tiles of 128 x 128, RGBA), which
`crates/android-step/src/touch.rs` indexes by the same numbers. Keep the
two in step when adding one.

| # | Pack file |
| --- | --- |
| 00-03 | `playstation_button_color_cross` / `circle` / `square` / `triangle` |
| 04 | `playstation_dpad` |
| 05-08 | `playstation_dpad_up` / `down` / `left` / `right` |
| 09-10 | `playstation_stick_top_l` / `r` |
| 11-14 | `playstation_trigger_l1_alternative` / `l2` / `r1` / `r2` |
| 15-16 | `playstation3_button_start` / `select` |
| 17-18 | `playstation_button_l3` / `r3` |
| 19 | (none: the sticks' base ring, drawn by `touch.rs` at load) |
