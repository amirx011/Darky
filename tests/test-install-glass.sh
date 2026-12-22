#!/usr/bin/env bash
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"
export PATH="$ROOT/tests/fakebin:/usr/bin:/bin"

newhome writers
terms="$("$BIN" __test detect-terminals | tr '\n' ' ')"
ck "detect all terminals" '[[ " $terms " == *" gnome-terminal "* && " $terms " == *" st "* ]]'
# save state first (also tests backup works)
"$BIN" __test save-terminal-state $terms >/dev/null
ck "state saved" '[ -f "$HOME/.config/darky-backup/terminal-state" ] && grep -q "^TERMINALS=.*gnome-terminal" "$HOME/.config/darky-backup/terminal-state"'

"$BIN" __test theme-writer alacritty >/dev/null
ck "alacritty glass blur>=0.13" 'grep -q "^opacity = 0.88$" "$HOME/.config/alacritty/darky.toml" && grep -q "^blur = true$" "$HOME/.config/alacritty/darky.toml"'
FAKE_ALACRITTY_VERSION=0.12.0 "$BIN" __test theme-writer alacritty >/dev/null
ck "alacritty no blur old" 'grep -q "^opacity = 0.88$" "$HOME/.config/alacritty/darky.toml" && ! grep -q "^blur = true$" "$HOME/.config/alacritty/darky.toml"'
FAKE_ALACRITTY_VERSION=0.13.0 "$BIN" __test theme-writer alacritty >/dev/null
ck "alacritty blur 0.13" 'grep -q "^blur = true$" "$HOME/.config/alacritty/darky.toml"'

mkdir -p "$HOME/.config/wezterm"
cat > "$HOME/.config/wezterm/wezterm.lua" <<'LUA'
local wezterm = require('wezterm')
local config = wezterm.config_builder()
return config
LUA
"$BIN" __test theme-writer wezterm >/dev/null
ck "wezterm glass + hook" 'grep -q "window_background_opacity = 0.88," "$HOME/.config/wezterm/darky.lua" && grep -q "window_background_opacity = darky.window_background_opacity" "$HOME/.config/wezterm/darky-hook.lua" && grep -q "darky-hook.lua" "$HOME/.config/wezterm/wezterm.lua"'
echo OLD > "$HOME/.config/wezterm/darky-hook.lua"
"$BIN" __test theme-writer wezterm >/dev/null
ck "wezterm hook refreshed on rerun" 'grep -q "window_background_opacity = darky.window_background_opacity" "$HOME/.config/wezterm/darky-hook.lua"'

"$BIN" __test theme-writer ghostty >/dev/null
ck "ghostty glass 1.1+" 'grep -qx "background-opacity = 0.88" "$HOME/.config/ghostty/darky.conf" && grep -qx "background-blur = true" "$HOME/.config/ghostty/darky.conf"'
FAKE_GHOSTTY_VERSION=1.0.1 "$BIN" __test theme-writer ghostty >/dev/null
ck "ghostty no blur old" 'grep -qx "background-opacity = 0.88" "$HOME/.config/ghostty/darky.conf" && ! grep -q "background-blur" "$HOME/.config/ghostty/darky.conf"'
FAKE_GHOSTTY_VERSION=2.0.0 "$BIN" __test theme-writer ghostty >/dev/null
ck "ghostty blur 2.0" 'grep -qx "background-blur = true" "$HOME/.config/ghostty/darky.conf"'

