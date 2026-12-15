#!/usr/bin/env bash
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"
fails=0
ck() { if ! eval "$2"; then echo "FAIL: $1"; fails=$((fails+1)); else echo "ok: $1"; fi; }
newhome() { H="$TEST_TMP/home-$1"; rm -rf "$H"; mkdir -p "$H"; export HOME="$H"; export DARKY_TEST_LOG="$H/test.log"; : > "$DARKY_TEST_LOG"; }
load_install() {
  source <(head -n -2 $ROOT/install.sh)
  source $ROOT/darky-terminal-state.sh
}
load_uninstall() {
  source <(head -n -2 $ROOT/uninstall.sh)
  source $ROOT/darky-terminal-state.sh
}
export PATH="$ROOT/tests/fakebin:/usr/bin:/bin"

newhome zoxide1
load_install
cat > "$HOME/.zshrc" <<'RC'
export PATH="/usr/bin:$PATH"
eval "$(zoxide init zsh)"
  eval "$(zoxide init zsh)"  # keep this comment
source <(zoxide init bash)
# command -v zoxide >/dev/null 2>&1 && eval "$(zoxide init zsh)"
RC
out="$(guard_stale_zoxide_init "$HOME/.zshrc" 2>&1)"; rc=$?
ck "guard succeeds" '[[ $rc -eq 0 && "$out" == *"Guarded 3 stale zoxide init"* ]]'
ck "plain line guarded" 'grep -qxF "command -v zoxide >/dev/null 2>&1 && eval \"\$(zoxide init zsh)\"  # Darky guard" "$HOME/.zshrc"'
ck "indent and comment preserved" 'grep -qxF "  command -v zoxide >/dev/null 2>&1 && eval \"\$(zoxide init zsh)\"  # keep this comment  # Darky guard" "$HOME/.zshrc"'
ck "source process substitution guarded" 'grep -qxF "command -v zoxide >/dev/null 2>&1 && source <(zoxide init bash)  # Darky guard" "$HOME/.zshrc"'
ck "already commented line untouched" 'grep -qxF "# command -v zoxide >/dev/null 2>&1 && eval \"\$(zoxide init zsh)\"" "$HOME/.zshrc"'
cp "$HOME/.zshrc" "$HOME/before-rerun"
guard_stale_zoxide_init "$HOME/.zshrc" >/dev/null
ck "idempotent rerun" 'cmp -s "$HOME/.zshrc" "$HOME/before-rerun"'

# Guarded line is silent when zoxide is absent and still works when present.
mkdir -p "$HOME/bin-missing" "$HOME/bin-present"
cat > "$HOME/bin-present/zoxide" <<'Z'
#!/bin/sh
echo "HOOK_OK"
Z
chmod +x "$HOME/bin-present/zoxide"
cat > "$HOME/.zshrc.eval" <<'RC'
command -v zoxide >/dev/null 2>&1 && eval "$(zoxide init zsh)"
RC
# Use a fake zsh init script instead of asking zoxide to emit zsh code.
cat > "$HOME/bin-present/zoxide" <<'Z'
#!/bin/sh
echo 'echo HOOK_OK'
Z
chmod +x "$HOME/bin-present/zoxide"
if ZSH_BIN="$(command -v zsh 2>/dev/null)"; then
    err="$(PATH="$HOME/bin-missing" "$ZSH_BIN" -c 'source "$1"' _ "$HOME/.zshrc.eval" 2>&1 >/dev/null | head -c 100)"; rc=$?
    ck "guarded line does not run missing zoxide" '[[ -z "$err" ]]'
    out="$(PATH="$HOME/bin-present" "$ZSH_BIN" -c 'source "$1"' _ "$HOME/.zshrc.eval" 2>&1)"; rc=$?
    ck "guarded line runs when zoxide exists" '[[ $rc -eq 0 && "$out" == "HOOK_OK" ]]'
else
    echo "SKIP: zsh is not installed"
fi

newhome zoxide2
load_uninstall
cat > "$HOME/.zshrc" <<'RC'
export PATH="/usr/bin:$PATH"
command -v zoxide >/dev/null 2>&1 && eval "$(zoxide init zsh)"  # Darky guard
  command -v zoxide >/dev/null 2>&1 && eval "$(zoxide init bash)"  # keep  # Darky guard
command -v zoxide >/dev/null 2>&1 && eval "$(zoxide init zsh)"
[ -r "$HOME/.local/share/darky/zsh/zsh-autosuggestions/zsh-autosuggestions.zsh" ] && source "$HOME/.local/share/darky/zsh/zsh-autosuggestions/zsh-autosuggestions.zsh"  # Darky
RC
strip_darky_shell_lines "$HOME/.zshrc"
ck "uninstall restores plain zoxide line" 'grep -qxF "eval \"\$(zoxide init zsh)\"" "$HOME/.zshrc"'
ck "uninstall restores indented/comment zoxide line" 'grep -qxF "  eval \"\$(zoxide init bash)\"  # keep" "$HOME/.zshrc"'
ck "uninstall keeps user own guard" 'grep -qxF "command -v zoxide >/dev/null 2>&1 && eval \"\$(zoxide init zsh)\"" "$HOME/.zshrc"'
ck "uninstall removes Darky plugin line" '! grep -q "darky/zsh" "$HOME/.zshrc"'

echo "FAILS=$fails"
exit $fails
