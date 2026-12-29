#!/usr/bin/env bash
# Static checks for the Darky native product metadata, UI contract and distro
# packaging.
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"

VERSION="$(tr -d '[:space:]' < "$ROOT/VERSION")"

ck "version is semver" '[[ "$VERSION" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]'
ck "version consistent across metadata" 'python3 - "$ROOT" "$VERSION" <<'"'"'PY'"'"'
import pathlib, re, sys
root = pathlib.Path(sys.argv[1]); version = sys.argv[2]
def cargo_version(rel):
    text = (root / rel).read_text()
    m = re.search(r"(?m)^version = \"([^\"]+)\"", text)
    return m.group(1) if m else None
checks = {}
for rel in [
    "crates/darky-app/Cargo.toml",
    "crates/darky-core/Cargo.toml",
    "crates/darky-term/Cargo.toml",
    "crates/darky-render/Cargo.toml",
    "crates/darky-legacy/Cargo.toml",
]:
    checks[rel] = cargo_version(rel)
lock = (root / "Cargo.lock").read_text()
for package in ["darky", "darky-core", "darky-term", "darky-render", "darky-legacy"]:
    m = re.search(r"\[\[package\]\]\nname = \"" + re.escape(package) + r"\"\nversion = \"([^\"]+)\"", lock)
    checks[f"Cargo.lock ({package})"] = m.group(1) if m else None
checks["PKGBUILD"] = re.search(r"(?m)^pkgver=(\S+)$", (root / "packaging/arch/PKGBUILD").read_text()).group(1)
checks[".SRCINFO"] = re.search(r"(?m)^\tpkgver = (\S+)$", (root / "packaging/arch/.SRCINFO").read_text()).group(1)
checks["metainfo release"] = re.search(r"<release version=\"([^\"]+)\"", (root / "packaging/common/dev.darky.Darky.metainfo.xml").read_text()).group(1)
bad = {k: v for k, v in checks.items() if v != version}
if bad:
    print("version mismatch:", bad)
    sys.exit(1)
PY'

ck "root is a native Rust workspace with no browser shell" 'python3 - "$ROOT" <<'"'"'PY'"'"'
import pathlib, sys
root = pathlib.Path(sys.argv[1])
workspace = (root / "Cargo.toml").read_text()
for member in ["crates/darky-app", "crates/darky-core", "crates/darky-term", "crates/darky-render", "crates/darky-legacy"]:
    assert f"\"{member}\"" in workspace, member
for stale in ["src-tauri", "src/main.ts", "src/styles.css", "index.html", "package.json", "package-lock.json", "vite.config.ts", "tsconfig.json"]:
    assert not (root / stale).exists(), f"stale browser/Tauri path present: {stale}"
assert (root / "assets/presets.json").is_file()
assert "presets.json" in (root / "crates/darky-render/src/theme.rs").read_text()
py = (root / "crates/darky-app/Cargo.toml").read_text()
for needle in ["name = \"darky\"", "winit", "wgpu", "darky-core", "darky-term", "darky-render"]:
    assert needle in py, needle
lock = (root / "Cargo.lock").read_text()
assert "webkit2gtk" not in lock and "xterm" not in lock.lower()
PY'

ck "terminal engine implements extended keyboard/graphics and VT protocols" 'grep -q "keyboard_protocol" "$ROOT/crates/darky-term/src/terminal.rs" && grep -q "KB_ASSOCIATED_TEXT" "$ROOT/crates/darky-term/src/terminal.rs" && grep -q "handle_apc" "$ROOT/crates/darky-term/src/terminal.rs" && grep -q "decode_png" "$ROOT/crates/darky-term/src/inline_graphics.rs" && grep -q "UnderlineStyle::Curly" "$ROOT/crates/darky-term/src/terminal.rs" && grep -q "\"8\" =>" "$ROOT/crates/darky-term/src/terminal.rs" && grep -q "\"52\" =>" "$ROOT/crates/darky-term/src/terminal.rs" && grep -q "\"133\" =>" "$ROOT/crates/darky-term/src/terminal.rs"'
ck "renderer draws text directly through wgpu and glyphon" 'grep -q "glyphon" "$ROOT/crates/darky-render/src/renderer.rs" && grep -q "wgpu" "$ROOT/crates/darky-render/src/renderer.rs" && grep -q "clip" "$ROOT/crates/darky-render/src/shaders.rs" && grep -q "Rgba8UnormSrgb" "$ROOT/crates/darky-render/src/renderer.rs"'
ck "native UI keeps features, settings and locale laws" 'grep -q "settings_open" "$ROOT/crates/darky-app/src/ui.rs" && ! grep -rqi "splash" "$ROOT/crates/darky-app/src" "$ROOT/crates/darky-render/src" "$ROOT/assets/presets.json" && grep -q "detect_system_lang\|detect_lang\|LANG" "$ROOT/crates/darky-app/src/i18n.rs" && grep -q "starts_with(\"fa\")\|starts_with(\"fa\")" "$ROOT/crates/darky-app/src/i18n.rs" && grep -q "cwd" "$ROOT/crates/darky-app/src/lib.rs" && grep -q "tooltip" "$ROOT/crates/darky-app/src/ui.rs"'
ck "appearance modes, twelve colour tables and legacy link are wired" 'python3 - "$ROOT" <<'"'"'PY'"'"'
import json, pathlib, re, sys
root = pathlib.Path(sys.argv[1])
presets = json.loads((root / "assets/presets.json").read_text())
assert presets["defaults"]["mode"] == "system"
assert presets["defaults"]["fontFamily"] == "monospace"
themes = presets["themes"]
expected = {"blue", "orange", "purple", "green", "teal", "rose"}
expected |= {f"{name}-light" for name in expected}
assert set(themes) == expected, sorted(themes)
assert len(themes) == 12 and themes["teal"]["light"] is False and themes["rose-light"]["light"] is True
starship = (root / "legacy/starship.toml").read_text()
palettes = set(re.findall(r"^\[palettes\.(darky-[a-z-]+)\]$", starship, re.M))
assert palettes == {f"darky-{name}" for name in expected}, sorted(palettes)
theme_rs = (root / "crates/darky-render/src/theme.rs").read_text()
assert "COLOR_THEMES: [&str; 6]" in theme_rs and "MODES: [&str; 3]" in theme_rs
app = root / "crates/darky-app/src"
assert (app / "appearance.rs").is_file()
ui = (app / "ui.rs").read_text()
assert "HitAction::Mode" in ui and "Darky-legacy" not in ui
renderer = (root / "crates/darky-render/src/renderer.rs").read_text()
assert "set_monospace_family" in renderer and "resolve_system_mono_family" in renderer
assert (root / "scripts/gen-icons.py").is_file()
readme = (root / "README.md").read_text()
assert "github.com/amirx011/Darky-legacy" not in readme
PY'
ck "appearance module detects portal, gsettings and KDE preferences" 'grep -q "org.freedesktop.appearance" "$ROOT/crates/darky-app/src/appearance.rs" && grep -q "org.gnome.desktop.interface" "$ROOT/crates/darky-app/src/appearance.rs" && grep -q "kdeglobals" "$ROOT/crates/darky-app/src/appearance.rs" && grep -q "parse_portal_color_scheme\|parse_kde_background_normal" "$ROOT/crates/darky-app/src/appearance.rs" && grep -q "SystemAppearance" "$ROOT/crates/darky-app/src/appearance.rs"'

