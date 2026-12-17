#!/usr/bin/env bash
# Build Darky release packages for every supported Linux format and arch.
#
#   bash packaging/build-packages.sh                    # build app + all packages
#   bash packaging/build-packages.sh --arch aarch64     # target architecture
#   bash packaging/build-packages.sh --binary ./darky   # reuse an existing binary
#   bash packaging/build-packages.sh --only deb,rpm     # selected formats
#
# Formats: deb, rpm, arch, appimage, tarball, apk, xbps, ebuild, eopkg, nix
# (aliases: gpkg -> ebuild, nar -> nix). Artifacts land in packaging/out/.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
OUT="${DARKY_OUT:-$ROOT/packaging/out}"
ARCH=""
BINARY="${DARKY_BIN:-}"
BINARY_SET=0
if [ -n "${DARKY_BIN:-}" ]; then
    BINARY_SET=1
fi
SKIP_BUILD=0
ONLY=""
ALL_FORMATS="deb,rpm,arch,appimage,tarball,apk,xbps,ebuild,eopkg,nix"

usage() {
    cat <<'EOF'
Usage: bash packaging/build-packages.sh [options]

  --arch ARCH       Target architecture: x86_64|amd64, aarch64|arm64 or
                    armv7l|armv7 (default: host `uname -m`).
  --binary PATH     Use an existing Darky binary instead of running cargo
                    build (same as setting DARKY_BIN).
  --skip-build      Reuse target/release/darky instead of rebuilding.
  --out DIR         Output directory (same as setting DARKY_OUT;
                    default: packaging/out).
  --only LIST       Comma-separated formats to build:
                    deb, rpm, arch, appimage, tarball, apk, xbps, ebuild,
                    eopkg, nix (default: all). Aliases: gpkg = ebuild,
                    nar = nix.

The package definitions for Alpine, Void, Gentoo, Solus and Nix use the
version from VERSION; the script refuses to build if any tracked metadata
disagrees. AppImage needs host-native appimagetool (PATH, APPIMAGETOOL or
downloaded once into <out>/.tools with a verified SHA256); cross-arch
AppImages use that native tool with ARCH set to the target architecture.
Packages that cross-compile from a prebuilt binary can be created with
--arch/--binary; build the binary on the target architecture (or pass a
cross-compiled one) first.
EOF
}

while [ $# -gt 0 ]; do
    case "$1" in
        --skip-build) SKIP_BUILD=1 ;;
        --arch)
            shift
            [ $# -gt 0 ] || { echo "--arch needs a value" >&2; exit 2; }
            ARCH="$1"
            ;;
        --arch=*) ARCH="${1#*=}" ;;
        --binary)
            shift
            [ $# -gt 0 ] || { echo "--binary needs a value" >&2; exit 2; }
            BINARY="$1"
            BINARY_SET=1
            ;;
        --binary=*)
            BINARY="${1#*=}"
            BINARY_SET=1
            ;;
        --out)
            shift
            [ $# -gt 0 ] || { echo "--out needs a value" >&2; exit 2; }
            OUT="$1"
            ;;
        --out=*) OUT="${1#*=}" ;;
        --only)
            shift
            [ $# -gt 0 ] || { echo "--only needs a value" >&2; exit 2; }
            ONLY="$1"
            ;;
        --only=*) ONLY="${1#*=}" ;;
        -h|--help) usage; exit 0 ;;
        *) echo "build-packages.sh: unknown argument '$1'" >&2; usage >&2; exit 2 ;;
    esac
    shift
done

log() { printf '==> %s\n' "$*"; }

need() {
    command -v "$1" >/dev/null 2>&1 || {
        echo "build-packages.sh: missing required tool '$1'" >&2
        exit 1
    }
}

need python3

RAW_ARCH="${ARCH:-$(uname -m)}"
case "$RAW_ARCH" in
    x86_64|amd64) ARCH=x86_64 ;;
    aarch64|arm64) ARCH=aarch64 ;;
    armv7l|armv7) ARCH=armv7l ;;
    *)
        echo "build-packages.sh: unsupported architecture '$RAW_ARCH' (supported: x86_64/amd64, aarch64/arm64, armv7l/armv7)" >&2
        exit 2
        ;;
esac

