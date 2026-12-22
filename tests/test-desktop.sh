#!/usr/bin/env bash
# Desktop-environment detection, GNOME/XFCE/Plasma light/dark detection,
# watcher setup, autostart and `darky-theme theme auto` retheme path.
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"
export PATH="$ROOT/tests/fakebin:/usr/bin:/bin"
export BIN

reset_de() {
    unset XDG_CURRENT_DESKTOP XDG_SESSION_DESKTOP DESKTOP_SESSION
    unset HYPRLAND_INSTANCE_SIGNATURE GNOME_DESKTOP_SESSION_ID
}

desktop() {
    "$BIN" __test detect-desktop 2>/dev/null | tail -n1
}

newhome desktop-detect
reset_de; export XDG_CURRENT_DESKTOP=KDE
ck "KDE detected" '[[ "$(desktop)" == kde ]]'
reset_de; export XDG_CURRENT_DESKTOP=KDE:Plasma
ck "KDE:Plasma detected" '[[ "$(desktop)" == kde ]]'
reset_de; export XDG_CURRENT_DESKTOP=ubuntu:GNOME
ck "ubuntu:GNOME detected" '[[ "$(desktop)" == gnome ]]'
reset_de; export XDG_CURRENT_DESKTOP=GNOME
ck "GNOME detected" '[[ "$(desktop)" == gnome ]]'
reset_de; export XDG_CURRENT_DESKTOP=XFCE
ck "XFCE detected" '[[ "$(desktop)" == xfce ]]'
reset_de; export XDG_CURRENT_DESKTOP=Hyprland
ck "Hyprland detected" '[[ "$(desktop)" == hyprland ]]'
reset_de; export HYPRLAND_INSTANCE_SIGNATURE=abc XDG_CURRENT_DESKTOP=GNOME
ck "Hyprland sig wins" '[[ "$(desktop)" == hyprland ]]'
reset_de; export XDG_CURRENT_DESKTOP=Cinnamon
ck "Cinnamon kept" '[[ "$(desktop)" == cinnamon ]]'
reset_de; export XDG_CURRENT_DESKTOP=Budgie
ck "Budgie detected" '[[ "$(desktop)" == budgie ]]'
reset_de; export XDG_SESSION_DESKTOP=gnome
ck "XDG_SESSION_DESKTOP fallback" '[[ "$(desktop)" == gnome ]]'
reset_de; export GNOME_DESKTOP_SESSION_ID=1
ck "GNOME_DESKTOP_SESSION_ID fallback" '[[ "$(desktop)" == gnome ]]'
reset_de
ck "unknown desktop" '[[ "$(desktop)" == unknown ]]'

# ── GNOME light/dark ──
newhome gnome-light
reset_de; export XDG_CURRENT_DESKTOP=ubuntu:GNOME
gsettings set org.gnome.desktop.interface color-scheme "prefer-light"
ck "GNOME color-scheme prefer-light" '"$BIN" __test gnome-is-light >/dev/null 2>&1'
ck "GNOME auto resolves blue-light" '[[ "$("$BIN" __test resolve-theme auto)" == blue-light ]]'
ck "GNOME mode desktop" '"$BIN" __test system-is-light >/dev/null 2>&1'
gsettings set org.gnome.desktop.interface color-scheme "prefer-dark"
ck "GNOME color-scheme prefer-dark" '! "$BIN" __test gnome-is-light >/dev/null 2>&1'
ck "GNOME auto resolves blue" '[[ "$("$BIN" __test resolve-theme auto)" == blue ]]'
gsettings reset org.gnome.desktop.interface color-scheme
gsettings set org.gnome.desktop.interface gtk-theme "'Adwaita-dark'"
ck "GNOME gtk-theme dark fallback" '! "$BIN" __test gnome-is-light >/dev/null 2>&1'
gsettings set org.gnome.desktop.interface gtk-theme "'Adwaita'"
ck "GNOME gtk-theme light fallback" '"$BIN" __test gnome-is-light >/dev/null 2>&1'
ck "GNOME auto light with light gtk-theme" '[[ "$("$BIN" __test resolve-theme auto)" == blue-light ]]'

