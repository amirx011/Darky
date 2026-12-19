#!/usr/bin/env bash
# Build, package and sign the Android APK without Gradle.
#
# Usage: scripts/build-android.sh [--release] [--target TRIPLE]... [--out FILE]
#
# Requires the Android SDK (platform-tools, build-tools, one platform jar and
# an NDK) plus the Rust Android target for each ABI. The NDK's clang wrappers
# are used directly as the cross linkers and C compilers. The bundled Debian
# rootfs and proot runtime are built/verified by scripts/android-rootfs.py and
# cached under $DARKY_ANDROID_CACHE (default ~/.cache/darky/android).
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
VERSION="$(tr -d '[:space:]' < "$ROOT/VERSION")"
IFS=. read -r V_MAJOR V_MINOR V_PATCH <<< "$VERSION"
VERSION_CODE=$((10#$V_MAJOR * 10000 + 10#$V_MINOR * 100 + 10#$V_PATCH))

SDK="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-$HOME/Android/Sdk}}"
if [ ! -d "$SDK" ]; then
    echo "build-android: Android SDK not found at $SDK (set ANDROID_HOME)" >&2
    exit 1
fi

# Prefer the newest NDK, build-tools and platform installed in the SDK.
find_latest() {
    local dir="$1" pattern="$2"
    [ -d "$dir" ] || return 1
    find "$dir" -mindepth 1 -maxdepth 1 -type d -name "$pattern" 2>/dev/null |
        sort -V | tail -n 1
}

NDK="${ANDROID_NDK_HOME:-}"
if [ -z "$NDK" ]; then
    NDK="$(find_latest "$SDK/ndk" '*' || true)"
fi
BUILD_TOOLS="${ANDROID_BUILD_TOOLS:-}"
if [ -z "$BUILD_TOOLS" ]; then
    BUILD_TOOLS="$(find_latest "$SDK/build-tools" '*' || true)"
fi
PLATFORM_JAR="${ANDROID_PLATFORM_JAR:-}"
if [ -z "$PLATFORM_JAR" ]; then
    PLATFORM_DIR="$(find_latest "$SDK/platforms" 'android-*' || true)"
    PLATFORM_JAR="$PLATFORM_DIR/android.jar"
fi
for required in "$NDK" "$BUILD_TOOLS/aapt2" "$BUILD_TOOLS/zipalign" \
    "$BUILD_TOOLS/apksigner" "$PLATFORM_JAR"; do
    if [ ! -e "$required" ]; then
        echo "build-android: missing required tool or file: $required" >&2
        exit 1
    fi
done

TOOLCHAIN="$NDK/toolchains/llvm/prebuilt/linux-x86_64/bin"
[ -d "$TOOLCHAIN" ] || TOOLCHAIN="$NDK/toolchains/llvm/prebuilt/darwin-x86_64/bin"
if [ ! -d "$TOOLCHAIN" ]; then
    echo "build-android: NDK clang toolchain not found under $NDK" >&2
    exit 1
fi

MIN_SDK=26
# targetSdk 28 keeps legacy external storage and W^X compatible with the
# manifest permissions declared in packaging/android/AndroidManifest.xml.
TARGET_SDK=28
RELEASE=0
OUT=""
TARGETS=()

while [ $# -gt 0 ]; do
    case "$1" in
        --release) RELEASE=1 ;;
        --target)
            [ $# -ge 2 ] || { echo "build-android: --target needs a triple" >&2; exit 2; }
            TARGETS+=("$2")
            shift
            ;;
        --out)
            [ $# -ge 2 ] || { echo "build-android: --out needs a path" >&2; exit 2; }
            OUT="$2"
            shift
            ;;
        -h|--help)
            sed -n '2,8p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'
            exit 0
            ;;
        *)
            echo "build-android: unknown argument: $1" >&2
            exit 2
            ;;
    esac
    shift
done

