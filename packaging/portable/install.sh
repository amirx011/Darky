#!/usr/bin/env bash
# Per-user installer shipped inside the portable Darky tarball.
set -euo pipefail

if [ -z "${HOME:-}" ] || [[ "$HOME" != /* ]]; then
    echo "Darky: HOME must be set to an absolute path" >&2
    exit 1
fi
if [[ "$HOME" == *$'\n'* || "$HOME" == *$'\r'* ]]; then
    echo "Darky: HOME must not contain newline characters" >&2
    exit 1
fi

quote_desktop_exec() {
    local LC_ALL=C s="$1" out="" c i
    for ((i = 0; i < ${#s}; i++)); do
        c=${s:i:1}
        case "$c" in
            '\' | '"' | '$' | '`') out+="\\$c" ;;
            '%') out+="%%" ;;
            *) out+="$c" ;;
        esac
    done
    printf '"%s"' "$out"
}

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
BIN="$HERE/darky"
DEST="$HOME/.local/bin"
APPS="$HOME/.local/share/applications"
ICON_DIR="$HOME/.local/share/icons/hicolor"

if [ ! -x "$BIN" ]; then
    echo "darky binary not found next to this installer: $BIN" >&2
    exit 1
fi

mkdir -p "$DEST" "$APPS" "$ICON_DIR/128x128/apps" "$ICON_DIR/512x512/apps"
install -m 755 "$BIN" "$DEST/darky"
install -m 644 "$HERE/darky.png" "$ICON_DIR/512x512/apps/darky.png"
install -m 644 "$HERE/darky-128.png" "$ICON_DIR/128x128/apps/darky.png"
template="$(<"$HERE/darky.desktop")"
exec_arg="$(quote_desktop_exec "$DEST/darky")"
desktop_tmp="$(mktemp "$APPS/.darky.desktop.XXXXXX")"
trap 'rm -f -- "$desktop_tmp"' EXIT
printf '%s\n' "$template" | while IFS= read -r line || [ -n "$line" ]; do
    case "$line" in
        "Exec=@EXEC@") printf 'Exec=%s\n' "$exec_arg" ;;
        "TryExec=@EXEC@") printf 'TryExec=%s\n' "$DEST/darky" ;;
        *) printf '%s\n' "$line" ;;
    esac
done > "$desktop_tmp"
chmod 644 "$desktop_tmp"
mv -f -- "$desktop_tmp" "$APPS/darky.desktop"
desktop_tmp=""

if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database "$APPS" >/dev/null 2>&1 || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    gtk-update-icon-cache -q -t "$ICON_DIR" >/dev/null 2>&1 || true
fi

echo "Darky installed: $DEST/darky"
if [[ ":$PATH:" != *":$DEST:"* ]]; then
    echo "Note: $DEST is not on PATH yet — run $DEST/darky or re-login."
fi
