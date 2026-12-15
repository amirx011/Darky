#!/usr/bin/env bash
# Desktop-environment detection, GNOME/XFCE/Plasma light/dark detection,
# watcher generation, autostart setup and `darky-theme theme auto` retheme path.
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"
export PATH="$ROOT/tests/fakebin:/usr/bin:/bin"

reset_de() {
    unset XDG_CURRENT_DESKTOP XDG_SESSION_DESKTOP DESKTOP_SESSION
    unset HYPRLAND_INSTANCE_SIGNATURE GNOME_DESKTOP_SESSION_ID
}

newhome desktop-detect
load_install

reset_de; XDG_CURRENT_DESKTOP=KDE detect_desktop >/dev/null
ck "KDE detected" '[[ "$DESKTOP" == kde ]]'
reset_de; XDG_CURRENT_DESKTOP=KDE:Plasma detect_desktop >/dev/null
ck "KDE:Plasma detected" '[[ "$DESKTOP" == kde ]]'
reset_de; XDG_CURRENT_DESKTOP=ubuntu:GNOME detect_desktop >/dev/null
ck "ubuntu:GNOME detected" '[[ "$DESKTOP" == gnome ]]'
reset_de; XDG_CURRENT_DESKTOP=GNOME detect_desktop >/dev/null
ck "GNOME detected" '[[ "$DESKTOP" == gnome ]]'
reset_de; XDG_CURRENT_DESKTOP=XFCE detect_desktop >/dev/null
ck "XFCE detected" '[[ "$DESKTOP" == xfce ]]'
reset_de; XDG_CURRENT_DESKTOP=Hyprland detect_desktop >/dev/null
ck "Hyprland detected" '[[ "$DESKTOP" == hyprland ]]'
reset_de; HYPRLAND_INSTANCE_SIGNATURE=abc XDG_CURRENT_DESKTOP=GNOME detect_desktop >/dev/null
ck "Hyprland sig wins" '[[ "$DESKTOP" == hyprland ]]'
reset_de; XDG_CURRENT_DESKTOP=Cinnamon detect_desktop >/dev/null
ck "Cinnamon kept" '[[ "$DESKTOP" == cinnamon ]]'
reset_de; XDG_CURRENT_DESKTOP=Budgie detect_desktop >/dev/null
ck "Budgie detected" '[[ "$DESKTOP" == budgie ]]'
reset_de; XDG_SESSION_DESKTOP=gnome detect_desktop >/dev/null
ck "XDG_SESSION_DESKTOP fallback" '[[ "$DESKTOP" == gnome ]]'
reset_de; GNOME_DESKTOP_SESSION_ID=1 detect_desktop >/dev/null
ck "GNOME_DESKTOP_SESSION_ID fallback" '[[ "$DESKTOP" == gnome ]]'
reset_de; detect_desktop >/dev/null
ck "unknown desktop" '[[ "$DESKTOP" == unknown ]]'

# ── GNOME light/dark ──
newhome gnome-light
load_install
reset_de; export XDG_CURRENT_DESKTOP=ubuntu:GNOME
gsettings set org.gnome.desktop.interface color-scheme "prefer-light"
ck "GNOME color-scheme prefer-light" 'darky_gnome_is_light'
ck "GNOME auto resolves blue-light" '[[ "$(resolve_theme_name auto)" == blue-light ]]'
ck "GNOME mode desktop" '[[ "$(darky_system_is_light; echo $?)" == 0 ]]'
gsettings set org.gnome.desktop.interface color-scheme "prefer-dark"
ck "GNOME color-scheme prefer-dark" '! darky_gnome_is_light'
ck "GNOME auto resolves blue" '[[ "$(resolve_theme_name auto)" == blue ]]'
gsettings reset org.gnome.desktop.interface color-scheme
gsettings set org.gnome.desktop.interface gtk-theme "'Adwaita-dark'"
ck "GNOME gtk-theme dark fallback" '! darky_gnome_is_light'
gsettings set org.gnome.desktop.interface gtk-theme "'Adwaita'"
ck "GNOME gtk-theme light fallback" 'darky_gnome_is_light'
ck "GNOME auto light with light gtk-theme" '[[ "$(resolve_theme_name auto)" == blue-light ]]'