# ── icons and desktop assets ──────────────────
ck "redesigned SVG icon and mark exist" 'grep -q "viewBox=\"0 0 512 512\"" "$ROOT/assets/icon.svg" && grep -q "fill=\"#050608\"" "$ROOT/assets/icon.svg" && grep -q "fill-rule=\"evenodd\"" "$ROOT/assets/icon.svg" && grep -q "id=\"sideGrad\"" "$ROOT/assets/icon.svg" && cmp -s "$ROOT/assets/icon.svg" "$ROOT/assets/mark.svg" && [ -s "$ROOT/assets/icons/mark.png" ]'
for size in 16 32 48 64 128 256 512; do
    ck "icon ${size}x${size}.png exists" '[ -s "$ROOT/assets/icons/${size}x${size}.png" ]'
done
ck "legacy ecosystem is rewritten in Rust" '[ ! -e "$ROOT/legacy/install.sh" ] && [ ! -e "$ROOT/legacy/uninstall.sh" ] && [ ! -e "$ROOT/legacy/darky-state.sh" ] && [ -f "$ROOT/crates/darky-legacy/Cargo.toml" ] && grep -q "scripts/install.sh" "$ROOT/crates/darky-legacy/src/install.rs"'
ck "legacy Cargo manifest has no Python/shell wrapper scripts" '! grep -q "\.sh" "$ROOT/crates/darky-legacy/Cargo.toml" && grep -q "darky-theme" "$ROOT/crates/darky-legacy/src/main.rs"'

newhome pkg-desktop
sed "s|@EXEC@|/usr/bin/darky|g" "$ROOT/packaging/common/darky.desktop.in" > "$TEST_TMP/darky.desktop"
ck "desktop entry is branded Darky" 'grep -qx "Name=Darky" "$TEST_TMP/darky.desktop" && grep -q "^Comment\[fa\]=" "$ROOT/packaging/common/darky.desktop.in" && grep -qx "Icon=darky" "$TEST_TMP/darky.desktop" && grep -qx "Exec=/usr/bin/darky" "$TEST_TMP/darky.desktop" && ! grep -q "Darky Terminal" "$TEST_TMP/darky.desktop"'
if command -v desktop-file-validate >/dev/null 2>&1; then
    ck "desktop entry validates" 'desktop-file-validate "$TEST_TMP/darky.desktop" >/dev/null'
fi
ck "AppStream metainfo is well-formed and native" 'python3 - "$ROOT/packaging/common/dev.darky.Darky.metainfo.xml" <<'"'"'PY'"'"'
import sys, xml.etree.ElementTree as ET
path = sys.argv[1]
root = ET.parse(path).getroot()
assert root.tag == "component" and root.findtext("id") == "dev.darky.Darky"
assert root.findtext("name") == "Darky"
text = open(path, encoding="utf-8").read()
assert "wgpu" in text and "WebKit" in text and "Tauri" not in text and "xterm.js" not in text
PY'

