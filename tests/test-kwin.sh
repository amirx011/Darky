#!/usr/bin/env bash
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"
fails=0
ck() { if ! eval "$2"; then echo "FAIL: $1"; fails=$((fails+1)); else echo "ok: $1"; fi; }
newhome() { H="$TEST_TMP/home-$1"; rm -rf "$H"; mkdir -p "$H/.config"; export HOME="$H"; export DARKY_TEST_LOG="$H/test.log"; : > "$DARKY_TEST_LOG"; }
source_state() { source $ROOT/darky-terminal-state.sh; }
source_install() {
  source <(head -n -2 $ROOT/install.sh)
  source_state
  DARKY_THEME_NAME="Darky Blue"; DARKY_FONT_FAMILY="JetBrains Mono"; set_theme_palette blue
  DESKTOP=kde
}
source_uninstall() { source <(head -n -1 $ROOT/uninstall.sh); }
export PATH="$ROOT/tests/fakebin:/usr/bin:/bin"
KWC=$(command -v kwriteconfig6)
KRC=$(command -v kreadconfig6)
export KWC KRC

newhome kwin1
source_install
"$KWC" --file "$HOME/.config/kwinrc" --group Plugins --key blurEnabled false
"$KWC" --file "$HOME/.config/kwinrulesrc" --group General --key Order "aaaaaaaa-1111-1111-1111-111111111111,9cc4209d-5d83-49c7-ae6e-85aed8132fb4,bbbbbbbb-2222-2222-2222-222222222222"
"$KWC" --file "$HOME/.config/kwinrulesrc" --group aaaaaaaa-1111-1111-1111-111111111111 --key Description "User rule A"
"$KWC" --file "$HOME/.config/kwinrulesrc" --group bbbbbbbb-2222-2222-2222-222222222222 --key Description "User rule B"
TERMINALS=(kitty xterm urxvt st gnome-terminal)
apply_kwin_glass >/dev/null
ck "kwin blur enabled" '[[ "$("$KRC" --file "$HOME/.config/kwinrc" --group Plugins --key blurEnabled)" == true ]]'
ck "kwin prev saved false" 'grep -qx "KWIN_BLUR_PREV=false" "$HOME/.config/darky-backup/terminal-extras"'
ck "4 rules written" '[[ $(grep -cE "^\\[(9cc4209d|a29bfe55|f6ff8154|4cab248e)-" "$HOME/.config/kwinrulesrc") -eq 4 ]]'
ck "gnome rule regex" '[[ "$("$KRC" --file "$HOME/.config/kwinrulesrc" --group 9cc4209d-5d83-49c7-ae6e-85aed8132fb4 --key wmclassmatch)" == 3 && "$("$KRC" --file "$HOME/.config/kwinrulesrc" --group 9cc4209d-5d83-49c7-ae6e-85aed8132fb4 --key wmclass)" == "gnome-terminal|org\\.gnome\\.Terminal" ]]'
ck "xterm rule substring/force" '[[ "$("$KRC" --file "$HOME/.config/kwinrulesrc" --group a29bfe55-2f89-4cfa-a803-6a7557ff0a20 --key wmclassmatch)" == 2 && "$("$KRC" --file "$HOME/.config/kwinrulesrc" --group a29bfe55-2f89-4cfa-a803-6a7557ff0a20 --key opacityactive)" == 80 && "$("$KRC" --file "$HOME/.config/kwinrulesrc" --group a29bfe55-2f89-4cfa-a803-6a7557ff0a20 --key opacityactiverule)" == 2 && "$("$KRC" --file "$HOME/.config/kwinrulesrc" --group a29bfe55-2f89-4cfa-a803-6a7557ff0a20 --key opacityinactive)" == 85 && "$("$KRC" --file "$HOME/.config/kwinrulesrc" --group a29bfe55-2f89-4cfa-a803-6a7557ff0a20 --key opacityinactiverule)" == 2 ]]'
ck "user rules preserved + Order cleaned" 'grep -q "^\\[aaaaaaaa-1111-1111-1111-111111111111\\]" "$HOME/.config/kwinrulesrc" && grep -q "^\\[bbbbbbbb-2222-2222-2222-222222222222\\]" "$HOME/.config/kwinrulesrc" && OUT="$("$KRC" --file "$HOME/.config/kwinrulesrc" --group General --key Order)"; [[ "$OUT" == "aaaaaaaa-1111-1111-1111-111111111111,bbbbbbbb-2222-2222-2222-222222222222" ]]'
# rerun keeps first snapshot
"$KWC" --file "$HOME/.config/kwinrc" --group Plugins --key blurEnabled false
apply_kwin_glass >/dev/null
ck "rerun keeps original prev false" 'grep -qx "KWIN_BLUR_PREV=false" "$HOME/.config/darky-backup/terminal-extras"'
ck "rerun still 4 rules" '[[ $(grep -cE "^\\[(9cc4209d|a29bfe55|f6ff8154|4cab248e)-" "$HOME/.config/kwinrulesrc") -eq 4 ]]'

