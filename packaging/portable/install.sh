#!/usr/bin/env bash
# Per-user installer shipped inside the portable Darky tarball.
set -euo pipefail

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
# Bash 5.2+ treats `&` in a substitution replacement as the matched text.
shopt -u patsub_replacement 2>/dev/null || true
printf '%s\n' "${template//@EXEC@/$DEST/darky}" > "$APPS/darky.desktop"
chmod 644 "$APPS/darky.desktop"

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
