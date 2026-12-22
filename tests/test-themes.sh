#!/usr/bin/env bash
# Theme coverage: all six colour families (dark + light) are accepted by the
# installer, the switcher CLI and the embedded Konsole schemes.
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"
export PATH="$ROOT/tests/fakebin:/usr/bin:/bin"

newhome themes-list
out="$("$BIN" list 2>&1)"; rc=$?
ck "theme list succeeds" '[[ $rc -eq 0 ]] && [[ "$out" == *"Darky themes"* ]]'
for t in blue orange purple green teal rose blue-light orange-light purple-light green-light teal-light rose-light; do
    ck "theme list includes $t" '[[ "$out" == *"$t"* ]]'
done

newhome themes-retheme-teal
mkdir -p "$HOME/.config/ghostty"
out="$(XDG_CURRENT_DESKTOP=KDE "$BIN" --retheme --theme teal 2>&1)"; rc=$?
ck "retheme teal succeeds" '[[ $rc -eq 0 && "$out" == *"Theme switched to Darky Teal."* ]]'
ck "teal ghostty colours" 'grep -q "^background = #060D0C$" "$HOME/.config/ghostty/darky.conf" && grep -q "^foreground = #EFFAF8$" "$HOME/.config/ghostty/darky.conf"'
ck "teal konsole scheme installed" '[ -f "$HOME/.local/share/konsole/DarkyTeal.colorscheme" ] && grep -q "^ColorScheme=DarkyTeal$" "$HOME/.local/share/konsole/Darky.profile"'
ck "embedded schemes include rose/teal variants" '[ -f "$HOME/.local/share/konsole/DarkyRose.colorscheme" ] && [ -f "$HOME/.local/share/konsole/DarkyRoseLight.colorscheme" ] && [ -f "$HOME/.local/share/konsole/DarkyTealLight.colorscheme" ]'

newhome themes-cli-rose-light
out="$(XDG_CURRENT_DESKTOP=KDE "$BIN" theme rose-light 2>&1)"; rc=$?
ck "darky-theme switches to rose-light" '[[ $rc -eq 0 && "$out" == *"Theme switched to Darky Rose Light."* ]]'
ck "rose-light recorded as current" '[ -f "$HOME/.config/darky-backup/current-theme" ] && grep -qx rose-light "$HOME/.config/darky-backup/current-theme"'
ck "rose-light ghostty colours" 'grep -q "^background = #FDF3F8$" "$HOME/.config/ghostty/darky.conf" && grep -q "^foreground = #2A1621$" "$HOME/.config/ghostty/darky.conf"'

ck "unknown theme is still rejected" '! "$BIN" --retheme --theme neon >/dev/null 2>&1'

newhome themes-cli-help
"$BIN" __test install-cli bash >/dev/null 2>&1
ck "darky-theme help lists teal and rose" '"$HOME/.local/bin/darky-theme" --help | grep -q "teal, rose"'

finish