# ── XFCE light/dark ──
newhome xfce-light
load_install
reset_de; export XDG_CURRENT_DESKTOP=XFCE
xfconf-query -c xsettings -p /Net/ThemeName -n -t string -s Greybird-dark
ck "XFCE dark theme" '! darky_xfce_is_light'
xfconf-query -c xsettings -p /Net/ThemeName -n -t string -s Greybird
ck "XFCE light theme" 'darky_xfce_is_light'
ck "XFCE auto resolves blue-light" '[[ "$(resolve_theme_name auto)" == blue-light ]]'
ck "XFCE mode desktop" '[[ "$(darky_system_is_light; echo $?)" == 0 ]]'

# ── watcher + autostart ──
newhome watcher
load_install
write_lightdark_watcher
wscript="$HOME/.local/share/darky/darky-lightdark.sh"
wdesk="$HOME/.local/share/darky/darky-lightdark.desktop"
ck "watcher generated and executable" '[ -x "$wscript" ] && bash -n "$wscript"'
ck "watcher covers KDE/GNOME/XFCE" 'grep -q "kreadconfig6" "$wscript" && grep -q "org.gnome.desktop.interface color-scheme" "$wscript" && grep -q "xfconf-query -c xsettings" "$wscript"'
ck "watcher reads plain kdeglobals fallback" 'grep -q "kdeglobals" "$wscript" && grep -q 'bin=.*darky-theme' "$wscript"'
ck "autostart entry is generic" 'grep -qF "desktop light/dark mode" "$wdesk" && grep -qF "X-GNOME-Autostart-enabled=true" "$wdesk"'

# pgrep returning success prevents the installer from launching a background loop.
mkdir -p "$TEST_TMP/bin-pg"
printf '#!/usr/bin/env bash\nexit 0\n' > "$TEST_TMP/bin-pg/pgrep"
printf '#!/usr/bin/env bash\nexit 0\n' > "$TEST_TMP/bin-pg/pkill"
chmod +x "$TEST_TMP/bin-pg/pgrep" "$TEST_TMP/bin-pg/pkill"
export PATH="$TEST_TMP/bin-pg:$ROOT/tests/fakebin:/usr/bin:/bin"
ask() { return 0; }

DESKTOP=gnome
out="$(install_darky_autoswitch 2>&1)"; rc=$?
ck "GNOME autoswitch enables autostart" '[[ $rc -eq 0 && -f "$HOME/.config/autostart/darky-lightdark.desktop" ]] && [[ "$out" == *"GNOME light/dark sync enabled"* ]]'
rm -f "$HOME/.config/autostart/darky-lightdark.desktop"
DESKTOP=kde
out="$(install_darky_autoswitch 2>&1)"; rc=$?
ck "KDE autoswitch enables autostart" '[[ $rc -eq 0 && -f "$HOME/.config/autostart/darky-lightdark.desktop" ]] && [[ "$out" == *"KDE Plasma light/dark sync enabled"* ]]'
rm -f "$HOME/.config/autostart/darky-lightdark.desktop"
DESKTOP=xfce
out="$(install_darky_autoswitch 2>&1)"; rc=$?
ck "XFCE autoswitch enables autostart" '[[ $rc -eq 0 && -f "$HOME/.config/autostart/darky-lightdark.desktop" ]] && [[ "$out" == *"XFCE light/dark sync enabled"* ]]'
rm -f "$HOME/.config/autostart/darky-lightdark.desktop"
DESKTOP=mate
out="$(install_darky_autoswitch 2>&1)"; rc=$?
ck "other DE skips autoswitch" '[[ $rc -eq 0 && ! -f "$HOME/.config/autostart/darky-lightdark.desktop" ]] && [[ "$out" == *"skipping automatic light/dark sync"* ]]'

write_darky_cli "$HOME/.local/bin/darky-theme"
ck "darky-theme CLI generated valid" 'bash -n "$HOME/.local/bin/darky-theme"'
ck "darky-theme CLI talks about desktop not only Plasma" 'grep -q "desktop.s light/dark mode" "$HOME/.local/bin/darky-theme" && ! grep -q "Plasma.s light/dark" "$HOME/.local/bin/darky-theme"'

# The legacy theme CLI lives at ~/.local/bin/darky-theme and never shadows the app.
newhome cli-collision
mkdir -p "$HOME/.local/bin"
printf '#!/usr/bin/env bash\n# darky — switch the Darky terminal theme. Generated by the Darky installer.\n' > "$HOME/.local/bin/darky"
chmod +x "$HOME/.local/bin/darky"
load_install
install_darky_cli >/dev/null 2>&1
ck "theme CLI is installed as darky-theme" '[ -x "$HOME/.local/bin/darky-theme" ] && grep -q "darky-theme — switch the Darky shell theme" "$HOME/.local/bin/darky-theme"'
ck "old theme wrapper at darky is migrated away" '[ ! -e "$HOME/.local/bin/darky" ]'

