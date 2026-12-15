#!/usr/bin/env bash
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"
fails=0
ck() { if ! eval "$2"; then echo "FAIL: $1"; fails=$((fails+1)); else echo "ok: $1"; fi; }
newhome() { H="$TEST_TMP/home-$1"; rm -rf "$H"; mkdir -p "$H"; export HOME="$H"; export DARKY_TEST_LOG="$H/test.log"; : > "$DARKY_TEST_LOG"; }
load() {
  source <(head -n -2 "$HOME/../DarkyRepo/install.sh" 2>/dev/null) 2>/dev/null || true
}
# use repo path directly
load_install() {
  source <(head -n -2 $ROOT/install.sh)
  source $ROOT/darky-terminal-state.sh
  DARKY_THEME_NAME="Darky Blue"
  DARKY_FONT_FAMILY="JetBrains Mono"
  set_theme_palette blue
}
export PATH="$ROOT/tests/fakebin:/usr/bin:/bin"

newhome writers
load_install
ck "detect all terminals" '[[ " ${TERMINALS[*]:-} " == *" kitty "* ]] || detect_terminals; [[ " ${TERMINALS[*]} " == *" kitty "* && " ${TERMINALS[*]} " == *" gnome-terminal "* && " ${TERMINALS[*]} " == *" st "* ]]'
# save state first (also tests backup works)
darky_save_terminal_state "${TERMINALS[@]}" >/dev/null
ck "state saved" '[ -f "$HOME/.config/darky-backup/terminal-state" ] && grep -q "^TERMINALS=.*kitty" "$HOME/.config/darky-backup/terminal-state"'

theme_kitty >/dev/null
ck "kitty glass" 'grep -qx "background_opacity    0.80" "$HOME/.config/kitty/darky.conf" && grep -qx "background_blur       8" "$HOME/.config/kitty/darky.conf"'

theme_alacritty >/dev/null
ck "alacritty glass blur>=0.13" 'grep -q "^opacity = 0.80$" "$HOME/.config/alacritty/darky.toml" && grep -q "^blur = true$" "$HOME/.config/alacritty/darky.toml"'
FAKE_ALACRITTY_VERSION=0.12.0 theme_alacritty >/dev/null
ck "alacritty no blur old" 'grep -q "^opacity = 0.80$" "$HOME/.config/alacritty/darky.toml" && ! grep -q "^blur = true$" "$HOME/.config/alacritty/darky.toml"'
FAKE_ALACRITTY_VERSION=0.13.0 theme_alacritty >/dev/null
ck "alacritty blur 0.13" 'grep -q "^blur = true$" "$HOME/.config/alacritty/darky.toml"'

mkdir -p "$HOME/.config/wezterm"
cat > "$HOME/.config/wezterm/wezterm.lua" <<'LUA'
local wezterm = require('wezterm')
local config = wezterm.config_builder()
return config
LUA
theme_wezterm >/dev/null
ck "wezterm glass + hook" 'grep -q "window_background_opacity = 0.80," "$HOME/.config/wezterm/darky.lua" && grep -q "window_background_opacity = darky.window_background_opacity" "$HOME/.config/wezterm/darky-hook.lua" && grep -q "darky-hook.lua" "$HOME/.config/wezterm/wezterm.lua"'
echo OLD > "$HOME/.config/wezterm/darky-hook.lua"
theme_wezterm >/dev/null
ck "wezterm hook refreshed on rerun" 'grep -q "window_background_opacity = darky.window_background_opacity" "$HOME/.config/wezterm/darky-hook.lua"'

theme_ghostty >/dev/null
ck "ghostty glass 1.1+" 'grep -qx "background-opacity = 0.80" "$HOME/.config/ghostty/darky.conf" && grep -qx "background-blur = true" "$HOME/.config/ghostty/darky.conf"'
FAKE_GHOSTTY_VERSION=1.0.1 theme_ghostty >/dev/null
ck "ghostty no blur old" 'grep -qx "background-opacity = 0.80" "$HOME/.config/ghostty/darky.conf" && ! grep -q "background-blur" "$HOME/.config/ghostty/darky.conf"'
FAKE_GHOSTTY_VERSION=2.0.0 theme_ghostty >/dev/null
ck "ghostty blur 2.0" 'grep -qx "background-blur = true" "$HOME/.config/ghostty/darky.conf"'

