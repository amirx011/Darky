#!/usr/bin/env bash
# Darky Terminal config integration: installer presets, merge/retheme and
# uninstall cleanup. Uses only throwaway $HOME directories.
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"
export PATH="$ROOT/tests/fakebin:/usr/bin:/bin"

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
load_install
ck "resolve glass aliases" '[[ "$(resolve_terminal_preset glass)" == glass && "$(resolve_terminal_preset CLEAR)" == glass && "$(resolve_terminal_preset opaque)" == solid && "$(resolve_terminal_preset matte-glass)" == matte ]]'
ck "invalid preset rejected" '! resolve_terminal_preset neon >/dev/null 2>&1'
ck "preset names and opacities" '[[ "$(terminal_preset_name matte)" == "Matte glass" && "$(terminal_preset_opacity glass)" == 0.80 && "$(terminal_preset_percent solid)" == 100 ]]'
parse_args --terminal-preset glass >/dev/null 2>&1
ck "parse_args --terminal-preset" '[[ "$DARKY_TERMINAL_PRESET" == glass && "$DARKY_TERMINAL_OPACITY" == 0.80 && "$DARKY_TERMINAL_PRESET_CHOSEN" -eq 1 ]]'
parse_args --terminal-preset=solid >/dev/null 2>&1
ck "parse_args --terminal-preset=value" '[[ "$DARKY_TERMINAL_PRESET" == solid && "$DARKY_TERMINAL_OPACITY" == 1.0 ]]'

# ── fresh install writes defaults ─────────────
newhome tc-fresh
load_install
set_theme_palette purple
out="$(choose_terminal_preset </dev/null 2>&1)"; rc=$?
ck "non-interactive preset prompt uses matte" '[[ $rc -eq 0 && "$DARKY_TERMINAL_PRESET" == matte && "$DARKY_TERMINAL_OPACITY" == 0.88 && "$out" == *"Non-interactive"* ]]'
apply_darky_terminal_config full >/dev/null 2>&1
CFG="$HOME/.config/darky-terminal/config.json"
ck "fresh config created" '[ -f "$CFG" ]'
ck "fresh config theme purple" '[[ "$(cfg_get "$CFG" theme)" == purple ]]'
ck "fresh config matte 0.88" '[[ "$(cfg_get "$CFG" preset)" == matte && "$(cfg_get "$CFG" opacity)" == 0.88 ]]'
ck "fresh config typography defaults" '[[ "$(cfg_get "$CFG" fontSize)" == 13 && "$(cfg_get "$CFG" lineHeight)" == 1.2 && "$(cfg_get "$CFG" padding)" == 14 && "$(cfg_get "$CFG" cursorStyle)" == block && "$(cfg_get "$CFG" cursorBlink)" == true ]]'
ck "fresh config has no backup" '[ ! -f "${CFG}.darky-backup" ]'

# ── existing config: merge and preserve user settings ──
newhome tc-merge
load_install
set_theme_palette orange
CFG="$HOME/.config/darky-terminal/config.json"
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
DARKY_TERMINAL_PRESET="matte"
DARKY_TERMINAL_OPACITY="0.88"
DARKY_TERMINAL_PRESET_CHOSEN=0
apply_darky_terminal_config full >/dev/null 2>&1
ck "non-interactive update keeps existing look" '[[ "$(cfg_get "$CFG" preset)" == solid && "$(cfg_get "$CFG" opacity)" == 1.0 ]]'
ck "non-interactive update changes theme" '[[ "$(cfg_get "$CFG" theme)" == orange ]]'
ck "existing user settings preserved" '[[ "$(cfg_get "$CFG" fontSize)" == 16 && "$(cfg_get "$CFG" shell)" == /bin/zsh && "$(cfg_get "$CFG" customKey)" == keep-me ]]'
ck "defaults filled for missing keys" '[[ "$(cfg_get "$CFG" lineHeight)" == 1.2 && "$(cfg_get "$CFG" cursorStyle)" == block ]]'
ck "original config backed up once" 'cmp -s "$CFG.darky-backup" "$TEST_TMP/tc-merge-original.json"'