# Default to 64-bit ARM phones; pass --target x86_64-linux-android for the
# emulator, or repeat --target to pack several ABIs into one APK.
if [ ${#TARGETS[@]} -eq 0 ]; then
    TARGETS=("aarch64-linux-android")
fi

abi_for() {
    case "$1" in
        aarch64-linux-android) echo "arm64-v8a" ;;
        x86_64-linux-android) echo "x86_64" ;;
        armv7-linux-androideabi|i686-linux-android)
            echo "build-android: $1 is not supported: the bundled Debian guest runtime only covers aarch64 and x86_64" >&2
            exit 2
            ;;
        *) echo "build-android: unsupported target: $1" >&2; exit 2 ;;
    esac
}

guest_abi_for() {
    case "$1" in
        arm64-v8a) echo "aarch64" ;;
        x86_64) echo "x86_64" ;;
        *) echo "build-android: unsupported ABI for guest assets: $1" >&2; exit 2 ;;
    esac
}

clang_prefix_for() {
    case "$1" in
        aarch64-linux-android) echo "aarch64-linux-android" ;;
        armv7-linux-androideabi) echo "armv7a-linux-androideabi" ;;
        x86_64-linux-android) echo "x86_64-linux-android" ;;
        i686-linux-android) echo "i686-linux-android" ;;
    esac
}

env_key_for() {
    echo "$1" | tr '[:lower:]-' '[:upper:]_'
}

if [ -z "${CARGO:-}" ]; then
    # Prefer the rustup shim: distro cargo often has no Android std targets.
    if [ -x "$HOME/.cargo/bin/cargo" ]; then
        CARGO="$HOME/.cargo/bin/cargo"
    elif command -v cargo >/dev/null 2>&1; then
        CARGO="cargo"
    else
        echo "build-android: cargo not found" >&2
        exit 1
    fi
fi
if [ "$RELEASE" -eq 1 ]; then
    PROFILE_FLAGS=(--release)
    PROFILE_DIR="release"
else
    PROFILE_FLAGS=()
    PROFILE_DIR="debug"
fi

STAGE="$ROOT/target/android/stage"
rm -rf "$STAGE"
mkdir -p "$STAGE"

libs=()
for target in "${TARGETS[@]}"; do
    abi="$(abi_for "$target")"
    prefix="$(clang_prefix_for "$target")"
    key="$(env_key_for "$target")"
    linker="$TOOLCHAIN/${prefix}${MIN_SDK}-clang"
    cc="$TOOLCHAIN/${prefix}${MIN_SDK}-clang"
    if [ ! -x "$linker" ] || [ ! -x "$cc" ]; then
        echo "build-android: NDK compiler not found: $linker" >&2
        exit 1
    fi
    ar="$TOOLCHAIN/llvm-ar"
    export "CARGO_TARGET_${key}_LINKER=$linker"
    export "CC_${target//-/_}=$cc"
    export "CXX_${target//-/_}=$TOOLCHAIN/${prefix}${MIN_SDK}-clang++"
    export "AR_${target//-/_}=$ar"
    echo "==> Building Darky for $target ($abi)"
    "$CARGO" build -p darky --lib --locked "${PROFILE_FLAGS[@]}" --target "$target"
    so="$ROOT/target/$target/$PROFILE_DIR/libdarky_app.so"
    if [ ! -s "$so" ]; then
        echo "build-android: missing built library: $so" >&2
        exit 1
    fi
    mkdir -p "$STAGE/lib/$abi"
    cp "$so" "$STAGE/lib/$abi/libdarky_app.so"
    libs+=("$abi")
done

echo "==> Staging Debian guest assets"
ANDROID_STAGE="$STAGE/android-assets"
GUEST_ABI_ARGS=()
for abi in "${libs[@]}"; do
    GUEST_ABI_ARGS+=(--abi "$(guest_abi_for "$abi")")
done
python3 "$ROOT/scripts/android-rootfs.py" "${GUEST_ABI_ARGS[@]}" --out "$ANDROID_STAGE"

echo "==> Packaging APK"
"$BUILD_TOOLS/aapt2" compile --dir "$ROOT/packaging/android/res" \
    -o "$STAGE/res.zip"
"$BUILD_TOOLS/aapt2" link \
    -o "$STAGE/base.apk" \
    -I "$PLATFORM_JAR" \
    --manifest "$ROOT/packaging/android/AndroidManifest.xml" \
    -R "$STAGE/res.zip" \
    --min-sdk-version "$MIN_SDK" \
    --target-sdk-version "$TARGET_SDK" \
    --version-code "$VERSION_CODE" \
    --version-name "$VERSION" \
    --auto-add-overlay