# ── packaging definitions ─────────────────────
ck "PKGBUILD syntax and native build are valid" 'bash -n "$ROOT/packaging/arch/PKGBUILD" && grep -q "^pkgname=darky$" "$ROOT/packaging/arch/PKGBUILD" && grep -q "^package()" "$ROOT/packaging/arch/PKGBUILD" && grep -q "cargo build --release --locked -p darky" "$ROOT/packaging/arch/PKGBUILD" && grep -q "target/release/darky" "$ROOT/packaging/arch/PKGBUILD" && grep -q "wayland" "$ROOT/packaging/arch/PKGBUILD" && grep -q "vulkan-icd-loader" "$ROOT/packaging/arch/PKGBUILD" && ! grep -q "webkit\|npm\|tauri" "$ROOT/packaging/arch/PKGBUILD"'
ck "RPM spec covers Fedora and openSUSE paths" 'grep -q "@VERSION@" "$ROOT/packaging/rpm/darky.spec" && grep -q "%if 0%{?suse_version}" "$ROOT/packaging/rpm/darky.spec" && grep -q "libwayland-client0" "$ROOT/packaging/rpm/darky.spec" && grep -qF "(wayland or libwayland-client)" "$ROOT/packaging/rpm/darky.spec" && grep -q "vulkan-loader" "$ROOT/packaging/rpm/darky.spec" && grep -q "%files" "$ROOT/packaging/rpm/darky.spec" && ! grep -q "webkit\|Tauri\|xterm.js" "$ROOT/packaging/rpm/darky.spec"'
ck "packaging script supports all formats" 'for f in deb rpm arch appimage tarball; do grep -q "$f" "$ROOT/packaging/build-packages.sh" || exit 1; done; bash -n "$ROOT/packaging/build-packages.sh"'
ck "Debian metadata and native dependencies are valid" 'bash -n "$ROOT/packaging/debian/postinst" "$ROOT/packaging/debian/postrm" && grep -q "Package: darky" "$ROOT/packaging/build-packages.sh" && grep -q "libwayland-client0" "$ROOT/packaging/build-packages.sh" && grep -q "libvulkan1" "$ROOT/packaging/build-packages.sh" && ! grep -q "webkit\|Tauri\|xterm.js\|npm\|node_modules" "$ROOT/packaging/build-packages.sh"'
ck "portable installer is standalone" 'grep -q "HERE=" "$ROOT/packaging/portable/install.sh" && bash -n "$ROOT/packaging/portable/install.sh" && grep -q "portable/install.sh" "$ROOT/packaging/build-packages.sh"'
ck "PKGBUILD and .SRCINFO carry a real checksum" 'grep -Eq "^sha256sums=.*[0-9a-f]{64}.*$" "$ROOT/packaging/arch/PKGBUILD" && grep -Eq "^	sha256sums = [0-9a-f]{64}$" "$ROOT/packaging/arch/.SRCINFO" && ! grep -q "SKIP" "$ROOT/packaging/arch/PKGBUILD" "$ROOT/packaging/arch/.SRCINFO"'
ck "RPM spec has no duplicate font recommendation" '[[ $(grep -c "^Recommends:     jetbrains-mono-fonts$" "$ROOT/packaging/rpm/darky.spec") -eq 1 ]]'

# Portable installer must handle $HOME paths containing sed metacharacters.
SPECIAL_HOME="$TEST_TMP/home-&|special"
mkdir -p "$SPECIAL_HOME/portable"
cp "$ROOT/packaging/portable/install.sh" "$SPECIAL_HOME/portable/install.sh"
printf '#!/bin/sh\nexit 0\n' > "$SPECIAL_HOME/portable/darky"
chmod +x "$SPECIAL_HOME/portable/darky"
printf 'PNG' > "$SPECIAL_HOME/portable/darky.png"
printf 'PNG' > "$SPECIAL_HOME/portable/darky-128.png"
cp "$ROOT/packaging/common/darky.desktop.in" "$SPECIAL_HOME/portable/darky.desktop"
SPECIAL_RC=0
HOME="$SPECIAL_HOME" bash "$SPECIAL_HOME/portable/install.sh" >/dev/null 2>&1 || SPECIAL_RC=$?
ck "portable installer works with & and | in HOME" '[[ $SPECIAL_RC -eq 0 ]] && grep -qxF "Exec=\"$SPECIAL_HOME/.local/bin/darky\"" "$SPECIAL_HOME/.local/share/applications/darky.desktop" && grep -qxF "TryExec=$SPECIAL_HOME/.local/bin/darky" "$SPECIAL_HOME/.local/share/applications/darky.desktop"'
SPACE_HOME="$TEST_TMP/home with spaces"
mkdir -p "$SPACE_HOME/portable"
cp "$ROOT/packaging/portable/install.sh" "$SPACE_HOME/portable/install.sh"
printf '#!/bin/sh\nexit 0\n' > "$SPACE_HOME/portable/darky"
chmod +x "$SPACE_HOME/portable/darky"
printf 'PNG' > "$SPACE_HOME/portable/darky.png"
printf 'PNG' > "$SPACE_HOME/portable/darky-128.png"
cp "$ROOT/packaging/common/darky.desktop.in" "$SPACE_HOME/portable/darky.desktop"
SPACE_RC=0
HOME="$SPACE_HOME" bash "$SPACE_HOME/portable/install.sh" >/dev/null 2>&1 || SPACE_RC=$?
ck "portable installer quotes HOME with spaces" '[[ $SPACE_RC -eq 0 ]] && grep -qxF "Exec=\"$SPACE_HOME/.local/bin/darky\"" "$SPACE_HOME/.local/share/applications/darky.desktop"'
PERCENT_HOME="$TEST_TMP/home-%percent"
mkdir -p "$PERCENT_HOME/portable"
cp "$ROOT/packaging/portable/install.sh" "$PERCENT_HOME/portable/install.sh"
printf '#!/bin/sh\nexit 0\n' > "$PERCENT_HOME/portable/darky"
chmod +x "$PERCENT_HOME/portable/darky"
printf 'PNG' > "$PERCENT_HOME/portable/darky.png"
printf 'PNG' > "$PERCENT_HOME/portable/darky-128.png"
cp "$ROOT/packaging/common/darky.desktop.in" "$PERCENT_HOME/portable/darky.desktop"
PERCENT_RC=0
HOME="$PERCENT_HOME" bash "$PERCENT_HOME/portable/install.sh" >/dev/null 2>&1 || PERCENT_RC=$?
ck "portable installer escapes literal percent in Exec" '[[ $PERCENT_RC -eq 0 ]] && grep -qxF "Exec=\"$TEST_TMP/home-%%percent/.local/bin/darky\"" "$PERCENT_HOME/.local/share/applications/darky.desktop"'
ck "portable installer leaves no desktop temp files" '! compgen -G "$SPECIAL_HOME/.local/share/applications/.darky.desktop.*" >/dev/null && ! compgen -G "$SPACE_HOME/.local/share/applications/.darky.desktop.*" >/dev/null && ! compgen -G "$PERCENT_HOME/.local/share/applications/.darky.desktop.*" >/dev/null'
REL_RC=0
HOME="relative/home" bash "$ROOT/packaging/portable/install.sh" >/dev/null 2>&1 || REL_RC=$?
EMPTY_RC=0
HOME="" bash "$ROOT/packaging/portable/install.sh" >/dev/null 2>&1 || EMPTY_RC=$?
ck "portable installer rejects empty or relative HOME" '[[ $REL_RC -ne 0 && $EMPTY_RC -ne 0 ]]'
ck "build/install scripts target native binary only" 'grep -q "target/release/darky" "$ROOT/scripts/install.sh" && grep -q "cargo build --release --locked -p darky" "$ROOT/scripts/install.sh" && ! grep -q "webkit\|Tauri\|npm\|src-tauri" "$ROOT/scripts/install.sh"'
ck "bump-version script is valid shell" 'bash -n "$ROOT/scripts/bump-version.sh" && grep -q "packaging/arch/PKGBUILD" "$ROOT/scripts/bump-version.sh" && grep -q "VERSION" "$ROOT/scripts/bump-version.sh"'
ck "workflow files test native Rust app and publish releases" 'grep -q "packaging/build-packages.sh" "$ROOT/.github/workflows/release.yml" && grep -q "contents: write" "$ROOT/.github/workflows/release.yml" && grep -q "uses: ./.github/workflows/ci.yml" "$ROOT/.github/workflows/release.yml" && grep -q "cargo test --workspace" "$ROOT/.github/workflows/ci.yml" && grep -q "target/release/darky" "$ROOT/.github/workflows/tests.yml" && ! grep -q "npm\|tauri\|webkit2gtk" "$ROOT/.github/workflows/tests.yml" "$ROOT/.github/workflows/release.yml"'