DARKY_TERMINAL_PRESET="glass"
DARKY_TERMINAL_OPACITY="0.80"
DARKY_TERMINAL_PRESET_CHOSEN=1
apply_darky_terminal_config full >/dev/null 2>&1
ck "explicit preset updates look" '[[ "$(cfg_get "$CFG" preset)" == glass && "$(cfg_get "$CFG" opacity)" == 0.8 ]]'
ck "explicit preset still preserves user settings" '[[ "$(cfg_get "$CFG" fontSize)" == 16 && "$(cfg_get "$CFG" shell)" == /bin/zsh && "$(cfg_get "$CFG" customKey)" == keep-me ]]'
ck "backup is not overwritten on re-run" 'cmp -s "$CFG.darky-backup" "$TEST_TMP/tc-merge-original.json"'

# ── retheme updates theme even without legacy terminals ──
newhome tc-retheme
load_install
set_theme_palette green
CFG="$HOME/.config/darky-terminal/config.json"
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
detect_terminals() { TERMINALS=(); }
detect_desktop() { DESKTOP="other"; }
detect_font_family() { DARKY_FONT_FAMILY="JetBrains Mono"; }
apply_desktop_glass() { return 0; }
apply_starship_palette() { return 0; }
darky_write_current_theme() { return 0; }
out="$(retheme_main 2>&1)"; rc=$?
ck "retheme completes with config only" '[[ $rc -eq 0 && "$out" == *"Theme switched to Darky Green."* ]]'
ck "retheme updates config theme" '[[ "$(cfg_get "$CFG" theme)" == green ]]'
ck "retheme preserves preset and custom settings" '[[ "$(cfg_get "$CFG" preset)" == glass && "$(cfg_get "$CFG" opacity)" == 0.8 && "$(cfg_get "$CFG" fontSize)" == 15 && "$(cfg_get "$CFG" customKey)" == keep ]]'

# no config and no terminal still warns cleanly
newhome tc-retheme-none
load_install
set_theme_palette blue
detect_terminals() { TERMINALS=(); }
detect_desktop() { DESKTOP="other"; }
detect_font_family() { DARKY_FONT_FAMILY="JetBrains Mono"; }
out="$(retheme_main 2>&1)"; rc=$?
ck "retheme without config or terminal warns" '[[ $rc -eq 0 && "$out" == *"nothing to re-theme"* ]]'

# ── terminal/install.sh --no-build installs user files ──
newhome tc-app
TAPP="$TEST_TMP/tc-terminal"
rm -rf "$TAPP"
mkdir -p "$TAPP/src-tauri/icons" "$TAPP/src-tauri/target/release"
cp "$ROOT/terminal/install.sh" "$TAPP/install.sh"
cp "$ROOT/terminal/src-tauri/icons/128x128.png" "$TAPP/src-tauri/icons/"
cp "$ROOT/terminal/src-tauri/icons/icon-512.png" "$TAPP/src-tauri/icons/"
printf '#!/bin/sh\necho fake darky-terminal\n' > "$TAPP/src-tauri/target/release/darky-terminal"
chmod +x "$TAPP/src-tauri/target/release/darky-terminal"
out="$(bash "$TAPP/install.sh" --no-build 2>&1)"; rc=$?
ck "terminal/install.sh --no-build succeeds" '[[ $rc -eq 0 && "$out" == *"Darky Terminal installed"* ]]'
ck "binary installed" '[ -x "$HOME/.local/bin/darky-terminal" ] && "$HOME/.local/bin/darky-terminal" | grep -q "fake darky-terminal"'
ck "desktop entry installed" '[ -f "$HOME/.local/share/applications/darky-terminal.desktop" ] && grep -qF "Exec=\"$HOME/.local/bin/darky-terminal\"" "$HOME/.local/share/applications/darky-terminal.desktop" && grep -qF "Name[fa]=ترمینال دارکی" "$HOME/.local/share/applications/darky-terminal.desktop"'
ck "icons installed" '[ -f "$HOME/.local/share/icons/hicolor/128x128/apps/darky-terminal.png" ] && [ -f "$HOME/.local/share/icons/hicolor/512x512/apps/darky-terminal.png" ]'