# Add the native libraries uncompressed so extractNativeLibs=false works and
# zipalign can page-align them, and add the bundled Debian guest assets (which
# are already compressed archives or trivial marker files) without
# recompression.
python3 - "$STAGE/base.apk" "$STAGE" "${TARGETS[@]}" <<'PY'
import pathlib
import sys
import zipfile

apk = pathlib.Path(sys.argv[1])
stage = pathlib.Path(sys.argv[2])
abis = {
    "aarch64-linux-android": "arm64-v8a",
    "x86_64-linux-android": "x86_64",
}
guest_abis = {
    "aarch64-linux-android": "aarch64",
    "x86_64-linux-android": "x86_64",
}
with zipfile.ZipFile(apk, "a") as zf:
    for target in sys.argv[3:]:
        abi = abis[target]
        guest_abi = guest_abis[target]
        data = (stage / "lib" / abi / "libdarky_app.so").read_bytes()
        zf.writestr(f"lib/{abi}/libdarky_app.so", data, compress_type=zipfile.ZIP_STORED)
        for name in ("rootfs.zip", "runtime.zip", "version"):
            asset = stage / "android-assets" / guest_abi / name
            if not asset.is_file():
                raise SystemExit(f"missing Android guest asset: {asset}")
            zf.writestr(
                f"assets/android/{guest_abi}/{name}",
                asset.read_bytes(),
                compress_type=zipfile.ZIP_STORED,
            )
PY
"$BUILD_TOOLS/zipalign" -f -p 4 "$STAGE/base.apk" "$STAGE/aligned.apk"

# Signing: debug keystore by default. Release signing reads the keystore and
# passwords from DARKY_ANDROID_KEYSTORE / _KEY_ALIAS / _KEYSTORE_PASS / _KEY_PASS.
if [ "$RELEASE" -eq 1 ] && [ -n "${DARKY_ANDROID_KEYSTORE:-}" ]; then
    : "${DARKY_ANDROID_KEY_ALIAS:?set DARKY_ANDROID_KEY_ALIAS for release signing}"
    : "${DARKY_ANDROID_KEYSTORE_PASS:?set DARKY_ANDROID_KEYSTORE_PASS for release signing}"
    KEY_PASS="${DARKY_ANDROID_KEY_PASS:-$DARKY_ANDROID_KEYSTORE_PASS}"
    "$BUILD_TOOLS/apksigner" sign \
        --ks "$DARKY_ANDROID_KEYSTORE" \
        --ks-key-alias "$DARKY_ANDROID_KEY_ALIAS" \
        --ks-pass "pass:$DARKY_ANDROID_KEYSTORE_PASS" \
        --key-pass "pass:$KEY_PASS" \
        --out "$STAGE/signed.apk" \
        "$STAGE/aligned.apk"
else
    KEYSTORE="${ANDROID_DEBUG_KEYSTORE:-$HOME/.android/debug.keystore}"
    if [ ! -f "$KEYSTORE" ]; then
        mkdir -p "$(dirname "$KEYSTORE")"
        keytool -genkeypair -keystore "$KEYSTORE" -storepass android \
            -alias androiddebugkey -keypass android \
            -dname "CN=Android Debug,O=Android,C=US" \
            -keyalg RSA -keysize 2048 -validity 10000 >/dev/null 2>&1
    fi
    "$BUILD_TOOLS/apksigner" sign \
        --ks "$KEYSTORE" \
        --ks-key-alias androiddebugkey \
        --ks-pass pass:android \
        --key-pass pass:android \
        --out "$STAGE/signed.apk" \
        "$STAGE/aligned.apk"
fi
"$BUILD_TOOLS/apksigner" verify "$STAGE/signed.apk"

if [ -z "$OUT" ]; then
    label="$(IFS=-; echo "${libs[*]}")"
    OUT="$ROOT/packaging/out/darky-android-${VERSION}-${label}.apk"
fi
mkdir -p "$(dirname "$OUT")"
cp "$STAGE/signed.apk" "$OUT"
echo "==> APK: $OUT ($(du -h "$OUT" | cut -f1))"