# ── XFCE light/dark ──
newhome xfce-light
reset_de; export XDG_CURRENT_DESKTOP=XFCE
xfconf-query -c xsettings -p /Net/ThemeName -n -t string -s Greybird-dark
ck "XFCE dark theme" '! "$BIN" __test xfce-is-light >/dev/null 2>&1'
xfconf-query -c xsettings -p /Net/ThemeName -n -t string -s Greybird
ck "XFCE light theme" '"$BIN" __test xfce-is-light >/dev/null 2>&1'
ck "XFCE auto resolves blue-light" '[[ "$("$BIN" __test resolve-theme auto)" == blue-light ]]'
ck "XFCE mode desktop" '"$BIN" __test system-is-light >/dev/null 2>&1'

# ── watcher + autostart ──
newhome watcher
"$BIN" __test write-watcher
wdesk="$HOME/.local/share/darky/darky-lightdark.desktop"
ck "watcher desktop entry generated" '[ -f "$wdesk" ] && grep -qF "$HOME/.local/bin/darky-theme" "$wdesk" && grep -qE "^Exec=.*darky-theme.* watch$" "$wdesk"'
ck "watcher desktop entry is generic" 'grep -qF "desktop light/dark mode" "$wdesk" && grep -qF "X-GNOME-Autostart-enabled=true" "$wdesk"'
ck "watcher is a Rust binary, not a generated shell script" '[ ! -e "$HOME/.local/share/darky/darky-lightdark.sh" ]'

# pgrep returning success prevents the installer from launching a background loop.
mkdir -p "$TEST_TMP/bin-pg"
printf '#!/usr/bin/env bash\nexit 0\n' > "$TEST_TMP/bin-pg/pgrep"
printf '#!/usr/bin/env bash\nexit 0\n' > "$TEST_TMP/bin-pg/pkill"
chmod +x "$TEST_TMP/bin-pg/pgrep" "$TEST_TMP/bin-pg/pkill"
export PATH="$TEST_TMP/bin-pg:$ROOT/tests/fakebin:/usr/bin:/bin"

out="$("$BIN" __test install-autoswitch gnome 2>&1)"; rc=$?
ck "GNOME autoswitch enables autostart" '[[ $rc -eq 0 && -f "$HOME/.config/autostart/darky-lightdark.desktop" ]] && [[ "$out" == *"GNOME light/dark sync enabled"* ]]'
rm -f "$HOME/.config/autostart/darky-lightdark.desktop"
out="$("$BIN" __test install-autoswitch kde 2>&1)"; rc=$?
ck "KDE autoswitch enables autostart" '[[ $rc -eq 0 && -f "$HOME/.config/autostart/darky-lightdark.desktop" ]] && [[ "$out" == *"KDE Plasma light/dark sync enabled"* ]]'
rm -f "$HOME/.config/autostart/darky-lightdark.desktop"
out="$("$BIN" __test install-autoswitch xfce 2>&1)"; rc=$?
ck "XFCE autoswitch enables autostart" '[[ $rc -eq 0 && -f "$HOME/.config/autostart/darky-lightdark.desktop" ]] && [[ "$out" == *"XFCE light/dark sync enabled"* ]]'
rm -f "$HOME/.config/autostart/darky-lightdark.desktop"
out="$("$BIN" __test install-autoswitch mate 2>&1)"; rc=$?
ck "MATE autoswitch enables autostart" '[[ $rc -eq 0 && -f "$HOME/.config/autostart/darky-lightdark.desktop" ]] && [[ "$out" == *"MATE light/dark sync enabled"* ]]'
rm -f "$HOME/.config/autostart/darky-lightdark.desktop"
out="$("$BIN" __test install-autoswitch unknown 2>&1)"; rc=$?
ck "unknown desktop autoswitch enables autostart" '[[ $rc -eq 0 && -f "$HOME/.config/autostart/darky-lightdark.desktop" ]] && [[ "$out" == *"your desktop light/dark sync enabled"* ]]'

