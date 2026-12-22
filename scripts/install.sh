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
#   ~/.local/share/icons/hicolor/{128x128,512x512}/apps/darky.png
# Nothing here needs root; system build dependencies are only checked.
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

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
NO_BUILD=0

print_deps() {
    cat <<'EOF'
Darky is a native Rust terminal (wgpu + winit + glyphon); it needs no browser
engine, web view, GTK or JavaScript toolchain to build or run.

Build requirements:
  - Rust (cargo) 1.90 or newer
  - A C linker (gcc / clang / lld)
  - Linux runtime libraries used through the app and graphics stack:

  Debian/Ubuntu: sudo apt install build-essential pkg-config \
      libwayland-dev libxkbcommon-dev libx11-dev libxcursor-dev libxi-dev \
      libxrandr-dev libxcb1-dev libvulkan-dev libegl1-mesa-dev \
      libgl1-mesa-dev libfontconfig1-dev libfreetype6-dev

  Fedora/RHEL:   sudo dnf install gcc pkgconf-pkg-config \
      wayland-devel libxkbcommon-devel libX11-devel libXcursor-devel \
      libXi-devel libXrandr-devel libxcb-devel \
      vulkan-loader-devel mesa-libEGL-devel mesa-libGL-devel \
      fontconfig-devel freetype-devel

  Arch:          sudo pacman -S base-devel pkgconf \
      wayland libxkbcommon libx11 libxcursor libxi libxrandr libxcb \
      vulkan-icd-loader mesa fontconfig freetype2

  openSUSE:      sudo zypper install gcc pkg-config \
      wayland-devel libxkbcommon-devel libX11-devel libXcursor-devel \
      libXi-devel libXrandr-devel libxcb-devel \
      libvulkan-devel libEGL-devel libGL-devel fontconfig-devel freetype2-devel
EOF
}

usage() {
    cat <<'EOF'
Usage: bash scripts/install.sh [--no-build | --uninstall]

  --no-build    Skip the cargo release build and install the release binary
                already at target/release/darky.
  --uninstall   Remove the per-user Darky app, launcher entry and icons.
                Configuration in ~/.config/darky is left untouched.
  -h, --help    Show this help.

On first launch Darky opens the default terminal and remembers your theme and
look preset in ~/.config/darky/config.json. The legacy theme installer
(Alacritty, zsh, Starship, ...) is written in Rust in crates/darky-legacy
and writes the same config file:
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
    echo "Darky needs the Rust toolchain and native graphics/runtime libraries:" >&2
    print_deps >&2
}

if [ "$NO_BUILD" -eq 0 ]; then
    missing=()
    if ! command -v cargo >/dev/null 2>&1; then
        missing+=("cargo")
    fi
    if ! command -v cc >/dev/null 2>&1 && ! command -v gcc >/dev/null 2>&1 && ! command -v clang >/dev/null 2>&1; then
        missing+=("cc")
    fi
    if [ "${#missing[@]}" -gt 0 ]; then
        echo "Darky: missing build tools: ${missing[*]}" >&2
        hint_deps
        exit 1
    fi

    cd "$REPO_DIR"
    echo "Building Darky (release)..."
    if ! cargo build --release --locked -p darky; then
        hint_deps
        exit 1
    fi
fi

BIN="${DARKY_BIN:-$REPO_DIR/target/release/darky}"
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

template="$(cat "$REPO_DIR/packaging/common/darky.desktop.in")"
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
echo "Launcher entry: $APPS/darky.desktop"
if [[ ":$PATH:" != *":$DEST:"* ]]; then
    echo "Note: $DEST is not on PATH yet — run $DEST/darky or re-login."
fi
