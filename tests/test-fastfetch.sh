#!/usr/bin/env bash
# Fastfetch config uses the distro logo (not the old bat file) and shows the
# local IP; retheme migrates both existing fastfetch configs.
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
out="$(XDG_CURRENT_DESKTOP=KDE "$BIN" --retheme --theme purple 2>&1)"; rc=$?
ck "retheme completes with existing fastfetch config" '[[ $rc -eq 0 && "$out" == *"Theme switched to Darky Purple."* ]]'
cfg="$HOME/.config/fastfetch/config.jsonc"
startup="$HOME/.config/fastfetch/config-startup.jsonc"
ck "fastfetch config marked as Darky" 'grep -q "^// Darky fastfetch config" "$cfg" && grep -q "^// Darky fastfetch config" "$startup"'
ck "fastfetch uses system logo instead of bat" '! grep -q "bat.txt" "$cfg" && ! grep -q "\"source\"" "$cfg" && grep -q "\"type\": \"auto\"" "$cfg"'
ck "startup banner migrated away from bat" '! grep -q "bat.txt" "$startup" && grep -q "\"type\": \"auto\"" "$startup"'
ck "fastfetch lists local IP" 'grep -q "\"type\": \"localip\"" "$cfg" && grep -q "Local IP" "$cfg"'
ck "local IP row uses themed true colour" 'grep -q "38;2;" "$cfg" && ! grep -q "38;5;240m" "$cfg"'
ck "legacy fastfetch assets use system logo and local IP" '! grep -q "bat.txt" "$LEGACY/config.jsonc" "$LEGACY/config-startup.jsonc" && grep -q "\"type\": \"localip\"" "$LEGACY/config.jsonc"'

if command -v fastfetch >/dev/null 2>&1; then
    out="$(fastfetch --config "$cfg" --pipe 2>&1)"; rc=$?
    ck "fastfetch accepts regenerated config" '[[ $rc -eq 0 && "$out" == *"Local IP"* ]]'
fi

newhome fastfetch-custom-startup
mkdir -p "$HOME/.config/fastfetch"
printf '{"logo":{"type":"auto"},"modules":[]}\n' > "$HOME/.config/fastfetch/config.jsonc"
printf '{"logo":{"type":"auto"},"modules":[],"display":{"color":{"title":"#112233"}}}\n' > "$HOME/.config/fastfetch/config-startup.jsonc"
XDG_CURRENT_DESKTOP=KDE "$BIN" --retheme --theme orange >/dev/null 2>&1
ck "custom startup config stays custom while recolouring" 'grep -q "\"modules\":\\[\\]" "$HOME/.config/fastfetch/config-startup.jsonc" && ! grep -q "^// Darky fastfetch config" "$HOME/.config/fastfetch/config-startup.jsonc" && grep -qi "#E95420\\|#e95420" "$HOME/.config/fastfetch/config-startup.jsonc"'

finish