"$BIN" __test theme-writer foot >/dev/null
ck "foot glass 1.18" 'grep -qx "alpha=0.88" "$HOME/.config/foot/darky.ini" && grep -qx "blur=yes" "$HOME/.config/foot/darky.ini" && grep -qx "\[colors-dark\]" "$HOME/.config/foot/darky.ini"'
FAKE_FOOT_VERSION=1.17.2 "$BIN" __test theme-writer foot >/dev/null
ck "foot 1.17 section, no blur" '! grep -q "^blur=" "$HOME/.config/foot/darky.ini" && grep -qx "\[colors-dark\]" "$HOME/.config/foot/darky.ini" && grep -qx "alpha=0.88" "$HOME/.config/foot/darky.ini"'
FAKE_FOOT_VERSION=1.16.0 "$BIN" __test theme-writer foot >/dev/null
ck "foot 1.16 colors section no blur" 'grep -qx "\[colors\]" "$HOME/.config/foot/darky.ini" && ! grep -q "^blur=" "$HOME/.config/foot/darky.ini"'

"$BIN" __test theme-writer blackbox >/dev/null
ck "blackbox opacity set" 'grep -q "gsettings set com.raggesilver.BlackBox opacity uint32 88" "$DARKY_TEST_LOG"'
ck "blackbox prev opacity saved" 'grep -qx "BLACKBOX_PREV_OPACITY=uint32 100" "$HOME/.config/darky-backup/terminal-extras"'

"$BIN" __test theme-writer tilix >/dev/null
ck "tilix transparency set" 'grep -q "gsettings set com.gexperts.Tilix.Profile:/com/gexperts/Tilix/profiles/11111111-1111-1111-1111-111111111111/ background-transparency-percent int32 12" "$DARKY_TEST_LOG"'
ck "tilix prev transparency saved" 'grep -qx "TILIX_PREV_TRANSPARENCY=0" "$HOME/.config/darky-backup/terminal-extras"'

"$BIN" __test theme-writer gnome-terminal >/dev/null
ck "gnome transparency keys" 'grep -q "dconf write /org/gnome/terminal/legacy/profiles:/:.*/background-transparency-percent 12" "$DARKY_TEST_LOG" && grep -q "use-transparent-background true" "$DARKY_TEST_LOG"'

"$BIN" __test theme-writer xfce4-terminal >/dev/null
ck "xfce mode unset sentinel saved" 'grep -qx "XFCE_PREV_background_mode=__DARKY_UNSET__" "$HOME/.config/darky-backup/terminal-extras" && grep -qx "XFCE_PREV_background_darkness=__DARKY_UNSET__" "$HOME/.config/darky-backup/terminal-extras"'
ck "xfce transparent set" 'grep -q "background-mode -n -t string -s TERMINAL_BACKGROUND_TRANSPARENT" "$DARKY_TEST_LOG" && grep -q "background-darkness -n -t double -s 0.88" "$DARKY_TEST_LOG"'

# existing props test
newhome xfce-prev
mkdir -p "$HOME/.fake-xfconf"
xfconf-query -c xfce4-terminal -p /background-mode -n -t string -s TERMINAL_BACKGROUND_SOLID
xfconf-query -c xfce4-terminal -p /background-darkness -n -t double -s 1.0
"$BIN" __test theme-writer xfce4-terminal >/dev/null
ck "xfce prev values saved" 'grep -qx "XFCE_PREV_background_mode=TERMINAL_BACKGROUND_SOLID" "$HOME/.config/darky-backup/terminal-extras" && grep -qx "XFCE_PREV_background_darkness=1.0" "$HOME/.config/darky-backup/terminal-extras"'
ck "xfce existing props updated" '[[ "$(xfconf-query -c xfce4-terminal -p /background-mode)" == "TERMINAL_BACKGROUND_TRANSPARENT" && "$(xfconf-query -c xfce4-terminal -p /background-darkness)" == "0.88" ]]'

newhome terminator
"$BIN" __test theme-writer terminator >/dev/null
ck "terminator glass keys" 'grep -q "^background_type = transparent$" "$HOME/.config/terminator/config" && grep -q "^background_darkness = 0.88$" "$HOME/.config/terminator/config" && grep -q "^background_blur = True$" "$HOME/.config/terminator/config"'
ck "terminator created saved" 'grep -qx "TERMINATOR_CREATED=yes" "$HOME/.config/darky-backup/terminal-extras"'

