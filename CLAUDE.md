# android-dothack

Porting .hack//IMOQ (the four PS2 games: Infection SLUS-20267, Mutation,
Outbreak, Quarantine) to Android as an APK, from the
Switch port in `../switch-dothack` (itself from `../vita-dothack`). The game
logic is piney_apples (`piney_apples/`, a copy of switch-dothack's); the
Android runner is its crate `crates/android-step` (made from
`crates/switch-step`). README.md is the public overview; docs/android.md
how it fits together.

## State (2026-12-23)

- `sh port/android/build.sh [install]` ->
  `port/android/build/dothack-imoq.apk` (~25 MB; piney-gen's saved disc
  locations built in). Package still `net.pineyapples.dothack`, label
  ".hack//IMOQ". NativeActivity, no
  Java, no Gradle (aapt2 / zipalign / apksigner from the SDK). Stable Rust
  1.100 + `aarch64-linux-android`, NDK 26.1, platform android-36.1 jar
  (newest found), minSdk 26, targetSdk 34.
- Gamepads, and on-screen touch controls (2026-12-21, at the user's
  request, art Kenney's CC0 Input Prompts in `port/android/art/touch/`).
- GL: `gles.rs` carries the Switch's desktop-GL calls onto GLES 3 (fixed
  function emulated with one shader, GLSL 1.20 translated to ES 3.00).
- Checked on the emulator (`Pixel_10_Pro_XL_2`, Android 17 arm64, 16 KB
  pages; `-gpu host`, GL is Apple's through the emulator's translator):
  logos, movies, title (START / D-pad / A sent by `adb shell input gamepad
  keyevent`), New Game into the opening, `playtown` flag into Mac Anu
  (models on the GPU, 16,500 shadow volumes per 300 frames, HUD wide), home
  and back (surface remade, game carried on), rotation (surface remade).
  No GL errors in logcat. Not tried: a phone, a real controller, the
  sticks and triggers (no axis events from `adb input`), the quit combo,
  HD textures (the emulator has no S3TC), long play.
- The disc for testing: `../vita-dothack/disc/infection.iso`, pushed with
  `adb push ... /sdcard/Android/data/net.pineyapples.dothack/files/`.
- The emulator's image counts as a large screen: Android ignores the fixed
  landscape and letterboxes; rotate it (`adb shell settings put system
  accelerometer_rotation 0; ... user_rotation 1`) to test landscape.

- SD cards (2026-12-21): the disc and `hd/` also found in the app's
  folder on removable volumes (`getExternalFilesDirs` via JNI in the
  glue). Checked on the user's Lenovo tablet (TB132FU, Android 14,
  Mali-G77, Wi-Fi adb) with the disc only on its 954 GB card: found, port
  data made in 8.2 s, movies 60 fps, Mac Anu 30 fps (step 3.1 batch 1.4
  gl 4.2 ms), skin shader on the GPU (4096 uniform vectors). On macOS,
  `adb` over Wi-Fi said "No route to host" until its server was restarted
  from this session (Local Network permission).

- HD textures (2026-12-21): without S3TC (most phones; the tablet's Mali)
  the loader decodes the pack's DXT5 to RGBA (`hd::decode_dxt5`, within 1
  of ffmpeg on a pack texture). On the tablet with `hd_textures.rar` on
  its SD card: 7,230 indexed in 0.8 s, Mac Anu 41 of 47 replaced, 30 fps,
  gl ~4 ms, 345 MB in all; the user saw the UI sharper. The user's
  controller works ("good so far").