"$BIN" __test install-cli bash >/dev/null 2>&1
ck "darky-theme CLI installed executable" '[ -x "$HOME/.local/bin/darky-theme" ] && "$HOME/.local/bin/darky-theme" --help >/dev/null 2>&1'
ck "darky-theme CLI talks about desktop not only Plasma" '"$HOME/.local/bin/darky-theme" --help | grep -q "desktop.s light/dark mode" && ! "$HOME/.local/bin/darky-theme" --help | grep -q "Plasma.s light/dark"'

# The legacy theme CLI lives at ~/.local/bin/darky-theme and never shadows the app.
newhome cli-collision
mkdir -p "$HOME/.local/bin"
printf '#!/usr/bin/env bash\n# darky — switch the Darky terminal theme. Generated by the Darky installer.\n' > "$HOME/.local/bin/darky"
chmod +x "$HOME/.local/bin/darky"
"$BIN" __test install-cli bash >/dev/null 2>&1
ck "theme CLI is installed as darky-theme" '[ -x "$HOME/.local/bin/darky-theme" ] && "$HOME/.local/bin/darky-theme" --help | grep -q "darky-theme — switch the Darky shell theme"'
ck "old theme wrapper at darky is migrated away" '[ ! -e "$HOME/.local/bin/darky" ]'

newhome cli-app-preserved
mkdir -p "$HOME/.local/bin"
printf '#!/bin/sh\necho APP\n' > "$HOME/.local/bin/darky"
chmod +x "$HOME/.local/bin/darky"
"$BIN" __test install-cli bash >/dev/null 2>&1
ck "app binary at darky is preserved by legacy install" '[ -x "$HOME/.local/bin/darky" ] && [ "$("$HOME/.local/bin/darky")" = APP ] && [ -x "$HOME/.local/bin/darky-theme" ]'

# Watcher actually calls `darky-theme theme auto` on GNOME/XFCE/KDE.
newhome watcher-run
mkdir -p "$HOME/.local/bin"
cat > "$HOME/.local/bin/darky-theme" <<'EOF'
#!/usr/bin/env bash
echo "darky-theme $*" >> "${DARKY_TEST_LOG:-/dev/null}"
EOF
chmod +x "$HOME/.local/bin/darky-theme"
gsettings set org.gnome.desktop.interface color-scheme "prefer-light"
export DARKY_TEST_LOG="$HOME/test.log"
: > "$DARKY_TEST_LOG"
export PATH="$ROOT/tests/fakebin:/usr/bin:/bin"
if command -v timeout >/dev/null 2>&1; then
    XDG_CURRENT_DESKTOP=GNOME timeout 1 "$BIN" watch >/dev/null 2>&1 || true
    ck "GNOME watcher calls darky-theme theme auto" 'grep -qx "darky-theme theme auto" "$DARKY_TEST_LOG"'
    kwriteconfig6 --file kdeglobals --group General --key ColorScheme BreezeLight
    : > "$DARKY_TEST_LOG"
    XDG_CURRENT_DESKTOP=KDE timeout 1 "$BIN" watch >/dev/null 2>&1 || true
    ck "KDE watcher calls darky-theme theme auto" 'grep -qx "darky-theme theme auto" "$DARKY_TEST_LOG"'
    xfconf-query -c xsettings -p /Net/ThemeName -n -t string -s Greybird
    : > "$DARKY_TEST_LOG"
    XDG_CURRENT_DESKTOP=XFCE timeout 1 "$BIN" watch >/dev/null 2>&1 || true
    ck "XFCE watcher calls darky-theme theme auto" 'grep -qx "darky-theme theme auto" "$DARKY_TEST_LOG"'
    : > "$DARKY_TEST_LOG"
    XDG_CURRENT_DESKTOP=MATE timeout 1 "$BIN" watch >/dev/null 2>&1 || true
    ck "MATE watcher calls darky-theme theme auto" 'grep -qx "darky-theme theme auto" "$DARKY_TEST_LOG"'
    : > "$DARKY_TEST_LOG"
    XDG_CURRENT_DESKTOP=LXQt timeout 1 "$BIN" watch >/dev/null 2>&1 || true
    ck "generic desktop watcher calls darky-theme theme auto" 'grep -qx "darky-theme theme auto" "$DARKY_TEST_LOG"'
