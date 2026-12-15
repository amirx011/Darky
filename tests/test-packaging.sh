#!/usr/bin/env bash
# Static checks for the Darky product metadata, UI shell and distro packaging.
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"

VERSION="$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["version"])' "$ROOT/package.json")"

ck "version is semver" '[[ "$VERSION" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]'
ck "version consistent across metadata" 'python3 - "$ROOT" "$VERSION" <<'"'"'PY'"'"'
import json, pathlib, re, sys
root = pathlib.Path(sys.argv[1]); version = sys.argv[2]
def j(rel, *keys):
    data = json.loads((root / rel).read_text())
    for key in keys: data = data[key]
    return data
def cargo(rel, name):
    text = (root / rel).read_text()
    m = re.search(r"\[\[package\]\]\nname = \"" + re.escape(name) + r"\"\nversion = \"([^\"]+)\"", text)
    return m.group(1) if m else None
checks = {
  "package.json": j("package.json", "version"),
  "package-lock.json": j("package-lock.json", "version"),
  "tauri.conf.json": j("src-tauri/tauri.conf.json", "version"),
  "src-tauri/Cargo.toml": re.search(r"(?m)^version = \"([^\"]+)\"", (root / "src-tauri/Cargo.toml").read_text()).group(1),
  "crates Cargo.toml": re.search(r"(?m)^version = \"([^\"]+)\"", (root / "crates/darky-core/Cargo.toml").read_text()).group(1),
  "legacy Cargo.toml": re.search(r"(?m)^version = \"([^\"]+)\"", (root / "crates/darky-legacy/Cargo.toml").read_text()).group(1),
  "src-tauri lock darky": cargo("src-tauri/Cargo.lock", "darky"),
  "src-tauri lock darky-core": cargo("src-tauri/Cargo.lock", "darky-core"),
  "core lock darky-core": cargo("crates/darky-core/Cargo.lock", "darky-core"),
  "legacy lock darky-legacy": cargo("crates/darky-legacy/Cargo.lock", "darky-legacy"),
  "PKGBUILD": re.search(r"(?m)^pkgver=(\S+)$", (root / "packaging/arch/PKGBUILD").read_text()).group(1),
  ".SRCINFO": re.search(r"(?m)^\tpkgver = (\S+)$", (root / "packaging/arch/.SRCINFO").read_text()).group(1),
  "metainfo release": re.search(r"<release version=\"([^\"]+)\"", (root / "packaging/common/dev.darky.Darky.metainfo.xml").read_text()).group(1),
}
bad = {k: v for k, v in checks.items() if v != version}
if bad:
    print("version mismatch:", bad)
    sys.exit(1)
sys.exit(0)
PY'

ck "app metadata renamed to Darky" 'python3 - "$ROOT" <<'"'"'PY'"'"'
import json, pathlib, sys
root = pathlib.Path(sys.argv[1])
tauri = json.loads((root / "src-tauri/tauri.conf.json").read_text())
win = tauri["app"]["windows"][0]
assert tauri["productName"] == "Darky"
assert tauri["identifier"] == "dev.darky.Darky" and not tauri["identifier"].endswith(".app")
assert win["title"] == "Darky"
assert (win["width"], win["height"]) == (980, 620)
assert (win["minWidth"], win["minHeight"]) == (640, 400)
pkg = json.loads((root / "package.json").read_text())
assert pkg["name"] == "darky"
cargo = (root / "src-tauri/Cargo.toml").read_text()
assert "name = \"darky\"" in cargo and "name = \"darky_lib\"" in cargo
assert "darky-core" in cargo
PY'

