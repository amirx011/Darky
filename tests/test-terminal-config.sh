#!/usr/bin/env bash
# Darky config integration: installer presets, merge/retheme, app install and
# uninstall cleanup. Uses only throwaway $HOME directories.
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"
# Keep fake binaries first, but retain the directory of the runner's python3
# (Ubuntu's setup-python and hosted images may keep it outside /usr/bin).
PYTHON_DIR="$(dirname "$(command -v python3 2>/dev/null || printf '/usr/bin/python3')")"
export PATH="$ROOT/tests/fakebin:$PYTHON_DIR:/usr/local/bin:/usr/bin:/bin"

cfg_get() {
    python3 - "$1" "$2" <<'PY'
import json, sys
try:
    with open(sys.argv[1], encoding="utf-8") as fh:
        data = json.load(fh)
    value = data.get(sys.argv[2], "")
    if isinstance(value, bool):
        value = "true" if value else "false"
    print(value)
except Exception:
    print("")
PY
}

# ── preset helpers / CLI flag ─────────────────
newhome tc-presets
ck "resolve glass aliases" '[[ "$("$BIN" __test resolve-preset glass)" == glass && "$("$BIN" __test resolve-preset CLEAR)" == glass && "$("$BIN" __test resolve-preset opaque)" == solid && "$("$BIN" __test resolve-preset matte-glass)" == matte ]]'
ck "invalid preset rejected" '! "$BIN" __test resolve-preset neon >/dev/null 2>&1'
ck "preset names and opacities" '[[ "$("$BIN" __test preset-name matte)" == "Matte glass" && "$("$BIN" __test preset-opacity glass)" == 0.80 && "$("$BIN" __test preset-percent solid)" == 100 ]]'
read -r p o c < <("$BIN" __test parse-preset glass)
ck "parse_args --terminal-preset" '[[ "$p" == glass && "$o" == 0.80 && "$c" == 1 ]]'
read -r p o c < <("$BIN" __test parse-preset solid)
ck "parse_args --terminal-preset=value" '[[ "$p" == solid && "$o" == 1.0 ]]'

# ── fresh install writes defaults ─────────────
newhome tc-fresh
out="$("$BIN" __test choose-preset 2>&1)"; rc=$?
ck "non-interactive preset prompt uses matte" '[[ $rc -eq 0 && "$out" == *"Non-interactive"* && "$out" == *"PRESET=matte OPACITY=0.88"* ]]'
"$BIN" __test apply-config purple matte 0.88 0 >/dev/null 2>&1
CFG="$HOME/.config/darky/config.json"
ck "fresh config created" '[ -f "$CFG" ]'
ck "fresh config theme purple" '[[ "$(cfg_get "$CFG" theme)" == purple ]]'
ck "fresh config matte 0.88" '[[ "$(cfg_get "$CFG" preset)" == matte && "$(cfg_get "$CFG" opacity)" == 0.88 ]]'
ck "fresh config typography defaults" '[[ "$(cfg_get "$CFG" fontSize)" == 13 && "$(cfg_get "$CFG" lineHeight)" == 1.2 && "$(cfg_get "$CFG" padding)" == 14 && "$(cfg_get "$CFG" cursorStyle)" == block && "$(cfg_get "$CFG" cursorBlink)" == true ]]'
ck "fresh config default font follows system" '[[ "$(cfg_get "$CFG" fontFamily)" == monospace ]]'
ck "fresh config has no backup" '[ ! -f "${CFG}.darky-backup" ]'

# ── existing config: merge and preserve user settings ──
newhome tc-merge
CFG="$HOME/.config/darky/config.json"
mkdir -p "$(dirname "$CFG")"
cat > "$CFG" <<'EOF'
{
  "theme": "blue",
  "preset": "solid",
  "opacity": 1.0,
  "fontSize": 16,
  "shell": "/bin/zsh",
  "customKey": "keep-me"
}
EOF
cp "$CFG" "$TEST_TMP/tc-merge-original.json"
"$BIN" __test apply-config orange matte 0.88 0 >/dev/null 2>&1
ck "non-interactive update keeps existing look" '[[ "$(cfg_get "$CFG" preset)" == solid && "$(cfg_get "$CFG" opacity)" == 1.0 ]]'
ck "non-interactive update changes theme" '[[ "$(cfg_get "$CFG" theme)" == orange ]]'
ck "existing user settings preserved" '[[ "$(cfg_get "$CFG" fontSize)" == 16 && "$(cfg_get "$CFG" shell)" == /bin/zsh && "$(cfg_get "$CFG" customKey)" == keep-me ]]'
ck "missing font defaults to system monospace" '[[ "$(cfg_get "$CFG" fontFamily)" == monospace ]]'
ck "defaults filled for missing keys" '[[ "$(cfg_get "$CFG" lineHeight)" == 1.2 && "$(cfg_get "$CFG" cursorStyle)" == block ]]'
ck "original config backed up once" 'cmp -s "$CFG.darky-backup" "$TEST_TMP/tc-merge-original.json"'