newhome cli-app-preserved
mkdir -p "$HOME/.local/bin"
printf '#!/bin/sh\necho APP\n' > "$HOME/.local/bin/darky"
chmod +x "$HOME/.local/bin/darky"
load_install
install_darky_cli >/dev/null 2>&1
ck "app binary at darky is preserved by legacy install" '[ -x "$HOME/.local/bin/darky" ] && [ "$("$HOME/.local/bin/darky")" = APP ] && [ -x "$HOME/.local/bin/darky-theme" ]'

# Watcher actually calls `darky-theme theme auto` on GNOME/XFCE/KDE.
newhome watcher-run
mkdir -p "$HOME/.local/bin"
cat > "$HOME/.local/bin/darky-theme" <<'EOF'
#!/usr/bin/env bash
echo "darky-theme $*" >> "${DARKY_TEST_LOG:-/dev/null}"
EOF
chmod +x "$HOME/.local/bin/darky-theme"
load_install
write_lightdark_watcher
gsettings set org.gnome.desktop.interface color-scheme "prefer-light"
export DARKY_TEST_LOG="$HOME/test.log"
: > "$DARKY_TEST_LOG"
export PATH="$ROOT/tests/fakebin:/usr/bin:/bin"
if command -v timeout >/dev/null 2>&1; then
    XDG_CURRENT_DESKTOP=GNOME timeout 1 bash "$HOME/.local/share/darky/darky-lightdark.sh" >/dev/null 2>&1 || true
    ck "GNOME watcher calls darky-theme theme auto" 'grep -qx "darky-theme theme auto" "$DARKY_TEST_LOG"'
    kwriteconfig6 --file kdeglobals --group General --key ColorScheme BreezeLight
    : > "$DARKY_TEST_LOG"
    XDG_CURRENT_DESKTOP=KDE timeout 1 bash "$HOME/.local/share/darky/darky-lightdark.sh" >/dev/null 2>&1 || true
    ck "KDE watcher calls darky-theme theme auto" 'grep -qx "darky-theme theme auto" "$DARKY_TEST_LOG"'
    xfconf-query -c xsettings -p /Net/ThemeName -n -t string -s Greybird
    : > "$DARKY_TEST_LOG"
    XDG_CURRENT_DESKTOP=XFCE timeout 1 bash "$HOME/.local/share/darky/darky-lightdark.sh" >/dev/null 2>&1 || true
    ck "XFCE watcher calls darky-theme theme auto" 'grep -qx "darky-theme theme auto" "$DARKY_TEST_LOG"'
    out="$(XDG_CURRENT_DESKTOP=MATE timeout 1 bash "$HOME/.local/share/darky/darky-lightdark.sh" 2>&1)"; rc=$?
    ck "unknown-session watcher exits immediately" '[[ $rc -eq 0 && -z "$out" ]]'
fi

# ── GNOME retheme path (dconf profile + theme auto) ──
newhome gnome-retheme
load_install
XDG_CURRENT_DESKTOP=GNOME retheme_main > "$TEST_TMP/gnome-retheme.out" 2>&1; rc=$?
ck "GNOME retheme completes" '[[ $rc -eq 0 ]] && grep -q "Theme switched to Darky Blue." "$TEST_TMP/gnome-retheme.out"'
ck "GNOME retheme writes terminal profile" 'grep -q "dconf write /org/gnome/terminal/legacy/profiles:/" "$DARKY_TEST_LOG" && grep -q "background-color .#151C24." "$DARKY_TEST_LOG"'
ck "GNOME retheme records active theme" '[ -f "$HOME/.config/darky-backup/current-theme" ] && grep -qx blue "$HOME/.config/darky-backup/current-theme"'

newhome gnome-retheme-light
load_install
gsettings set org.gnome.desktop.interface color-scheme "prefer-light"
XDG_CURRENT_DESKTOP=ubuntu:GNOME resolve_theme_name auto > "$TEST_TMP/resolve.out" 2>&1
ck "GNOME auto picks light before retheme" 'grep -qx blue-light "$TEST_TMP/resolve.out"'

finish