# ── new distro packaging definitions ──────────
check_new_versions() {
    python3 - "$ROOT" "$VERSION" <<'PY'
import pathlib, re, sys
root = pathlib.Path(sys.argv[1]); version = sys.argv[2]
checks = {}
checks["alpine APKBUILD"] = re.search(r"(?m)^pkgver=(\S+)$", (root / "packaging/alpine/APKBUILD").read_text()).group(1)
checks["void template"] = re.search(r"(?m)^version=(\S+)$", (root / "packaging/void/template").read_text()).group(1)
checks["solus package.yml"] = re.search(r"(?m)^version\s*:\s*(\S+)", (root / "packaging/solus/package.yml").read_text()).group(1)
checks["nix package.nix"] = re.search(r'(?m)^\s*version = "([^"]+)";', (root / "packaging/nix/package.nix").read_text()).group(1)
ebuilds = sorted(p.name for p in (root / "packaging/gentoo").glob("darky-*.ebuild"))
assert ebuilds == [f"darky-{version}.ebuild"], ebuilds
bad = {k: v for k, v in checks.items() if v != version}
if bad:
    print("new packaging version mismatch:", bad)
    sys.exit(1)
PY
}
ck "version consistent across new distro definitions" check_new_versions

check_new_definitions() {
    python3 - "$ROOT" "$VERSION" <<'PY'
import pathlib, re, struct, sys
root = pathlib.Path(sys.argv[1]); version = sys.argv[2]

apk = (root / "packaging/alpine/APKBUILD").read_text()
assert 'arch="x86_64 aarch64"' in apk
assert "pkgrel=0" in apk
assert 'source="$pkgname-$pkgver.tar.gz::https://github.com/amirx011/Darky/archive/refs/tags/v$pkgver.tar.gz"' in apk
assert 'builddir="$srcdir/Darky-$pkgver"' in apk
assert re.search(r'(?m)^sha512sums="[0-9a-f]{128}  darky-\$pkgver\.tar\.gz"$', apk), "APKBUILD sha512sums"
assert "SKIP" not in apk
for needle in [
    "wayland-libs-client", "wayland-libs-egl", "vulkan-loader",
    "hicolor-icon-theme", "fontconfig", "freetype", "cargo", "rust",
    "wayland-dev", "wayland-protocols", "vulkan-loader-dev",
]:
    assert needle in apk, needle
for fn in ["prepare()", "build()", "check()", "package()"]:
    assert fn in apk, fn
assert "cargo build --release --locked -p darky" in apk
assert "cargo test --workspace --locked" in apk
assert 'install -Dm755 target/release/darky "$pkgdir/usr/bin/darky"' in apk
assert "packaging/common/dev.darky.Darky.metainfo.xml" in apk
assert "packaging/common/darky.desktop.in" in apk
for size in ["32", "48", "128", "256", "512"]:
    assert "assets/icons/${size}x${size}.png" in apk, size
assert "webkit" not in apk.lower() and "tauri" not in apk.lower()

void = (root / "packaging/void/template").read_text()
assert re.search(r"(?m)^version=" + re.escape(version) + r"$", void)
assert "revision=1" in void and "build_style=cargo" in void
assert 'make_build_args="--package darky"' in void
assert 'make_install_args="--path crates/darky-app"' in void
assert 'distfiles="https://github.com/amirx011/Darky/archive/refs/tags/v${version}.tar.gz"' in void
assert re.search(r"(?m)^checksum=[0-9a-f]{64}$", void), "Void checksum"
assert "SKIP" not in void
assert "vlicense LICENSE" in void and "vdoc README.md" in void
assert "dev.darky.Darky.metainfo.xml" in void and "darky.desktop.in" in void
for dep in ["libwayland-client", "libxkbcommon", "vulkan-loader", "hicolor-icon-theme", "mesa", "freetype"]:
    assert dep in void, dep
assert "webkit" not in void.lower() and "tauri" not in void.lower()

solus = (root / "packaging/solus/package.yml").read_text()
assert re.search(r"(?m)^version\s*:\s*" + re.escape(version) + r"\s*$", solus)
assert re.search(
    r"https://github\.com/amirx011/Darky/archive/refs/tags/v" + re.escape(version) + r"\.tar\.gz : [0-9a-f]{64}",
    solus,
), "Solus source sha256"
assert "SKIP" not in solus
assert re.search(r"(?m)^component\s*:\s*system\.utils\s*$", solus)
assert "networking : true" in solus
for needle in [
    "setup      : |", "build      : |", "install    : |",
    "cargo fetch --locked", "cargo build --release --locked -p darky",
    "pkgconfig(wayland-client)", "vulkan-loader", "hicolor-icon-theme",
    "rust", "dev.darky.Darky.metainfo.xml", "darky.desktop.in",
]:
    assert needle in solus, needle
assert "webkit2gtk" not in solus.lower() and "webkitgtk" not in solus.lower()
assert "tauri" not in solus.lower()

ebuild = (root / f"packaging/gentoo/darky-{version}.ebuild").read_text()
assert "EAPI=8" in ebuild and "inherit cargo" in ebuild
assert 'KEYWORDS="amd64 arm64"' in ebuild
assert 'SRC_URI="https://github.com/amirx011/Darky/archive/refs/tags/v${PV}.tar.gz -> ${P}.tar.gz"' in ebuild
assert 'S="${WORKDIR}/Darky-${PV}"' in ebuild
for atom in [
    "gui-libs/wayland", "media-libs/vulkan-loader", "media-libs/mesa",
    "x11-themes/hicolor-icon-theme", "x11-libs/libxkbcommon",
]:
    assert atom in ebuild, atom
assert "cargo_src_compile -p darky" in ebuild
assert 'dobin "$(cargo_target_dir)/darky"' in ebuild
assert "dev.darky.Darky.metainfo.xml" in ebuild
assert "darky.desktop.in" in ebuild
assert "webkit" not in ebuild.lower() and "tauri" not in ebuild.lower()

nix = (root / "packaging/nix/package.nix").read_text()
assert re.search(r'(?m)^\s*version = "' + re.escape(version) + r'";', nix)
assert "rustPlatform.buildRustPackage" in nix
assert "cargoLock" in nix and "lockFile = ../../Cargo.lock;" in nix
assert "src = ../..;" in nix
assert 'cargoBuildFlags = [ "-p" "darky" ];' in nix
assert 'mainProgram = "darky";' in nix and "license = lib.licenses.gpl3Plus;" in nix
for dep in ["wayland", "libxkbcommon", "vulkan-loader", "libGL", "libEGL", "hicolor-icon-theme"]:
    assert dep in nix, dep
assert "dev.darky.Darky.metainfo.xml" in nix and "darky.desktop.in" in nix

assert 'dobin "$(cargo_target_dir)/darky"' in ebuild
assert "makeWrapper" in nix and "makeLibraryPath runtimeLibs" in nix and "postFixup" in nix

flake = (root / "packaging/nix/flake.nix").read_text()
for system in ["x86_64-linux", "aarch64-linux"]:
    assert f'"{system}"' in flake, system
assert "callPackage ./package.nix" in flake and "default = darky;" in flake

pkgbuild = (root / "packaging/arch/PKGBUILD").read_text()
assert "arch=('x86_64' 'aarch64')" in pkgbuild
srcinfo = (root / "packaging/arch/.SRCINFO").read_text()
arches = re.findall(r"(?m)^\tarch = (\S+)$", srcinfo)
assert arches == ["x86_64", "aarch64"], arches

spec = (root / "packaging/rpm/darky.spec").read_text()
assert "BuildArch" not in spec and "ExclusiveArch" not in spec
assert "%if 0%{?suse_version}" in spec
for needle in [
    "libwayland-client0", "(wayland or libwayland-client)", "vulkan-loader",
    "twelve", "colour", "Light, Dark and Follow system",
]:
    assert needle in spec, needle

meta = (root / "packaging/common/dev.darky.Darky.metainfo.xml").read_text()
for needle in ["twelve colour palettes", "six colour families", "Light, Dark and Follow system", "Breeze"]:
    assert needle in meta, needle

builder = (root / "packaging/build-packages.sh").read_text()
for needle in [
    'ALL_FORMATS="deb,rpm,arch,appimage,tarball,apk,xbps,ebuild,eopkg,nix"',
    "--arch", "--binary", "--skip-build", "--out", "--only",
    'gpkg) canon="ebuild"', 'nix|nar) canon="nix"',
    "DEB_ARCH=arm64", "RPM_ARCH=aarch64", "ARCH_PKG_ARCH=aarch64",
    "APPIMAGE_ARCH=aarch64", "APK_ARCH=aarch64", "NIX_SYSTEM=aarch64-linux",
    "APPIMAGE_TOOL_ARCH=x86_64", "APPIMAGE_TOOL_ARCH=aarch64",
    "ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0",
    "f0837e7448a0c1e4e650a93bb3e85802546e60654ef287576f46c71c126a9158",
    "run_writer apk", "run_writer xbps", "run_writer gpkg",
    "run_writer eopkg", "run_writer nar",
    "packaging/alpine/APKBUILD", "packaging/void/template",
    "packaging/solus/package.yml", "packaging/nix/package.nix",
    "packaging/gentoo",
]:
    assert needle in builder, needle
assert "write_apk" not in builder
assert "CKSUM" not in builder
assert "qemu" not in builder

writers = (root / "packaging/package-writers.py").read_text()
for needle in [
    "write_apk", "write_xbps", "write_eopkg", "write_gpkg", "write_nar",
    "LONG_DESCRIPTION", "pkgver = {version}-r0", "datahash",
    "props.plist", "files.plist", "metadata.xml", "install.tar.xz",
    "gpkg-1", "Manifest", "nix-archive-1",
    '"vulkan-loader"', '"libwayland-client>=0"', '"libxkbcommon>=0"',
]:
    assert needle in writers, needle
assert '<Dependency release=' not in writers
assert 'pf = f"darky-{version}"' in writers
assert '"PF": pf,' in writers
assert '"PVR": version,' in writers
assert "fmt=tarfile.PAX_FORMAT, exact=False" in writers

extras = (root / "crates/darky-legacy/src/extras.rs").read_text()
assert "fastfetch_arch" in extras and "fastfetch_deb_url" in extras
assert "fastfetch-linux-{arch}.deb" in extras
assert "fastfetch-linux-amd64.deb" not in extras

for name in ["main.png"]:
    data = (root / "docs/screenshots" / name).read_bytes()
    assert data[:8] == b"\x89PNG\r\n\x1a\n", name
    width, height = struct.unpack(">II", data[16:24])
    assert (width, height) == (980, 620), (name, width, height)
PY
}
ck "Alpine, Void, Gentoo, Solus and Nix definitions are complete" check_new_definitions

