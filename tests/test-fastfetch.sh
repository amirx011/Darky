#!/usr/bin/env bash
# Fastfetch config uses the normal per-OS built-in logo (type auto) instead of
# the old bat and shows the local IP; retheme migrates old configs.
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"
export PATH="$ROOT/tests/fakebin:/usr/bin:/bin"

newhome fastfetch-migrate
mkdir -p "$HOME/.config/fastfetch"
cat > "$HOME/.config/fastfetch/config.jsonc" <<'JSON'
{
  "logo": { "type": "file", "source": "~/.config/fastfetch/bat.txt" },
  "modules": []
}
JSON
cat > "$HOME/.config/fastfetch/config-startup.jsonc" <<'JSON'
{
  "logo": {
    "type": "file",
    "source": "~/.config/fastfetch/bat.txt",
    "color": { "1": "#5B9BD5" }
  },
  "modules": []
}
JSON
cat > "$HOME/.config/fastfetch/bat.txt" <<'BAT'
    =/\                 /\=
    / \'._   (\_/)   _.'/ \
   / .''._'--(o.o)--'_.''. \
  /.' _/ |`'=/ " \='`| \_ `.\
 /` .' `\;-,'\___/',-;/` '. '\
/.-'       `\(-V-)/`       `-.\
`            "   "            `
BAT
out="$(XDG_CURRENT_DESKTOP=KDE "$BIN" --retheme --theme purple 2>&1)"; rc=$?
ck "retheme completes with existing fastfetch config" '[[ $rc -eq 0 && "$out" == *"Theme switched to Darky Purple."* ]]'
cfg="$HOME/.config/fastfetch/config.jsonc"
startup="$HOME/.config/fastfetch/config-startup.jsonc"
ck "fastfetch config marked as Darky" 'grep -q "^// Darky fastfetch config" "$cfg" && grep -q "^// Darky fastfetch config" "$startup"'
ck "fastfetch uses normal OS logo" 'grep -q "\"type\": \"auto\"" "$cfg" && ! grep -q "\"type\": \"small\"" "$cfg" && ! grep -q "\"source\"" "$cfg" && ! grep -q "bat.txt" "$cfg" && [ ! -e "$HOME/.config/fastfetch/bat.txt" ]'
ck "startup banner uses normal OS logo" 'grep -q "\"type\": \"auto\"" "$startup" && ! grep -q "\"type\": \"small\"" "$startup" && ! grep -q "\"source\"" "$startup" && ! grep -q "bat.txt" "$startup"'
ck "fastfetch lists local IP" 'grep -q "\"type\": \"localip\"" "$cfg" && grep -q "Local IP" "$cfg"'
ck "local IP row uses themed true colour" 'grep -q "38;2;" "$cfg" && ! grep -q "38;5;240m" "$cfg"'
ck "legacy fastfetch assets use normal OS logo and local IP" 'grep -q "\"type\": \"auto\"" "$LEGACY/config.jsonc" "$LEGACY/config-startup.jsonc" && ! grep -q "\"type\": \"small\"" "$LEGACY/config.jsonc" "$LEGACY/config-startup.jsonc" && ! grep -q "\"source\"" "$LEGACY/config.jsonc" "$LEGACY/config-startup.jsonc" && ! grep -q "bat.txt" "$LEGACY/config.jsonc" "$LEGACY/config-startup.jsonc" && [ ! -e "$LEGACY/bat.txt" ] && grep -q "\"type\": \"localip\"" "$LEGACY/config.jsonc"'

if command -v fastfetch >/dev/null 2>&1; then
    out="$(fastfetch --config "$cfg" --pipe 2>&1)"; rc=$?
    ck "fastfetch accepts regenerated config" '[[ $rc -eq 0 && "$out" == *"Local IP"* ]]'
    ck "fastfetch renders the normal OS logo (not the old bat)" '[[ "$out" != *"(o.o)"* ]]'
fi

newhome fastfetch-custom-startup
mkdir -p "$HOME/.config/fastfetch"
printf '{"logo":{"type":"auto"},"modules":[]}\n' > "$HOME/.config/fastfetch/config.jsonc"
printf '{"logo":{"type":"auto"},"modules":[],"display":{"color":{"title":"#112233"}}}\n' > "$HOME/.config/fastfetch/config-startup.jsonc"
XDG_CURRENT_DESKTOP=KDE "$BIN" --retheme --theme orange >/dev/null 2>&1
ck "custom startup config stays custom while recolouring" 'grep -q "\"modules\":\\[\\]" "$HOME/.config/fastfetch/config-startup.jsonc" && ! grep -q "^// Darky fastfetch config" "$HOME/.config/fastfetch/config-startup.jsonc" && grep -qi "#E95420\\|#e95420" "$HOME/.config/fastfetch/config-startup.jsonc"'

# The startup banner is opt-in through the legacy installer / darky-theme CLI:
# the rc line is added only when requested and removed again when turned off.
newhome fastfetch-banner-toggle
rc="$HOME/.bashrc"
printf 'echo keep\n' > "$rc"
"$BIN" __test set-banner "$rc" on >/dev/null 2>&1
"$BIN" __test set-banner "$rc" on >/dev/null 2>&1
ck "banner line added once on opt-in" '[[ $(grep -cF "fastfetch --config ~/.config/fastfetch/config-startup.jsonc" "$rc") -eq 1 ]] && grep -qx "echo keep" "$rc"'
ck "banner status reports on" '[[ "$("$BIN" __test banner-status "$rc" 2>/dev/null)" == "on" ]]'
"$BIN" __test set-banner "$rc" off >/dev/null 2>&1
ck "banner line removed when disabled" '! grep -q "config-startup.jsonc" "$rc" && grep -qx "echo keep" "$rc"'
ck "banner status reports off" '[[ "$("$BIN" __test banner-status "$rc" 2>/dev/null)" == "off" ]]'

finish