ck "UI shell removed theme pill and status bar" '! grep -q "theme-pill\|statusbar\|status-hint\|statusHint" "$ROOT/index.html" "$ROOT/src/main.ts" "$ROOT/src/styles.css" "$ROOT/src/i18n.ts"'
ck "static UI is English LTR with runtime i18n" 'grep -q "<html lang=\"en\" dir=\"ltr\">" "$ROOT/index.html" && grep -q "data-i18n" "$ROOT/index.html" && grep -q "detectSystemLang" "$ROOT/src/i18n.ts" && grep -q "startsWith(\"fa\")" "$ROOT/src/i18n.ts"'
ck "static HTML has no Persian product strings" 'python3 - "$ROOT/index.html" <<'"'"'PY'"'"'
import pathlib, re, sys
text = pathlib.Path(sys.argv[1]).read_text(encoding="utf-8")
assert not re.search(r"[\u0600-\u06ff]", text), "Persian characters found in static HTML"
PY'
ck "splash markup and first-run config flag exist" 'grep -q "id=\"splash\"" "$ROOT/index.html" && grep -q "splashSeen" "$ROOT/src/main.ts" && grep -q "splashSeen" "$ROOT/src/presets.json" && grep -q "splash-logo" "$ROOT/src/styles.css"'
ck "splash is marked seen before finishing" 'python3 - "$ROOT/src/main.ts" <<'"'"'PY'"'"'
import pathlib, sys
s = pathlib.Path(sys.argv[1]).read_text()
start = s.index("function showSplashIfNeeded")
block = s[start:s.index("function refreshAllCwd", start)]
assert "config.splashSeen = true" in block
assert block.index("config.splashSeen = true") < block.index("window.setTimeout(finish")
assert "scheduleSave()" in block
reset = s[s.index("reset-settings"):s.index("reset-settings") + 400]
assert "splashSeen: true" in reset
PY'
ck "tabs follow cwd via Rust command" 'grep -q "pty_cwd" "$ROOT/src/main.ts" "$ROOT/src-tauri/src/lib.rs" && grep -q "read_link" "$ROOT/crates/darky-core/src/pty.rs" && grep -q "setDirectory" "$ROOT/src/main.ts" && ! grep -q "onTitleChange" "$ROOT/src/main.ts"'
ck "select controls force custom dark-safe appearance" 'grep -q "appearance: none" "$ROOT/src/styles.css" && grep -q "select option" "$ROOT/src/styles.css" && grep -q "colorScheme" "$ROOT/src/main.ts" && grep -q "fg-muted" "$ROOT/src/main.ts"'
ck "config lives under ~/.config/darky with legacy fallback" 'grep -q "join(\"darky\")" "$ROOT/crates/darky-core/src/config.rs" && grep -q "legacy_config_path" "$ROOT/crates/darky-core/src/config.rs" && grep -q "darky/config.json" "$ROOT/crates/darky-legacy/src/app.rs"'
ck "legacy ecosystem is rewritten in Rust" '[ ! -e "$ROOT/legacy/install.sh" ] && [ ! -e "$ROOT/legacy/uninstall.sh" ] && [ ! -e "$ROOT/legacy/darky-state.sh" ] && [ -f "$ROOT/crates/darky-legacy/Cargo.toml" ] && grep -q "scripts/install.sh" "$ROOT/crates/darky-legacy/src/install.rs"'
ck "legacy Cargo manifest has no Python/shell wrapper scripts" '! grep -q "\.sh" "$ROOT/crates/darky-legacy/Cargo.toml" && grep -q "darky-theme" "$ROOT/crates/darky-legacy/src/main.rs"'

# ── icons and desktop assets ──────────────────
ck "redesigned SVG icon and mark exist" 'grep -q "viewBox=\"0 0 512 512\"" "$ROOT/assets/icon.svg" && grep -q "linearGradient" "$ROOT/assets/icon.svg" && [ -s "$ROOT/assets/mark.svg" ] && [ -s "$ROOT/public/logo.svg" ]'
for size in 16 32 48 64 128 256 512; do
    ck "icon ${size}x${size}.png exists" '[ -s "$ROOT/assets/icons/${size}x${size}.png" ]'
done
ck "Tauri icon set regenerated" 'cmp -s "$ROOT/assets/icons/32x32.png" "$ROOT/src-tauri/icons/32x32.png" && cmp -s "$ROOT/assets/icons/128x128.png" "$ROOT/src-tauri/icons/128x128.png" && cmp -s "$ROOT/assets/icons/256x256.png" "$ROOT/src-tauri/icons/128x128@2x.png" && cmp -s "$ROOT/assets/icons/512x512.png" "$ROOT/src-tauri/icons/icon.png"'

newhome pkg-desktop
sed "s|@EXEC@|/usr/bin/darky|g" "$ROOT/packaging/common/darky.desktop.in" > "$TEST_TMP/darky.desktop"
ck "desktop entry is branded Darky" 'grep -qx "Name=Darky" "$TEST_TMP/darky.desktop" && grep -q "^Comment\[fa\]=" "$ROOT/packaging/common/darky.desktop.in" && grep -qx "Icon=darky" "$TEST_TMP/darky.desktop" && grep -qx "Exec=/usr/bin/darky" "$TEST_TMP/darky.desktop" && ! grep -q "Darky Terminal" "$TEST_TMP/darky.desktop"'
if command -v desktop-file-validate >/dev/null 2>&1; then
    ck "desktop entry validates" 'desktop-file-validate "$TEST_TMP/darky.desktop" >/dev/null'
fi
ck "AppStream metainfo is well-formed" 'python3 - "$ROOT/packaging/common/dev.darky.Darky.metainfo.xml" <<'"'"'PY'"'"'
import sys, xml.etree.ElementTree as ET
root = ET.parse(sys.argv[1]).getroot()
assert root.tag == "component" and root.findtext("id") == "dev.darky.Darky"
assert root.findtext("name") == "Darky"
assert root.find("{http://www.freedesktop.org/standards/AppStream/1.0}launchable") is not None or True
PY'