ck "new packaging shell files parse and writers compile" 'bash -n "$ROOT/packaging/alpine/APKBUILD" "$ROOT/packaging/void/template" "$ROOT/packaging/gentoo/darky-$VERSION.ebuild" && PYTHONPYCACHEPREFIX="$TEST_TMP/pycache" python3 -m py_compile "$ROOT/packaging/package-writers.py"'

# ── bump-version works on a throwaway copy of the metadata ──
BV="$TEST_TMP/bump-root"
mkdir -p "$BV/scripts" "$BV/docs" "$BV/packaging/arch" "$BV/packaging/common" \
    "$BV/packaging/alpine" "$BV/packaging/void" "$BV/packaging/solus" \
    "$BV/packaging/nix" "$BV/packaging/gentoo"
for crate in darky-app darky-core darky-term darky-render darky-legacy; do
    mkdir -p "$BV/crates/$crate"
    cp "$ROOT/crates/$crate/Cargo.toml" "$BV/crates/$crate/"
done
cp "$ROOT/scripts/bump-version.sh" "$BV/scripts/"
cp "$ROOT/VERSION" "$BV/VERSION"
cp "$ROOT/docs/DARKY-SKILL.md" "$BV/docs/"
for f in Cargo.lock packaging/arch/PKGBUILD packaging/arch/.SRCINFO \
    packaging/common/dev.darky.Darky.metainfo.xml \
    packaging/alpine/APKBUILD packaging/void/template \
    packaging/solus/package.yml packaging/nix/package.nix; do
    cp "$ROOT/$f" "$BV/$f"