# existing Terminator config is updated in place, preserving comments/CRLF/order
newhome terminator-existing
mkdir -p "$HOME/.config/terminator"
printf '[global_config]\r\n  title = keep\r\n\r\n[profiles]\r\n  [[default]]\r\n    background_color = "#111111"  # old bg\r\n    font = Ubuntu Mono 12\r\n  [[other]]\r\n    background_type = solid\r\n' > "$HOME/.config/terminator/config"
cp "$HOME/.config/terminator/config" "$TEST_TMP/terminator-original"
out="$("$BIN" __test theme-writer terminator 2>&1)"; rc=$?
ck "terminator existing config updated" '[[ $rc -eq 0 && "$out" == *"Terminator:"* ]]'
ck "terminator keeps formatting, comments, CRLF and other profiles" 'python3 - "$HOME/.config/terminator/config" <<'"'"'PY'"'"'
import sys
text = open(sys.argv[1], "rb").read().decode("utf-8")
if "\n" in text.replace("\r\n", ""):
    print("found bare LF")
    sys.exit(1)
for needle in [
    "[global_config]\r\n  title = keep\r\n",
    "    background_color = \"#151C24\"  # old bg\r\n",
    "    font = Ubuntu Mono 12\r\n",
    "  [[other]]\r\n    background_type = solid\r\n",
    "    background_type = transparent\r\n",
    "    background_darkness = 0.88\r\n",
    "    background_blur = True\r\n",
]:
    if needle not in text:
        print("missing", repr(needle))
        sys.exit(1)
if text.count("background_color =") != 1:
    print("duplicate background_color")
    sys.exit(1)
PY'
ck "terminator existing config backed up once" 'cmp -s "$HOME/.config/terminator/config.darky-backup" "$TEST_TMP/terminator-original"'
inode_before="$(stat -c %i "$HOME/.config/terminator/config")"
"$BIN" __test theme-writer terminator >/dev/null 2>&1
ck "terminator rerun is a no-op without rewrite" '[[ "$(stat -c %i "$HOME/.config/terminator/config")" == "$inode_before" ]] && cmp -s "$HOME/.config/terminator/config.darky-backup" "$TEST_TMP/terminator-original"'

# missing [profiles] and [[default]] sections are inserted without touching existing lines
newhome terminator-sections
mkdir -p "$HOME/.config/terminator"
printf '[global_config]\n  title = keep\n' > "$HOME/.config/terminator/config"
"$BIN" __test theme-writer terminator >/dev/null 2>&1
ck "terminator inserts missing profiles and default" 'grep -qx "\[global_config\]" "$HOME/.config/terminator/config" && grep -qx "  title = keep" "$HOME/.config/terminator/config" && grep -qx "\[profiles\]" "$HOME/.config/terminator/config" && grep -qx "\[\[default\]\]" "$HOME/.config/terminator/config" && grep -qx "background_type = transparent" "$HOME/.config/terminator/config"'
newhome terminator-default
mkdir -p "$HOME/.config/terminator"
printf '[profiles]\n[[other]]\nbackground_type = solid\n' > "$HOME/.config/terminator/config"
"$BIN" __test theme-writer terminator >/dev/null 2>&1
ck "terminator inserts default subsection before other" 'python3 - "$HOME/.config/terminator/config" <<'"'"'PY'"'"'
import sys
lines = open(sys.argv[1], encoding="utf-8").read().splitlines()
default = lines.index("[[default]]")
other = lines.index("[[other]]")
assert default < other
assert "background_color = " in "\n".join(lines[default:other])
assert lines[other + 1] == "background_type = solid"
PY'

"$BIN" __test theme-writer xterm >/dev/null
ck "urxvt alpha + depth" 'grep -q "^URxvt\*background: \[88\]#" "$HOME/.Xresources" && grep -q "^URxvt\*depth: 32$" "$HOME/.Xresources" && grep -q "^XTerm\*background: #" "$HOME/.Xresources"'

finish