# main installer helper installs a prebuilt binary without prompting
newhome tc-app-helper
mkdir -p "$TEST_TMP/tc-scriptdir/terminal/src-tauri/target/release" "$TEST_TMP/tc-scriptdir/terminal/src-tauri/icons"
cp "$ROOT/terminal/install.sh" "$TEST_TMP/tc-scriptdir/terminal/install.sh"
cp "$ROOT/terminal/src-tauri/icons/128x128.png" "$ROOT/terminal/src-tauri/icons/icon-512.png" "$TEST_TMP/tc-scriptdir/terminal/src-tauri/icons/"
printf '#!/bin/sh\nexit 0\n' > "$TEST_TMP/tc-scriptdir/terminal/src-tauri/target/release/darky-terminal"
chmod +x "$TEST_TMP/tc-scriptdir/terminal/src-tauri/target/release/darky-terminal"
load_install
SCRIPT_DIR="$TEST_TMP/tc-scriptdir"
out="$(install_darky_terminal_app </dev/null 2>&1)"; rc=$?
ck "installer helper installs prebuilt binary" '[[ $rc -eq 0 && "$out" == *"darky-terminal"* && -x "$HOME/.local/bin/darky-terminal" ]]'

# and a missing app build is skipped cleanly in headless mode
newhome tc-app-skip
load_install
SCRIPT_DIR="$TEST_TMP/tc-no-such"
out="$(install_darky_terminal_app </dev/null 2>&1)"; rc=$?
ck "installer helper skips missing app safely" '[[ $rc -eq 0 && "$out" == *"skipping"* && ! -e "$HOME/.local/bin/darky-terminal" ]]'

# ── uninstall removes app + restores backed-up config ──
newhome tc-uninstall
CFG="$HOME/.config/darky-terminal/config.json"
mkdir -p "$(dirname "$CFG")" "$HOME/.local/bin" "$HOME/.local/share/applications" \
    "$HOME/.local/share/icons/hicolor/128x128/apps" "$HOME/.local/share/icons/hicolor/512x512/apps"
printf '{"theme":"original"}\n' > "$CFG.darky-backup"
printf '{"theme":"green","custom":"drop"}\n' > "$CFG"
printf '#!/bin/sh\n' > "$HOME/.local/bin/darky-terminal"
chmod +x "$HOME/.local/bin/darky-terminal"
printf '[Desktop Entry]\nExec=darky-terminal\n' > "$HOME/.local/share/applications/darky-terminal.desktop"
printf 'png' > "$HOME/.local/share/icons/hicolor/128x128/apps/darky-terminal.png"
printf 'png' > "$HOME/.local/share/icons/hicolor/512x512/apps/darky-terminal.png"
(
    source <(head -n -1 "$ROOT/uninstall.sh")
    ask() { return 0; }
    remove_darky_terminal >/dev/null 2>&1
)
ck "uninstall restores previous terminal config" '[ -f "$CFG" ] && grep -qF "original" "$CFG" && [ ! -f "$CFG.darky-backup" ]'
ck "uninstall removes terminal app files" '[ ! -e "$HOME/.local/bin/darky-terminal" ] && [ ! -f "$HOME/.local/share/applications/darky-terminal.desktop" ] && [ ! -f "$HOME/.local/share/icons/hicolor/128x128/apps/darky-terminal.png" ] && [ ! -f "$HOME/.local/share/icons/hicolor/512x512/apps/darky-terminal.png" ]'

# without a backup the config dir is removed entirely
newhome tc-uninstall-fresh
CFG="$HOME/.config/darky-terminal/config.json"
mkdir -p "$(dirname "$CFG")"
printf '{"theme":"blue"}\n' > "$CFG"
(
    source <(head -n -1 "$ROOT/uninstall.sh")
    ask() { return 0; }
    remove_darky_terminal >/dev/null 2>&1
)
ck "uninstall removes fresh terminal config dir" '[ ! -f "$CFG" ] && [ ! -d "$(dirname "$CFG")" ]'

finish
