#!/usr/bin/env bash
# Cross-compile Darky's Android host runtime: proot, talloc and the shared
# memory shim. Sources are pinned by URL and SHA-256 and verified on every
# build. The resulting tree is packaged into runtime.zip by
# scripts/android-rootfs.py.
#
# Usage: scripts/build-android-runtime.sh [--abi ABI]... [--out DIR]
#          [--cache DIR] [--ndk DIR] [--offline]
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

PROOT_VERSION="5.4.0"
PROOT_URL="https://github.com/proot-me/proot/archive/refs/tags/v${PROOT_VERSION}.tar.gz"
PROOT_SHA256="29248aac2a7ce10c3bd5ee5602742ec33b2532310ff9cf73b79f3c133e5a5f68"

TALLOC_VERSION="2.4.3"
TALLOC_URL="https://download.samba.org/pub/talloc/talloc-${TALLOC_VERSION}.tar.gz"
TALLOC_SHA256="dc46c40b9f46bb34dd97fe41f548b0e8b247b77a918576733c528e83abd854dd"

SHMEM_VERSION="0.5"
SHMEM_LICENSE="BSD-3-Clause"
SHMEM_DIR="$ROOT/packaging/android-runtime/libandroid-shmem"
SOURCE_DATE_EPOCH="${SOURCE_DATE_EPOCH:-1797465600}"
MIN_SDK=26
RUNTIME_REVISION=5

CACHE="${DARKY_ANDROID_CACHE:-$HOME/.cache/darky/android}"
OUT="$ROOT/target/android/runtime"
NDK="${ANDROID_NDK_HOME:-}"
OFFLINE=0
ABIS=()

usage() {
    sed -n '2,9p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'
}

while [ $# -gt 0 ]; do
    case "$1" in
        --abi)
            [ $# -ge 2 ] || { echo "build-android-runtime: --abi needs a value" >&2; exit 2; }
            ABIS+=("$2")
            shift
            ;;
        --out)
            [ $# -ge 2 ] || { echo "build-android-runtime: --out needs a path" >&2; exit 2; }
            OUT="$2"
            shift
            ;;
        --cache)
            [ $# -ge 2 ] || { echo "build-android-runtime: --cache needs a path" >&2; exit 2; }
            CACHE="$2"
            shift
            ;;
        --ndk)
            [ $# -ge 2 ] || { echo "build-android-runtime: --ndk needs a path" >&2; exit 2; }
            NDK="$2"
            shift
            ;;
        --offline) OFFLINE=1 ;;
        -h|--help) usage; exit 0 ;;
        *)
            echo "build-android-runtime: unknown argument: $1" >&2
            exit 2
            ;;
    esac
    shift
done

