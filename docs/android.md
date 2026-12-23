# The Android port: how it fits together

How the APK is built and what each piece is for. README.md covers building
and installing it as a player.

## The runner

`piney_apples/crates/android-step` is `crates/switch-step` (the Switch
runner, itself the Vita's `vita-step`) moved to Android. The engine crates
are unchanged (piney_apples is a copy of switch-dothack's, which matches the
Vita's). It builds as `libdothack.so`, loaded by Android's own
`NativeActivity`: the APK has no Java or Kotlin of its own.

| File | From the Switch | Android changes |
| --- | --- | --- |
| `main.rs` | yes | the app's folder for every path (`data`), the disc found there, `ANativeActivity_onCreate` / `android_step_main` entries; the activity's events handled while the port data is made and the game boots; the view taken each frame (the surface can change size) |
| `game.rs` | yes | the boot waited for with the activity's events handled |
| `gl_draw.rs`, `gl_models.rs`, `gl_shadows.rs`, `movie.rs` | yes | their GL from `gles.rs` instead of `extern "C"` blocks; `gl_draw`'s wide picture centred on the frame rather than from the window's left (see Widescreen) |
| `bench.rs`, `check.rs`, `hd.rs`, `watch.rs` | yes | paths in the app's folder; HD textures decoded to RGBA without S3TC; the watcher a Rust thread |
| `gles.rs` | new | desktop GL on GLES 3 (below) |
| `present.rs` | rewritten | EGL (GLES 3) on the activity's window, the surface made and let go as the window comes and goes, the pad, the frame clock, the splash from the APK's assets, the log |
| `sound.rs` | rewritten | AAudio (blocking writes of 512-frame grains, low-latency, usage GAME); reopened when the output changes; paused while the app is away; thread priorities by `setpriority` instead of core pins |
| `glue/android_native_app_glue.c` | NDK | the NDK's glue, its thread's stack raised to 16 MB (the game is drawn on it) |
| `glue/android_glue.c` | new | the activity's commands to Rust, gamepad keys and axes into one pad, the fingers on the screen, the app's folders, assets |
| `touch.rs` | new | on-screen controls (below) |

`build.rs` compiles the glue with the NDK's clang (the `cc` crate), renames
the glue's `ANativeActivity_onCreate` (main.rs exports the real one, which
a cdylib's export list keeps), links `android log EGL GLESv3 aaudio`, and
links for 16 KB pages. `main.rs` is `#![cfg(target_os = "android")]`, so a
desktop `cargo build --workspace` builds an empty crate.

Threads: the glue's (drawing, GL, the activity's events; the frame loop
runs inside `android_main`), the game's step, the mixer, the movie decoder
and its slice helper, the port data's (first start), `log` and `watch`.

## GL: `gles.rs`

The drawing code is the Switch's, which ran on a compatibility-profile
desktop GL context: GL 1.x fixed function for the batch's triangles and
GLSL 1.20 shaders for models, shadows and movies. Android has only GLES.
Rather than rewrite `gl_draw`, its files `use crate::gles::*`, which has
every GL function they call with the signatures they declared:

- Most go straight to `libGLESv3`.
- Fixed function is kept as state: `glEnableClientState` and the
  `gl*Pointer`s (with the array buffer bound at the time), `glMatrixMode` /
  `glLoadIdentity` / `glTranslatef`, `glTexEnvi(GL_TEXTURE_ENV_MODE)`,
  `glAlphaFunc`, `glEnable` / `glDisable` of `GL_TEXTURE_2D` and
  `GL_ALPHA_TEST`. A `glDrawArrays` / `glDrawElements` with no program of
  the caller's bound draws with the shim's own program: the arrays at
  attributes 13-15 (above the runner's 0-5), projection x modelview as one
  uniform, the texture stage (modulate / replace / decal) and alpha test
  (compared on 8-bit values) as a vec4. Its attributes are turned off
  before a draw of the caller's own programs.
- `glUseProgram` is tracked and bound lazily (at a draw or a uniform).
- `glShaderSource` turns a `#version 120` source into GLSL ES 3.00:
  `#version 300 es`, high precision, `attribute` / `varying` by `#define`,
  `gl_FragColor` and `texture2D(` renamed in the text.
- `glClearDepth` is `glClearDepthf`.

The skin shader asks for 448 uniform vectors (`u_nodes[256]`,
`u_bones[192]`). GLES 3 promises only 256; the emulator gives 1024, Mali
1024, many Adrenos 256. Where the program does not link, `models_ready()`
is false and the batch places models on the CPU, as before GPU models
(slower; the log says `models on the GPU: false` and why).

## Window, input, timing

- Surface: GLES 3, RGBA8, depth 24, stencil 8. Drawn at most 1080 lines
  (`720p` flag file: 720), `ANativeWindow_setBuffersGeometry`, scaled up
  by the display. Remade when the window changes size (turned, resized),
  let go when the window goes (`APP_CMD_TERM_WINDOW`); the context and
  all GPU objects stay.
- While the app has no window or is paused, `present::poll` sleeps in the
  looper, so the game's thread waits on its frame channel; the mixer
  pauses the stream.
- Pad: keys `BUTTON_A/B/X/Y` (bottom/right/left/top) as Cross / Circle /
  Square / Triangle, L1/R1, L2/R2 (keys or the trigger axes past 0.4,
  `LTRIGGER`/`BRAKE`, `RTRIGGER`/`GAS`), `THUMBL/R` L3/R3, `START` (and
  `MENU`), `SELECT` (and `BACK`, kept from closing the activity), the D-pad
  keys or the hat. Sticks `X`/`Y` and `Z`/`RZ` (or `RX`/`RY` on pads that
  send those), squared from round as on the Switch. All pads are read as
  one. L1 + R1 + SELECT + START quits.
- Touch (`touch.rs`): the glue keeps each finger (pointer id and place in
  the window's pixels) and which was used last, a gamepad (a key, or an
  axis past 0.5) or the screen. `present::poll` ORs the touched buttons
  into the pad's and lets a held touch stick override the pad's stick;
  `present::swap` draws the controls just before `eglSwapBuffers` (own
  program and buffer through `gles.rs`, premultiplied blending, the GL
  state read back and restored around it). Sizes from the density: a face
  button about 0.45 in, 9-16% of the screen's height. Art: Kenney's Input
  Prompts (CC0), `port/android/art/touch/`, put in one atlas by
  `build.sh`. Hidden after a gamepad is used; never with `notouch`.
  The sides mirror (d-pad / face buttons in the bottom corners, the
  sticks beside them; L3 / R3 beside L1 / R1, moved outwards on a narrow
  screen to keep half a unit clear of SELECT / START). The sticks float: a new finger off every button
  takes its half's stick, centred where it landed, until it lifts.
- Frame clock: phones refresh at 60, 90 or 120 Hz, so the swap interval
  cannot pace the game as on the consoles. `present::swap` sleeps to each
  frame's time (`rate` / 59.94 s after the last, restarting after a
  hitch) and swaps with interval 1.

## Widescreen

The wide picture (The World, cutscenes, the title and menus) spans the
whole screen, however wide (`present::wide_view`). On the emulator at
2833 x 1344 (2.1:1): Mac Anu, its menus, a field, the opening cutscene and
Infection's title fill it with nothing missing at the sides. With the
`16x9` flag file it stops at 16:9 (the Switch's and Vita's screens),
centred, black beyond. `Viewport::wide` is the wide picture's size,
centred on the frame. (It was capped at 16:9 at first, after the left edge
showed black on the emulator; that was the wide picture placed from x = 0
rather than centred, since fixed. Not yet seen wider than 2.1:1, nor the
desktop's and top page's backdrops.)

The window covers a camera cutout too (`res/values-v28`, `-v30`: the
theme's `windowLayoutInDisplayCutoutMode`, `shortEdges` / `always`), so
the wide picture reaches a punch hole's side of the screen (on the
emulator the window went from 2833 to 2992 across).

## Folders

`/storage/emulated/0/Android/data/net.pineyapples.dothack/files/`
(`externalDataPath`; no storage permission, reachable by `adb push` and
over USB), else the app's private folder: the disc images (any `.iso`
names, told apart by what is on them; see "Which game"), `game.txt` (the
last game picked), `piney/` (`data/<game>-<size>/` a disc), `card/`, `log.txt` (also logcat, tag `android-step`),
`watch.txt`, `hd/` (`hd-mutation/` and so on for the later games), and the flag files: the Switch's (`narrow`, `opening`,
`town`, `playtown`, `field`, `story` + `pads.txt`, `shot`, `noreads`,
`noshadows`, `bench`, `finish`, `gpuskip`, `nohd`, `hdfull`), `720p` and
`16x9`.

