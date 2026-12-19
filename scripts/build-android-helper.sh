#!/usr/bin/env bash
# Cross-compile the static Darky Android guest helper with the NDK's
# static bionic libc. The helper is installed as /usr/local/bin/darky in
# the bundled Debian rootfs by scripts/android-rootfs.py.
#
# Usage: scripts/build-android-helper.sh [--abi ABI]... [--out DIR]
#          [--cache DIR] [--ndk DIR]
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
SOURCE="$ROOT/packaging/android-helper/darky.c"
CACHE="${DARKY_ANDROID_CACHE:-$HOME/.cache/darky/android}"
OUT="$ROOT/target/android/helper"
NDK="${ANDROID_NDK_HOME:-}"
MIN_SDK=26
ABIS=()

usage() {
    sed -n '2,7p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'
}

while [ $# -gt 0 ]; do
    case "$1" in
        --abi)
            [ $# -ge 2 ] || { echo "build-android-helper: --abi needs a value" >&2; exit 2; }
            ABIS+=("$2")
            shift
            ;;
        --out)
            [ $# -ge 2 ] || { echo "build-android-helper: --out needs a path" >&2; exit 2; }
            OUT="$2"
            shift
            ;;
        --cache)
            [ $# -ge 2 ] || { echo "build-android-helper: --cache needs a path" >&2; exit 2; }
            CACHE="$2"
            shift
            ;;
        --ndk)
            [ $# -ge 2 ] || { echo "build-android-helper: --ndk needs a path" >&2; exit 2; }
            NDK="$2"
            shift
            ;;
        -h|--help) usage; exit 0 ;;
        *)
            echo "build-android-helper: unknown argument: $1" >&2
            exit 2
            ;;
    esac
    shift
done

if [ ${#ABIS[@]} -eq 0 ] || [[ " ${ABIS[*]} " == *" all "* ]]; then
    ABIS=("aarch64" "x86_64")
fi

if [ ! -f "$SOURCE" ]; then
    echo "build-android-helper: helper source not found: $SOURCE" >&2
    exit 1
fi

SDK="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-$HOME/Android/Sdk}}"
find_latest() {
    local dir="$1" pattern="$2"
    [ -d "$dir" ] || return 1
    find "$dir" -mindepth 1 -maxdepth 1 -type d -name "$pattern" 2>/dev/null |
        sort -V | tail -n 1
}
if [ -z "$NDK" ]; then
    NDK="$(find_latest "$SDK/ndk" '*' || true)"
fi
if [ -z "$NDK" ] || [ ! -d "$NDK" ]; then
    echo "build-android-helper: Android NDK not found (set ANDROID_NDK_HOME or --ndk)" >&2
    exit 1
fi
TOOLCHAIN="$NDK/toolchains/llvm/prebuilt/linux-x86_64/bin"
[ -d "$TOOLCHAIN" ] || TOOLCHAIN="$NDK/toolchains/llvm/prebuilt/darwin-x86_64/bin"
if [ ! -d "$TOOLCHAIN" ]; then
    echo "build-android-helper: NDK toolchain not found under $NDK" >&2
    exit 1
fi

CACHE="$(mkdir -p "$CACHE" && cd "$CACHE" && pwd)"
OUT="$(mkdir -p "$OUT" && cd "$OUT" && pwd)"
export SOURCE_DATE_EPOCH="${SOURCE_DATE_EPOCH:-1797465600}"

for abi in "${ABIS[@]}"; do
    case "$abi" in
        aarch64) clang_prefix="aarch64-linux-android" ;;
        x86_64) clang_prefix="x86_64-linux-android" ;;
        *)
            echo "build-android-helper: unsupported ABI: $abi" >&2
            exit 2
            ;;
    esac
    cc="$TOOLCHAIN/${clang_prefix}${MIN_SDK}-clang"
    strip="$TOOLCHAIN/llvm-strip"
    readelf="$TOOLCHAIN/llvm-readelf"
    for tool in "$cc" "$strip" "$readelf"; do
        if [ ! -x "$tool" ]; then
            echo "build-android-helper: missing NDK tool: $tool" >&2
            exit 1
        fi
    done

    work="$OUT/.work-helper-$abi"
    dest_dir="$OUT/$abi"
    rm -rf "$work"
    mkdir -p "$work" "$dest_dir"
    echo "==> [$abi] compiling static Darky guest helper"
    "$cc" -static -O2 -Wall -Wextra -Werror -o "$work/darky" "$SOURCE"
    if "$readelf" -l "$work/darky" | grep -q 'INTERP'; then
        echo "build-android-helper: helper for $abi is not statically linked" >&2
        exit 1
    fi
    "$strip" --strip-all "$work/darky"
    chmod 0755 "$work/darky"
    tmp="$dest_dir/darky.tmp"
    cp "$work/darky" "$tmp"
    mv "$tmp" "$dest_dir/darky"
    rm -rf "$work"
done
