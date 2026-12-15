#!/usr/bin/env bash
# Fish greeting suppression, idempotence, config validity and uninstall cleanup.
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"
export PATH="$ROOT/tests/fakebin:/usr/bin:/bin"

if ! command -v fish >/dev/null 2>&1; then
    echo "SKIP: fish is not installed"
    finish
fi

newhome fish-greeting
load_install
cfg="$HOME/.config/fish/config.fish"
mkdir -p "$(dirname "$cfg")"
cat > "$cfg" <<'EOF'
set -gx EDITOR vim
alias ll='ls -l'
EOF

setup_fish > /dev/null 2>&1
setup_fish > /dev/null 2>&1
ck "fish greeting line added once" '[[ $(grep -cF "fish_greeting \"\"  # Darky" "$cfg") -eq 1 ]]'
ck "fish user config preserved" 'grep -qx "set -gx EDITOR vim" "$cfg" && grep -qx "alias ll='\''ls -l'\''" "$cfg"'
ck "fish config syntax valid" 'fish -n "$cfg"'

err="$(HOME="$HOME" fish -i -c 'true' 2>&1)" || true
ck "fish prints no welcome banner" '[[ "$err" != *"Welcome to fish"* ]]'
out="$(HOME="$HOME" fish -c 'fish_greeting' 2>&1)"
ck "fish_greeting evaluates empty" '[[ -z "$out" ]]'

# Even a user-defined greeting set earlier in config.fish is overridden by the
# appended Darky line, so the welcome text never appears on this machine.
cat > "$cfg" <<'EOF'
set -g fish_greeting "Welcome to fish, custom"
EOF
setup_fish > /dev/null 2>&1
err="$(HOME="$HOME" fish -i -c 'true' 2>&1)" || true
ck "custom greeting also suppressed" '[[ "$err" != *"Welcome to fish"* ]]'
ck "fish greeting line still only once" '[[ $(grep -cF "fish_greeting \"\"  # Darky" "$cfg") -eq 1 ]]'

# strip_darky_shell_lines (used by uninstall) removes our line only.
load_uninstall
strip_darky_shell_lines "$cfg"
ck "uninstall removes greeting line" '! grep -q "fish_greeting.*Darky" "$cfg"'
ck "uninstall leaves user greeting alone" 'grep -qF "set -g fish_greeting \"Welcome to fish, custom\"" "$cfg"'

# apply_shell_default must invoke fish setup even when no terminal exists.
newhome fish-no-terminal
load_install
mkdir -p "$HOME/.local/bin"
cat > "$HOME/.local/bin/starship" <<'EOF'
#!/usr/bin/env bash
exit 0
EOF
chmod +x "$HOME/.local/bin/starship"
export PATH="$HOME/.local/bin:$ROOT/tests/fakebin:/usr/bin:/bin"
CHOSEN_SHELL=fish
SHELL_RC="$HOME/.config/fish/config.fish"
PREV_SHELL_NAME=fish
set_login_shell() { :; }
apply_shell_default > /dev/null 2>&1
ck "fish setup runs without terminals" '[ -f "$SHELL_RC" ] && grep -qF "fish_greeting \"\"  # Darky" "$SHELL_RC"'
ck "starship init wired in fish" 'grep -qF "starship init fish | source  # Darky" "$SHELL_RC"'

finish