Removable volumes (SD cards, USB drives): the glue asks
`Context.getExternalFilesDirs(null)` through JNI (NativeActivity has no
field for it), which lists the app's folder on every mounted volume and
makes each (an app may not make `Android/data/<package>` on a removable
card itself). Those other than the primary are searched after it for the
disc images and the HD packs; everything else
stays in the primary folder. Volumes are read once at start.

## Which game

From the Vita (its `main.rs`): every `.iso` in the app's folders (not
macOS's `._` files) is opened and its volume read off the disc
(`Iso::volume`); a game's first copy wins, a file named for its game
(`mutation.iso`) before any other name. One game: it is played. More: a
screen asks (`choose_game`, the buttons in volume order, the last one
picked, `game.txt`, chosen first); the test modes take the last one
unasked. The cross saves' screens come before it, as on the Vita.

A later volume's port data is made with Infection's disc
(`piney_build::use_disc(Volume::Inf, ...)`; the others found are
registered too), from the locations piney-gen saved for each disc
(`piney-gen/saved/`), so it takes under a second on the emulator. It also
reads some of Infection's tables (sound, the pause texts), which the Vita
builds in: on Android Infection's port data is made too, first, and its
disc registered with `piney_data::store::use_disc`. Each game's data folder
is named for the game, not the file (`piney/data/mutation-df718000`), so
renaming an image doesn't make it again.