if [ ${#ABIS[@]} -eq 0 ] || [[ " ${ABIS[*]} " == *" all "* ]]; then
    ABIS=("aarch64" "x86_64")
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
    echo "build-android-runtime: Android NDK not found (set ANDROID_NDK_HOME or --ndk)" >&2
    exit 1
fi
TOOLCHAIN="$NDK/toolchains/llvm/prebuilt/linux-x86_64/bin"
[ -d "$TOOLCHAIN" ] || TOOLCHAIN="$NDK/toolchains/llvm/prebuilt/darwin-x86_64/bin"
if [ ! -d "$TOOLCHAIN" ]; then
    echo "build-android-runtime: NDK toolchain not found under $NDK" >&2
    exit 1
fi

sha256_file() {
    sha256sum "$1" | awk '{print $1}'
}

fetch_verified() {
    local url="$1" expected="$2" dest="$3"
    if [ -f "$dest" ]; then
        local actual
        actual="$(sha256_file "$dest")"
        if [ "$actual" = "$expected" ]; then
            return 0
        fi
        if [ "$OFFLINE" -eq 1 ]; then
            echo "build-android-runtime: checksum mismatch for cached $dest" >&2
            echo "  expected $expected, got $actual" >&2
            exit 1
        fi
        echo "build-android-runtime: cached $dest failed checksum; re-downloading" >&2
        rm -f "$dest"
    fi
    if [ "$OFFLINE" -eq 1 ]; then
        echo "build-android-runtime: missing cached source $dest ($url)" >&2
        exit 1
    fi
    mkdir -p "$(dirname "$dest")"
    local tmp="$dest.download"
    rm -f "$tmp"
    echo "build-android-runtime: downloading $url" >&2
    if ! curl -fsSL --retry 3 --connect-timeout 30 "$url" -o "$tmp"; then
        rm -f "$tmp"
        echo "build-android-runtime: download failed: $url" >&2
        exit 1
    fi
    local actual
    actual="$(sha256_file "$tmp")"
    if [ "$actual" != "$expected" ]; then
        rm -f "$tmp"
        echo "build-android-runtime: checksum mismatch for $url" >&2
        echo "  expected $expected, got $actual" >&2
        exit 1
    fi
    mv "$tmp" "$dest"
}

CACHE="$(mkdir -p "$CACHE" && cd "$CACHE" && pwd)"
SOURCES="$CACHE/sources"
mkdir -p "$SOURCES"
PROOT_TAR="$SOURCES/proot-${PROOT_VERSION}.tar.gz"
TALLOC_TAR="$SOURCES/talloc-${TALLOC_VERSION}.tar.gz"
fetch_verified "$PROOT_URL" "$PROOT_SHA256" "$PROOT_TAR"
fetch_verified "$TALLOC_URL" "$TALLOC_SHA256" "$TALLOC_TAR"

for shmem_file in shmem.c shm.h exports.txt LICENSE; do
    if [ ! -f "$SHMEM_DIR/$shmem_file" ]; then
        echo "build-android-runtime: missing vendored shim file: $SHMEM_DIR/$shmem_file" >&2
        exit 1
    fi
done

OUT="$(mkdir -p "$OUT" && cd "$OUT" && pwd)"
JOBS="$(nproc 2>/dev/null || echo 2)"

build_abi() {
    local abi="$1"
    local triple clang_prefix machine
    case "$abi" in
        aarch64)
            triple="aarch64-linux-android"
            clang_prefix="aarch64-linux-android"
            machine="aarch64"
            ;;
        x86_64)
            triple="x86_64-linux-android"
            clang_prefix="x86_64-linux-android"
            machine="x86_64"
            ;;
        *)
            echo "build-android-runtime: unsupported ABI: $abi" >&2
            exit 2
            ;;
    esac
    local cc="$TOOLCHAIN/${clang_prefix}${MIN_SDK}-clang"
    local strip="$TOOLCHAIN/llvm-strip"
    local ar="$TOOLCHAIN/llvm-ar"
    local ranlib="$TOOLCHAIN/llvm-ranlib"
    local objcopy="$TOOLCHAIN/llvm-objcopy"
    local objdump="$TOOLCHAIN/llvm-objdump"
    local readelf="$TOOLCHAIN/llvm-readelf"
    for tool in "$cc" "$strip" "$ar" "$ranlib" "$objcopy" "$objdump" "$readelf"; do
        if [ ! -x "$tool" ]; then
            echo "build-android-runtime: missing NDK tool: $tool" >&2
            exit 1
        fi
    done

    local work="$OUT/.work-$abi"
    local dest="$OUT/$abi"
    rm -rf "$work" "$dest"
    mkdir -p "$work" "$dest/bin" "$dest/libexec/proot" "$dest/lib" \
        "$dest/share/doc/darky-android"

    echo "==> [$abi] extracting pinned sources"
    tar -xzf "$PROOT_TAR" -C "$work"
    tar -xzf "$TALLOC_TAR" -C "$work"
    local proot_src="$work/proot-${PROOT_VERSION}"
    local talloc_src="$work/talloc-${TALLOC_VERSION}"

    echo "==> [$abi] applying proot Android seccomp compatibility patch"
    local proot_patch="$ROOT/packaging/android-runtime/patches/proot-android-seccomp.patch"
    if [ ! -f "$proot_patch" ]; then
        echo "build-android-runtime: missing proot patch: $proot_patch" >&2
        exit 1
    fi
    if ! patch -p1 --batch --forward -d "$proot_src" <"$proot_patch" >"$work/proot-patch.log" 2>&1; then
        echo "build-android-runtime: failed to apply proot patch for $abi" >&2
        tail -40 "$work/proot-patch.log" >&2 || true
        exit 1
    fi

    echo "==> [$abi] building talloc ${TALLOC_VERSION}"
    local answers="$work/talloc-cross-answers.txt"
    cat >"$answers" <<EOF