HOST_RAW="$(uname -m)"
case "$HOST_RAW" in
    x86_64|amd64) HOST_ARCH=x86_64 ;;
    aarch64|arm64) HOST_ARCH=aarch64 ;;
    armv7l|armv7h|armv7) HOST_ARCH=armv7l ;;
    *) HOST_ARCH="$HOST_RAW" ;;
esac

case "$ARCH" in
    x86_64)
        DEB_ARCH=amd64
        RPM_ARCH=x86_64
        ARCH_PKG_ARCH=x86_64
        APPIMAGE_ARCH=x86_64
        APK_ARCH=x86_64
        NIX_SYSTEM=x86_64-linux
        ;;
    aarch64)
        DEB_ARCH=arm64
        RPM_ARCH=aarch64
        ARCH_PKG_ARCH=aarch64
        APPIMAGE_ARCH=aarch64
        APK_ARCH=aarch64
        NIX_SYSTEM=aarch64-linux
        ;;
    armv7l)
        DEB_ARCH=armhf
        RPM_ARCH=armv7hl
        ARCH_PKG_ARCH=armv7h
        APPIMAGE_ARCH=armhf
        APK_ARCH=armv7
        NIX_SYSTEM=armv7l-linux
        ;;
esac

# appimagetool runs natively on the host and cross-builds by selecting the
# target runtime from ARCH, so the pinned tool asset matches HOST_ARCH.
case "$HOST_ARCH" in
    x86_64)
        APPIMAGE_TOOL_ARCH=x86_64
        APPIMAGE_TOOL_URL="https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage"
        APPIMAGE_TOOL_SHA256="ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0"
        ;;
    aarch64)
        APPIMAGE_TOOL_ARCH=aarch64
        APPIMAGE_TOOL_URL="https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-aarch64.AppImage"
        APPIMAGE_TOOL_SHA256="f0837e7448a0c1e4e650a93bb3e85802546e60654ef287576f46c71c126a9158"
        ;;
    armv7l)
        APPIMAGE_TOOL_ARCH=armhf
        APPIMAGE_TOOL_URL="https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-armhf.AppImage"
        APPIMAGE_TOOL_SHA256="42b61cba5495d8aaf418a5c9a015a49b85ad92efabcbd3c341f1540440e4e23d"
        ;;
    *)
        APPIMAGE_TOOL_ARCH=""
        APPIMAGE_TOOL_URL=""
        APPIMAGE_TOOL_SHA256=""
        ;;
esac

if [ -z "$ONLY" ]; then
    ONLY="$ALL_FORMATS"
fi
FORMATS=""
IFS=',' read -r -a requested <<< "$ONLY"
for raw_fmt in "${requested[@]}"; do
    fmt="${raw_fmt//[[:space:]]/}"
    [ -n "$fmt" ] || continue
    case "$fmt" in
        deb|rpm|arch|appimage|tarball|apk|xbps|eopkg) canon="$fmt" ;;
        ebuild|gpkg) canon="ebuild" ;;
        nix|nar) canon="nix" ;;
        *)
            echo "build-packages.sh: unknown format '$fmt' (supported: $ALL_FORMATS; aliases: gpkg, nar)" >&2
            exit 2
            ;;
    esac
    case ",$FORMATS," in
        *",$canon,"*) ;;
        *) FORMATS="${FORMATS:+$FORMATS,}$canon" ;;
    esac
done
[ -n "$FORMATS" ] || { echo "build-packages.sh: --only selected no formats" >&2; exit 2; }

wants() { [[ ",$FORMATS," == *",$1,"* ]]; }

mkdir -p "$OUT"
OUT="$(cd "$OUT" && pwd)"
WORK="$OUT/.work"

VERSION="$(tr -d '[:space:]' < "$ROOT/VERSION")"
python3 - "$ROOT" "$VERSION" <<'PY'
import pathlib, re, sys
root = pathlib.Path(sys.argv[1])
version = sys.argv[2]
errors = []


def check(label, value):
    if value != version:
        errors.append(f"{label}: {value} != {version}")


def find(rel, pattern, flags=re.M):
    text = (root / rel).read_text(encoding="utf-8")
    match = re.search(pattern, text, flags)
    return match.group(1) if match else "missing"


for rel in [
    "crates/darky-app/Cargo.toml",
    "crates/darky-core/Cargo.toml",
    "crates/darky-term/Cargo.toml",
    "crates/darky-render/Cargo.toml",
    "crates/darky-legacy/Cargo.toml",
]:
    check(rel, find(rel, r'(?m)^version\s*=\s*"([^"]+)"'))