done
cp "$ROOT"/packaging/gentoo/darky-*.ebuild "$BV/packaging/gentoo/"
old_version="$(tr -d '[:space:]' < "$ROOT/VERSION")"
out="$(bash "$BV/scripts/bump-version.sh" 9.8.7 2>&1)"; rc=$?
check_bump_tree() {
    python3 - "$BV" "$old_version" <<'PY'
import datetime, pathlib, re, sys
r = pathlib.Path(sys.argv[1]); old = sys.argv[2]; v = "9.8.7"
today = datetime.date.today().isoformat()
assert (r / "VERSION").read_text().strip() == v
for crate in ["darky-app", "darky-core", "darky-term", "darky-render", "darky-legacy"]:
    assert re.search(r"(?m)^version = \"9[.]8[.]7\"", (r / "crates" / crate / "Cargo.toml").read_text()), crate
for crate, deps in [("darky-app", ["darky-core", "darky-term", "darky-render"]), ("darky-render", ["darky-term"]), ("darky-legacy", ["darky-render"])]:
    toml = (r / "crates" / crate / "Cargo.toml").read_text()
    for dep in deps:
        assert re.search(r"^" + dep + r' = \{ path = "\.\./' + dep + r'", version = "9[.]8[.]7" \}$', toml, re.M), (crate, dep)
lock = (r / "Cargo.lock").read_text()
for package in ["darky", "darky-core", "darky-term", "darky-render", "darky-legacy"]:
    assert re.search(r"name = \"" + re.escape(package) + r"\"\nversion = \"9[.]8[.]7\"", lock), package
assert "pkgver=9.8.7" in (r / "packaging/arch/PKGBUILD").read_text()
assert "v9.8.7.tar.gz" in (r / "packaging/arch/PKGBUILD").read_text()
assert "pkgver = 9.8.7" in (r / "packaging/arch/.SRCINFO").read_text()
assert "darky-9.8.7.tar.gz::" in (r / "packaging/arch/.SRCINFO").read_text()
meta = (r / "packaging/common/dev.darky.Darky.metainfo.xml").read_text()
assert f'<release version="{v}" date="{today}">' in meta
assert f'<release version="{old}"' in meta
assert meta.index(f'<release version="{v}"') < meta.index(f'<release version="{old}"')
skill = (r / "docs/DARKY-SKILL.md").read_text()
assert re.search(r"(?m)^\s*version:\s*9[.]8[.]7\s*$", skill)
assert re.search(r"(?m)^\s*updated:\s*" + re.escape(today) + r"\s*$", skill)
apk = (r / "packaging/alpine/APKBUILD").read_text()
assert "pkgver=9.8.7" in apk
assert re.search(r"(?m)^sha512sums=\"[0-9a-f]{128}  darky-\$pkgver\.tar\.gz\"$", apk)
void = (r / "packaging/void/template").read_text()
assert "version=9.8.7" in void
assert re.search(r"(?m)^checksum=[0-9a-f]{64}$", void)
solus = (r / "packaging/solus/package.yml").read_text()
assert re.search(r"(?m)^version\s*:\s*9[.]8[.]7\s*$", solus)
assert "refs/tags/v9.8.7.tar.gz : 9" not in solus
assert re.search(r"refs/tags/v9[.]8[.]7[.]tar[.]gz : [0-9a-f]{64}", solus)
assert 'version = "9.8.7";' in (r / "packaging/nix/package.nix").read_text()
assert sorted(p.name for p in (r / "packaging/gentoo").glob("darky-*.ebuild")) == ["darky-9.8.7.ebuild"]
PY
}
ck "bump-version updates a throwaway metadata tree" '[[ $rc -eq 0 && "$out" == *"9.8.7"* ]] && check_bump_tree'
ck "bump-version renames the ebuild and reminds about checksums" '[[ "$out" == *"darky-9.8.7"* || "$out" == *"9.8.7"* ]] && [[ "$out" == *"Reminder"* && "$out" == *"checksum"* ]] && [ -f "$BV/packaging/gentoo/darky-9.8.7.ebuild" ] && [ ! -e "$BV/packaging/gentoo/darky-'"$old_version"'.ebuild" ]'
if bash "$BV/scripts/bump-version.sh" not-a-version >/dev/null 2>&1; then
    ck "bump-version rejects invalid versions" 'false'
