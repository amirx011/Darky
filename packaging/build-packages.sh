#!/usr/bin/env bash
# Build Darky release packages for every major Linux package format.
#
#   bash packaging/build-packages.sh                  # build app + all packages
#   bash packaging/build-packages.sh --skip-build     # reuse built binary
#   bash packaging/build-packages.sh --only deb,rpm   # selected formats
#
# Formats: deb, rpm, arch, appimage, tarball. Artifacts land in packaging/out/.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
OUT="$ROOT/packaging/out"
WORK="$OUT/.work"
SKIP_BUILD=0
ONLY="deb,rpm,arch,appimage,tarball"

usage() {
    cat <<'EOF'
Usage: bash packaging/build-packages.sh [--skip-build] [--only LIST]

  --skip-build   Do not run the cargo release build; use the existing
                 target/release/darky binary.
  --only LIST    Comma-separated formats to build:
                 deb, rpm, arch, appimage, tarball (default: all).

Requires: cargo (unless --skip-build), dpkg-deb, rpmbuild, bsdtar, tar, zstd,
          python3.
The AppImage step downloads appimagetool once into packaging/out/.tools
when it is not already on PATH (set APPIMAGETOOL to override).
EOF
}

while [ $# -gt 0 ]; do
    case "$1" in
        --skip-build) SKIP_BUILD=1 ;;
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
need tar

VERSION="$(tr -d '[:space:]' < "$ROOT/VERSION")"
python3 - "$ROOT" "$VERSION" <<'PY'
import pathlib, re, sys
root = pathlib.Path(sys.argv[1])
version = sys.argv[2]
errors = []
def check(label, value):
    if value != version:
        errors.append(f"{label}: {value} != {version}")
for rel in [
    "crates/darky-app/Cargo.toml",
    "crates/darky-core/Cargo.toml",
    "crates/darky-term/Cargo.toml",
    "crates/darky-render/Cargo.toml",
    "crates/darky-legacy/Cargo.toml",
]:
    text = (root / rel).read_text()
    match = re.search(r'(?m)^version\s*=\s*"([^"]+)"', text)
    check(rel, match.group(1) if match else "missing")
lock = (root / "Cargo.lock").read_text()
for package in ["darky", "darky-core", "darky-term", "darky-render", "darky-legacy"]:
    match = re.search(r'\[\[package\]\]\nname = "' + re.escape(package) + r'"\nversion = "([^"]+)"', lock)
    check(f"Cargo.lock ({package})", match.group(1) if match else "missing")
pkgbuild = (root / "packaging/arch/PKGBUILD").read_text()
match = re.search(r'(?m)^pkgver=(\S+)$', pkgbuild)
check("packaging/arch/PKGBUILD", match.group(1) if match else "missing")
srcinfo = (root / "packaging/arch/.SRCINFO").read_text()
match = re.search(r'(?m)^\tpkgver = (\S+)$', srcinfo)
check("packaging/arch/.SRCINFO", match.group(1) if match else "missing")
metainfo = (root / "packaging/common/dev.darky.Darky.metainfo.xml").read_text()
match = re.search(r'<release version="([^"]+)"', metainfo)
check("AppStream metainfo", match.group(1) if match else "missing")
if errors:
    print("Version metadata mismatch:\n  " + "\n  ".join(errors), file=sys.stderr)
    sys.exit(1)
PY

BIN="$ROOT/target/release/darky"

wants() { [[ ",$ONLY," == *",$1,"* ]]; }

if [ "$SKIP_BUILD" -eq 1 ]; then
    [ -x "$BIN" ] || { echo "Darky release binary not found at $BIN" >&2; exit 1; }
else
    need cargo
    log "Building Darky $VERSION (release)"
    (cd "$ROOT" && cargo build --release --locked -p darky)
    [ -x "$BIN" ] || { echo "Darky release binary missing after build: $BIN" >&2; exit 1; }
fi

rm -rf "$WORK"
mkdir -p "$OUT" "$WORK/stage"

STAGE="$WORK/stage"
log "Staging desktop assets"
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
    log "Building Debian package"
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
        printf 'Architecture: amd64\n'
        printf 'Maintainer: amirx011 <amirx011@users.noreply.github.com>\n'
        printf 'Installed-Size: %s\n' "$installed_size"
        printf 'Depends: libc6, libgcc-s1, libwayland-client0, libwayland-egl1, libxkbcommon0, libxkbcommon-x11-0, libxcb1, libx11-6, libxcursor1, libxi6, libxrandr2, libvulkan1, libegl1, libgl1, libfontconfig1, libfreetype6\n'
        printf 'Recommends: fonts-jetbrains-mono, xdg-utils, wl-clipboard\n'
        printf 'Homepage: https://github.com/amirx011/Darky\n'
        printf 'Description: native GPU terminal with themes, tabs and matte glass\n'
        printf ' Darky is a native Linux terminal emulator written in Rust with a\n'
        printf ' custom wgpu/winit GPU renderer, a Kitty-parity VT emulator and\n'
        printf ' no WebKit or browser dependency. It ships twelve colour\n'
        printf ' palettes across six colour families with light, dark and\n'
        printf ' follow-system appearance modes, three surface presets, tabs\n'
        printf ' that follow the shell working directory and an English-first\n'
        printf ' interface that switches to right-to-left Persian on Persian\n'
        printf ' system locales.\n'
    } > "$root/DEBIAN/control"
    (cd "$root" && find usr -type f -print0 | sort -z | xargs -0 md5sum > DEBIAN/md5sums)
    dpkg-deb --root-owner-group -Zxz --build "$root" "$OUT/darky_${VERSION}_amd64.deb" >/dev/null
