#!/usr/bin/env bash
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"
export PATH="$ROOT/tests/fakebin:/usr/bin:/bin"

newhome hypr1
mkdir -p "$HOME/.config/hypr"; echo "# main" > "$HOME/.config/hypr/hyprland.conf"
DARKY_FONT_FAMILY="JetBrains Mono" "$BIN" __test apply-hypr alacritty xterm gnome-terminal st urxvt >/dev/null
ck "hypr blur block" 'grep -q "^decoration {" "$HOME/.config/hypr/darky.conf" && grep -q "^    blur {" "$HOME/.config/hypr/darky.conf" && grep -q "^        enabled = true$" "$HOME/.config/hypr/darky.conf" && grep -q "^        size = 8$" "$HOME/.config/hypr/darky.conf"'
ck "hypr modern windowrule" 'grep -q "^windowrule = opacity 0.88 0.90, class:" "$HOME/.config/hypr/darky.conf" && ! grep -q "windowrulev2" "$HOME/.config/hypr/darky.conf"'
ck "hypr regex includes terminals" 'grep -q "xterm|XTerm|urxvt|URxvt|st|st-256color|gnome-terminal-server|org\\\\.gnome\\\\.Terminal" "$HOME/.config/hypr/darky.conf"'
ck "hypr sourced once" '[[ $(grep -c "source = ~/.config/hypr/darky.conf" "$HOME/.config/hypr/hyprland.conf") -eq 1 ]]'
# rerun does not duplicate source
"$BIN" __test apply-hypr alacritty xterm gnome-terminal st urxvt >/dev/null
ck "hypr rerun no duplicate source" '[[ $(grep -c "source = ~/.config/hypr/darky.conf" "$HOME/.config/hypr/hyprland.conf") -eq 1 ]]'
# legacy version
FAKE_HYPR_VERSION=0.52.0 "$BIN" __test apply-hypr alacritty xterm gnome-terminal st urxvt >/dev/null
ck "hypr legacy windowrulev2" 'grep -q "^windowrulev2 = opacity 0.88 0.90, class:" "$HOME/.config/hypr/darky.conf" && ! grep -q "^windowrule =" "$HOME/.config/hypr/darky.conf"'
# 0.53 modern
FAKE_HYPR_VERSION=0.53.0 "$BIN" __test apply-hypr alacritty xterm gnome-terminal st urxvt >/dev/null
ck "hypr 0.53 modern windowrule" 'grep -q "^windowrule = opacity 0.88 0.90, class:" "$HOME/.config/hypr/darky.conf"'
# unknown version default modern
FAKE_HYPR_VERSION= "$BIN" __test apply-hypr alacritty xterm gnome-terminal st urxvt >/dev/null
ck "hypr unknown default modern" 'grep -q "^windowrule = opacity 0.88 0.90, class:" "$HOME/.config/hypr/darky.conf"'

# exact source matching: comments and longer names survive cleanup, no-op keeps file
newhome hypr-exact
mkdir -p "$HOME/.config/hypr"
cat > "$HOME/.config/hypr/hyprland.conf" <<'EOF'
# source = ~/.config/hypr/darky.conf
source = ~/.config/hypr/user.conf
source = ~/.config/hypr/notdarky.conf
source = ~/.config/hypr/darky.conf # generated
source = "$HOME/.config/hypr/darky.conf"
EOF
printf 'decoration {}\n' > "$HOME/.config/hypr/darky.conf"
"$BIN" __test remove-hypr >/dev/null 2>&1
ck "hypr cleanup drops only exact darky sources" 'grep -qx "# source = ~/.config/hypr/darky.conf" "$HOME/.config/hypr/hyprland.conf" && grep -qx "source = ~/.config/hypr/user.conf" "$HOME/.config/hypr/hyprland.conf" && grep -qx "source = ~/.config/hypr/notdarky.conf" "$HOME/.config/hypr/hyprland.conf" && [[ $(grep -c "darky.conf" "$HOME/.config/hypr/hyprland.conf") -eq 2 ]] && [ ! -f "$HOME/.config/hypr/darky.conf" ]'

newhome hypr-noop
mkdir -p "$HOME/.config/hypr"
printf '# source = ~/.config/hypr/darky.conf\nsource = ~/.config/hypr/notdarky.conf\n' > "$HOME/.config/hypr/hyprland.conf"
before_inode="$(stat -c %i "$HOME/.config/hypr/hyprland.conf")"
"$BIN" __test remove-hypr >/dev/null 2>&1
ck "hypr cleanup is a no-op without exact source" '[[ "$(stat -c %i "$HOME/.config/hypr/hyprland.conf")" == "$before_inode" ]] && grep -qx "source = ~/.config/hypr/notdarky.conf" "$HOME/.config/hypr/hyprland.conf"'

newhome hypr-quoted
mkdir -p "$HOME/.config/hypr"
printf '# keep\nsource = "$HOME/.config/hypr/darky.conf" # user comment\n' > "$HOME/.config/hypr/hyprland.conf"
"$BIN" __test apply-hypr alacritty >/dev/null
ck "hypr apply recognizes already quoted source" '[[ $(grep -c "darky.conf" "$HOME/.config/hypr/hyprland.conf") -eq 1 ]]'

finish
