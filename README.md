# .hack//IMOQ for Android

A native Android port of the four .hack games (PS2, 2002-2003):
**.hack//Infection**, **Mutation**, **Outbreak** and **Quarantine**, played
from your own copies of the games with a gamepad or on-screen touch
controls, built as an **APK** for arm64 phones, tablets and Android TV
boxes. Infection is the furthest along; the other three are in early
testing.

There is no emulation here. The game runs on
[piney apples](https://github.com/Toyz/piney_apples), a Rust rewrite of the
.hack games' engine that plays the original discs. This is the Switch port
(itself the [Vita port](https://github.com/Palidino/dot_hack_imoq)) moved
to Android: the same engine and drawing code, with OpenGL ES 3, AAudio and
NativeActivity around it. No game data ships with it: the game is read from
your disc images at run time.

## Status

Early. Infection on the Android emulator (arm64, Android 17) and a Lenovo
tablet (Android 14, Mali-G77, with a controller): the logos, movies, the
title, New Game into the opening, and Mac Anu with models, shadows and the
HUD, with sound, at the game's own frame rate. Mutation on the emulator:
its movie and title. Not yet tried on a phone.

- Widescreen in The World, cutscenes, the title and menus, across the
  whole screen however wide (an empty file named `16x9` in the app's
  folder keeps it to 16:9, as on the Switch and Vita)
- HD textures from a PCSX2 texture pack (`.rar` / `.zip` in `hd/` in the
  app's folder, on the device or an SD card, for Infection; `hd-mutation/`,
  `hd-outbreak/` and `hd-quarantine/` for the others)
- On-screen touch controls, hidden while a gamepad is in use

With more than one game's disc image in the app's folder, it asks which to
play (the last one picked first). If no disc image is found, or one isn't
the game, it says so on screen and names the folder they go in. If something else goes wrong, `log.txt` in
the app's folder (and `adb logcat -s android-step`) says how far it got.

## What you need

- An arm64 Android 8.0+ device with OpenGL ES 3.0 (a USB or Bluetooth
  gamepad recommended; touch controls work without one)
- A disc image (`.iso`) of the North American **.hack//Infection**
  (SLUS-20267), dumped from a disc you own (about 2.6 GB)
- Optionally, the later parts, in early testing: **.hack//Mutation**
  (SLUS-20562, about 3.7 GB), **.hack//Outbreak** (SLUS-20563, 3.8 GB) and
  **.hack//Quarantine** (SLUS-20564, 4.5 GB). Each needs Infection's disc
  image beside it.
- Room for the images you copy (or the discs on an SD card and ~100 MB on
  the device)

## Building

On macOS (Linux should work the same):

1. Rust with the Android target: `rustup target add aarch64-linux-android`.
2. The Android SDK with an NDK, build-tools and a platform (Android
   Studio's SDK Manager, or `sdkmanager "ndk;26.1.10909125"
   "build-tools;36.1.0" "platforms;android-34"`), at `ANDROID_HOME`
   (default `~/Library/Android/sdk`).
3. A JDK (for `keytool`) and `ffmpeg`.
4. Build:

   ```sh
   sh port/android/build.sh
   ```

   This writes `port/android/build/dothack-imoq.apk`. The first build
   makes a signing key, `port/android/debug.keystore`; keep it to install
   newer builds over the old one.

## Installing

1. Install the APK: `adb install -r port/android/build/dothack-imoq.apk`
   (or `sh port/android/build.sh install`), or copy it to the device and
   open it.
   It installs over an earlier `.hack//Infection` build, keeping its saves
   and data.
2. Start the app once (it makes its folder), then copy your disc images
   into it:

   ```sh
   adb push infection.iso /sdcard/Android/data/net.pineyapples.dothack/files/
   ```

   Over USB the folder is `Android/data/net.pineyapples.dothack/files/` on
   the device's storage. Any names ending in `.iso` do: each image is told
   apart by what is on it (`Dot Hack Part 2 - Mutation (USA).iso` works as
   well as `mutation.iso`).

   **On an SD card** (or a USB drive): start the app once with the card in,
   which makes the app's folder on it, then copy the disc to
   `Android/data/net.pineyapples.dothack/files/` on the card (with the
   card in a computer's reader, over USB, or `adb push` to
   `/storage/XXXX-XXXX/Android/data/net.pineyapples.dothack/files/`). The
   discs anywhere else on the card are not found: Android lets the app read
   only its own folder there. An HD pack can go there too. Saves,
   the log and the game's data from the disc stay on the device's storage.
3. Connect your controller and start **.hack//IMOQ**.

A game's first start makes the data it needs from its disc image (in
`piney/` in the same folder; a few seconds). Saves go in `card/` there. Uninstalling the app
deletes that folder, saves included: copy `card/` out first.

## Cross saves (optional)

Your memory card can be kept in a secret gist on your own GitHub account,
so a game saved on Android goes on on the Vita or Switch ports (or PC) and
back. At the first start the game offers to link: tap **Link GitHub**,
then **Open GitHub**, which opens `github.com/login/device` in the browser
with the code copied, ready to paste (or type the code shown on a phone or
PC). From then on each start syncs before the game begins, and each save is
uploaded a few seconds after it's made. When both sides changed since the
last sync, you choose which to keep, shown each copy's furthest save (name,
level, play time) and which has played longer; the other stays in a backup
or the gist's history. If a save can't be uploaded (offline), the game
pauses once to say so and keeps trying every minute; if GitHub stops
taking the link (expired or revoked), it pauses to offer **Relink now**,
which finds your gist again without asking about anything else. Hold **Select** (or Back), or touch the screen, as the
game starts to get the menu back (sync, unlink, play without syncing). The
link only has GitHub's `gist` scope. Details: `docs/cross-saves.md`.

## Controls

By position, as on a PS2 pad: the bottom face button is Cross, right
Circle, left Square, top Triangle; bumpers L1 / R1, triggers L2 / R2, stick
clicks L3 / R3, Start and Select (or Back / View). **L1 + R1 + Select +
Start** quits.

Without a gamepad, a PS2 pad is drawn over the picture, the two sides
mirrored: the D-pad bottom left and the face buttons bottom right, each
stick beside them towards the middle, L1 / L2 and R1 / R2 in the top
corners with L3 / R3 (the stick clicks) beside them, Select and Start
at the top's middle. The sticks float: put a thumb down
anywhere on a half of the screen that isn't a button and that side's stick
centres there, following the thumb until it lifts. A finger between two
face buttons presses both; a thumb in the gap among them presses nothing
and doesn't take the right stick. Untouched controls are faint (the sticks
fainter still). The controls hide as
soon as a gamepad is used and come back at the next touch. To never show
them, put an empty file named `notouch` in the app's folder.

### Added controls

The port adds a few controls the PS2 games don't have. Each one only
takes over a button once you set it up or switch it on; until then the
game plays as it always did. (R3, which the games never used, is the
exception: it is the lock-on from the start.)

- **Lock-on (R3):** holds the enemy you have targeted, so attacks go to
  it even with others close by. The target cursor turns green while
  locked. Press again to let go; it lets go too when the enemy moves out
  of reach. To turn the lock-on off, put an empty file named `nolockon`
  in the app's folder.
- **Items on the D-pad:** in the Items menu, hold **Select** and press a
  direction to put the highlighted item there (healing drinks, antidotes,
  scrolls; press it again to take it off). The face buttons work for this
  too, each standing for the direction in its place: triangle up, circle
  right, cross down, square left. In a field or dungeon, that
  direction then opens the menu to pick who to use it on, and the items
  you have set are listed in the screen's bottom right, each with its
  direction and how many you carry. With any item set, the D-pad no
  longer walks; the left stick still does.
- **Kite's skills on L1 + a face button:** in the Skills menu, hold
  **Select** and press triangle, circle, cross or square to put the
  highlighted skill there. In a field or dungeon, hold **L1** and press
  that button to use it. With any skill set, L1 no longer turns the
  camera; the right stick still does.
- **Party orders on L1 + the D-pad:** Up "First Aid!", Right "Attack!",
  Down "Skills!", Left "Magic!", given to the whole party at once. Switch
  them on with **Select** on the Skill Usage page of the CHAT menu
  (square in the field).
- **While L1 is held**, the orders are listed at the screen's left edge
  and your skill shortcuts at its right, above the items, each with its
  button. The items are greyed out while the D-pad gives orders.
- **Sprint (R1):** switch it on with **Select** in the Option menu
  (Start). Then hold **R1** out of battle, in towns too, to run 1.5 times
  as fast. Out of battle, R1 then no longer turns the camera; in battle
  it works as before.

L3 does nothing yet; it is there for controls to come.

### Learned skills

Like the arts in .hack//G.U., Kite can keep the skills his equipment
teaches instead of having to wear the piece. Every weapon and piece of
armour he carries or wears, and could equip, adds its skills to a list
he keeps for good. That covers pickups, chests, shops and trades, not
just equipping. The list keeps growing whether the option is on or
off. Switch it on with **Start** in the Option menu: the Skills menu then
holds every skill learned so far, each on its own page (Repth under
Recovery and so on), as well as what his equipment gives now. Pages
longer than the window scroll. They are sorted by element, then
single target before area, then level and SP, with each element's
summons last. **Start** in the Skills menu puts the best of each
element's single-target and area skills (the highest level) at the top
of the page, then each element's best summon, then the rest. Off, the
Skills menu is the game's. Only Kite learns this way; the party keeps
the game's rules. A new game of the next volume starts with the
previous volume's learned skills.

The shortcuts, switches and learned skills are kept per game, in that
game's save folder (`piney-settings.txt`). With cross saves they travel
with your saves: a change to them goes up with your next save, and comes
down on another device with that save.

### Other changes

- **Fortune Wire at hand:** opening a trapped chest with a Fortune Wire in
  your bag uses the wire first, so the trap never goes off. Without a
  wire, the chest opens as it always did. (From piney apples, where it is
  an option; here it is always on.)
- **A bigger bag:** Kite carries up to 90 items instead of 40, as in the
  .hack//G.U. remaster (party members keep 40). Items past the 40th are
  saved in the file beside the save slot (`dhdataNN.rules`), so the slot
  itself stays as the game writes it. They carry over to the next
  volume, and cross saves carry them with the save. If that file is
  lost, items 41-90 are lost with it.
