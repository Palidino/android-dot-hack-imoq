# .hack//Infection for Android

A native Android port of **.hack//Infection** (PS2, 2002), played from your
own copy of the game with a gamepad or on-screen touch controls, built as an
**APK** for arm64
phones, tablets and Android TV boxes.

There is no emulation here. The game runs on
[piney apples](https://github.com/Toyz/piney_apples), a Rust rewrite of the
.hack games' engine that plays the original disc. This is the Switch port
(itself the [Vita port](https://github.com/Palidino/dot_hack_imoq)) moved
to Android: the same engine and drawing code, with OpenGL ES 3, AAudio and
NativeActivity around it. No game data ships with it: the game is read from
your disc image at run time.

## Status

Early. On the Android emulator (arm64, Android 17): the logos, movies, the
title, New Game into the opening, and Mac Anu with models, shadows and the
HUD, with sound, at the game's own frame rate. Not yet tried on a phone or
with a real controller (the emulator's gamepad key events work).

- Widescreen in The World, cutscenes, the title and menus, up to 16:9
  (wider phones get black bars at the sides)
- HD textures from a PCSX2 texture pack (`.rar` / `.zip` in `hd/` in the
  app's folder, on the device or an SD card)
- On-screen touch controls, hidden while a gamepad is in use

If the disc image is missing or isn't the game, it says so on screen and
names the folder it goes in. If something else goes wrong, `log.txt` in
the app's folder (and `adb logcat -s android-step`) says how far it got.

## What you need

- An arm64 Android 8.0+ device with OpenGL ES 3.0 (a USB or Bluetooth
  gamepad recommended; touch controls work without one)
- A disc image (`.iso`) of the North American **.hack//Infection**
  (SLUS-20267), dumped from a disc you own (about 2.6 GB)
- About 2.7 GB free (or the disc on an SD card and ~100 MB on the device)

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

   This writes `port/android/build/dothack-infection.apk`. The first build
   makes a signing key, `port/android/debug.keystore`; keep it to install
   newer builds over the old one.

## Installing

1. Install the APK: `adb install -r port/android/build/dothack-infection.apk`
   (or `sh port/android/build.sh install`), or copy it to the device and
   open it.
2. Start the app once (it makes its folder), then copy your disc image
   into it:

   ```sh
   adb push infection.iso /sdcard/Android/data/net.pineyapples.dothack/files/infection.iso
   ```

   Over USB the folder is `Android/data/net.pineyapples.dothack/files/` on
   the device's storage. The image must be named `infection.iso` (any
   case); the game says so if it finds another name there.

   **On an SD card** (or a USB drive): start the app once with the card in,
   which makes the app's folder on it, then copy the disc to
   `Android/data/net.pineyapples.dothack/files/` on the card (with the
   card in a computer's reader, over USB, or `adb push` to
   `/storage/XXXX-XXXX/Android/data/net.pineyapples.dothack/files/`). The
   disc anywhere else on the card is not found: Android lets the app read
   only its own folder there. An HD pack (`hd/`) can go there too. Saves,
   the log and the game's data from the disc stay on the device's storage.
3. Connect your controller and start **.hack//Infection**.

The first start makes the data it needs from your disc image (in `piney/`
in the same folder). Saves go in `card/` there. Uninstalling the app
deletes that folder, saves included: copy `card/` out first.

## Cross saves (optional)

Your memory card can be kept in a secret gist on your own GitHub account,
so a game saved on Android goes on on the Vita or Switch ports (or PC) and
back. At the first start the game offers to link: tap **Link GitHub**,
then **Open GitHub**, which opens `github.com/login/device` in the browser
with the code copied, ready to paste (or type the code shown on a phone or
PC). From then on each start syncs before the game begins, and each save is
uploaded a few seconds after it's made. When both sides changed since the
last sync, you choose which to keep (the other stays in a backup or the
gist's history). Hold **Select** (or Back), or touch the screen, as the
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
corners, Select and Start at the top. The sticks float: put a thumb down
anywhere on a half of the screen that isn't a button and that side's stick
centres there, following the thumb until it lifts. A finger between two
face buttons presses both. The controls hide as
soon as a gamepad is used and come back at the next touch. To never show
them, put an empty file named `notouch` in the app's folder.