A first start shows "Preparing the game" while the data is made.

## When the game can't start

`ui::fatal` (the Switch's): the cross saves' screen with the reason and
a Quit button, in place of a red screen, for no disc image (it names the
app's folders, on the device and SD cards, as a file manager or a
computer shows them: `Internal storage/...`, `SD card/...`), one that
isn't the game, the port data not made, or the game's thread stopped.
Quit is tapped, or A (B, Back) pressed.

## Cross saves

The Switch's (`docs/cross-saves.md`): piney-cloud keeps the card folder
(`card/`) in a secret gist; `cloud.rs` runs the link offer or the sync
after the port data and before the game, then uploads each save a few
seconds after the card's last write (`piney_desktop::card::WRITES`).
`ui.rs` draws its screens (the Switch's, 1280 x 720 over the darkened
splash, `present::show` fitting them to the screen) in the system's font
(`/system/fonts/Roboto-Regular.ttf`, by fontdue), and takes taps as well as
the pad (`present::poll_with(false)`: the on-screen controls' buttons
left out). The glue's `glue_open_url` (an `ACTION_VIEW` intent) and
`glue_copy_text` (the clipboard) let the device link itself. rustls /
ring / webpki-roots build for Android as they are; the manifest has
`INTERNET`. Its folder: `cloud/` in the app's folder.

From the Vita (2026-12-23): a conflict's screen is
`piney_cloud::conflict_text` (each copy's furthest slot from the game's
index, the time each was saved in the device's zone, `tm_gmtoff`); a
refused token relinks (`Cloud::relink`, the same account's gist and sync
state kept). While the game runs, a failed upload is tried every minute,
and a failure (once until one goes through) or a refused token pauses the
game: the draw thread reads the frame just drawn (`Renderer::read`, then
`present::screen_picture`, its middle 16:9), swaps it, and shows the
screen over it darkened (`Ui::over`), the sound held (`sound::hold`);
Each is Yes / No as on the Vita: Yes relinks, or tries the
upload again; No stops the warnings until the game restarts (the retries
go on). A file `cloudwarn` in the app's
folder (`offline` or `relink`) shows one 20 s in, to test (adb's files
need `chmod 666` for the app to read them).

## HD textures

As on the Switch (`hd.rs`, a PCSX2 pack's `.zip` / `.rar` in `hd/`, the
first app folder that has one, SD cards included). The packs are DXT5; few
phone GPUs take S3TC (`GL_EXT_texture_compression_s3tc`; Mali, Adreno and
PowerVR mostly not), so without it the loader's thread decodes each
replacement's levels to RGBA8 (`decode_dxt5`, checked against ffmpeg's
decoder on a pack texture: every byte within 1) and `take_hd_slice`
uploads them with `glTexImage2D`. Four times the bytes of DXT5 against
the same 1 GB budget (`HD_BUDGET`).

## The APK

`port/android/build.sh`: cargo for `aarch64-linux-android` (API 26, for
AAudio) with the NDK's clang as linker, `llvm-strip --strip-debug`, ffmpeg
for the splash (raw RGB 1280 x 720, an asset), icon and TV banner, then
`aapt2 compile` / `link` against the newest platform's `android.jar`, the
library zipped in uncompressed, `zipalign -P 16`, `apksigner` with
`port/android/debug.keystore` (made by keytool on first build, gitignored:
keep it to install updates over an installed copy). No Gradle.

Manifest: `android.app.NativeActivity`, `hasCode=false`, landscape
(`sensorLandscape`), full screen, `isGame`, gamepad and leanback features
optional (it lists on Android TV too), GLES 3 required, minSdk 26.
Large screens on Android 16+ may ignore the fixed orientation and
letterbox (the emulator's Pixel 10 Pro XL image did, until rotated).

## The port's added controls

From the Vita (piney-fieldui's `quick.rs`, piney-game's party call and
lock-on, piney-rules' `fortune_wire`): the runner only sets
`piney_game::LOCK_ON` (off with `nolockon`) and the rules at boot
(`main::port_rules`, Fortune Wire at hand on); the rest is the shared
game's. Shortcuts, switches and learned skills are kept in the volume's
save folder as `piney-settings.txt` (`card/piney-settings-<game>.txt`
until the first save, then moved in); cross saves carry the file with
the save but leave it out of the hash (piney-cloud `bundle::RIDING`).
The D-pad items at the bottom right, SELECT + face button assigning, and
learned skills (START in OPTION; START in Skills for best first) are all
shared code: nothing in android-step.