else
    ck "bump-version rejects invalid versions" 'true'
fi

# Staged bump-version runs must not partially mutate the tree on failure.
BADV="$TEST_TMP/bump-invalid"
cp -a "$BV" "$BADV"
python3 - "$BADV/packaging/nix/package.nix" <<'PY'
import pathlib, sys
path = pathlib.Path(sys.argv[1])
text = path.read_text(encoding="utf-8")
assert 'version = "9.8.7";' in text
path.write_text(text.replace('version = "9.8.7";', 'version_missing = true;', 1), encoding="utf-8")
PY
cp -a "$BADV" "$TEST_TMP/bump-invalid-snap"
if bash "$BADV/scripts/bump-version.sh" 8.1.2 >/dev/null 2>&1; then
    ck "bump-version rejects a broken metadata tree without mutation" 'false'
else
    ck "bump-version rejects a broken metadata tree without mutation" 'diff -r "$BADV" "$TEST_TMP/bump-invalid-snap" >/dev/null && [ ! -e "$BADV/packaging/gentoo/darky-8.1.2.ebuild" ] && grep -qx "9.8.7" "$BADV/VERSION"'
fi
BADE="$TEST_TMP/bump-ebuilds"
cp -a "$BV" "$BADE"
cp "$BADE/packaging/gentoo/darky-9.8.7.ebuild" "$BADE/packaging/gentoo/darky-9.8.6.ebuild"
cp -a "$BADE" "$TEST_TMP/bump-ebuilds-snap"
if bash "$BADE/scripts/bump-version.sh" 8.1.2 >/dev/null 2>&1; then
    ck "bump-version refuses an ambiguous gentoo tree without mutation" 'false'
else
    ck "bump-version refuses an ambiguous gentoo tree without mutation" 'diff -r "$BADE" "$TEST_TMP/bump-ebuilds-snap" >/dev/null && [ ! -e "$BADE/packaging/gentoo/darky-8.1.2.ebuild" ] && grep -qx "9.8.7" "$BADE/VERSION"'
fi

# ── cross-arch package builder matrix (structural validation) ──
if [ "$(uname -m)" != "aarch64" ]; then
    out="$(bash "$ROOT/packaging/build-packages.sh" --arch aarch64 --out "$TEST_TMP/cross-out" --only tarball 2>&1)"; rc=$?
    ck "builder requires --binary for cross-arch source builds" '[[ $rc -eq 2 && "$out" == *"--binary"* ]]'
fi
pkg_tools=(python3 dpkg-deb rpmbuild rpm bsdtar tar zstd sha256sum)
missing_tools=()
for tool in "${pkg_tools[@]}"; do
    command -v "$tool" >/dev/null 2>&1 || missing_tools+=("$tool")
done
if [ "${#missing_tools[@]}" -gt 0 ]; then
    echo "skip: builder matrix (missing tools: ${missing_tools[*]})"
else
    BT="$TEST_TMP/buildtest"
    mkdir -p "$BT"
    printf '#!/bin/sh\nexit 0\n' > "$BT/fake-darky"
    chmod +x "$BT/fake-darky"
    cat > "$BT/fake-appimagetool" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
printf 'ARCH=%s ARGS=%s\n' "${ARCH:-}" "$*" >> "${APPIMAGE_FAKE_LOG:-/dev/null}"
out="${*: -1}"
printf 'FAKE-APPIMAGE %s\n' "${ARCH:-}" > "$out"
EOF
    chmod +x "$BT/fake-appimagetool"

    for arch in x86_64 aarch64; do
        outdir="$BT/out-$arch"
        log="$BT/appimage-$arch.log"
        : > "$log"
        APPIMAGETOOL="$BT/fake-appimagetool" APPIMAGE_FAKE_LOG="$log" \
            bash "$ROOT/packaging/build-packages.sh" \
                --arch "$arch" --binary "$BT/fake-darky" --out "$outdir" \
                > "$BT/build-$arch.log" 2>&1
        rc=$?
        if [ "$rc" -ne 0 ]; then cat "$BT/build-$arch.log"; fi
        ck "builder creates every format for $arch" '[[ $rc -eq 0 ]]'
        ck "artifacts validate for $arch" 'python3 "$ROOT/tests/validate_packages.py" --version "$VERSION" --arch "$arch" --out "$outdir" --appimage-log "$log" --fake-binary "$BT/fake-darky"'
    done

    envout="$BT/out-env-alias"
    DARKY_BIN="$BT/fake-darky" DARKY_OUT="$envout" \
        bash "$ROOT/packaging/build-packages.sh" --arch aarch64 --only "gpkg, nar" \
        > "$BT/env-alias.log" 2>&1
    rc=$?
    if [ "$rc" -ne 0 ]; then cat "$BT/env-alias.log"; fi
    ck "builder honors DARKY_BIN/DARKY_OUT and --only aliases" '[[ $rc -eq 0 ]] && grep -q "Gentoo GPKG package (aarch64 keywords)" "$BT/env-alias.log" && grep -q "Nix NAR (aarch64-linux)" "$BT/env-alias.log"'
    ck "alias build contains only gpkg and nar" 'python3 "$ROOT/tests/validate_packages.py" --version "$VERSION" --arch aarch64 --out "$envout" --formats ebuild,nix --fake-binary "$BT/fake-darky"'

    STALE_OUT="$BT/out-stale"
    mkdir -p "$STALE_OUT"
    printf 'stale\n' > "$STALE_OUT/darky_${VERSION}_amd64.deb"
    printf 'stale\n' > "$STALE_OUT/darky-0.0.1-linux-x86_64.tar.gz"
    bash "$ROOT/packaging/build-packages.sh" --arch x86_64 --binary "$BT/fake-darky" \
        --out "$STALE_OUT" --only tarball > "$BT/stale.log" 2>&1
    rc=$?
    if [ "$rc" -ne 0 ]; then cat "$BT/stale.log"; fi
    ck "builder checksums only freshly built artifacts" '[[ $rc -eq 0 ]] && python3 - "$STALE_OUT" "$VERSION" <<'"'"'PY'"'"'