"$BIN" __test apply-config orange glass 0.80 1 >/dev/null 2>&1
ck "explicit preset updates look" '[[ "$(cfg_get "$CFG" preset)" == glass && "$(cfg_get "$CFG" opacity)" == 0.8 ]]'
ck "explicit preset still preserves user settings" '[[ "$(cfg_get "$CFG" fontSize)" == 16 && "$(cfg_get "$CFG" shell)" == /bin/zsh && "$(cfg_get "$CFG" customKey)" == keep-me ]]'
ck "backup is not overwritten on re-run" 'cmp -s "$CFG.darky-backup" "$TEST_TMP/tc-merge-original.json"'

# explicit font family override is preserved across legacy retheme
newhome tc-font-override
CFG="$HOME/.config/darky/config.json"
mkdir -p "$(dirname "$CFG")"
printf '{"theme":"blue","fontFamily":"JetBrains Mono"}\n' > "$CFG"
printf 'theme blue\nfont_family JetBrains Mono\n' > "$HOME/.config/darky/darky.conf"
"$BIN" __test apply-config purple matte 0.88 0 >/dev/null 2>&1
ck "explicit font override kept in config" '[[ "$(cfg_get "$CFG" fontFamily)" == "JetBrains Mono" ]]'
ck "explicit font override kept in darky.conf" 'grep -qx "font_family JetBrains Mono" "$HOME/.config/darky/darky.conf"'

# darky.conf is edited in place: formatting, comments, unrelated lines and CRLF survive.
newhome tc-conf-format
CFG="$HOME/.config/darky/config.json"
mkdir -p "$(dirname "$CFG")"
printf '{"theme":"blue","fontFamily":"Fira Code"}\n' > "$CFG"
printf '# keep comment\r\n  color_theme   =  blue   # palette\r\npreset   = matte\r\nopacity\t= 0.88\r\nfontfamily   Fira Code  # font\r\nunrelated = keep\r\n' > "$HOME/.config/darky/darky.conf"
"$BIN" __test apply-config purple glass 0.80 1 >/dev/null 2>&1
ck "darky.conf formatting and CRLF preserved" 'python3 - "$HOME/.config/darky/darky.conf" <<'"'"'PY'"'"'
import sys
text = open(sys.argv[1], "rb").read().decode("utf-8")
expected = "# keep comment\r\n  color_theme   =  purple   # palette\r\npreset   = glass\r\nopacity\t= 0.8\r\nfontfamily   Fira Code  # font\r\nunrelated = keep\r\nmode dark\r\n"
if text != expected:
    print(repr(text))
    sys.exit(1)
PY'
before_inode="$(stat -c %i "$HOME/.config/darky/darky.conf")"
"$BIN" __test apply-config purple glass 0.80 1 >/dev/null 2>&1
ck "darky.conf no-op sync does not rewrite" '[[ "$(stat -c %i "$HOME/.config/darky/darky.conf")" == "$before_inode" ]]'

# missing keys are appended after existing content without disturbing comments
newhome tc-conf-append
CFG="$HOME/.config/darky/config.json"
mkdir -p "$(dirname "$CFG")"
printf '{"theme":"blue","fontFamily":"Fira Code"}\n' > "$CFG"
printf 'theme = blue\n# keep comment\n' > "$HOME/.config/darky/darky.conf"
"$BIN" __test apply-config purple glass 0.80 1 >/dev/null 2>&1
ck "darky.conf appends missing appearance keys" 'python3 - "$HOME/.config/darky/darky.conf" <<'"'"'PY'"'"'
import sys
text = open(sys.argv[1], encoding="utf-8").read()
expected = "theme = purple\n# keep comment\nmode dark\npreset glass\nopacity 0.8\nfont_family Fira Code\n"
if text != expected:
    print(repr(text))
    sys.exit(1)
PY'

