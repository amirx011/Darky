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

ck "terminal engine implements Kitty and VT protocols" 'grep -q "kitty_keyboard" "$ROOT/crates/darky-term/src/terminal.rs" && grep -q "KITTY_KB_ASSOCIATED_TEXT" "$ROOT/crates/darky-term/src/terminal.rs" && grep -q "handle_apc" "$ROOT/crates/darky-term/src/terminal.rs" && grep -q "decode_png" "$ROOT/crates/darky-term/src/kitty_graphics.rs" && grep -q "UnderlineStyle::Curly" "$ROOT/crates/darky-term/src/terminal.rs" && grep -q "\"8\" =>" "$ROOT/crates/darky-term/src/terminal.rs" && grep -q "\"52\" =>" "$ROOT/crates/darky-term/src/terminal.rs" && grep -q "\"133\" =>" "$ROOT/crates/darky-term/src/terminal.rs"'
ck "renderer draws text directly through wgpu and glyphon" 'grep -q "glyphon" "$ROOT/crates/darky-render/src/renderer.rs" && grep -q "wgpu" "$ROOT/crates/darky-render/src/renderer.rs" && grep -q "clip" "$ROOT/crates/darky-render/src/shaders.rs" && grep -q "Rgba8UnormSrgb" "$ROOT/crates/darky-render/src/renderer.rs"'
ck "native UI keeps features, settings and locale laws" 'grep -q "settings_open" "$ROOT/crates/darky-app/src/main.rs" && grep -q "splash" "$ROOT/crates/darky-app/src/main.rs" && grep -q "detect_system_lang\|detect_lang\|LANG" "$ROOT/crates/darky-app/src/i18n.rs" && grep -q "starts_with(\"fa\")\|starts_with(\"fa\")" "$ROOT/crates/darky-app/src/i18n.rs" && grep -q "cwd" "$ROOT/crates/darky-app/src/main.rs" && grep -q "tooltip" "$ROOT/crates/darky-app/src/ui.rs"'
ck "appearance modes, twelve colour tables and legacy link are wired" 'python3 - "$ROOT" <<'"'"'PY'"'"'
import json, pathlib, re, sys
root = pathlib.Path(sys.argv[1])
presets = json.loads((root / "assets/presets.json").read_text())
assert presets["defaults"]["mode"] == "system"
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
assert "https://github.com/amirx011/Darky-legacy" in ui and "HitAction::Mode" in ui
assert (root / "scripts/gen-icons.py").is_file()
readme = (root / "README.md").read_text()
assert "github.com/amirx011/Darky-legacy" in readme
PY'
ck "appearance module detects portal, gsettings and KDE preferences" 'grep -q "org.freedesktop.appearance" "$ROOT/crates/darky-app/src/appearance.rs" && grep -q "org.gnome.desktop.interface" "$ROOT/crates/darky-app/src/appearance.rs" && grep -q "kdeglobals" "$ROOT/crates/darky-app/src/appearance.rs" && grep -q "parse_portal_color_scheme\|parse_kde_background_normal" "$ROOT/crates/darky-app/src/appearance.rs" && grep -q "SystemAppearance" "$ROOT/crates/darky-app/src/appearance.rs"'

# ── icons and desktop assets ──────────────────
ck "redesigned SVG icon and mark exist" 'grep -q "viewBox=\"0 0 512 512\"" "$ROOT/assets/icon.svg" && grep -q "linearGradient" "$ROOT/assets/icon.svg" && [ -s "$ROOT/assets/mark.svg" ]'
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
ck "build/install scripts target native binary only" 'grep -q "target/release/darky" "$ROOT/scripts/install.sh" && grep -q "cargo build --release --locked -p darky" "$ROOT/scripts/install.sh" && ! grep -q "webkit\|Tauri\|npm\|src-tauri" "$ROOT/scripts/install.sh"'
ck "bump-version script is valid shell" 'bash -n "$ROOT/scripts/bump-version.sh" && grep -q "packaging/arch/PKGBUILD" "$ROOT/scripts/bump-version.sh" && grep -q "VERSION" "$ROOT/scripts/bump-version.sh"'
ck "workflow files test native Rust app and publish releases" 'grep -q "packaging/build-packages.sh" "$ROOT/.github/workflows/release.yml" && grep -q "contents: write" "$ROOT/.github/workflows/release.yml" && grep -q "cargo test --workspace" "$ROOT/.github/workflows/release.yml" && grep -q "cargo test --workspace" "$ROOT/.github/workflows/tests.yml" && grep -q "target/release/darky" "$ROOT/.github/workflows/tests.yml" && ! grep -q "npm\|tauri\|webkit2gtk" "$ROOT/.github/workflows/tests.yml" "$ROOT/.github/workflows/release.yml"'


# ── bump-version works on a throwaway copy of the metadata ──
BV="$TEST_TMP/bump-root"
mkdir -p "$BV/scripts" "$BV/packaging/arch" "$BV/packaging/common"
for crate in darky-app darky-core darky-term darky-render darky-legacy; do
    mkdir -p "$BV/crates/$crate"
    cp "$ROOT/crates/$crate/Cargo.toml" "$BV/crates/$crate/"
done
cp "$ROOT/scripts/bump-version.sh" "$BV/scripts/"
cp "$ROOT/VERSION" "$BV/VERSION"
for f in Cargo.lock packaging/arch/PKGBUILD packaging/arch/.SRCINFO packaging/common/dev.darky.Darky.metainfo.xml; do
    cp "$ROOT/$f" "$BV/$f"
done
out="$(bash "$BV/scripts/bump-version.sh" 9.8.7 2>&1)"; rc=$?
ck "bump-version updates a throwaway metadata tree" '[[ $rc -eq 0 && "$out" == *"9.8.7"* ]] && python3 - "$BV" <<'"'"'PY'"'"'
import pathlib, re, sys
r = pathlib.Path(sys.argv[1]); v = "9.8.7"
assert (r / "VERSION").read_text().strip() == v
for crate in ["darky-app", "darky-core", "darky-term", "darky-render", "darky-legacy"]:
    assert re.search(r"(?m)^version = \"9[.]8[.]7\"", (r / "crates" / crate / "Cargo.toml").read_text()), crate
lock = (r / "Cargo.lock").read_text()
for package in ["darky", "darky-core", "darky-term", "darky-render", "darky-legacy"]:
    assert re.search(r"name = \"" + re.escape(package) + r"\"\nversion = \"9[.]8[.]7\"", lock), package
assert "pkgver=9.8.7" in (r / "packaging/arch/PKGBUILD").read_text()
assert "v9.8.7.tar.gz" in (r / "packaging/arch/PKGBUILD").read_text()
assert "pkgver = 9.8.7" in (r / "packaging/arch/.SRCINFO").read_text()
assert "darky-9.8.7.tar.gz::" in (r / "packaging/arch/.SRCINFO").read_text()
assert "<release version=\"9.8.7\"" in (r / "packaging/common/dev.darky.Darky.metainfo.xml").read_text()
PY'
if bash "$BV/scripts/bump-version.sh" not-a-version >/dev/null 2>&1; then
    ck "bump-version rejects invalid versions" 'false'
else
    ck "bump-version rejects invalid versions" 'true'
fi

finish
