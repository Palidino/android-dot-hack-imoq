#!/bin/sh
# Build .hack//IMOQ (Infection, Mutation, Outbreak, Quarantine) for
# Android: android-step (piney_apples's crates/android-step, the game's
# Session drawn with OpenGL ES 3) as port/android/build/dothack-imoq.apk,
# for arm64 phones, tablets and TV boxes. The package stays
# net.pineyapples.dothack, so it installs over the Infection build with
# its saves and data.
#
#   sh port/android/build.sh            # build the APK
#   sh port/android/build.sh install    # ... and install it with adb
#
# The APK holds nothing of the games': copy your disc images (any .iso
# names) into the app's folder (see README.md); a game's first start makes
# its port data.
#
# Needs: Rust (stable) with the aarch64-linux-android target
# (`rustup target add aarch64-linux-android`), the Android SDK with an NDK,
# build-tools and a platform (ANDROID_HOME, default ~/Library/Android/sdk),
# a JDK (keytool, for the signing key), and ffmpeg.
set -eu

here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
root=$(CDPATH= cd -- "$here/../.." && pwd)
src="$root/piney_apples"
out="$here/build"
target=aarch64-linux-android
api=26

: "${ANDROID_HOME:=$HOME/Library/Android/sdk}"
if [ ! -d "$ANDROID_HOME/ndk" ] && [ -d "$HOME/Library/Android/sdk/ndk" ]; then
    ANDROID_HOME="$HOME/Library/Android/sdk"
fi
# The newest NDK, build-tools and platform installed, unless named.
newest() { ls "$1" 2>/dev/null | sort -V | tail -1; }
: "${ANDROID_NDK_HOME:=$ANDROID_HOME/ndk/$(newest "$ANDROID_HOME/ndk")}"
: "${BUILD_TOOLS:=$ANDROID_HOME/build-tools/$(newest "$ANDROID_HOME/build-tools")}"
: "${PLATFORM:=$ANDROID_HOME/platforms/$(newest "$ANDROID_HOME/platforms")}"
host=$(ls "$ANDROID_NDK_HOME/toolchains/llvm/prebuilt" | head -1)
tc="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/$host/bin"

for need in "$tc/$target$api-clang" "$BUILD_TOOLS/aapt2" "$BUILD_TOOLS/zipalign" "$BUILD_TOOLS/apksigner" "$PLATFORM/android.jar"; do
    if [ ! -e "$need" ]; then
        echo "missing: $need (install the NDK, build-tools and a platform with sdkmanager)" >&2
        exit 1
    fi
done

# The glue's C (cc crate) and the link: the NDK's clang for API $api.
CC_aarch64_linux_android="$tc/$target$api-clang"
AR_aarch64_linux_android="$tc/llvm-ar"
CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$tc/$target$api-clang"
export CC_aarch64_linux_android AR_aarch64_linux_android CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER

echo "== android-step for $target"
(cd "$src" && cargo build --release --target "$target" -p android-step)

rm -rf "$out/apk" "$out/res" "$out/assets"
mkdir -p "$out/apk/lib/arm64-v8a" "$out/assets" "$out/res/mipmap-xxxhdpi" "$out/res/drawable-xhdpi"
"$tc/llvm-strip" --strip-debug -o "$out/apk/lib/arm64-v8a/libdothack.so" "$src/target/$target/release/libdothack.so"

# The splash shown from start until the game's first frame (raw RGB,
# 1280 x 720), the launcher's icon and the TV launcher's banner.
ffmpeg -v error -y -i "$here/art/pic0.webp" -vf scale=1280:720:flags=lanczos -f rawvideo -pix_fmt rgb24 "$out/assets/splash.rgb"
# The on-screen controls' art in one atlas (raw RGBA, 10 x 2 tiles of
# 128 x 128, in the files' order: art/touch/README.md, src/touch.rs).
ffmpeg -v error -y -pattern_type glob -i "$here/art/touch/*.png" -vf "format=rgba,tile=10x2" -frames:v 1 \
    -f rawvideo -pix_fmt rgba "$out/assets/touch.rgba"
# The theme (res/: the window over a camera cutout too).
cp -R "$here/res/." "$out/res/"
ffmpeg -v error -y -i "$here/art/icon0.png" -vf scale=192:192:flags=lanczos "$out/res/mipmap-xxxhdpi/ic_launcher.png"
ffmpeg -v error -y -i "$here/art/pic0.webp" -vf "scale=320:180:force_original_aspect_ratio=increase:flags=lanczos,crop=320:180" "$out/res/drawable-xhdpi/banner.png"

echo "== APK"
"$BUILD_TOOLS/aapt2" compile --dir "$out/res" -o "$out/res.zip"
"$BUILD_TOOLS/aapt2" link -o "$out/unsigned.apk" -I "$PLATFORM/android.jar" \
    --manifest "$here/AndroidManifest.xml" -A "$out/assets" "$out/res.zip"
# The library added uncompressed beside the rest; the splash too (aapt2
# left it compressed: it is read once).
(cd "$out/apk" && zip -q -0 -r "$out/unsigned.apk" lib)
"$BUILD_TOOLS/zipalign" -f -P 16 4 "$out/unsigned.apk" "$out/aligned.apk"

# A signing key of this checkout's, made once (an APK must be signed to
# install; Android only updates an app with the key it was installed with).
key="$here/debug.keystore"
if [ ! -f "$key" ]; then
    keytool -genkeypair -keystore "$key" -storepass android -keypass android \
        -alias dothack -keyalg RSA -keysize 2048 -validity 10000 \
        -dname "CN=dothack-android" >/dev/null 2>&1
fi
"$BUILD_TOOLS/apksigner" sign --ks "$key" --ks-pass pass:android --ks-key-alias dothack \
    --out "$out/dothack-imoq.apk" "$out/aligned.apk"
rm -f "$out/unsigned.apk" "$out/aligned.apk" "$out/dothack-imoq.apk.idsig"

ls -l "$out/dothack-imoq.apk"
if [ "${1:-}" = install ]; then
    adb install -r "$out/dothack-imoq.apk"
fi
echo "Then copy your disc images (Infection's is needed) to the app's folder:"
echo "  adb push infection.iso /sdcard/Android/data/net.pineyapples.dothack/files/"