lock = (root / "Cargo.lock").read_text(encoding="utf-8")
for package in ["darky", "darky-core", "darky-term", "darky-render", "darky-legacy"]:
    match = re.search(
        r'\[\[package\]\]\nname = "' + re.escape(package) + r'"\nversion = "([^"]+)"',
        lock,
    )
    check(f"Cargo.lock ({package})", match.group(1) if match else "missing")

check("packaging/arch/PKGBUILD", find("packaging/arch/PKGBUILD", r"^pkgver=(\S+)$"))
check("packaging/arch/.SRCINFO", find("packaging/arch/.SRCINFO", r"^\tpkgver = (\S+)$"))
check("packaging/alpine/APKBUILD", find("packaging/alpine/APKBUILD", r"^pkgver=(\S+)$"))
check("packaging/void/template", find("packaging/void/template", r"^version=(\S+)$"))
check(
    "packaging/solus/package.yml",
    find("packaging/solus/package.yml", r"^version\s*:\s*([^\s#]+)\s*$"),
)
check(
    "packaging/nix/package.nix",
    find("packaging/nix/package.nix", r'^\s*version = "([^"]+)";'),
)
check(
    "AppStream metainfo",
    find("packaging/common/dev.darky.Darky.metainfo.xml", r'<release version="([^"]+)"'),
)
ebuilds = sorted(p.name for p in (root / "packaging/gentoo").glob("darky-*.ebuild"))
expected_ebuild = [f"darky-{version}.ebuild"]
if ebuilds != expected_ebuild:
    errors.append(f"packaging/gentoo ebuild: {ebuilds} != {expected_ebuild}")

if errors:
    print("Version metadata mismatch:\n  " + "\n  ".join(errors), file=sys.stderr)
    sys.exit(1)
PY

if [ "$SKIP_BUILD" -eq 0 ] && [ "$BINARY_SET" -eq 0 ]; then
    if [ "$ARCH" != "$HOST_ARCH" ]; then
        echo "build-packages.sh: cross-packaging $ARCH on $HOST_ARCH requires --binary <path> built for $ARCH" >&2
        exit 2
    fi
    need cargo
    log "Building Darky $VERSION (release)"
    (cd "$ROOT" && cargo build --release --locked -p darky)
    BIN="$ROOT/target/release/darky"
else
    if [ "$BINARY_SET" -eq 1 ]; then
        BIN="$BINARY"
    else
        BIN="$ROOT/target/release/darky"
    fi
fi
if [ ! -x "$BIN" ]; then
    echo "build-packages.sh: Darky binary not found or not executable at $BIN" >&2
    exit 1
fi
BIN_DIR="$(cd "$(dirname "$BIN")" && pwd)"
BIN="$BIN_DIR/$(basename "$BIN")"

BUILD_EPOCH="${SOURCE_DATE_EPOCH:-$(date +%s)}"

rm -rf "$WORK"
mkdir -p "$OUT" "$WORK/stage"

STAGE="$WORK/stage"
log "Staging Darky $VERSION for $ARCH desktop assets"
install -Dm755 "$BIN" "$STAGE/usr/bin/darky"
install -Dm644 "$ROOT/README.md" "$STAGE/usr/share/doc/darky/README.md"
install -Dm644 "$ROOT/LICENSE" "$STAGE/usr/share/licenses/darky/LICENSE"
install -Dm644 "$ROOT/packaging/common/dev.darky.Darky.metainfo.xml" \
    "$STAGE/usr/share/metainfo/dev.darky.Darky.metainfo.xml"
install -d "$STAGE/usr/share/applications"
sed 's|@EXEC@|/usr/bin/darky|g' "$ROOT/packaging/common/darky.desktop.in" \
    > "$STAGE/usr/share/applications/darky.desktop"
chmod 644 "$STAGE/usr/share/applications/darky.desktop"
for size in 32 48 128 256 512; do
    install -Dm644 "$ROOT/assets/icons/${size}x${size}.png" \
        "$STAGE/usr/share/icons/hicolor/${size}x${size}/apps/darky.png"
done