theme_foot >/dev/null
ck "foot glass 1.18" 'grep -qx "alpha=0.80" "$HOME/.config/foot/darky.ini" && grep -qx "blur=yes" "$HOME/.config/foot/darky.ini" && grep -qx "\[colors-dark\]" "$HOME/.config/foot/darky.ini"'
FAKE_FOOT_VERSION=1.17.2 theme_foot >/dev/null
ck "foot 1.17 section, no blur" '! grep -q "^blur=" "$HOME/.config/foot/darky.ini" && grep -qx "\[colors-dark\]" "$HOME/.config/foot/darky.ini" && grep -qx "alpha=0.80" "$HOME/.config/foot/darky.ini"'
FAKE_FOOT_VERSION=1.16.0 theme_foot >/dev/null
ck "foot 1.16 colors section no blur" 'grep -qx "\[colors\]" "$HOME/.config/foot/darky.ini" && ! grep -q "^blur=" "$HOME/.config/foot/darky.ini"'

theme_blackbox >/dev/null
ck "blackbox opacity set" 'grep -q "gsettings set com.raggesilver.BlackBox opacity uint32 80" "$DARKY_TEST_LOG"'
ck "blackbox prev opacity saved" 'grep -qx "BLACKBOX_PREV_OPACITY=uint32 100" "$HOME/.config/darky-backup/terminal-extras"'

theme_tilix >/dev/null
ck "tilix transparency set" 'grep -q "gsettings set com.gexperts.Tilix.Profile:/com/gexperts/Tilix/profiles/11111111-1111-1111-1111-111111111111/ background-transparency-percent int32 20" "$DARKY_TEST_LOG"'
ck "tilix prev transparency saved" 'grep -qx "TILIX_PREV_TRANSPARENCY=0" "$HOME/.config/darky-backup/terminal-extras"'

theme_gnome_terminal >/dev/null
ck "gnome transparency keys" 'grep -q "dconf write /org/gnome/terminal/legacy/profiles:/:.*/background-transparency-percent 20" "$DARKY_TEST_LOG" && grep -q "use-transparent-background true" "$DARKY_TEST_LOG"'

theme_xfce4_terminal >/dev/null
ck "xfce mode unset sentinel saved" 'grep -qx "XFCE_PREV_background_mode=__DARKY_UNSET__" "$HOME/.config/darky-backup/terminal-extras" && grep -qx "XFCE_PREV_background_darkness=__DARKY_UNSET__" "$HOME/.config/darky-backup/terminal-extras"'
ck "xfce transparent set" 'grep -q "background-mode -n -t string -s TERMINAL_BACKGROUND_TRANSPARENT" "$DARKY_TEST_LOG" && grep -q "background-darkness -n -t double -s 0.80" "$DARKY_TEST_LOG"'
# existing props test
newhome xfce-prev
load_install
xfconf-query -c xfce4-terminal -p /background-mode -n -t string -s TERMINAL_BACKGROUND_SOLID 2>/dev/null || true
# reset fake file? we called before load; PATH fake applies
rm -f "$HOME/.fake-xfconf"; mkdir -p "$HOME/.fake-xfconf"
xfconf-query -c xfce4-terminal -p /background-mode -n -t string -s TERMINAL_BACKGROUND_SOLID
xfconf-query -c xfce4-terminal -p /background-darkness -n -t double -s 1.0
theme_xfce4_terminal >/dev/null
ck "xfce prev values saved" 'grep -qx "XFCE_PREV_background_mode=TERMINAL_BACKGROUND_SOLID" "$HOME/.config/darky-backup/terminal-extras" && grep -qx "XFCE_PREV_background_darkness=1.0" "$HOME/.config/darky-backup/terminal-extras"'
ck "xfce existing props updated" '[[ "$(xfconf-query -c xfce4-terminal -p /background-mode)" == "TERMINAL_BACKGROUND_TRANSPARENT" && "$(xfconf-query -c xfce4-terminal -p /background-darkness)" == "0.80" ]]'

newhome terminator
load_install
theme_terminator >/dev/null
ck "terminator glass keys" 'grep -q "^background_type = transparent$" "$HOME/.config/terminator/config" && grep -q "^background_darkness = 0.80$" "$HOME/.config/terminator/config" && grep -q "^background_blur = True$" "$HOME/.config/terminator/config"'
ck "terminator created saved" 'grep -qx "TERMINATOR_CREATED=yes" "$HOME/.config/darky-backup/terminal-extras"'

theme_xterm >/dev/null
ck "urxvt alpha + depth" 'grep -q "^URxvt\*background: \[80\]#" "$HOME/.Xresources" && grep -q "^URxvt\*depth: 32$" "$HOME/.Xresources" && grep -q "^XTerm\*background: #" "$HOME/.Xresources"'

echo "FAILS=$fails"
exit $fails
