#!/usr/bin/env bash
# Build and install Darky for the current user.
#
#   bash scripts/install.sh              # build (if needed) and install
#   bash scripts/install.sh --no-build   # install the existing release binary
#   bash scripts/install.sh --uninstall  # remove the per-user install
#
# The app is installed per-user:
#   ~/.local/bin/darky
#   ~/.local/share/applications/darky.desktop
#   ~/.local/share/icons/hicolor/*/apps/darky.png
# Nothing here needs root; system build dependencies are only checked.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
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
Usage: bash scripts/install.sh [--no-build | --uninstall]

  --no-build    Skip the npm/Tauri build and install the release binary
                already at src-tauri/target/release/darky.
  --uninstall   Remove the per-user Darky app, launcher entry and icons.
                Configuration in ~/.config/darky is left untouched.
  -h, --help    Show this help.

On first launch Darky asks nothing: it opens the default terminal and
remembers your theme and look preset in ~/.config/darky/config.json.
The legacy theme installer (kitty, Alacritty, zsh, Starship, ...) is written
in Rust in crates/darky-legacy and writes the same config file:
  cargo run --manifest-path crates/darky-legacy/Cargo.toml -- install
EOF
    print_deps
}

for arg in "$@"; do
    case "$arg" in
        --no-build) NO_BUILD=1 ;;
        --uninstall)
            exec bash "$SCRIPT_DIR/uninstall.sh"
            ;;
        -h|--help) usage; exit 0 ;;
        *)
            echo "scripts/install.sh: unknown argument '$arg'" >&2
            usage >&2
            exit 2
            ;;
    esac
done

hint_deps() {
    echo "" >&2
    echo "Darky needs Tauri v2's Linux build dependencies:" >&2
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
        echo "Darky: missing system libraries: ${missing[*]}" >&2
        hint_deps
        exit 1
    fi
    for tool in cargo npm; do
        if ! command -v "$tool" >/dev/null 2>&1; then
            echo "Darky: '$tool' is not installed." >&2
            hint_deps
            exit 1
        fi
    done

    cd "$REPO_DIR"
    if [ ! -d node_modules ] || [ ! -f node_modules/.package-lock.json ]; then
        echo "Installing frontend dependencies..."
        if [ -f package-lock.json ]; then
            npm ci --no-audit --no-fund || npm install --no-audit --no-fund
        else
            npm install --no-audit --no-fund
        fi
    fi
    echo "Building Darky (release)..."
    npm run tauri -- build --no-bundle
fi

BIN="${DARKY_BIN:-$REPO_DIR/src-tauri/target/release/darky}"
if [ ! -x "$BIN" ]; then
    echo "Darky: release binary not found at $BIN" >&2
    echo "Build it first with: bash scripts/install.sh" >&2
    exit 1
fi

DEST="$HOME/.local/bin"
APPS="$HOME/.local/share/applications"
ICON_DIR="$HOME/.local/share/icons/hicolor"
mkdir -p "$DEST" "$APPS" "$ICON_DIR/128x128/apps" "$ICON_DIR/512x512/apps"
install -m 755 "$BIN" "$DEST/darky"
install -m 644 "$REPO_DIR/assets/icons/128x128.png" "$ICON_DIR/128x128/apps/darky.png"
install -m 644 "$REPO_DIR/assets/icons/512x512.png" "$ICON_DIR/512x512/apps/darky.png"

sed "s|@EXEC@|$DEST/darky|g" "$REPO_DIR/packaging/common/darky.desktop.in" > "$APPS/darky.desktop"
chmod 644 "$APPS/darky.desktop"

if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database "$APPS" >/dev/null 2>&1 || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    gtk-update-icon-cache -q -t "$ICON_DIR" >/dev/null 2>&1 || true
fi

echo "Darky installed: $DEST/darky"
echo "Launcher entry: $APPS/darky.desktop"
if [[ ":$PATH:" != *":$DEST:"* ]]; then
    echo "Note: $DEST is not on PATH yet — run $DEST/darky or re-login."
fi