if wants deb; then
    need dpkg-deb
    log "Building Debian package ($DEB_ARCH)"
    root="$WORK/deb/root"
    rm -rf "$WORK/deb"
    mkdir -p "$root/DEBIAN" "$root/usr/share/doc/darky"
    cp -a "$STAGE/." "$root/"
    install -m 644 "$ROOT/packaging/debian/copyright" "$root/usr/share/doc/darky/copyright"
    install -m 755 "$ROOT/packaging/debian/postinst" "$root/DEBIAN/postinst"
    install -m 755 "$ROOT/packaging/debian/postrm" "$root/DEBIAN/postrm"
    installed_size="$(du -sk "$root/usr" | cut -f1)"
    {
        printf 'Package: darky\n'
        printf 'Version: %s\n' "$VERSION"
        printf 'Section: x11\n'
        printf 'Priority: optional\n'
        printf 'Architecture: %s\n' "$DEB_ARCH"
        printf 'Maintainer: amirx011 <amirx011@users.noreply.github.com>\n'
        printf 'Installed-Size: %s\n' "$installed_size"
        printf 'Depends: libc6, libgcc-s1, libwayland-client0, libwayland-egl1, libxkbcommon0, libxkbcommon-x11-0, libxcb1, libx11-6, libxcursor1, libxi6, libxrandr2, libvulkan1, libegl1, libgl1, libfontconfig1, libfreetype6\n'
        printf 'Recommends: fonts-jetbrains-mono, xdg-utils, wl-clipboard\n'
        printf 'Homepage: https://github.com/amirx011/Darky\n'
        printf 'Description: native GPU terminal with themes, tabs and matte glass\n'
        printf ' Darky is a native Linux terminal emulator written in Rust with a\n'
        printf ' custom wgpu/winit GPU renderer, a Kitty-parity VT emulator and\n'
        printf ' no WebKit or browser dependency. It ships twelve colour palettes\n'
        printf ' across six colour families with Light, Dark and Follow system\n'
        printf ' appearance modes, three surface presets, tabs that follow the\n'
        printf ' shell working directory and an English-first interface that\n'
        printf ' switches to right-to-left Persian on Persian system locales.\n'
    } > "$root/DEBIAN/control"
    (cd "$root" && find usr -type f -print0 | sort -z | xargs -0 md5sum > DEBIAN/md5sums)
    dpkg-deb --root-owner-group -Zxz --build "$root" \
        "$OUT/darky_${VERSION}_${DEB_ARCH}.deb" >/dev/null
fi

if wants rpm; then
    need rpmbuild
    need tar
    log "Building RPM package ($RPM_ARCH)"
    rm -rf "$WORK/rpm" "$WORK/rpm-src"
    mkdir -p "$WORK/rpm"/{BUILD,BUILDROOT,RPMS,SOURCES,SPECS,SRPMS}
    mkdir -p "$WORK/rpm-src/darky-${VERSION}"
    cp -a "$STAGE/." "$WORK/rpm-src/darky-${VERSION}/"
    tar -C "$WORK/rpm-src" -czf "$WORK/rpm/SOURCES/darky-${VERSION}.tar.gz" "darky-${VERSION}"
    sed "s/@VERSION@/$VERSION/g" "$ROOT/packaging/rpm/darky.spec" > "$WORK/rpm/SPECS/darky.spec"
    if ! rpmbuild -bb --target "$RPM_ARCH" --define "_topdir $WORK/rpm" \
        "$WORK/rpm/SPECS/darky.spec" > "$WORK/rpm/build.log" 2>&1; then
        cat "$WORK/rpm/build.log" >&2
        exit 1
    fi
    rpm_file="$(find "$WORK/rpm/RPMS" -name 'darky-*.rpm' | head -n1)"
    [ -n "$rpm_file" ] || { echo "RPM build produced no output" >&2; exit 1; }
    cp "$rpm_file" "$OUT/darky-${VERSION}-1.${RPM_ARCH}.rpm"
fi

if wants arch; then
    need bsdtar
    log "Building Arch package ($ARCH_PKG_ARCH)"
    pkgdir="$WORK/arch/pkg"
    rm -rf "$WORK/arch"
    mkdir -p "$pkgdir"
    cp -a "$STAGE/." "$pkgdir/"
    size="$(du -sb "$pkgdir/usr" | cut -f1)"
    cat > "$pkgdir/.PKGINFO" <<EOF