fi

if wants rpm; then
    need rpmbuild
    log "Building RPM package"
    rm -rf "$WORK/rpm" "$WORK/rpm-src"
    mkdir -p "$WORK/rpm"/{BUILD,BUILDROOT,RPMS,SOURCES,SPECS,SRPMS}
    mkdir -p "$WORK/rpm-src/darky-${VERSION}"
    cp -a "$STAGE/." "$WORK/rpm-src/darky-${VERSION}/"
    tar -C "$WORK/rpm-src" -czf "$WORK/rpm/SOURCES/darky-${VERSION}.tar.gz" "darky-${VERSION}"
    sed "s/@VERSION@/$VERSION/g" "$ROOT/packaging/rpm/darky.spec" > "$WORK/rpm/SPECS/darky.spec"
    if ! rpmbuild -bb --define "_topdir $WORK/rpm" "$WORK/rpm/SPECS/darky.spec" \
        > "$WORK/rpm/build.log" 2>&1; then
        cat "$WORK/rpm/build.log" >&2
        exit 1
    fi
    rpm_file="$(find "$WORK/rpm/RPMS" -name 'darky-*.rpm' | head -n1)"
    [ -n "$rpm_file" ] || { echo "RPM build produced no output" >&2; exit 1; }
    cp "$rpm_file" "$OUT/darky-${VERSION}-1.x86_64.rpm"
fi

if wants arch; then
    need bsdtar
    log "Building Arch package"
    pkgdir="$WORK/arch/pkg"
    rm -rf "$WORK/arch"
    mkdir -p "$pkgdir"
    cp -a "$STAGE/." "$pkgdir/"
    size="$(du -sb "$pkgdir/usr" | cut -f1)"
    builddate="$(date +%s)"
    cat > "$pkgdir/.PKGINFO" <<EOF
# Generated by build-packages.sh
pkgname = darky
pkgbase = darky
pkgver = ${VERSION}-1
pkgdesc = Native GPU terminal with themes, tabs and matte glass
url = https://github.com/amirx011/Darky
builddate = ${builddate}
packager = amirx011 <amirx011@users.noreply.github.com>
size = ${size}
arch = x86_64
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
        bsdtar --zstd -cf "$OUT/darky-${VERSION}-1-x86_64.pkg.tar.zst" \
            --uid 0 --gid 0 --uname root --gname root .PKGINFO .MTREE usr
    )
fi

if wants tarball; then
    need tar
    log "Building portable tarball"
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
        -czf "$OUT/darky-${VERSION}-linux-x86_64.tar.gz" "darky-${VERSION}"
fi

if wants appimage; then
    need curl
    log "Building AppImage"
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
    install -m 755 "$ROOT/assets/icons/512x512.png" "$appdir/darky.png"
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

    if [ -n "${APPIMAGETOOL:-}" ] && [ -x "${APPIMAGETOOL}" ]; then
        tool="$APPIMAGETOOL"
    elif command -v appimagetool >/dev/null 2>&1; then
        tool="$(command -v appimagetool)"
    else
        toolsdir="$OUT/.tools"
        tool="$toolsdir/squashfs-root/AppRun"
        tool_url="${APPIMAGETOOL_URL:-https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage}"
        tool_sha="${APPIMAGETOOL_SHA256:-ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0}"
        if [ ! -x "$tool" ]; then
            mkdir -p "$toolsdir"
            if ! printf '%s  %s\n' "$tool_sha" "$toolsdir/appimagetool-x86_64.AppImage" | sha256sum -c - >/dev/null 2>&1; then
                rm -f "$toolsdir/appimagetool-x86_64.AppImage"
                curl -fsSL --retry 3 -o "$toolsdir/appimagetool-x86_64.AppImage" "$tool_url"
                if ! printf '%s  %s\n' "$tool_sha" "$toolsdir/appimagetool-x86_64.AppImage" | sha256sum -c -; then
                    echo "AppImage: appimagetool checksum mismatch" >&2
                    exit 1
                fi
            fi
            chmod +x "$toolsdir/appimagetool-x86_64.AppImage"
            (cd "$toolsdir" && ./appimagetool-x86_64.AppImage --appimage-extract >/dev/null)
        fi
    fi
    if [ ! -x "$tool" ]; then
        echo "AppImage: appimagetool is not executable at $tool" >&2
        exit 1
    fi
    export ARCH=x86_64
    if ! "$tool" --no-appstream "$appdir" "$OUT/Darky-${VERSION}-x86_64.AppImage" \
        > "$WORK/appimage/build.log" 2>&1; then
        cat "$WORK/appimage/build.log" >&2
        exit 1
    fi
fi

if command -v sha256sum >/dev/null 2>&1; then
    (
        cd "$OUT"
        shopt -s nullglob
        files=(darky_*.deb darky-*.rpm darky-*.pkg.tar.zst Darky-*.AppImage darky-*-linux-x86_64.tar.gz)
        if [ "${#files[@]}" -gt 0 ]; then
            sha256sum "${files[@]}" > SHA256SUMS
        fi
    )
fi

log "Artifacts in packaging/out:"
ls -lh "$OUT" | sed '1d'