fi

# ── generic desktop light/dark ──
newhome generic-light
reset_de; export XDG_CURRENT_DESKTOP=LXQt
gsettings set org.gnome.desktop.interface color-scheme "prefer-light"
ck "generic desktop auto resolves blue-light" '[[ "$("$BIN" __test resolve-theme auto)" == blue-light ]]'
gsettings set org.gnome.desktop.interface color-scheme "prefer-dark"
ck "generic desktop auto resolves blue" '[[ "$("$BIN" __test resolve-theme auto)" == blue ]]'
gsettings reset org.gnome.desktop.interface color-scheme
gsettings reset org.gnome.desktop.interface gtk-theme
mkdir -p "$HOME/.config/gtk-3.0"
printf '[Settings]\ngtk-theme-name=Adwaita-dark\n' > "$HOME/.config/gtk-3.0/settings.ini"
ck "GTK settings.ini dark fallback" '! "$BIN" __test system-is-light >/dev/null 2>&1'
printf '[Settings]\ngtk-theme-name=Adwaita\n' > "$HOME/.config/gtk-3.0/settings.ini"
ck "GTK settings.ini light fallback" '"$BIN" __test system-is-light >/dev/null 2>&1'

# ── zsh plugin step is skipped for bash/fish ──
newhome zsh-skip
printf '# user zshrc\n' > "$HOME/.zshrc"
cp "$HOME/.zshrc" "$TEST_TMP/zshrc-before"
out="$("$BIN" __test install-zsh bash 2>&1)"; rc=$?
ck "bash skips zsh plugin step silently" '[[ $rc -eq 0 && -z "$out" ]] && cmp -s "$HOME/.zshrc" "$TEST_TMP/zshrc-before"'
out="$("$BIN" __test install-zsh fish 2>&1)"; rc=$?
ck "fish skips zsh plugin step silently" '[[ $rc -eq 0 && -z "$out" ]] && cmp -s "$HOME/.zshrc" "$TEST_TMP/zshrc-before"'

# ── GNOME retheme path (dconf profile + theme auto) ──
newhome gnome-retheme
XDG_CURRENT_DESKTOP=GNOME "$BIN" --retheme --theme blue > "$TEST_TMP/gnome-retheme.out" 2>&1; rc=$?
ck "GNOME retheme completes" '[[ $rc -eq 0 ]] && grep -q "Theme switched to Darky Blue." "$TEST_TMP/gnome-retheme.out"'
ck "GNOME retheme writes terminal profile" 'grep -q "dconf write /org/gnome/terminal/legacy/profiles:/" "$DARKY_TEST_LOG" && grep -q "background-color .#151C24." "$DARKY_TEST_LOG"'
ck "GNOME retheme records active theme" '[ -f "$HOME/.config/darky-backup/current-theme" ] && grep -qx blue "$HOME/.config/darky-backup/current-theme"'

newhome gnome-retheme-light
gsettings set org.gnome.desktop.interface color-scheme "prefer-light"
XDG_CURRENT_DESKTOP=ubuntu:GNOME "$BIN" __test resolve-theme auto > "$TEST_TMP/resolve.out" 2>&1
ck "GNOME auto picks light before retheme" 'grep -qx blue-light "$TEST_TMP/resolve.out"'

finish
