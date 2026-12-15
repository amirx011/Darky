#!/usr/bin/env bash
# Build and install Darky Terminal for the current user.
#
#   bash terminal/install.sh              # build (if needed) and install
#   bash terminal/install.sh --no-build   # install an existing release binary
#
# The app is installed per-user:
#   ~/.local/bin/darky-terminal
#   ~/.local/share/applications/darky-terminal.desktop
#   ~/.local/share/icons/hicolor/128x128/apps/darky-terminal.png
# Nothing here needs root; system build dependencies are only checked.
set -euo pipefail

TERM_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
NO_BUILD=0

print_deps() {
    cat <<'EOF'
Build dependencies on Linux:
  Debian/Ubuntu: sudo apt install libwebkit2gtk-4.1-dev libjavascriptcoregtk-4.1-dev libsoup-3.0-dev libgtk-3-dev librsvg2-dev libxdo-dev libssl-dev build-essential curl wget file
  Fedora:        sudo dnf install webkit2gtk4.1-devel javascriptcoregtk4.1-devel libsoup3-devel gtk3-devel librsvg2-devel libxdo-devel openssl-devel gcc curl wget file
  Arch:          sudo pacman -S webkit2gtk-4.1 javascriptcoregtk-4.1 libsoup3 gtk3 librsvg libxdo openssl base-devel curl wget file
  openSUSE:      sudo zypper install webkit2gtk4.1-devel javascriptcoregtk4.1-devel libsoup3-devel gtk3-devel librsvg2-devel libxdo-devel libopenssl-devel gcc curl wget file

Also needs Rust (cargo) and Node.js (npm). The Rust Tauri CLI is optional;
the project uses its local @tauri-apps/cli from devDependencies.
EOF
}

usage() {
    cat <<'EOF'
Usage: bash terminal/install.sh [--no-build]

  --no-build   Skip npm/Tauri build and install the release binary already in
               terminal/src-tauri/target/release/darky-terminal.
  -h, --help   Show this help.

Run the root ./install.sh first (or re-run it) so the selected theme and look
preset are written to ~/.config/darky-terminal/config.json.

EOF
    print_deps
}

for arg in "$@"; do
    case "$arg" in
        --no-build) NO_BUILD=1 ;;
        -h|--help) usage; exit 0 ;;
        *)
            echo "terminal/install.sh: unknown argument '$arg'" >&2
            usage >&2
            exit 2
            ;;
    esac
done

hint_deps() {
    echo "" >&2
    echo "Darky Terminal needs Tauri v2's Linux build dependencies:" >&2
    print_deps >&2
}

if [ "$NO_BUILD" -eq 0 ]; then
    missing=()
    for pkg in webkit2gtk-4.1 javascriptcoregtk-4.1 libsoup-3.0 gtk+-3.0; do
        if ! command -v pkg-config >/dev/null 2>&1 || ! pkg-config --exists "$pkg" 2>/dev/null; then
            missing+=("$pkg")
        fi
    done
    if [ "${#missing[@]}" -gt 0 ]; then
        echo "Darky Terminal: missing system libraries: ${missing[*]}" >&2
        hint_deps
        exit 1
    fi
    for tool in cargo npm; do
        if ! command -v "$tool" >/dev/null 2>&1; then
            echo "Darky Terminal: '$tool' is not installed." >&2
            hint_deps
            exit 1
        fi
    done

    cd "$TERM_DIR"
    if [ ! -d node_modules ] || [ ! -f node_modules/.package-lock.json ]; then
        echo "Installing frontend dependencies..."
        if [ -f package-lock.json ]; then
            npm ci --no-audit --no-fund || npm install --no-audit --no-fund
        else
            npm install --no-audit --no-fund
        fi
    fi
    echo "Building Darky Terminal (release)..."
    npm run tauri -- build --no-bundle
fi

BIN="$TERM_DIR/src-tauri/target/release/darky-terminal"
if [ ! -x "$BIN" ]; then
    echo "Darky Terminal: release binary not found at $BIN" >&2
    echo "Build it first with: bash terminal/install.sh" >&2
    exit 1
fi

DEST="$HOME/.local/bin"
APPS="$HOME/.local/share/applications"
ICON_DIR="$HOME/.local/share/icons/hicolor"
mkdir -p "$DEST" "$APPS" "$ICON_DIR/128x128/apps" "$ICON_DIR/512x512/apps"
install -m 755 "$BIN" "$DEST/darky-terminal"
install -m 644 "$TERM_DIR/src-tauri/icons/128x128.png" "$ICON_DIR/128x128/apps/darky-terminal.png"
install -m 644 "$TERM_DIR/src-tauri/icons/icon-512.png" "$ICON_DIR/512x512/apps/darky-terminal.png"

cat > "$APPS/darky-terminal.desktop" <<EOF
[Desktop Entry]
Type=Application
Version=1.0
Name=Darky Terminal
Name[fa]=ترمینال دارکی
Comment=A themed terminal with Darky presets and matte glass
Comment[fa]=ترمینال با تم‌ها و پریست‌های دارکی و ظاهر شیشه‌ای مات
Exec="$DEST/darky-terminal"
TryExec=$DEST/darky-terminal
Icon=darky-terminal
Terminal=false
Categories=System;TerminalEmulator;
Keywords=terminal;shell;darky;console;
StartupNotify=true
StartupWMClass=darky-terminal
EOF

if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database "$APPS" >/dev/null 2>&1 || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    gtk-update-icon-cache -q -t "$ICON_DIR" >/dev/null 2>&1 || true
fi

echo "Darky Terminal installed: $DEST/darky-terminal"
echo "Launcher entry: $APPS/darky-terminal.desktop"
if [[ ":$PATH:" != *":$DEST:"* ]]; then
    echo "Note: $DEST is not on PATH yet — run $DEST/darky-terminal or re-login."
fi