Checking uname sysname type: "Linux"
Checking uname machine type: "${machine}"
Checking uname release type: "6.0.0"
Checking uname version type: "#1"
Checking getconf LFS_CFLAGS: NO
Checking for large file support without additional flags: OK
Checking for -D_FILE_OFFSET_BITS=64: NO
Checking for -D_LARGE_FILES: NO
rpath library support: OK
-Wl,--version-script support: OK
Checking correct behavior of strtoll: OK
Checking for working strptime: OK
Checking for C99 vsnprintf: OK
Checking for HAVE_SHARED_MMAP: OK
Checking for HAVE_MREMAP: OK
Checking for HAVE_INCOHERENT_MMAP: NO
Checking for HAVE_SECURE_MKSTEMP: OK
EOF
    (
        cd "$talloc_src"
        export PATH="$TOOLCHAIN:$PATH"
        export SOURCE_DATE_EPOCH
        CC="$cc" AR="$ar" RANLIB="$ranlib" CFLAGS="-O2 -g0" \
            ./configure \
            --host="$triple" \
            --cross-compile \
            --cross-answers="$answers" \
            --prefix="$work/talloc-prefix" \
            --disable-python \
            --disable-rpath \
            --without-gettext \
            --disable-symbol-versions \
            >"$work/talloc-configure.log" 2>&1
        make -j"$JOBS" >"$work/talloc-make.log" 2>&1
    ) || {
        echo "build-android-runtime: talloc build failed for $abi" >&2
        tail -40 "$work/talloc-configure.log" >&2 || true
        tail -40 "$work/talloc-make.log" >&2 || true
        exit 1
    }
    local talloc_bin="$talloc_src/bin/default"
    local talloc_so="$talloc_bin/libtalloc.so.${TALLOC_VERSION}"
    if [ ! -f "$talloc_so" ]; then
        echo "build-android-runtime: talloc shared library was not built for $abi" >&2
        exit 1
    fi
    cp "$talloc_so" "$dest/lib/libtalloc.so.2"
    "$strip" --strip-unneeded "$dest/lib/libtalloc.so.2"

    echo "==> [$abi] building proot ${PROOT_VERSION}"
    (
        cd "$proot_src/src"
        # The NDK linker produces a sparse 128 GiB sparse file with -Ttext at
        # the high aarch64 loader address; --image-base sets the same address
        # without inflating the file.
        python3 - "$proot_src/src/GNUmakefile" <<'PY'
import pathlib
import sys

path = pathlib.Path(sys.argv[1])
text = path.read_text(encoding="utf-8")
old = "-Wl$(BUILD_ID_NONE),-Ttext=$(LOADER_ADDRESS$1),-z,noexecstack"
new = "-Wl$(BUILD_ID_NONE),--image-base=$(LOADER_ADDRESS$1),-z,noexecstack"
if old not in text:
    raise SystemExit("expected loader link rule not found in GNUmakefile")
path.write_text(text.replace(old, new), encoding="utf-8")
PY
        export SOURCE_DATE_EPOCH
        make -f GNUmakefile -j"$JOBS" \
            CC="$cc" \
            LD="$cc" \
            STRIP="$strip" \
            OBJCOPY="$objcopy" \
            OBJDUMP="$objdump" \
            HAS_SWIG= \
            GIT_VERSION="v${PROOT_VERSION}" \
            GIT_COMMIT=source \
            CFLAGS="-O2 -g0 -Wall -Wextra -I$talloc_src -I$talloc_bin" \
            CPPFLAGS="-D_FILE_OFFSET_BITS=64 -D_GNU_SOURCE -I. -I../lib/uthash/include" \
            LDFLAGS="-L$talloc_bin -ltalloc -Wl,-z,noexecstack" \
            proot >"$work/proot-make.log" 2>&1
    ) || {
        echo "build-android-runtime: proot build failed for $abi" >&2
        tail -60 "$work/proot-make.log" >&2 || true
        exit 1
    }
    if [ ! -f "$proot_src/src/proot" ] || [ ! -f "$proot_src/src/loader/loader" ]; then
        echo "build-android-runtime: proot outputs missing for $abi" >&2
        exit 1
    fi
    cp "$proot_src/src/proot" "$dest/bin/proot"
    cp "$proot_src/src/loader/loader" "$dest/libexec/proot/loader"
    chmod 755 "$dest/bin/proot" "$dest/libexec/proot/loader"
    "$strip" --strip-unneeded "$dest/bin/proot"
    "$strip" --strip-all "$dest/libexec/proot/loader"

    echo "==> [$abi] building shared-memory shim"
    "$cc" -fPIC -shared -std=c11 -O2 -Wall -Wextra \
        -Wl,--version-script="$SHMEM_DIR/exports.txt" \
        -Wl,-z,noexecstack \
        -Wl,-z,max-page-size=16384 \
        -I"$SHMEM_DIR" \
        "$SHMEM_DIR/shmem.c" -llog -o "$dest/lib/libandroid-shmem.so"
    "$strip" --strip-unneeded "$dest/lib/libandroid-shmem.so"

    echo "==> [$abi] writing notices and artifact manifest"
    cp "$ROOT/packaging/android-runtime/NOTICE.txt" \
        "$dest/share/doc/darky-android/THIRD_PARTY_NOTICES.txt"
    local artifacts="$dest/share/doc/darky-android/artifacts.txt"
    {
        echo "Darky Android guest runtime artifacts"
        echo "ABI: $abi"
        echo "Runtime revision: $RUNTIME_REVISION"
        echo "SOURCE_DATE_EPOCH: $SOURCE_DATE_EPOCH"
        echo "NDK: $(basename "$NDK")"
        echo "Compiler: $("$cc" --version | head -n 1)"
        echo
        echo "Upstream sources:"
        echo "proot $PROOT_VERSION"
        echo "  source: $PROOT_URL"
        echo "  sha256: $PROOT_SHA256"
        echo "  license: GPL-2.0-or-later"
        echo "  patch: packaging/android-runtime/patches/proot-android-seccomp.patch"
        echo "  patch sha256: $(sha256_file "$proot_patch")"
        echo "talloc $TALLOC_VERSION"
        echo "  source: $TALLOC_URL"
        echo "  sha256: $TALLOC_SHA256"
        echo "  license: LGPL-3.0-or-later"
        echo "libandroid-shmem $SHMEM_VERSION"
        echo "  source: vendored BSD-3-Clause shim at packaging/android-runtime/libandroid-shmem"
        echo "  license: $SHMEM_LICENSE"
        for shmem_file in shmem.c shm.h exports.txt LICENSE; do
            echo "  $shmem_file sha256: $(sha256_file "$SHMEM_DIR/$shmem_file")"
        done
        echo
        echo "Built artifacts:"
        (cd "$dest" && find . -type f ! -path './share/doc/*' | sort | while read -r file; do
            echo "  ${file#./} sha256: $(sha256_file "$file")"
        done)
    } >"$artifacts"
    rm -rf "$work"
    echo "==> [$abi] runtime ready at $dest"
}

for abi in "${ABIS[@]}"; do
    build_abi "$abi"
done