# ── retheme updates theme even without legacy terminals ──
EMPTY_BIN="$TEST_TMP/empty-bin"
rm -rf "$EMPTY_BIN"; mkdir -p "$EMPTY_BIN"
newhome tc-retheme
CFG="$HOME/.config/darky/config.json"
mkdir -p "$(dirname "$CFG")"
cat > "$CFG" <<'EOF'
{
  "theme": "blue",
  "preset": "glass",
  "opacity": 0.8,
  "fontSize": 15,
  "shell": "/bin/bash",
  "customKey": "keep"
}
EOF
out="$(PATH="$EMPTY_BIN" "$BIN" --retheme --theme green 2>&1)"; rc=$?
ck "retheme completes with config only" '[[ $rc -eq 0 && "$out" == *"Theme switched to Darky Green."* ]]'
ck "retheme updates config theme" '[[ "$(cfg_get "$CFG" theme)" == green ]]'
ck "retheme preserves preset and custom settings" '[[ "$(cfg_get "$CFG" preset)" == glass && "$(cfg_get "$CFG" opacity)" == 0.8 && "$(cfg_get "$CFG" fontSize)" == 15 && "$(cfg_get "$CFG" customKey)" == keep ]]'

# no config and no terminal still warns cleanly
newhome tc-retheme-none
out="$(PATH="$EMPTY_BIN" "$BIN" --retheme --theme blue 2>&1)"; rc=$?
ck "retheme without config or terminal warns" '[[ $rc -eq 0 && "$out" == *"nothing to re-theme"* ]]'

# ── scripts/install.sh --no-build installs user files ──
newhome tc-app
TAPP="$TEST_TMP/tc-app"
rm -rf "$TAPP"
mkdir -p "$TAPP/scripts" "$TAPP/target/release" "$TAPP/packaging/common" "$TAPP/assets/icons"
cp "$ROOT/scripts/install.sh" "$ROOT/scripts/uninstall.sh" "$TAPP/scripts/"
cp "$ROOT/packaging/common/darky.desktop.in" "$TAPP/packaging/common/"
cp "$ROOT/assets/icons/128x128.png" "$ROOT/assets/icons/512x512.png" "$TAPP/assets/icons/"
printf '#!/bin/sh\necho fake darky\n' > "$TAPP/target/release/darky"
chmod +x "$TAPP/target/release/darky"
out="$(bash "$TAPP/scripts/install.sh" --no-build 2>&1)"; rc=$?
ck "scripts/install.sh --no-build succeeds" '[[ $rc -eq 0 && "$out" == *"Darky installed"* ]]'
ck "binary installed" '[ -x "$HOME/.local/bin/darky" ] && "$HOME/.local/bin/darky" | grep -q "fake darky"'
ck "desktop entry installed" '[ -f "$HOME/.local/share/applications/darky.desktop" ] && grep -qF "Exec=$HOME/.local/bin/darky" "$HOME/.local/share/applications/darky.desktop" && grep -qx "Name=Darky" "$HOME/.local/share/applications/darky.desktop" && ! grep -q "Darky Terminal" "$HOME/.local/share/applications/darky.desktop"'
ck "installer leaves no desktop temp files" '! compgen -G "$HOME/.local/share/applications/.darky.desktop.*" >/dev/null'
if command -v desktop-file-validate >/dev/null 2>&1; then
    ck "desktop entry validates" 'desktop-file-validate "$HOME/.local/share/applications/darky.desktop" >/dev/null'
else
    echo "skip: desktop-file-validate not installed"
fi
ck "icons installed" '[ -f "$HOME/.local/share/icons/hicolor/128x128/apps/darky.png" ] && [ -f "$HOME/.local/share/icons/hicolor/512x512/apps/darky.png" ]'
ck "installer has no Darky Terminal branding" '! grep -q "Darky Terminal" "$ROOT/scripts/install.sh"'
out="$(bash "$TAPP/scripts/install.sh" --uninstall 2>&1)"; rc=$?
ck "scripts/install.sh --uninstall removes app" '[[ $rc -eq 0 && ! -e "$HOME/.local/bin/darky" && ! -f "$HOME/.local/share/applications/darky.desktop" && ! -f "$HOME/.local/share/icons/hicolor/128x128/apps/darky.png" ]]'

# main installer helper installs a prebuilt binary without prompting
newhome tc-app-helper
mkdir -p "$TEST_TMP/tc-scriptdir/legacy" "$TEST_TMP/tc-scriptdir/scripts" "$TEST_TMP/tc-scriptdir/packaging/common" "$TEST_TMP/tc-scriptdir/assets/icons" "$TEST_TMP/tc-scriptdir/target/release"
cp "$ROOT/scripts/install.sh" "$TEST_TMP/tc-scriptdir/scripts/install.sh"
cp "$ROOT/packaging/common/darky.desktop.in" "$TEST_TMP/tc-scriptdir/packaging/common/"
cp "$ROOT/assets/icons/128x128.png" "$ROOT/assets/icons/512x512.png" "$TEST_TMP/tc-scriptdir/assets/icons/"
printf '#!/bin/sh\nexit 0\n' > "$TEST_TMP/tc-scriptdir/target/release/darky"
chmod +x "$TEST_TMP/tc-scriptdir/target/release/darky"
out="$("$BIN" __test install-app "$TEST_TMP/tc-scriptdir/legacy" </dev/null 2>&1)"; rc=$?
ck "installer helper installs prebuilt binary" '[[ $rc -eq 0 && "$out" == *"darky"* && -x "$HOME/.local/bin/darky" ]]'

