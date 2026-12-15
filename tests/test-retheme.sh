#!/usr/bin/env bash
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"
fails=0
ck() { if ! eval "$2"; then echo "FAIL: $1"; fails=$((fails+1)); else echo "ok: $1"; fi; }
newhome() { H="$TEST_TMP/home-$1"; rm -rf "$H"; mkdir -p "$H"; export HOME="$H"; export DARKY_TEST_LOG="$H/test.log"; : > "$DARKY_TEST_LOG"; }
source_retheme() {
  source <(head -n -2 $ROOT/install.sh)
  source $ROOT/darky-terminal-state.sh
  SCRIPT_DIR=$ROOT
}
export PATH="$ROOT/tests/fakebin:/usr/bin:/bin"
KRC=$(command -v kreadconfig6)
export KRC

newhome re-kde
XDG_CURRENT_DESKTOP=KDE source_retheme
set_theme_palette purple
out="$(XDG_CURRENT_DESKTOP=KDE retheme_main 2>&1)"; rc=$?
ck "retheme kde completes" '[[ $rc -eq 0 && "$out" == *"Theme switched to Darky Purple."* ]]'
ck "retheme rewrites terminal glass" 'grep -q "^background_opacity    0.80$" "$HOME/.config/kitty/darky.conf" && grep -q "^opacity = 0.80$" "$HOME/.config/alacritty/darky.toml" && grep -q "^background-opacity = 0.80$" "$HOME/.config/ghostty/darky.conf" && grep -q "window_background_opacity = 0.80," "$HOME/.config/wezterm/darky.lua" && grep -q "^alpha=0.80$" "$HOME/.config/foot/darky.ini"'
ck "retheme uses purple colour" 'grep -q "background.*#282a36" "$HOME/.config/kitty/darky.conf"'
ck "retheme runs kwin glass" '[[ "$("$KRC" --file "$HOME/.config/kwinrc" --group Plugins --key blurEnabled)" == true ]] && grep -q "^\\[a29bfe55-" "$HOME/.config/kwinrulesrc" && grep -q "^\\[9cc4209d-" "$HOME/.config/kwinrulesrc"'
ck "retheme records current theme" '[ -f "$HOME/.config/darky-backup/current-theme" ] && grep -q "purple" "$HOME/.config/darky-backup/current-theme"'

newhome re-hypr
mkdir -p "$HOME/.config/hypr"; echo "# main" > "$HOME/.config/hypr/hyprland.conf"
source_retheme
set_theme_palette orange
out="$(XDG_CURRENT_DESKTOP=Hyprland retheme_main 2>&1)"; rc=$?
ck "retheme hypr completes" '[[ $rc -eq 0 && "$out" == *"Theme switched to Darky Orange."* ]]'
ck "retheme hypr blur + rule" 'grep -q "^    blur {" "$HOME/.config/hypr/darky.conf" && grep -q "^windowrule = opacity 0.80 0.85, class:" "$HOME/.config/hypr/darky.conf" && grep -q "source = ~/.config/hypr/darky.conf" "$HOME/.config/hypr/hyprland.conf"'

echo "FAILS=$fails"
exit $fails