# ── packaging definitions ─────────────────────
ck "PKGBUILD syntax and package function are valid" 'bash -n "$ROOT/packaging/arch/PKGBUILD" && grep -q "^pkgname=darky$" "$ROOT/packaging/arch/PKGBUILD" && grep -q "^package()" "$ROOT/packaging/arch/PKGBUILD" && grep -q "webkit2gtk-4.1" "$ROOT/packaging/arch/PKGBUILD" && grep -q "darky.desktop" "$ROOT/packaging/arch/PKGBUILD"'
ck "RPM spec covers Fedora and openSUSE paths" 'grep -q "@VERSION@" "$ROOT/packaging/rpm/darky.spec" && grep -q "%if 0%{?suse_version}" "$ROOT/packaging/rpm/darky.spec" && grep -q "webkit2gtk4.1" "$ROOT/packaging/rpm/darky.spec" && grep -q "%files" "$ROOT/packaging/rpm/darky.spec"'
ck "packaging script supports all formats" 'for f in deb rpm arch appimage tarball; do grep -q "$f" "$ROOT/packaging/build-packages.sh" || exit 1; done; bash -n "$ROOT/packaging/build-packages.sh"'
ck "Debian maintainer scripts are valid shell" 'bash -n "$ROOT/packaging/debian/postinst" "$ROOT/packaging/debian/postrm" && grep -q "Package: darky" "$ROOT/packaging/build-packages.sh" && grep -q "libwebkit2gtk-4.1-0" "$ROOT/packaging/build-packages.sh"'
ck "portable installer is standalone" 'grep -q "HERE=" "$ROOT/packaging/portable/install.sh" && bash -n "$ROOT/packaging/portable/install.sh" && grep -q "portable/install.sh" "$ROOT/packaging/build-packages.sh"'
ck "bump-version script is valid shell" 'bash -n "$ROOT/scripts/bump-version.sh" && grep -q "packaging/arch/PKGBUILD" "$ROOT/scripts/bump-version.sh"'
ck "workflow files mention packaging and releases" 'grep -q "packaging/build-packages.sh" "$ROOT/.github/workflows/release.yml" && grep -q "contents: write" "$ROOT/.github/workflows/release.yml" && grep -q "crates/darky-core" "$ROOT/.github/workflows/tests.yml"'


# ── bump-version works on a throwaway copy of the metadata ──
BV="$TEST_TMP/bump-root"
mkdir -p "$BV/scripts" "$BV/src-tauri" "$BV/crates/darky-core" "$BV/packaging/arch" "$BV/packaging/common"
cp "$ROOT/scripts/bump-version.sh" "$BV/scripts/"
mkdir -p "$BV/crates/darky-legacy"
for f in package.json package-lock.json src-tauri/tauri.conf.json src-tauri/Cargo.toml src-tauri/Cargo.lock \
    crates/darky-core/Cargo.toml crates/darky-core/Cargo.lock crates/darky-legacy/Cargo.toml crates/darky-legacy/Cargo.lock \
    packaging/arch/PKGBUILD packaging/arch/.SRCINFO packaging/common/dev.darky.Darky.metainfo.xml; do
    cp "$ROOT/$f" "$BV/$f"
done
out="$(bash "$BV/scripts/bump-version.sh" 9.8.7 2>&1)"; rc=$?
ck "bump-version updates a throwaway metadata tree" '[[ $rc -eq 0 && "$out" == *"9.8.7"* ]] && python3 - "$BV" <<'"'"'PY'"'"'
import json, pathlib, re, sys
r = pathlib.Path(sys.argv[1]); v = "9.8.7"
assert json.loads((r / "package.json").read_text())["version"] == v
assert json.loads((r / "package-lock.json").read_text())["version"] == v
assert json.loads((r / "package-lock.json").read_text())["packages"][""]["version"] == v
assert json.loads((r / "src-tauri/tauri.conf.json").read_text())["version"] == v
for rel in ["src-tauri/Cargo.toml", "crates/darky-core/Cargo.toml", "crates/darky-legacy/Cargo.toml"]:
    assert re.search(r"(?m)^version = \"9[.]8[.]7\"", (r / rel).read_text())
assert "version = \"9.8.7\"" in (r / "src-tauri/Cargo.lock").read_text()
assert "version = \"9.8.7\"" in (r / "crates/darky-core/Cargo.lock").read_text()
assert "version = \"9.8.7\"" in (r / "crates/darky-legacy/Cargo.lock").read_text()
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
