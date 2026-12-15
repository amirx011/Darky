#!/usr/bin/env bash
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"
fails=0
ck() { if ! eval "$2"; then echo "FAIL: $1"; fails=$((fails+1)); else echo "ok: $1"; fi; }
newhome() { H="$TEST_TMP/home-$1"; rm -rf "$H"; mkdir -p "$H"; export HOME="$H"; export DARKY_TEST_LOG="$H/test.log"; : > "$DARKY_TEST_LOG"; }
source_install() {
  source <(head -n -2 $ROOT/install.sh)
  source $ROOT/darky-terminal-state.sh
  DARKY_THEME_NAME="Darky Blue"; DARKY_FONT_FAMILY="JetBrains Mono"; set_theme_palette blue
  DESKTOP=hyprland
}
export PATH="$ROOT/tests/fakebin:/usr/bin:/bin"

newhome hypr1
mkdir -p "$HOME/.config/hypr"; echo "# main" > "$HOME/.config/hypr/hyprland.conf"
source_install
TERMINALS=(kitty xterm gnome-terminal st urxvt)
apply_hyprland_config >/dev/null
ck "hypr blur block" 'grep -q "^decoration {" "$HOME/.config/hypr/darky.conf" && grep -q "^    blur {" "$HOME/.config/hypr/darky.conf" && grep -q "^        enabled = true$" "$HOME/.config/hypr/darky.conf" && grep -q "^        size = 8$" "$HOME/.config/hypr/darky.conf"'
ck "hypr modern windowrule" 'grep -q "^windowrule = opacity 0.88 0.90, class:" "$HOME/.config/hypr/darky.conf" && ! grep -q "windowrulev2" "$HOME/.config/hypr/darky.conf"'
ck "hypr regex includes terminals" 'grep -q "xterm|XTerm|urxvt|URxvt|st|st-256color|gnome-terminal-server|org\\\\.gnome\\\\.Terminal" "$HOME/.config/hypr/darky.conf"'
ck "hypr sourced once" '[[ $(grep -c "source = ~/.config/hypr/darky.conf" "$HOME/.config/hypr/hyprland.conf") -eq 1 ]]'
# rerun does not duplicate source
apply_hyprland_config >/dev/null
ck "hypr rerun no duplicate source" '[[ $(grep -c "source = ~/.config/hypr/darky.conf" "$HOME/.config/hypr/hyprland.conf") -eq 1 ]]'
# legacy version
FAKE_HYPR_VERSION=0.52.0 apply_hyprland_config >/dev/null
ck "hypr legacy windowrulev2" 'grep -q "^windowrulev2 = opacity 0.88 0.90, class:" "$HOME/.config/hypr/darky.conf" && ! grep -q "^windowrule =" "$HOME/.config/hypr/darky.conf"'
# 0.53 modern
FAKE_HYPR_VERSION=0.53.0 apply_hyprland_config >/dev/null
ck "hypr 0.53 modern windowrule" 'grep -q "^windowrule = opacity 0.88 0.90, class:" "$HOME/.config/hypr/darky.conf"'
# unknown version default modern
FAKE_HYPR_VERSION= apply_hyprland_config >/dev/null
ck "hypr unknown default modern" 'grep -q "^windowrule = opacity 0.88 0.90, class:" "$HOME/.config/hypr/darky.conf"'

echo "FAILS=$fails"
exit $fails
