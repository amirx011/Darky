#!/usr/bin/env bash
# Remove the per-user Darky installation created by scripts/install.sh.
# Configuration in ~/.config/darky is intentionally left in place.
set -euo pipefail

if [ -z "${HOME:-}" ] || [[ "$HOME" != /* ]]; then
    echo "Darky: HOME must be set to an absolute path" >&2
    exit 1
fi
if [[ "$HOME" == *$'\n'* || "$HOME" == *$'\r'* ]]; then
    echo "Darky: HOME must not contain newline characters" >&2
    exit 1
fi

DEST="$HOME/.local/bin/darky"
DESKTOP="$HOME/.local/share/applications/darky.desktop"
ICON_DIR="$HOME/.local/share/icons/hicolor"

removed=0
for target in "$DEST" "$DESKTOP" \
    "$ICON_DIR/128x128/apps/darky.png" "$ICON_DIR/512x512/apps/darky.png"; do
    # Unlink only the expected file or symlink itself; never follow a link
    # into user data or recurse into directories.
    if [ -L "$target" ] || [ -f "$target" ]; then
        rm -f -- "$target"
        removed=1
    fi
done

if [ "$removed" -eq 0 ]; then
    echo "Darky is not installed in ~/.local — nothing to remove."
    exit 0
fi

if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database "$HOME/.local/share/applications" >/dev/null 2>&1 || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1 && [ -d "$ICON_DIR" ]; then
    gtk-update-icon-cache -q -t "$ICON_DIR" >/dev/null 2>&1 || true
fi

echo "Removed the per-user Darky app and launcher entry."
echo "Your settings are still in ${XDG_CONFIG_HOME:-$HOME/.config}/darky."