# Generated by build-packages.sh
pkgname = darky
pkgbase = darky
pkgver = ${VERSION}-1
pkgdesc = Native GPU terminal with themes, tabs and matte glass
url = https://github.com/amirx011/Darky
builddate = ${BUILD_EPOCH}
packager = amirx011 <amirx011@users.noreply.github.com>
size = ${size}
arch = ${ARCH_PKG_ARCH}
license = MIT
depend = wayland
depend = libxkbcommon
depend = libxkbcommon-x11
depend = libxcb
depend = libx11
depend = libxcursor
depend = libxi
depend = libxrandr
depend = vulkan-icd-loader
depend = mesa
depend = fontconfig
depend = freetype2
depend = hicolor-icon-theme
EOF
    (
        cd "$pkgdir"
        bsdtar -czf .MTREE --format=mtree \
            --options='!all,use-set,type,uid,gid,mode,time,size,md5,sha256,link' \
            .PKGINFO usr
        bsdtar --zstd -cf "$OUT/darky-${VERSION}-1-${ARCH_PKG_ARCH}.pkg.tar.zst" \
            --uid 0 --gid 0 --uname root --gname root .PKGINFO .MTREE usr
    )
fi

if wants tarball; then
    need tar
    log "Building portable tarball ($ARCH)"
    tarball="$WORK/tarball/darky-${VERSION}"
    rm -rf "$WORK/tarball"
    mkdir -p "$tarball"
    install -m 755 "$BIN" "$tarball/darky"
    install -m 644 "$ROOT/assets/icons/512x512.png" "$tarball/darky.png"
    install -m 644 "$ROOT/assets/icons/128x128.png" "$tarball/darky-128.png"
    install -m 644 "$ROOT/packaging/common/darky.desktop.in" "$tarball/darky.desktop"
    install -m 755 "$ROOT/packaging/portable/install.sh" "$tarball/install.sh"
    install -m 644 "$ROOT/README.md" "$ROOT/LICENSE" "$tarball/"
    tar -C "$WORK/tarball" --owner=0 --group=0 --numeric-owner \
        -czf "$OUT/darky-${VERSION}-linux-${ARCH}.tar.gz" "darky-${VERSION}"
fi

if wants appimage; then
    log "Building AppImage ($APPIMAGE_ARCH)"
    rm -rf "$WORK/appimage"
    appdir="$WORK/appimage/Darky.AppDir"
    mkdir -p "$appdir/usr/bin" "$appdir/usr/share/applications" \
        "$appdir/usr/share/metainfo" "$appdir/usr/share/doc/darky" \
        "$appdir/usr/share/licenses/darky"
    install -m 755 "$BIN" "$appdir/usr/bin/darky"
    install -m 644 "$ROOT/packaging/common/dev.darky.Darky.metainfo.xml" \
        "$appdir/usr/share/metainfo/dev.darky.Darky.metainfo.xml"
    install -m 644 "$ROOT/README.md" "$appdir/usr/share/doc/darky/README.md"
    install -m 644 "$ROOT/LICENSE" "$appdir/usr/share/licenses/darky/LICENSE"
    for size in 32 48 128 256 512; do
        install -Dm644 "$ROOT/assets/icons/${size}x${size}.png" \
            "$appdir/usr/share/icons/hicolor/${size}x${size}/apps/darky.png"
    done
    install -m 644 "$ROOT/assets/icons/512x512.png" "$appdir/darky.png"
    ln -sf darky.png "$appdir/.DirIcon"
    install -d "$appdir/usr/share/applications"
    sed 's|@EXEC@|darky|g' "$ROOT/packaging/common/darky.desktop.in" \
        > "$appdir/darky.desktop"
    cp "$appdir/darky.desktop" "$appdir/usr/share/applications/darky.desktop"
    chmod 644 "$appdir/darky.desktop" "$appdir/usr/share/applications/darky.desktop"
    cat > "$appdir/AppRun" <<'EOF'