# uninstall cleanup
source_uninstall
remove_kwin_glass >/dev/null
ck "uninstall restores blur false" '[[ "$("$KRC" --file "$HOME/.config/kwinrc" --group Plugins --key blurEnabled)" == false ]]'
ck "uninstall removes darky rules" '! grep -qE "^\\[(9cc4209d|a29bfe55|f6ff8154|4cab248e)-" "$HOME/.config/kwinrulesrc"'
ck "uninstall keeps user rules" 'grep -q "^\\[aaaaaaaa-1111-1111-1111-111111111111\\]" "$HOME/.config/kwinrulesrc" && grep -q "^\\[bbbbbbbb-2222-2222-2222-222222222222\\]" "$HOME/.config/kwinrulesrc"'
ck "uninstall Order only user" 'OUT="$("$KRC" --file "$HOME/.config/kwinrulesrc" --group General --key Order)"; [[ "$OUT" == "aaaaaaaa-1111-1111-1111-111111111111,bbbbbbbb-2222-2222-2222-222222222222" ]]'

newhome kwin2
source_install
TERMINALS=(kitty xterm)
apply_kwin_glass >/dev/null
ck "unset prev sentinel" 'grep -qx "KWIN_BLUR_PREV=__DARKY_UNSET__" "$HOME/.config/darky-backup/terminal-extras"'
ck "only xterm rule for kitty+xterm" 'grep -q "^\\[a29bfe55-2f89-4cfa-a803-6a7557ff0a20\\]" "$HOME/.config/kwinrulesrc" && ! grep -q "^\\[9cc4209d-" "$HOME/.config/kwinrulesrc"'
source_uninstall
remove_kwin_glass >/dev/null
ck "uninstall deletes blur key when originally unset" '[[ -z "$("$KRC" --file "$HOME/.config/kwinrc" --group Plugins --key blurEnabled)" ]] && ! grep -q "blurEnabled" "$HOME/.config/kwinrc"'
ck "uninstall removes xterm rule" '! grep -q "^\\[a29bfe55-" "$HOME/.config/kwinrulesrc"'

# already true: prev saved true, no unnecessary write but stays true
newhome kwin3
source_install
"$KWC" --file "$HOME/.config/kwinrc" --group Plugins --key blurEnabled true
TERMINALS=(st)
apply_kwin_glass >/dev/null
ck "prev true saved" 'grep -qx "KWIN_BLUR_PREV=true" "$HOME/.config/darky-backup/terminal-extras" && [[ "$("$KRC" --file "$HOME/.config/kwinrc" --group Plugins --key blurEnabled)" == true ]]'
ck "st rule" '[[ "$("$KRC" --file "$HOME/.config/kwinrulesrc" --group 4cab248e-09ba-4a4c-a1b0-4bc16e23e110 --key opacityactive)" == 80 ]]'

echo "FAILS=$fails"
exit $fails