# and a missing app build is skipped cleanly in headless mode
newhome tc-app-skip
out="$("$BIN" __test install-app "$TEST_TMP/tc-no-such" </dev/null 2>&1)"; rc=$?
ck "installer helper skips missing app safely" '[[ $rc -eq 0 && "$out" == *"skipping"* && ! -e "$HOME/.local/bin/darky" ]]'

# ── uninstall removes app + restores backed-up config ──
newhome tc-uninstall
CFG="$HOME/.config/darky/config.json"
mkdir -p "$(dirname "$CFG")" "$HOME/.local/bin" "$HOME/.local/share/applications" \
    "$HOME/.local/share/icons/hicolor/128x128/apps" "$HOME/.local/share/icons/hicolor/512x512/apps"
printf '{"theme":"original"}\n' > "$CFG.darky-backup"
printf '{"theme":"green","custom":"drop"}\n' > "$CFG"
printf '#!/bin/sh\n# could not save darky.conf DARKY_TERMINAL_CONFIG\n' > "$HOME/.local/bin/darky"
chmod +x "$HOME/.local/bin/darky"
printf '[Desktop Entry]\nExec=darky\n' > "$HOME/.local/share/applications/darky.desktop"
printf 'png' > "$HOME/.local/share/icons/hicolor/128x128/apps/darky.png"
printf 'png' > "$HOME/.local/share/icons/hicolor/512x512/apps/darky.png"
"$BIN" __test remove-terminal-app >/dev/null 2>&1
ck "uninstall restores previous terminal config" '[ -f "$CFG" ] && grep -qF "original" "$CFG" && [ ! -f "$CFG.darky-backup" ]'
ck "uninstall removes terminal app files" '[ ! -e "$HOME/.local/bin/darky" ] && [ ! -f "$HOME/.local/share/applications/darky.desktop" ] && [ ! -f "$HOME/.local/share/icons/hicolor/128x128/apps/darky.png" ] && [ ! -f "$HOME/.local/share/icons/hicolor/512x512/apps/darky.png" ]'

# without a backup the config dir is removed entirely
newhome tc-uninstall-fresh
CFG="$HOME/.config/darky/config.json"
mkdir -p "$(dirname "$CFG")"
printf '{"theme":"blue"}\n' > "$CFG"
"$BIN" __test remove-terminal-app >/dev/null 2>&1
ck "uninstall removes fresh terminal config dir" '[ ! -f "$CFG" ] && [ ! -d "$(dirname "$CFG")" ]'

# scripts/uninstall.sh removes symlinks themselves and never follows or recurses.
newhome tc-uninstall-symlink
mkdir -p "$HOME/real-target/keep" "$HOME/.local/bin" \
    "$HOME/.local/share/applications/darky.desktop" \
    "$HOME/.local/share/icons/hicolor/128x128/apps" \
    "$HOME/.local/share/icons/hicolor/512x512/apps"
printf 'keep\n' > "$HOME/real-target/keep/file"
printf 'sentinel\n' > "$HOME/real-target/sentinel"
printf 'inside dir\n' > "$HOME/.local/share/applications/darky.desktop/keep"
ln -s "$HOME/real-target" "$HOME/.local/bin/darky"
ln -s "$HOME/real-target/sentinel" "$HOME/.local/share/icons/hicolor/128x128/apps/darky.png"
ln -s "$HOME/real-target/keep/file" "$HOME/.local/share/icons/hicolor/512x512/apps/darky.png"
out="$(bash "$ROOT/scripts/uninstall.sh" 2>&1)"; rc=$?
ck "uninstall removes only files and symlinks without recursing" '[[ $rc -eq 0 && ! -L "$HOME/.local/bin/darky" && ! -L "$HOME/.local/share/icons/hicolor/128x128/apps/darky.png" && ! -L "$HOME/.local/share/icons/hicolor/512x512/apps/darky.png" && -d "$HOME/.local/share/applications/darky.desktop" ]] && grep -qx "inside dir" "$HOME/.local/share/applications/darky.desktop/keep" && grep -qx keep "$HOME/real-target/keep/file" && grep -qx sentinel "$HOME/real-target/sentinel"'

finish
