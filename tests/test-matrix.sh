#!/usr/bin/env bash
# Desktop x terminal x distro matrix. Each combination runs in a throwaway
# $HOME with only that terminal's fake binary (plus the desktop's fake tools)
# available, then checks the written theme and compositor integration.
#
# Optional env:
#   DARKY_TEST_DESKTOP   comma/space list of desktops (default: all)
#   DARKY_TEST_TERMINALS comma/space list of terminals (default: all)
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"

# Only the binaries copied into each temp dir are fake; system utilities stay
# available via /usr/bin:/bin. The repo fakebin is used only as a source of
# individual fake tool scripts, never on PATH wholesale (it contains every
# terminal).
ALL_DESKTOPS="kde gnome xfce hyprland"
ALL_TERMS="konsole kitty alacritty wezterm foot ghostty blackbox tilix gnome-terminal xfce4-terminal terminator xterm urxvt st"
DESKTOPS="${DARKY_TEST_DESKTOP:-$ALL_DESKTOPS}"
TERMS="${DARKY_TEST_TERMINALS:-$ALL_TERMS}"
DESKTOPS="${DESKTOPS//,/ }"
TERMS="${TERMS//,/ }"

term_bin() {
    case "$1" in
        blackbox) echo blackbox-terminal ;;
        *) echo "$1" ;;
    esac
}

desktop_env() {
    case "$1" in
        kde) echo "KDE" ;;
        gnome) echo "ubuntu:GNOME" ;;
        xfce) echo "XFCE" ;;
        hyprland) echo "Hyprland" ;;
    esac
}

# Build a temp bin dir containing one terminal fake + all settings fakes.
make_matrix_bin() {
    local term="$1" dir="$2"
    rm -rf "$dir"
    mkdir -p "$dir"
    local b
    for b in "$(term_bin "$term")" gsettings dconf xfconf-query hyprctl \
             kwriteconfig6 kwriteconfig5 kreadconfig6 kreadconfig5; do
        if [ -f "$ROOT/tests/fakebin/$b" ]; then
            cp "$ROOT/tests/fakebin/$b" "$dir/$b"
            chmod +x "$dir/$b"
        fi
    done
}

check_term_theme() {
    local term="$1"
    case "$term" in
        konsole)
            [ -f "$HOME/.local/share/konsole/Darky.profile" ] \
                && grep -q '^ColorScheme=DarkyBlue' "$HOME/.local/share/konsole/Darky.profile" \
                && [ -f "$HOME/.local/share/konsole/DarkyBlue.colorscheme" ]
            ;;
        kitty)
            [ -f "$HOME/.config/kitty/darky.conf" ] \
                && grep -q '151C24' "$HOME/.config/kitty/darky.conf"
            ;;
        alacritty)
            [ -f "$HOME/.config/alacritty/darky.toml" ] \
                && grep -q '151C24' "$HOME/.config/alacritty/darky.toml"
            ;;
        wezterm)
            [ -f "$HOME/.config/wezterm/darky.lua" ] \
                && grep -q '151C24' "$HOME/.config/wezterm/darky.lua"
            ;;
        foot)
            [ -f "$HOME/.config/foot/darky.ini" ] \
                && grep -q '151C24' "$HOME/.config/foot/darky.ini"
            ;;
        ghostty)
            [ -f "$HOME/.config/ghostty/darky.conf" ] \
                && grep -q '151C24' "$HOME/.config/ghostty/darky.conf"
            ;;
        blackbox)
            [ -f "$HOME/.local/share/blackbox/schemes/DarkyBlue.json" ]
            ;;
        tilix)
            [ -f "$HOME/.config/tilix/schemes/DarkyBlue.json" ]
            ;;
        gnome-terminal)
            grep -q 'dconf write /org/gnome/terminal/legacy/profiles:/' "$DARKY_TEST_LOG" \
                && grep -q "background-color '#151C24'" "$DARKY_TEST_LOG"
            ;;
        xfce4-terminal)
            [ -f "$HOME/.config/xfce4/terminal/colorschemes/DarkyBlue.desktop" ]
            ;;
        terminator)
            [ -f "$HOME/.config/terminator/config" ] \
                && grep -q '151C24' "$HOME/.config/terminator/config"
            ;;
        xterm|urxvt|st)
            [ -f "$HOME/.Xresources" ] \
                && grep -q '151C24' "$HOME/.Xresources"
            ;;
        *)
            return 1
            ;;
    esac
}

for desktop in $DESKTOPS; do
    for term in $TERMS; do
        label="$desktop/$term"
        newhome "mx-${desktop}-${term}"
        bin="$TEST_TMP/bin-mx-${desktop}-${term}"
        make_matrix_bin "$term" "$bin"
        export PATH="$bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin"
        if [ "$desktop" = "hyprland" ]; then
            mkdir -p "$HOME/.config/hypr"
            echo "# main" > "$HOME/.config/hypr/hyprland.conf"
        fi

        load_install
        SCRIPT_DIR="$LEGACY"
        set_theme_palette blue
        denv="$(desktop_env "$desktop")"
        out="$(XDG_CURRENT_DESKTOP="$denv" retheme_main 2>&1)"; rc=$?
        ck "$label retheme succeeds" '[[ $rc -eq 0 && "$out" == *"Theme switched to Darky Blue."* ]]'
        ck "$label terminal themed" 'check_term_theme "'"$term"'"'
        if [ "$desktop" = "kde" ]; then
            ck "$label KWin glass enabled" \
                'grep -q "^blurEnabled=true$" "$HOME/.config/kwinrc"'
            case "$term" in
                gnome-terminal) ck "$label KWin rule for gnome-terminal" 'grep -q "^\[9cc4209d-" "$HOME/.config/kwinrulesrc"' ;;
                xterm) ck "$label KWin rule for xterm" 'grep -q "^\[a29bfe55-" "$HOME/.config/kwinrulesrc"' ;;
                urxvt) ck "$label KWin rule for urxvt" 'grep -q "^\[f6ff8154-" "$HOME/.config/kwinrulesrc"' ;;
                st) ck "$label KWin rule for st" 'grep -q "^\[4cab248e-" "$HOME/.config/kwinrulesrc"' ;;
            esac
        else
            ck "$label no KWin config" '[ ! -f "$HOME/.config/kwinrc" ]'
        fi
        if [ "$desktop" = "hyprland" ]; then
            ck "$label Hyprland config sourced" \
                '[ -f "$HOME/.config/hypr/darky.conf" ] && grep -q "decoration {" "$HOME/.config/hypr/darky.conf" && grep -q "source = ~/.config/hypr/darky.conf" "$HOME/.config/hypr/hyprland.conf"'
        else
            ck "$label no Hyprland config" '[ ! -f "$HOME/.config/hypr/darky.conf" ]'
        fi
    done
done

finish