- Touch controls (2026-12-21): `touch.rs`, drawn before the swap, read
  in `present::poll`. On the tablet by `adb shell input motionevent`:
  every button with the right PS2 bit (the log's `touch: buttons`), the
  d-pad's 8 ways, both sticks (Kite walked), hidden after a gamepad
  key; 30 fps kept. Then (the user's ask) the sides mirrored and the
  sticks floating (a thumb down off the buttons centres its half's
  stick there), checked the same way. Not yet: a real hand on it, a
  phone's size. The d-pad sits over the field HUD's portrait (drawn
  see-through).

- Cross saves (2026-12-21): piney_apples synced from switch-dothack
  54c1ddc (piney-cloud, `card::WRITES`, the Vita / Switch sides);
  android-step's `cloud.rs` and `ui.rs` from the Switch's, plus the
  browser / clipboard for the link (glue's `glue_open_url`,
  `glue_copy_text`) and taps on the screens; `INTERNET` in the manifest.
  On the tablet: the offer, the device code from GitHub (HTTPS works),
  Open GitHub opened Chrome with the code copied.
  The user then linked on the tablet and it downloaded their Switch save
  (log: "Downloaded .hack//Infection."; no backup, the tablet had none).
  Not yet seen: a save made on Android uploaded and picked up elsewhere.

- Missing disc (2026-12-21, from the Switch's uncommitted change of the
  same day): `ui::fatal` in place of `present::failed` (removed), with
  `no_disc` naming the app's folders. On the emulator: no .iso, and a
  1 MB junk game.iso ("no primary volume descriptor"), each its screen;
  Quit by tap and by a gamepad's A. Then (the user's ask) only
  `infection.iso` in any case is taken (no other `.iso`); the screen
  names it and any other `.iso` found ("rename it to infection.iso").
  On the emulator: `INFECTION.ISO` found, `game.iso` refused with the
  hint. (A case-only `mv` on emulated storage is a no-op: go through a
  temporary name.)

- Vita sync (2026-12-21, vita-dothack 8fbd6021): its piney_apples
  changes (piney-gen's saved locations for all four discs, data folders
  named for the game, Mutation's title wide), vita-step copied; in
  android-step the Vita's picker: every `.iso` told apart by its disc
  (the infection.iso-only rule gone), a "Which game?" screen after the
  cross saves when more than one (`game.txt` the last), Infection's disc
  and port data used by a later volume (also for its Infection tables,
  which the Vita builds in: without, sound panicked), `hd-<game>/` packs.
  Renamed .hack//IMOQ, art (icon, splash, banner) from the Vita's. On the
  emulator with infection.iso and "Dot Hack Part 2 - Mutation (USA).iso":
  picker, Mutation's data and Infection's in 0.7 s, its movie and wide
  title, sound on, no GL errors; the no-disc screen. Outbreak /
  Quarantine not tried on Android.

- Full-screen wide (2026-12-21, the user's ask): the wide picture spans
  the whole screen, not at most 16:9 (`16x9` flag file for the old cap).
  On the emulator (2.1:1): Mac Anu and its menus, a field, the opening,
  the title. Not seen: wider than 2.1:1, the desktop / top page.

- Phone (2026-12-21): the user's Galaxy S25 (SM-S938U1, Android 17,
  2340 x 1080, Adreno), Wi-Fi adb (pairing port and connect port differ;
  `adb mdns services` finds the latter). Given the APK, infection.iso and
  hd_textures.rar. Then (the user's asks): the window over the camera
  cutout (theme in `port/android/res/`), the face cluster's gap no longer
  taking the right stick, controls fainter (0.3, idle sticks 0.15, held
  0.7). Checked on the emulator (window 2833 -> 2992; a finger in the
  gap took no stick); not yet on the phone.

- Cloud from the Vita (2026-12-23, its uncommitted work over 8fbd6021):
  piney-cloud (conflict text with slots / play time, `relink`), vita-step
  copied; android-step's `cloud.rs` with the new wording, relink, retries,
  and the game paused under a warning, Yes / No as on the Vita (Yes:
  relink, or try the upload again; No: quiet until a restart; `cloudwarn`
  file to test). On the
  emulator: both warnings over the paused game, the game going on after.
  Not seen: a real conflict, a real relink.

- Controls from the Vita (2026-12-23, vita-dothack 89611366): R3
  lock-on (`nolockon` flag), D-pad item shortcuts, L1 + face skill
  shortcuts, L1 + D-pad party orders, R1 sprint, Fortune Wire at hand
  (`port_rules` at boot); README's added-controls section copied. Touch
  L3 / R3 added (beside L1 / R1, kept clear of SELECT / START; Kenney's `playstation_button_l3`
  / `r3`, atlas tiles 17-18, ring now 19). On the emulator: L3 / R3 give
  0x0200 / 0x0400, L1 held turns the camera with nothing set. Not tried:
  the shortcuts / orders / sprint themselves on Android.

- Learned skills and more from the Vita (2026-12-23, vita-dothack
  89611366..05ce1a9a, shared code only, vita-step unchanged): SELECT +
  face button assigns D-pad items, the set items at the bottom right,
  shortcuts in each game's save folder (`piney-settings.txt`, carried by
  cross saves outside the hash), learned skills (START in OPTION; START
  in Skills: best first). Built; not run on Android (the Vita tested it).

- Kite's bag 90 (2026-12-23, vita-dothack 5f8d2ae9, shared code only):
  items 41-90 in the slot's rules sidecar (`dhdataNN.rules`, in the save
  folder, so cross saves carry it). Built; not run on Android.

- Shortcut lists (2026-12-23, vita-dothack eb618973, shared code only):
  items / skills / orders listed in stacks clear of a third member's
  panel, D-pad directions drawn as triangles. Built; not run on Android.

## Next

1. A real phone with a real controller: sticks, triggers, buttons by
   position, frame pacing at 90 / 120 Hz, Adreno's 256 uniform vectors
   (skin shader may not link: CPU models fallback).
2. Performance on a mid-range phone; the client-array draws upload the
   vertex range per draw (a per-frame VBO could save that).

## Synced from switch-dothack / vita-dothack

- 2026-12-21: made from switch-dothack 1209d32 (piney_apples copied as it
  was there; switch-step and vita-step kept in the workspace for syncing).
- 2026-12-21: piney_apples from switch-dothack 54c1ddc (cross saves),
  everything but android-step rsynced over.
- 2026-12-21: from vita-dothack 8fbd6021 (`git diff 1f2eb1aa 8fbd6021 --
  piney_apples ':!piney_apples/crates/vita-step'` applied; vita-step
  rsynced).
- 2026-12-23: vita-dothack 03ef204e..89611366 (`git diff 03ef204e HEAD
  -- piney_apples ':!piney_apples/crates/vita-step'` applied; vita-step
  rsynced): the added controls, Fortune Wire at hand.
- 2026-12-23: vita-dothack's uncommitted tree over 8fbd6021 (`git diff --
  piney_apples ':!piney_apples/crates/vita-step'` applied; vita-step
  rsynced): cross-save conflicts, relink, warnings.
- 2026-12-23: vita-dothack 89611366..05ce1a9a (`git diff 89611366
  05ce1a9a -- piney_apples ':!piney_apples/crates/vita-step'` applied;
  vita-step had no changes; the Vita's uncommitted work left out):
  learned skills, D-pad items shown, shortcuts in the save folder.
- 2026-12-23: vita-dothack 05ce1a9a..5f8d2ae9 (same method; vita-step
  unchanged): Kite's bag of 90.
- 2026-12-23: vita-dothack 5f8d2ae9..eb618973 (same method; vita-step
  unchanged): shortcut lists stacked, D-pad triangles.