#!/bin/sh
HERE="$(dirname "$(readlink -f "$0")")"
exec "$HERE/usr/bin/darky" "$@"
EOF
    chmod 755 "$appdir/AppRun"

    tool_url="${APPIMAGETOOL_URL:-$APPIMAGE_TOOL_URL}"
    tool_sha="${APPIMAGETOOL_SHA256:-$APPIMAGE_TOOL_SHA256}"
    if [ -n "${APPIMAGETOOL:-}" ] && [ -x "${APPIMAGETOOL}" ]; then
        tool="$APPIMAGETOOL"
    elif command -v appimagetool >/dev/null 2>&1; then
        tool="$(command -v appimagetool)"
    else
        if [ -z "$tool_url" ] || [ -z "$tool_sha" ]; then
            echo "AppImage: no pinned appimagetool download is available for host architecture '$HOST_ARCH' (pass APPIMAGETOOL)" >&2
            exit 1
        fi
        toolsdir="$OUT/.tools"
        archive="$toolsdir/appimagetool-${APPIMAGE_TOOL_ARCH}.AppImage"
        extractdir="$toolsdir/extract-${APPIMAGE_TOOL_ARCH}"
        tool="$extractdir/squashfs-root/AppRun"
        mkdir -p "$toolsdir"
        if [ ! -f "$archive" ] || ! printf '%s  %s\n' "$tool_sha" "$archive" | sha256sum -c - >/dev/null 2>&1; then
            need curl
            rm -f "$archive"
            if ! curl -fsSL --retry 3 -o "$archive" "$tool_url"; then
                echo "AppImage: failed to download $tool_url" >&2
                exit 1
            fi
            if ! printf '%s  %s\n' "$tool_sha" "$archive" | sha256sum -c -; then
                echo "AppImage: appimagetool checksum mismatch" >&2
                rm -f "$archive"
                exit 1
            fi
        fi
        chmod +x "$archive"
        if [ ! -x "$tool" ]; then
            rm -rf "$extractdir"
            mkdir -p "$extractdir"
            if ! (cd "$extractdir" && "$archive" --appimage-extract >/dev/null); then
                echo "AppImage: failed to extract appimagetool" >&2
                exit 1
            fi
        fi
    fi
    if [ ! -x "$tool" ]; then
        echo "AppImage: appimagetool is not executable at $tool" >&2
        exit 1
    fi
    if ! ARCH="$APPIMAGE_ARCH" "$tool" --no-appstream "$appdir" \
        "$OUT/Darky-${VERSION}-${APPIMAGE_ARCH}.AppImage" \
        > "$WORK/appimage/build.log" 2>&1; then
        cat "$WORK/appimage/build.log" >&2
        exit 1
    fi
fi

run_writer() {
    python3 "$ROOT/packaging/package-writers.py" "$1" \
        --stage "$STAGE" --version "$VERSION" --arch "$ARCH" \
        --out "$2" --timestamp "$BUILD_EPOCH"
}

if wants apk; then
    log "Building Alpine APK package ($APK_ARCH)"
    run_writer apk "$OUT/darky-${VERSION}-r0.${APK_ARCH}.apk"
fi

if wants xbps; then
    log "Building Void XBPS package ($ARCH)"
    run_writer xbps "$OUT/darky-${VERSION}_1.${ARCH}.xbps"
fi

if wants ebuild; then
    log "Building Gentoo GPKG package (${ARCH} keywords)"
    run_writer gpkg "$OUT/darky-${VERSION}-1.gpkg.tar"
fi

if wants eopkg; then
    log "Building Solus eopkg package ($ARCH)"
    run_writer eopkg "$OUT/darky-${VERSION}-1-1-${ARCH}.eopkg"
fi

if wants nix; then
    log "Building Nix NAR ($NIX_SYSTEM)"
    run_writer nar "$OUT/darky-${VERSION}-${NIX_SYSTEM}.nar"
fi

if command -v sha256sum >/dev/null 2>&1; then
    (
        cd "$OUT"
        shopt -s nullglob
        files=(darky_*.deb darky-*.rpm darky-*.pkg.tar.zst Darky-*.AppImage \
            darky-*-linux-*.tar.gz darky-*-r0.*.apk darky-*_1.*.xbps \
            darky-*-1-1-*.eopkg darky-*-1.gpkg.tar darky-*-*.nar)
        if [ "${#files[@]}" -gt 0 ]; then
            mapfile -t files < <(printf '%s\n' "${files[@]}" | LC_ALL=C sort)
            sha256sum "${files[@]}" > SHA256SUMS
        fi
    )
fi

log "Artifacts in $OUT:"
ls -lh "$OUT" | sed '1d'