import pathlib, sys
out = pathlib.Path(sys.argv[1]); version = sys.argv[2]
entries = [line for line in (out / "SHA256SUMS").read_text(encoding="utf-8").splitlines() if line.strip()]
fresh = f"darky-{version}-linux-x86_64.tar.gz"
assert len(entries) == 1, entries
assert entries[0].endswith("  " + fresh), entries
assert "darky_0.0.1" not in entries[0]
assert f"darky_{version}_amd64.deb" not in entries[0]
assert (out / fresh).is_file()
PY'

    out="$(bash "$ROOT/packaging/build-packages.sh" --arch riscv64 --only tarball 2>&1)"; rc=$?
    ck "builder rejects unsupported architectures" '[[ $rc -ne 0 && "$out" == *"unsupported architecture"* ]]'
    out="$(bash "$ROOT/packaging/build-packages.sh" --arch armv7 --only tarball 2>&1)"; rc=$?
    ck "builder rejects removed armv7l architecture" '[[ $rc -ne 0 && "$out" == *"unsupported architecture"* ]]'
    out="$(bash "$ROOT/packaging/build-packages.sh" --arch x86_64 --only flatpak 2>&1)"; rc=$?
    ck "builder rejects unknown formats" '[[ $rc -ne 0 && "$out" == *"unknown format"* ]]'
    out="$(bash "$ROOT/packaging/build-packages.sh" --help 2>&1)"; rc=$?
    ck "builder help documents every option" '[[ $rc -eq 0 && "$out" == *"--arch ARCH"* && "$out" == *"--only LIST"* && "$out" == *"host-native appimagetool"* ]]'
fi

# ── workflow guards ───────────────────────────
check_workflows() {
    python3 - "$ROOT" <<'PY'
import pathlib, re, sys
root = pathlib.Path(sys.argv[1])
tests = (root / ".github/workflows/tests.yml").read_text()
ci = (root / ".github/workflows/ci.yml").read_text()
release = (root / ".github/workflows/release.yml").read_text()

assert "python3 -m py_compile packaging/package-writers.py scripts/gen-icons.py tests/validate_packages.py" in tests
assert re.search(r"EmbarkStudios/cargo-deny-action@[0-9a-f]{40}\b", tests)
assert "command: check" in tests
assert "cargo install cargo-deny --locked" not in tests
assert "cargo build --release --locked -p darky-legacy" in tests
matrix = tests.split("desktop-terminal-matrix:", 1)[1].split("  distro-containers:", 1)[0]
assert re.search(r"dtolnay/rust-toolchain@[0-9a-f]{40}\b", matrix) and "cargo build --release --locked -p darky-legacy" in matrix
assert "packaging/alpine/APKBUILD" in tests and "packaging/void/template" in tests
assert "packaging/gentoo/*.ebuild" in tests
for tool in ["dpkg-dev", "rpm", "libarchive-tools", "zstd", "file"]:
    assert tool in tests, f"tests.yml unit job missing {tool}"
for distro, pm in [("gentoo/stage3", "emerge"), ("silkeh/solus", "eopkg"), ("nixos/nix", "nix")]:
    assert distro in tests and f"expect_pm: {pm}" in tests, distro
assert "gh release" not in tests

header, body = release.split("\njobs:", 1)
assert re.search(r"^on:\s*$", header, re.M), header
assert re.search(r"push:\s*\n\s*tags:\s*\[\"v\*\"\]", header), "release push trigger must be tag-only"
assert "workflow_dispatch:" in header
assert "branches" not in header
assert "workflow_run" not in release
assert "contents: write" in release
assert re.search(r"needs:\s*\[build\]", release)
assert "Check tag matches VERSION" in release
assert "already exists" in release and "gh release create" in release
assert "gh release upload" not in release and "gh release edit" not in release
assert "--clobber" not in release
for needle in [
    "arch: x86_64", "arch: aarch64",
    "x86_64-unknown-linux-gnu", "aarch64-unknown-linux-gnu",
    "gcc-aarch64-linux-gnu",
    "CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER",
    "pattern: packages-*", "darky-${version}-1.gpkg.tar",
    "sha256sum", "Expected 21 release assets",
    "build-essential",
]:
    assert needle in release, f"release.yml missing {needle}"
assert "uses: ./.github/workflows/ci.yml" in release
assert "cargo test --workspace" in ci
assert "packaging/build-packages.sh" in release
for forbidden in ["webkit2gtk", "npm", "tauri"]:
    assert forbidden not in tests and forbidden not in release
PY
}
ck "workflows cover multi-arch packaging and safe publishing" check_workflows

finish
