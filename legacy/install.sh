#!/usr/bin/env bash

# ╔══════════════════════════════════════════════╗
# ║         Darky-Plasma Installer               ║
# ║  Supports: Arch, Fedora, RHEL, Debian, SUSE, ║
# ║  Alpine, Void, Gentoo, Solus, NixOS          ║
# ╚══════════════════════════════════════════════╝

# NOTE: `set -e` is deliberately NOT used.
# A single failing optional step (package not in the repo, no network, mirror
# down, permission denied, missing tool...) must never abort the whole
# installation — every step reports a warning and the installer moves on.
# The only hard stops are the explicit `error` calls in detect_distro and
# check_git, where nothing else could possibly work.

REPO_URL="https://github.com/amirx011/Darky"
TMP_DIR="/tmp/darky-install"

# NixOS packages are declarative, so the installer never installs system
# packages there. Anything missing is collected here and printed once at the
# end as an `environment.systemPackages` line.
DARKY_NIX_MISSING=()
DARKY_NIX_SHELL_HINTED=0

# Shell the user was running before this run changed anything. Captured in
# install_shell() so apply_shell_default() can migrate the right config even
# after chsh/ml4w already point at the new shell.
PREV_SHELL_NAME=""

# Set by install_terminal_theme() when at least one emulator was themed, so
# main() only relaunches a terminal when there is something new to show.
DARKY_TERMINAL_THEMED=0

# Font family every terminal writer uses. install_fonts() switches it to the
# Nerd Font variant when that font is present, so the prompt icons have glyphs.
DARKY_FONT_FAMILY="JetBrains Mono"
DARKY_NERD=0

# --retheme: re-apply the colour theme only. This is what the installed
# `darky` command runs; it never installs packages or touches shell config.
DARKY_RETHEME=0

# ─── Shared terminal state module ─────────────
# Saves the user's pre-Darky terminal setup so uninstall.sh can put it back.
# The file lives next to this script (repo root) and is optional: if it is
# missing, the installer still works, only the restore step is skipped.
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" 2>/dev/null && pwd)"
if [ -n "$SCRIPT_DIR" ] && [ -f "$SCRIPT_DIR/darky-state.sh" ]; then
    # shellcheck source=darky-state.sh
    . "$SCRIPT_DIR/darky-state.sh"
fi
# The module is optional; keep the theme writers from failing if it is absent.
if ! declare -F darky_extra_save >/dev/null; then
    darky_extra_save() { :; }
fi
if ! declare -F darky_extra_get >/dev/null; then
    darky_extra_get() { :; }
fi

# ─── Colors ───────────────────────────────────
RED='\033[0;31m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
CYAN='\033[0;36m'
BOLD='\033[1m'
RESET='\033[0m'

info()    { echo -e "${CYAN}[INFO]${RESET}  $*"; }
success() { echo -e "${GREEN}[OK]${RESET}    $*"; }
warn()    { echo -e "${YELLOW}[WARN]${RESET}  $*"; }
error()   { echo -e "${RED}[ERROR]${RESET} $*"; exit 1; }

# ─── Failure-tolerant helpers ─────────────────
# Run an optional step: report and continue, never abort the installer.
run_step() {
    local name="$1"; shift
    if ! "$@"; then
        warn "Step '${name}' did not finish cleanly — continuing with the rest."
    fi
    return 0
}

# Run an optional command: warn instead of dying.
try() {
    if ! "$@"; then
        warn "Command failed (ignored): $*"
        return 1
    fi
    return 0
}

ask() {
    local ans
    while true; do
        # EOF (piped/closed stdin) must behave like an empty answer, otherwise
        # an invalid previous value could keep the loop spinning forever.
        if ! read -rp "$(echo -e "${BOLD}$1 [y/N]${RESET} ")" ans; then
            ans=""
        fi
        case "${ans,,}" in
            y|yes) return 0 ;;
            n|no|"") return 1 ;;
            *) echo "Please enter y or n." ;;
        esac
    done
}

# Back up a file once. First snapshot wins, so re-running the installer can
# never replace the user's real "before" state with an already-themed copy.
backup_once() {
    local file="$1"
    [ -f "$file" ] || return 0
    [ -f "${file}.darky-backup" ] && return 0
    cp "$file" "${file}.darky-backup" 2>/dev/null || return 0
}

# Appending to a config that does not end in a newline would glue the new
# line onto the last one. Make sure there is a newline before every append.
ensure_trailing_newline() {
    local file="$1"
    [ -s "$file" ] || return 0
    [ -n "$(tail -c 1 "$file" 2>/dev/null)" ] || return 0
    printf '\n' >> "$file" 2>/dev/null || true
}

# ─── Detect distro ────────────────────────────
# DARKY_OS_RELEASE lets the test-suite feed fixture files without root; on a
# real system it is unset and /etc/os-release is used.
detect_distro() {
    local osr="${DARKY_OS_RELEASE:-/etc/os-release}"
    local ID="" ID_LIKE="" PRETTY_NAME="" NAME=""
    if [ -f "$osr" ]; then
        # shellcheck disable=SC1090  # intentional: /etc/os-release or a test fixture
        . "$osr"
        DISTRO_ID="${ID,,}"
        DISTRO_LIKE="${ID_LIKE,,}"
        DISTRO_PRETTY="${PRETTY_NAME:-${NAME:-$DISTRO_ID}}"
    else
        error "Could not detect distro. $osr not found."
    fi

    # ── NixOS ──
    # Declarative by design: the installer only writes under $HOME, and every
    # package it would normally install is reported as a configuration.nix line
    # instead. /etc/passwd and /etc/shells are generated, so chsh is skipped too.
    if [[ "$DISTRO_ID" == "nixos" || "$DISTRO_LIKE" == *"nixos"* ]]; then
        PKG_MANAGER="nix"
        info "Detected distro: NixOS (per-user install, no system packages touched)"
    # ── Arch family (Arch, Manjaro, EndeavourOS, Garuda, CachyOS, Artix, Parch...) ──
    elif [[ "$DISTRO_ID" == "arch" || "$DISTRO_LIKE" == *"arch"* ]]; then
        PKG_MANAGER="pacman"
        if ! command -v pacman &>/dev/null; then
            error "Arch-based distro detected but 'pacman' was not found."
        fi
        info "Detected distro: Arch-based (${DISTRO_PRETTY})"
    # ── Fedora / RHEL family (Fedora, RHEL, CentOS, Rocky, Alma, Oracle, Mageia, OpenMandriva...) ──
    elif [[ "$DISTRO_ID" == "fedora" || "$DISTRO_ID" == "rhel" || \
            "$DISTRO_ID" == "centos" || "$DISTRO_ID" == "almalinux" || \
            "$DISTRO_ID" == "rocky" || "$DISTRO_ID" == "ol" || \
            "$DISTRO_ID" == "oracle" || "$DISTRO_ID" == "mageia" || \
            "$DISTRO_ID" == "openmandriva" || "$DISTRO_ID" == "amzn" || \
            "$DISTRO_ID" == "nobara" || "$DISTRO_ID" == "bazzite" || \
            "$DISTRO_LIKE" == *"rhel"* || "$DISTRO_LIKE" == *"fedora"* || \
            "$DISTRO_LIKE" == *"centos"* || "$DISTRO_LIKE" == *"mageia"* ]]; then
        PKG_MANAGER="dnf"
        if command -v dnf &>/dev/null; then
            info "Detected distro: Fedora/RHEL-based (${DISTRO_PRETTY})"
        elif command -v tdnf &>/dev/null; then
            DNF_CMD="tdnf"
            info "Detected distro: Fedora/RHEL-based (${DISTRO_PRETTY}, tdnf)"
        elif command -v microdnf &>/dev/null; then
            DNF_CMD="microdnf"
            info "Detected distro: Fedora/RHEL-based (${DISTRO_PRETTY}, microdnf)"
        else
            error "RPM-based distro detected but dnf/tdnf/microdnf was not found."
        fi
    # ── Debian family (Debian, Ubuntu, Kali, Mint, Pop!_OS, Zorin, Deepin...) ──
    # ID_LIKE covers derivatives (Mint: "ubuntu", Pop: "ubuntu debian",
    # Kali: "debian"), while plain Debian has an empty ID_LIKE.
    elif [[ "$DISTRO_ID" == "debian" || "$DISTRO_ID" == "ubuntu" || \
            "$DISTRO_ID" == "kali" || "$DISTRO_ID" == "linuxmint" || \
            "$DISTRO_ID" == "pop" || "$DISTRO_ID" == "elementary" || \
            "$DISTRO_ID" == "zorin" || "$DISTRO_ID" == "deepin" || \
            "$DISTRO_ID" == "raspbian" || "$DISTRO_ID" == "devuan" || \
            "$DISTRO_ID" == "parrot" || "$DISTRO_ID" == "neon" || \
            "$DISTRO_LIKE" == *"debian"* || "$DISTRO_LIKE" == *"ubuntu"* ]]; then
        PKG_MANAGER="apt"
        if ! command -v apt-get &>/dev/null && ! command -v apt &>/dev/null; then
            error "Debian-based distro detected but 'apt' was not found."
        fi
        info "Detected distro: Debian-based (${DISTRO_PRETTY})"
    # ── openSUSE / SUSE family (Leap, Tumbleweed, SLES, SLED, GeckoLinux...) ──
    elif [[ "$DISTRO_ID" == opensuse* || "$DISTRO_ID" == sles* || \
            "$DISTRO_ID" == sled* || "$DISTRO_ID" == "suse" || \
            "$DISTRO_LIKE" == *"suse"* || "$DISTRO_LIKE" == *"opensuse"* ]]; then
        PKG_MANAGER="zypper"
        if ! command -v zypper &>/dev/null; then
            error "openSUSE/SUSE distro detected but 'zypper' was not found."
        fi
        info "Detected distro: openSUSE/SUSE-based (${DISTRO_PRETTY})"
    # ── Alpine / postmarketOS ──
    elif [[ "$DISTRO_ID" == "alpine" || "$DISTRO_ID" == "postmarketos" || \
            "$DISTRO_LIKE" == *"alpine"* ]]; then
        PKG_MANAGER="apk"
        if ! command -v apk &>/dev/null; then
            error "Alpine-based distro detected but 'apk' was not found."
        fi
        info "Detected distro: Alpine-based (${DISTRO_PRETTY})"
    # ── Void Linux / musl derivatives ──
    elif [[ "$DISTRO_ID" == "void" || "$DISTRO_LIKE" == *"void"* ]]; then
        PKG_MANAGER="xbps"
        if ! command -v xbps-install &>/dev/null; then
            error "Void Linux detected but 'xbps-install' was not found."
        fi
        info "Detected distro: Void Linux (${DISTRO_PRETTY})"
    # ── Gentoo / Funtoo / calculate ──
    elif [[ "$DISTRO_ID" == "gentoo" || "$DISTRO_ID" == "funtoo" || \
            "$DISTRO_LIKE" == *"gentoo"* ]]; then
        PKG_MANAGER="emerge"
        if ! command -v emerge &>/dev/null; then
            error "Gentoo-based distro detected but 'emerge' was not found."
        fi
        info "Detected distro: Gentoo-based (${DISTRO_PRETTY})"
    # ── Solus ──
    elif [[ "$DISTRO_ID" == "solus" || "$DISTRO_LIKE" == *"solus"* ]]; then
        PKG_MANAGER="eopkg"
        if ! command -v eopkg &>/dev/null; then
            error "Solus detected but 'eopkg' was not found."
        fi
        info "Detected distro: Solus (${DISTRO_PRETTY})"
    else
        error "Unsupported distro: ${DISTRO_PRETTY:-$DISTRO_ID}"
    fi
    [ -n "${DNF_CMD:-}" ] || DNF_CMD="dnf"
}

# ─── Distro package name translation ──────────
# Most distros share upstream names; Gentoo needs category/name atoms.
darky_pkg_name() {
    local pkg="$1"
    if [[ "$PKG_MANAGER" == "emerge" ]]; then
        case "$pkg" in
            zsh)  echo "app-shells/zsh" ;;
            fish) echo "app-shells/fish" ;;
            bash) echo "app-shells/bash" ;;
            git)  echo "dev-vcs/git" ;;
            curl) echo "net-misc/curl" ;;
            unzip) echo "app-arch/unzip" ;;
            fastfetch) echo "app-misc/fastfetch" ;;
            starship) echo "app-misc/starship" ;;
            ttf-jetbrains-mono|jetbrains-mono-fonts-all|jetbrains-mono-fonts)
                echo "media-fonts/jetbrains-mono" ;;
            *) echo "$pkg" ;;
        esac
        return 0
    fi
    echo "$pkg"
}

# Package name for the JetBrains Mono font, or empty to use the direct ZIP.
font_package_name() {
    case "$PKG_MANAGER" in
        pacman) echo "ttf-jetbrains-mono" ;;
        dnf)    echo "jetbrains-mono-fonts-all" ;;
        zypper) echo "jetbrains-mono-fonts" ;;
        apk)    echo "font-jetbrains-mono" ;;
        xbps)   echo "font-jetbrains-mono" ;;
        emerge) echo "media-fonts/jetbrains-mono" ;;
        eopkg)  echo "font-jetbrains-mono-ttf" ;;
        *)      echo "" ;;
    esac
}

# ─── Install a package (no prompt) ────────────
install_pkg_silent() {
    local pkg="$1"

    # NixOS: record it for the end-of-run hint instead of touching the system.
    if [[ "$PKG_MANAGER" == "nix" ]]; then
        nixos_want_pkg "$pkg"
        info "${pkg} is not installed (NixOS packages are declarative)."
        return 1
    fi

    pkg="$(darky_pkg_name "$pkg")"
    info "Installing ${pkg}..."
    case "$PKG_MANAGER" in
        pacman)
            # --needed: skip reinstall. On failure refresh the db and retry once.
            if sudo pacman -S --needed --noconfirm "$pkg"; then
                success "${pkg} installed."
                return 0
            fi
            warn "Could not install ${pkg} from the local database. Refreshing..."
            sudo pacman -Sy --noconfirm || true
            if sudo pacman -S --needed --noconfirm "$pkg"; then
                success "${pkg} installed."
                return 0
            fi
            ;;
        dnf)
            if sudo "$DNF_CMD" install -y "$pkg"; then
                success "${pkg} installed."
                return 0
            fi
            warn "Could not install ${pkg} from the enabled repos. Refreshing metadata..."
            sudo "$DNF_CMD" makecache --refresh -y >/dev/null 2>&1 || true
            if sudo "$DNF_CMD" install -y "$pkg"; then
                success "${pkg} installed."
                return 0
            fi
            ;;
        apt)
            if sudo apt install -y "$pkg"; then
                success "${pkg} installed."
                return 0
            fi
            warn "Could not install ${pkg}. Refreshing package lists..."
            sudo apt update -y || true
            if sudo apt install -y "$pkg"; then
                success "${pkg} installed."
                return 0
            fi
            ;;
        zypper)
            if sudo zypper --non-interactive install --auto-agree-with-licenses "$pkg"; then
                success "${pkg} installed."
                return 0
            fi
            warn "Could not install ${pkg}. Refreshing repositories..."
            sudo zypper --non-interactive refresh >/dev/null 2>&1 || true
            if sudo zypper --non-interactive install --auto-agree-with-licenses "$pkg"; then
                success "${pkg} installed."
                return 0
            fi
            ;;
        apk)
            if sudo apk add "$pkg"; then
                success "${pkg} installed."
                return 0
            fi
            warn "Could not install ${pkg}. Refreshing package index..."
            sudo apk update >/dev/null 2>&1 || true
            if sudo apk add "$pkg"; then
                success "${pkg} installed."
                return 0
            fi
            ;;
        xbps)
            if sudo xbps-install -y "$pkg"; then
                success "${pkg} installed."
                return 0
            fi
            warn "Could not install ${pkg}. Syncing repositories..."
            if sudo xbps-install -Sy -y "$pkg"; then
                success "${pkg} installed."
                return 0
            fi
            ;;
        emerge)
            if sudo emerge --noreplace --quiet "$pkg"; then
                success "${pkg} installed."
                return 0
            fi
            warn "Could not install ${pkg}. Syncing the portage tree..."
            sudo emaint --auto sync >/dev/null 2>&1 || sudo emerge --sync --quiet || true
            if sudo emerge --noreplace --quiet "$pkg"; then
                success "${pkg} installed."
                return 0
            fi
            ;;
        eopkg)
            if sudo eopkg install -y "$pkg"; then
                success "${pkg} installed."
                return 0
            fi
            warn "Could not install ${pkg}. Refreshing Solus repositories..."
            sudo eopkg update-repo -y >/dev/null 2>&1 || true
            if sudo eopkg install -y "$pkg"; then
                success "${pkg} installed."
                return 0
            fi
            ;;
        *)
            warn "No package installer configured for ${PKG_MANAGER}."
            return 1
            ;;
    esac
    warn "Could not install ${pkg}."
    return 1
}

# ─── NixOS: hints instead of installs ─────────
# Nothing under /etc is writable and there is no imperative package manager to
# call, so every "install this" request turns into a line for the user's
# configuration.nix. Names are mapped where nixpkgs differs from distro names.
nixos_pkg_name() {
    case "$1" in
        ttf-jetbrains-mono|jetbrains-mono-fonts-all) echo "jetbrains-mono" ;;
        *) echo "$1" ;;
    esac
}

# Remember a missing attribute, without duplicates.
nixos_want_pkg() {
    local attr p
    attr="$(nixos_pkg_name "$1")"
    for p in ${DARKY_NIX_MISSING[@]+"${DARKY_NIX_MISSING[@]}"}; do
        [ "$p" = "$attr" ] && return 0
    done
    DARKY_NIX_MISSING+=("$attr")
}

# One summary at the end of the run, so the user gets a single copy-paste block.
print_nixos_hint() {
    [[ "$PKG_MANAGER" == "nix" ]] || return 0
    [ "${#DARKY_NIX_MISSING[@]}" -gt 0 ] || return 0

    local p
    echo ""
    echo -e "${BOLD}NixOS: packages this setup expects${RESET}"
    echo "  These are optional. Add them to configuration.nix and rebuild:"
    echo ""
    echo "    environment.systemPackages = with pkgs; ["
    for p in "${DARKY_NIX_MISSING[@]}"; do
        echo "      ${p}"
    done
    echo "    ];"
    echo ""
    echo "  sudo nixos-rebuild switch"
    echo "  (Home Manager users can put the same names in home.packages.)"
}

# ─── Install a package with confirmation ──────
install_pkg() {
    local pkg="$1"
    local display="${2:-$1}"

    # No question on NixOS: the answer would be "it cannot be installed here".
    if [[ "$PKG_MANAGER" == "nix" ]]; then
        nixos_want_pkg "$pkg"
        warn "${display} is not installed. Add it to configuration.nix (see the summary at the end)."
        return 1
    fi

    if ask "  Install package '${display}'?"; then
        install_pkg_silent "$pkg" || warn "${display} was not installed — continuing."
    else
        warn "Skipped installation of ${display}."
    fi
}

# ─── Check git ────────────────────────────────
check_git() {
    if ! command -v git &>/dev/null; then
        warn "git not found."
        if [[ "$PKG_MANAGER" == "nix" ]]; then
            error "git is required. On NixOS run: nix shell nixpkgs#git --command ./install.sh"
        fi
        if ask "  Install git?"; then
            # git is the one thing the installer cannot work without.
            if ! install_pkg_silent "git"; then
                error "git could not be installed, but it is required to fetch the Darky files."
            fi
        else
            error "git is required to continue."
        fi
    fi
}

# ─── Clone repo ───────────────────────────────
clone_repo() {
    SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
    if [ -f "$SCRIPT_DIR/Darky.profile" ]; then
        info "Using local repo directory: $SCRIPT_DIR"
        TMP_DIR="$SCRIPT_DIR"
        return
    fi

    info "Cloning Darky repository..."
    rm -rf "$TMP_DIR"
    if ! git clone --depth=1 "$REPO_URL" "$TMP_DIR"; then
        error "Could not clone the Darky repository. Check your connection and run the installer again."
    fi
    success "Repository cloned."
}

# ─── Detect desktop environment / compositor ──
detect_desktop() {
    # XDG_CURRENT_DESKTOP is what the running session reports — trust it
    # first. XDG_SESSION_DESKTOP / DESKTOP_SESSION are fallbacks for sessions
    # that only export one of them. `command -v Hyprland` is only a last
    # resort for a plain TTY, otherwise a *different* compositor installed on
    # the machine (Hyprland on a KDE box, or the reverse) would be detected
    # instead of the real one.
    local raw="${XDG_CURRENT_DESKTOP:-${XDG_SESSION_DESKTOP:-${DESKTOP_SESSION:-}}}"
    local xdg="${raw,,}"
    if [[ -n "${HYPRLAND_INSTANCE_SIGNATURE:-}" || "$xdg" == *"hyprland"* ]]; then
        DESKTOP="hyprland"
    elif [[ "$xdg" == *"kde"* || "$xdg" == *"plasma"* ]]; then
        DESKTOP="kde"
    elif [[ "$xdg" == *"gnome"* || "$xdg" == *"unity"* ]]; then
        DESKTOP="gnome"
    elif [[ "$xdg" == *"xfce"* ]]; then
        DESKTOP="xfce"
    elif [[ "$xdg" == *"cinnamon"* ]]; then
        DESKTOP="cinnamon"
    elif [[ "$xdg" == *"mate"* ]]; then
        DESKTOP="mate"
    elif [[ "$xdg" == *"lxqt"* ]]; then
        DESKTOP="lxqt"
    elif [[ "$xdg" == *"lxde"* ]]; then
        DESKTOP="lxde"
    elif [[ "$xdg" == *"sway"* ]]; then
        DESKTOP="sway"
    elif [[ "$xdg" == *"cosmic"* ]]; then
        DESKTOP="cosmic"
    elif [[ "$xdg" == *"budgie"* ]]; then
        DESKTOP="budgie"
    elif [[ -n "$xdg" ]]; then
        DESKTOP="${xdg%%:*}"
    elif [[ -n "${GNOME_DESKTOP_SESSION_ID:-}" ]]; then
        DESKTOP="gnome"
    elif command -v Hyprland &>/dev/null; then
        DESKTOP="hyprland"
    else
        DESKTOP="unknown"
    fi
    export DESKTOP
    info "Detected desktop: ${DESKTOP}"
}

# ─── Terminal registry ────────────────────────
# Every supported emulator is one row: <id>:<binary>. Adding a terminal means
# adding a row plus a theme_<id> function (dashes become underscores) — the
# detection loop, the theme loop and relaunch all read this table.
DARKY_TERMINAL_TABLE=(
    "konsole:konsole"
    "kitty:kitty"
    "alacritty:alacritty"
    "wezterm:wezterm"
    "foot:foot"
    "ghostty:ghostty"
    "blackbox:blackbox-terminal"
    "tilix:tilix"
    "gnome-terminal:gnome-terminal"
    "xfce4-terminal:xfce4-terminal"
    "terminator:terminator"
    "xterm:xterm"
    "urxvt:urxvt"
    "st:st"
)

# Terminals that are themed by another terminal's writer:
# <terminal-id>:<writer-id>
DARKY_TERMINAL_WRITER_ALIASES=(
    "urxvt:xterm"
    "st:xterm"
)

# ─── Shared glass look ─────────────────────────
# One opacity everywhere, matching Konsole's .colorscheme Opacity=0.88.
# Terminals that can request blur natively do so; KWin and Hyprland also get
# blur enabled, plus window opacity rules for terminals with no native alpha.
DARKY_GLASS_OPACITY="0.88"
DARKY_GLASS_OPACITY_PERCENT="88"
DARKY_GLASS_INACTIVE_OPACITY="0.90"
DARKY_GLASS_INACTIVE_PERCENT="90"
DARKY_GLASS_BLUR_STRENGTH="8"

# Darky (the Tauri app) starts with the same matte glass look. The
# installer asks for a look preset and writes ~/.config/darky/config.json,
# so the app opens with the chosen theme even before it is launched once.
DARKY_TERMINAL_PRESET="matte"
DARKY_TERMINAL_OPACITY="0.88"
DARKY_TERMINAL_PRESET_CHOSEN=0

# Fixed KWin window-rule ids for terminals without native transparency.
# Kept stable so re-runs update the same rule and uninstall can find it.
DARKY_KWIN_GLASS_RULES=(
    "gnome-terminal;9cc4209d-5d83-49c7-ae6e-85aed8132fb4;3;gnome-terminal|org\\.gnome\\.Terminal"
    "xterm;a29bfe55-2f89-4cfa-a803-6a7557ff0a20;2;xterm"
    "urxvt;f6ff8154-690a-4d09-9298-f28ec90f0f33;2;urxvt"
    "st;4cab248e-09ba-4a4c-a1b0-4bc16e23e110;2;st"
)

# ─── Detect every terminal emulator present ───
# Fills the TERMINALS array with ids of installed terminals.
detect_terminals() {
    TERMINALS=()
    local entry name cmd
    for entry in "${DARKY_TERMINAL_TABLE[@]}"; do
        name="${entry%%:*}"
        cmd="${entry#*:}"
        if command -v "$cmd" &>/dev/null; then
            case " ${TERMINALS[*]} " in
                *" $name "*) ;;
                *) TERMINALS+=("$name") ;;
            esac
        fi
    done

    # BlackBox from Flathub has no `blackbox-terminal` binary on PATH.
    if ! command -v blackbox-terminal &>/dev/null \
       && command -v flatpak &>/dev/null \
       && flatpak list 2>/dev/null | grep -qi 'com\.raggesilver\.BlackBox'; then
        TERMINALS+=("blackbox")
    fi

    # Konsole from Flatpak/Snap: no `konsole` binary on PATH, so it would be
    # missed even when the user clearly has it.
    if ! command -v konsole &>/dev/null; then
        local has_konsole=0
        if command -v flatpak &>/dev/null \
           && flatpak list 2>/dev/null | grep -qi 'konsole'; then
            has_konsole=1
        elif command -v snap &>/dev/null \
           && snap list 2>/dev/null | grep -qi '^konsole'; then
            has_konsole=1
        fi
        if [ "$has_konsole" -eq 1 ]; then
            case " ${TERMINALS[*]} " in
                *" konsole "*) ;;
                *) TERMINALS+=("konsole") ;;
            esac
        fi
    fi
    export TERMINALS
}

# ─── Helper: detect kwriteconfig ──────────────
detect_kwrite() {
    if command -v kwriteconfig6 &>/dev/null; then
        KWRITE="kwriteconfig6"
    elif command -v kwriteconfig5 &>/dev/null; then
        KWRITE="kwriteconfig5"
    else
        KWRITE=""
    fi
}

# ─── Login shell: chsh, or config.nix on NixOS ─
set_login_shell() {
    local shell="$1" shell_path current

    # NixOS generates /etc/passwd and keeps /etc/shells in the read-only store,
    # so neither the append nor chsh can stick. Print the declarative lines.
    if [[ "$PKG_MANAGER" == "nix" ]]; then
        # getent still works on NixOS and returns the declarative shell, which
        # is the real answer even when the current session still uses the old
        # one (a rebuild only affects new logins).
        local cur
        cur="$(getent passwd "$USER" 2>/dev/null | cut -d: -f7)"
        if [ -n "$cur" ] && [ "$(basename "$cur")" = "$shell" ]; then
            success "${shell} is already your login shell."
            return 0
        fi

        # install_shell and apply_shell_default both come through here.
        [ "$DARKY_NIX_SHELL_HINTED" -eq 1 ] && return 0
        DARKY_NIX_SHELL_HINTED=1
        case "$shell" in
            zsh)
                info "NixOS: set the login shell in configuration.nix:"
                info "  programs.zsh.enable = true;"
                info "  users.users.${USER}.shell = pkgs.zsh;"
                ;;
            fish)
                info "NixOS: set the login shell in configuration.nix:"
                info "  programs.fish.enable = true;"
                info "  users.users.${USER}.shell = pkgs.fish;"
                ;;
            *)
                info "NixOS: bash is already the default login shell."
                ;;
        esac
        info "Then run: sudo nixos-rebuild switch"
        return 0
    fi

    shell_path="$(command -v "$shell" 2>/dev/null)"
    if [ -z "$shell_path" ]; then
        warn "Could not locate the ${shell} binary. Skipping login shell change."
        return 1
    fi

    grep -qF "$shell_path" /etc/shells 2>/dev/null \
        || echo "$shell_path" | sudo tee -a /etc/shells > /dev/null 2>&1 || true

    current="$(getent passwd "$USER" 2>/dev/null | cut -d: -f7)"
    if [ "$current" = "$shell_path" ]; then
        success "${shell} is already your login shell."
        return 0
    fi

    if sudo chsh -s "$shell_path" "$USER" 2>/dev/null; then
        success "Default shell changed to ${shell}. Takes effect on next login."
    else
        warn "chsh failed. Run manually: chsh -s $shell_path"
    fi
    return 0
}

# Point SHELL_RC at the chosen shell's rc file, snapshot it before the first
# change when a shell switch will migrate settings into it, and make sure the
# file (and its directory) exists.
prepare_shell_rc() {
    local shell="$1"
    SHELL_RC="$(shell_rc_path "$shell")"
    [ -n "$SHELL_RC" ] || SHELL_RC="$HOME/.bashrc"
    mkdir -p "$(dirname "$SHELL_RC")" 2>/dev/null || true
    [ -f "$SHELL_RC" ] || touch "$SHELL_RC" 2>/dev/null || true
    # Snapshot after the file exists but before anything is written, so an rc
    # that did not exist before becomes an empty backup, not a themed one.
    if [ -n "$PREV_SHELL_NAME" ] && [ "$PREV_SHELL_NAME" != "$shell" ]; then
        backup_once "$SHELL_RC"
    fi
}

# True when the named shell is already the *login* shell. `$SHELL` is not
# reliable here: it reflects the process that launched the installer (often a
# parent shell or a script), not the passwd entry chsh would change.
login_shell_matches() {
    local want="$1" cur="${OLD_SHELL:-}"
    [ -n "$cur" ] && cur="$(basename "$cur")"
    [ -n "$cur" ] || cur="$PREV_SHELL_NAME"
    [ "$cur" = "$want" ]
}

# ─── Step 0: Shell selection (Bash or Zsh) ────
install_shell() {
    echo ""
    echo -e "${BOLD}━━━ Step 0: Shell ━━━${RESET}"
    echo ""
    echo -e "  ${BOLD}Which shell do you want to use?${RESET}"
    echo -e "  ${CYAN}1)${RESET} Zsh  (recommended)"
    echo -e "  ${CYAN}2)${RESET} Bash"
    echo -e "  ${CYAN}3)${RESET} Fish"
    echo ""

    # Any empty/failed read (EOF on a piped or closed stdin) falls back to the
    # shell the user already has, instead of looping forever. Interactive runs
    # still re-prompt until a valid choice is entered.
    local shell_choice=""
    while true; do
        if ! read -rp "$(echo -e "${BOLD}  Enter choice [1/2/3]: ${RESET}")" shell_choice; then
            shell_choice=""
        fi
        case "$shell_choice" in
            1) CHOSEN_SHELL="zsh";  break ;;
            2) CHOSEN_SHELL="bash"; break ;;
            3) CHOSEN_SHELL="fish"; break ;;
            "") break ;;
            *) echo "  Please enter 1, 2 or 3." ;;
        esac
    done
    if [ -z "$CHOSEN_SHELL" ]; then
        case "$(current_shell_name)" in
            zsh|bash|fish) CHOSEN_SHELL="$(current_shell_name)" ;;
            *)             CHOSEN_SHELL="bash" ;;
        esac
        info "No input — keeping your current shell (${CHOSEN_SHELL})."
    fi

    # Capture the shell that is actually in use BEFORE chsh or the ml4w
    # launcher is touched: migration has to start from the real previous shell.
    PREV_SHELL_NAME="$(current_shell_name)"

    OLD_SHELL="$(getent passwd "$USER" 2>/dev/null | cut -d: -f7)"
    if [ -n "$OLD_SHELL" ]; then
        mkdir -p "$HOME/.config/darky-backup"
        local saved_shell="$HOME/.config/darky-backup/old-shell"
        if [ ! -s "$saved_shell" ]; then
            echo "$OLD_SHELL" > "$saved_shell" 2>/dev/null || true
            info "Original shell saved: $OLD_SHELL"
        else
            info "Original shell already saved: $(cat "$saved_shell" 2>/dev/null)"
        fi
    fi

    if [[ "$CHOSEN_SHELL" == "zsh" ]]; then
        if ! command -v zsh &>/dev/null; then
            info "zsh is not installed. Installing..."
            if ! install_pkg_silent "zsh"; then
                warn "zsh could not be installed — falling back to bash."
                CHOSEN_SHELL="bash"
                prepare_shell_rc bash
                export CHOSEN_SHELL SHELL_RC PREV_SHELL_NAME
                return 0
            fi
        else
            success "zsh is already installed."
        fi

        if login_shell_matches zsh; then
            success "zsh is already your default shell."
        else
            set_login_shell zsh
        fi

        prepare_shell_rc zsh

    elif [[ "$CHOSEN_SHELL" == "fish" ]]; then
        if ! command -v fish &>/dev/null; then
            info "fish is not installed. Installing..."
            if ! install_pkg_silent "fish"; then
                warn "fish could not be installed — falling back to bash."
                CHOSEN_SHELL="bash"
                prepare_shell_rc bash
                export CHOSEN_SHELL SHELL_RC PREV_SHELL_NAME
                return 0
            fi
        else
            success "fish is already installed."
        fi

        if login_shell_matches fish; then
            success "fish is already your default shell."
        else
            set_login_shell fish
        fi

        prepare_shell_rc fish

    else
        if ! command -v bash &>/dev/null; then
            install_pkg_silent "bash" || warn "bash could not be installed — continuing."
        else
            success "bash is already installed."
        fi

        if login_shell_matches bash; then
            success "bash is already your default shell."
        else
            set_login_shell bash
        fi

        prepare_shell_rc bash
    fi

    export CHOSEN_SHELL SHELL_RC PREV_SHELL_NAME
}

# ─── Step 1: JetBrains Mono Font ──────────────
jetbrains_installed() {
    if fc-list 2>/dev/null | grep -qiE "JetBrains ?Mono"; then
        return 0
    fi
    if [ -d "$HOME/.local/share/fonts/JetBrainsMono" ] && \
       ls "$HOME/.local/share/fonts/JetBrainsMono"/*.ttf &>/dev/null; then
        return 0
    fi
    return 1
}

# Icon-patched variant (nerd-fonts). Its family name is "JetBrainsMono Nerd
# Font" — no space between JetBrains and Mono — and it keeps the ligatures.
nerd_font_installed() {
    if [ -d "$HOME/.local/share/fonts/JetBrainsMonoNerdFont" ] && \
       ls "$HOME/.local/share/fonts/JetBrainsMonoNerdFont"/*.ttf &>/dev/null; then
        return 0
    fi
    command -v fc-list &>/dev/null || return 1
    fc-list : family 2>/dev/null | grep -qiE "JetBrains ?Mono.*Nerd Font"
}

use_nerd_font() {
    DARKY_FONT_FAMILY="JetBrainsMono Nerd Font"
    DARKY_NERD=1
}

# Pick the font family every writer should use. Called both by the full
# installer and by --retheme (which must not reinstall anything).
detect_font_family() {
    if nerd_font_installed; then
        use_nerd_font
    else
        DARKY_FONT_FAMILY="JetBrains Mono"
        DARKY_NERD=0
    fi
}

# Download JetBrainsMono Nerd Font from the nerd-fonts releases. Optional: on
# failure the installer simply keeps the text-only prompt.
install_nerd_font() {
    echo ""
    echo -e "${BOLD}━━━ Step 1b: Prompt icons (Nerd Font) ━━━${RESET}"

    if nerd_font_installed; then
        use_nerd_font
        success "JetBrainsMono Nerd Font is installed — prompt icons enabled."
        return 0
    fi

    if ! ask "  Install JetBrainsMono Nerd Font for prompt icons?"; then
        info "Keeping the plain JetBrains Mono font (no prompt icons)."
        return 0
    fi

    ensure_download_tools
    if ! command -v curl &>/dev/null || ! command -v unzip &>/dev/null; then
        warn "curl/unzip unavailable — skipping the icon font."
        return 0
    fi

    local zip="$HOME/.cache/darky/JetBrainsMonoNerdFont.zip" tmp
    mkdir -p "$(dirname "$zip")"
    info "Downloading JetBrainsMono Nerd Font..."
    if ! curl -fsSL --connect-timeout 20 \
            "https://github.com/ryanoasis/nerd-fonts/releases/latest/download/JetBrainsMono.zip" \
            -o "$zip" 2>/dev/null; then
        warn "Could not download the Nerd Font — prompt stays text-only."
        rm -f "$zip" 2>/dev/null || true
        return 0
    fi

    tmp="$(mktemp -d 2>/dev/null)" || { rm -f "$zip"; return 0; }
    if unzip -oq "$zip" -d "$tmp" 2>/dev/null; then
        mkdir -p "$HOME/.local/share/fonts/JetBrainsMonoNerdFont"
        cp "$tmp"/*.ttf "$HOME/.local/share/fonts/JetBrainsMonoNerdFont/" 2>/dev/null || true
    fi
    rm -rf "$tmp" "$zip"
    if command -v fc-cache &>/dev/null; then
        fc-cache -f "$HOME/.local/share/fonts" &>/dev/null || true
    fi
    detect_font_family
    if [ "$DARKY_NERD" -eq 1 ]; then
        success "JetBrainsMono Nerd Font installed — prompt icons enabled."
    else
        warn "The Nerd Font did not register with fontconfig — keeping text symbols."
    fi
    return 0
}

# Runs both font steps; main() calls this as one step so a skipped base font
# never skips the icon font check.
install_fonts() {
    install_font
    install_nerd_font
}

# ─── Ensure curl + unzip are available (needed for direct downloads) ───
ensure_download_tools() {
    local missing=()
    command -v curl  &>/dev/null || missing+=("curl")
    command -v unzip &>/dev/null || missing+=("unzip")

    if [ ${#missing[@]} -gt 0 ]; then
        if [[ "$PKG_MANAGER" == "nix" ]]; then
            info "Missing tools: ${missing[*]} (NixOS: add them to configuration.nix)"
        else
            info "Installing required tools: ${missing[*]}"
        fi
        for tool in "${missing[@]}"; do
            install_pkg_silent "$tool" || warn "Could not install ${tool}."
        done
    fi
}

# ─── Install JetBrains Mono from the official ZIP (distro-independent) ──
install_font_from_zip() {
    ensure_download_tools
    if ! command -v curl &>/dev/null || ! command -v unzip &>/dev/null; then
        warn "curl/unzip unavailable. Install JetBrains Mono manually."
        return 1
    fi

    info "Installing JetBrains Mono via direct download..."
    if ! curl -fsSL "https://download.jetbrains.com/fonts/JetBrainsMono-2.304.zip" \
            -o /tmp/JetBrainsMono.zip; then
        warn "Download failed. Skipping JetBrains Mono."
        return 1
    fi

    rm -rf /tmp/JetBrainsMono
    if ! unzip -oq /tmp/JetBrainsMono.zip -d /tmp/JetBrainsMono; then
        warn "Could not extract the font archive. Skipping JetBrains Mono."
        rm -rf /tmp/JetBrainsMono /tmp/JetBrainsMono.zip
        return 1
    fi
    mkdir -p "$HOME/.local/share/fonts/JetBrainsMono"
    if ! cp /tmp/JetBrainsMono/fonts/ttf/*.ttf "$HOME/.local/share/fonts/JetBrainsMono/" 2>/dev/null; then
        warn "Could not copy the JetBrains Mono font files."
        rm -rf /tmp/JetBrainsMono /tmp/JetBrainsMono.zip
        return 1
    fi
    if command -v fc-cache &>/dev/null; then
        fc-cache -f "$HOME/.local/share/fonts" &>/dev/null || true
    fi
    rm -rf /tmp/JetBrainsMono /tmp/JetBrainsMono.zip
    success "JetBrains Mono installed."
    return 0
}

install_font() {
    echo ""
    echo -e "${BOLD}━━━ Step 1: JetBrains Mono Font ━━━${RESET}"
    detect_font_family

    if jetbrains_installed; then
        success "JetBrains Mono is already installed. Skipping."
        return
    fi

    local font_pkg
    font_pkg="$(font_package_name)"
    if [[ "$PKG_MANAGER" == "nix" ]]; then
        # A user-local font needs no rebuild: fontconfig reads
        # ~/.local/share/fonts on NixOS too.
        if ask "  Install JetBrains Mono for this user (~/.local/share/fonts)?"; then
            if ! install_font_from_zip; then
                warn "JetBrains Mono could not be installed."
                warn "NixOS alternative: fonts.packages = with pkgs; [ jetbrains-mono ];"
            fi
        else
            warn "Skipped JetBrains Mono."
        fi
    elif [ -z "$font_pkg" ]; then
        # Distros without a known package name (or Debian/Ubuntu) get the
        # official user-local archive, which works everywhere.
        if ask "  Install JetBrains Mono font for this user?"; then
            install_font_from_zip || warn "JetBrains Mono could not be installed. Continuing."
        else
            warn "Skipped JetBrains Mono."
        fi
    else
        if ask "  Install JetBrains Mono (${font_pkg})?"; then
            if ! install_pkg_silent "$font_pkg"; then
                warn "${PKG_MANAGER} install failed. Falling back to direct download..."
                install_font_from_zip || warn "JetBrains Mono could not be installed. Continuing."
            fi
        else
            warn "Skipped JetBrains Mono."
        fi
    fi
}

# ─── Step 2: KDE Rounded Corners (optional) ───
# The Fedora COPR route was dropped on purpose: it needs an extra repository
# that is often unavailable, and the window rounding it provided is not worth
# risking the rest of the install for. On KDE the installer now just turns on
# the Breeze rounding that ships with Plasma, and never fails the run.
install_rounded_corners() {
    echo ""
    echo -e "${BOLD}━━━ Step 2: Rounded Corners ━━━${RESET}"

    # On Hyprland rounding is built in — handled by apply_hyprland_config.
    if [[ "$DESKTOP" == "hyprland" ]]; then
        info "Hyprland detected: rounding is built in (decoration.rounding = 10)."
        info "It will be written to ~/.config/hypr/darky.conf at the end."
        return 0
    fi

    if [[ "$DESKTOP" != "kde" ]]; then
        info "Rounded corners are only configured for KDE and Hyprland. Skipping."
        return 0
    fi

    if ! ask "  Enable rounded window corners?"; then
        warn "Skipped rounded corners."
        return 0
    fi

    # Nothing is installed here — only the built-in KWin/Breeze settings are
    # touched, and every write is allowed to fail without stopping the run.
    detect_kwrite
    if [ -z "$KWRITE" ]; then
        warn "kwriteconfig not found. Skipping KWin config."
        return 0
    fi

    $KWRITE --file kwinrc --group Effect-Breeze --key RoundedCorners "true" 2>/dev/null || true
    $KWRITE --file breezerc --group "Windeco Exception 0" --key OutlineIntensity "OutlineOff" 2>/dev/null || true
    success "Rounded corners enabled (Breeze built-in)."

    if command -v qdbus6 &>/dev/null; then
        qdbus6 org.kde.KWin /KWin reconfigure 2>/dev/null \
            && success "KWin reconfigured (changes applied live)." \
            || true
    elif command -v qdbus &>/dev/null; then
        qdbus org.kde.KWin /KWin reconfigure 2>/dev/null \
            && success "KWin reconfigured (changes applied live)." \
            || true
    else
        warn "qdbus not found. Changes will apply after next login."
    fi
    return 0
}

# ─── Desktop glass (KDE / KWin) ───────────────
# KWin's Blur effect is what turns terminal transparency into the frosted
# glass look. Native Wayland terminals (Konsole, Kitty, Alacritty, Ghostty,
# Foot) request the blur region themselves; terminals with no alpha option
# (GNOME Terminal, xterm, urxvt, st) get a KWin window rule so they become
# translucent too. Rules use fixed group ids, so reruns update them and
# uninstall can remove exactly them without touching the user's own rules.
kwin_cfg_get() {
    local file="$1" group="$2" key="$3" kr=""
    if command -v kreadconfig6 >/dev/null 2>&1; then
        kr="kreadconfig6"
    elif command -v kreadconfig5 >/dev/null 2>&1; then
        kr="kreadconfig5"
    fi
    if [ -n "$kr" ]; then
        "$kr" --file "$file" --group "$group" --key "$key" 2>/dev/null || true
        return 0
    fi
    [ -f "$file" ] || return 0
    awk -v g="$group" -v k="$key" '
        /^\[/ {
            cur = $0
            sub(/^\[/, "", cur)
            sub(/\]$/, "", cur)
            next
        }
        cur == g {
            line = $0
            sub(/^[[:space:]]+/, "", line)
            if (index(line, k "=") == 1) {
                print substr(line, length(k) + 2)
                exit
            }
        }
    ' "$file" 2>/dev/null
}

# Delete only Darky's fixed KWin rule groups and their Order entries.
darky_kwin_strip_glass_rules() {
    local file="$1"
    [ -f "$file" ] || return 0
    local ids="9cc4209d-5d83-49c7-ae6e-85aed8132fb4 a29bfe55-2f89-4cfa-a803-6a7557ff0a20 f6ff8154-690a-4d09-9298-f28ec90f0f33 4cab248e-09ba-4a4c-a1b0-4bc16e23e110"
    awk -v idlist="$ids" '
        BEGIN {
            n = split(idlist, ids, " ")
            for (i = 1; i <= n; i++) drop[ids[i]] = 1
        }
        /^\[/ {
            g = $0
            sub(/^\[/, "", g)
            sub(/\]$/, "", g)
            skip = (g in drop)
        }
        skip { next }
        /^Order=/ {
            line = substr($0, 7)
            cnt = split(line, arr, ",")
            out = ""
            for (i = 1; i <= cnt; i++) {
                if (arr[i] != "" && !(arr[i] in drop)) {
                    out = (out == "" ? arr[i] : out "," arr[i])
                }
            }
            if (out != "") print "Order=" out
            next
        }
        { print }
    ' "$file" > "$file.darky-tmp" 2>/dev/null \
        && mv "$file.darky-tmp" "$file" 2>/dev/null \
        || rm -f "$file.darky-tmp" 2>/dev/null || true
}

apply_kwin_glass() {
    detect_kwrite
    if [ -z "$KWRITE" ]; then
        warn "KWin config tool not found. Skipping desktop glass setup."
        return 0
    fi

    local rc="$HOME/.config/kwinrc"
    local rules="$HOME/.config/kwinrulesrc"
    mkdir -p "$HOME/.config" 2>/dev/null || true

    # Remember whether the blur plugin was already on, so uninstall can put
    # the exact previous setting back (missing key stays missing).
    local prev
    prev="$(kwin_cfg_get "$rc" Plugins blurEnabled)"
    if declare -F darky_extra_save >/dev/null; then
        darky_extra_save KWIN_BLUR_PREV "${prev:-__DARKY_UNSET__}"
    fi
    if [ "$prev" != "true" ]; then
        if "$KWRITE" --file "$rc" --group Plugins --key blurEnabled true 2>/dev/null; then
            success "KWin: blur effect enabled for glass transparency."
        else
            warn "KWin: could not enable the blur effect."
        fi
    fi

    darky_kwin_strip_glass_rules "$rules"

    local entry term uuid match pattern wrote=0
    for entry in "${DARKY_KWIN_GLASS_RULES[@]}"; do
        IFS=';' read -r term uuid match pattern <<< "$entry"
        case " ${TERMINALS[*]} " in
            *" $term "*) ;;
            *) continue ;;
        esac
        "$KWRITE" --file "$rules" --group "$uuid" \
            --key Description "Darky Glass: ${term}" 2>/dev/null || continue
        "$KWRITE" --file "$rules" --group "$uuid" --key wmclass "$pattern" 2>/dev/null || true
        "$KWRITE" --file "$rules" --group "$uuid" --key wmclassmatch "$match" 2>/dev/null || true
        "$KWRITE" --file "$rules" --group "$uuid" --key wmclasscomplete true 2>/dev/null || true
        "$KWRITE" --file "$rules" --group "$uuid" --key types 1 2>/dev/null || true
        "$KWRITE" --file "$rules" --group "$uuid" \
            --key opacityactive "$DARKY_GLASS_OPACITY_PERCENT" 2>/dev/null || true
        "$KWRITE" --file "$rules" --group "$uuid" --key opacityactiverule 2 2>/dev/null || true
        "$KWRITE" --file "$rules" --group "$uuid" \
            --key opacityinactive "$DARKY_GLASS_INACTIVE_PERCENT" 2>/dev/null || true
        "$KWRITE" --file "$rules" --group "$uuid" --key opacityinactiverule 2 2>/dev/null || true
        wrote=1
    done
    if [ "$wrote" -eq 1 ]; then
        success "KWin: glass opacity rules added for terminals without native transparency."
    fi

    if command -v qdbus6 >/dev/null 2>&1; then
        qdbus6 org.kde.KWin /KWin reconfigure 2>/dev/null \
            && success "KWin reconfigured (glass changes applied live)." \
            || true
    elif command -v qdbus >/dev/null 2>&1; then
        qdbus org.kde.KWin /KWin reconfigure 2>/dev/null \
            && success "KWin reconfigured (glass changes applied live)." \
            || true
    else
        warn "qdbus not found. Glass changes will apply after next login."
    fi
    return 0
}

# KDE only; Hyprland glass lives in ~/.config/hypr/darky.conf.
apply_desktop_glass() {
    if [[ "$DESKTOP" == "kde" ]]; then
        apply_kwin_glass
    fi
    return 0
}

# ─── Step 3: Terminal theme (any terminal) ────
# Four palettes with the same structure — only the colours differ. One palette
# drives every terminal writer (the 16 ANSI colours), the Konsole scheme and
# profile, and the Starship prompt palette.
DARKY_THEME_ENV="${DARKY_THEME:-}"
DARKY_THEME="blue"
DARKY_THEME_CHOSEN=0
# 1 for the -light palettes. Drives the fastfetch ramp direction only.
DARKY_LIGHT=0

# ─── Small colour helpers (hex <-> rgb) ───────
# Everything fastfetch-related is derived from a single accent colour per
# theme, so all four themes share exactly the same ramp logic.
darky_hex_rgb() {
    local h="${1#\#}"
    DARKY_HEX_R=$((16#${h:0:2}))
    DARKY_HEX_G=$((16#${h:2:2}))
    DARKY_HEX_B=$((16#${h:4:2}))
}

# darky_hex_mix <a> <b> <percent-of-b>
# 0% -> a, 100% -> b. Rounds to the nearest channel value.
darky_hex_mix() {
    local a="${1#\#}" b="${2#\#}" pct="${3:-50}"
    darky_hex_rgb "$a"; local ar=$DARKY_HEX_R ag=$DARKY_HEX_G ab=$DARKY_HEX_B
    darky_hex_rgb "$b"; local br=$DARKY_HEX_R bg=$DARKY_HEX_G bb=$DARKY_HEX_B
    DARKY_MIX_R=$(( (ar * (100 - pct) + br * pct + 50) / 100 ))
    DARKY_MIX_G=$(( (ag * (100 - pct) + bg * pct + 50) / 100 ))
    DARKY_MIX_B=$(( (ab * (100 - pct) + bb * pct + 50) / 100 ))
}

set_theme_palette() {
    DARKY_LIGHT=0
    case "${1,,}" in
        blue)
            DARKY_THEME="blue"
            DARKY_THEME_NAME="Darky Blue"
            DARKY_SCHEME="DarkyBlue"
            DARKY_CURSOR_PASTEL="94B9F8"
            DARKY_BG="151C24"
            DARKY_FG="F3F7FD"
            DARKY_CURSOR="94B9F8"
            DARKY_PALETTE=(
                "151C24" "F08282" "8CD2A0" "E6C88C"
                "94B9F8" "AAA0E4" "76CADE" "D8E3F3"
                "263241" "FFA0A0" "AAE6B9" "F5DCA5"
                "B4D0FF" "C6BEF8" "96E1F5" "F3F7FD"
            )
            # fastfetch is derived from this accent: pale tint -> accent.
            DARKY_ACCENT="94B9F8"
            ;;
        orange)
            # Accent is Papirus' deep orange (#e95420, highlight #eb6637),
            # i.e. the same orange as the folder icons.
            DARKY_THEME="orange"
            DARKY_THEME_NAME="Darky Orange"
            DARKY_SCHEME="DarkyOrange"
            DARKY_CURSOR_PASTEL="F08C5F"
            DARKY_BG="1C1511"
            DARKY_FG="F0E8DE"
            DARKY_CURSOR="F08C5F"
            DARKY_PALETTE=(
                "1E1713" "F08282" "8CD2A0" "E6C88C"
                "F08C5F" "C8A5E1" "76CADE" "E2D8CC"
                "30261E" "FFA0A0" "AAE6B9" "F5DCA5"
                "FFAF82" "E1C3F5" "96E1F5" "F6F0E8"
            )
            # Same vivid orange as the folder icons / Papirus highlight.
            DARKY_ACCENT="E95420"
            ;;
        purple)
            # Dracula's official ANSI palette.
            DARKY_THEME="purple"
            DARKY_THEME_NAME="Darky Purple"
            DARKY_SCHEME="DarkyPurple"
            DARKY_CURSOR_PASTEL="BD93F9"
            DARKY_BG="282a36"
            DARKY_FG="f8f8f2"
            DARKY_CURSOR="bd93f9"
            DARKY_PALETTE=(
                "21222c" "ff5555" "50fa7b" "f1fa8c"
                "bd93f9" "ff79c6" "8be9fd" "f8f8f2"
                "44475a" "ff7878" "6eff96" "ffffa5"
                "d6acff" "ff96d7" "a5f5ff" "ffffff"
            )
            DARKY_ACCENT="BD93F9"
            ;;
        green)
            # Same pastel structure as Blue, with a pastel green accent.
            DARKY_THEME="green"
            DARKY_THEME_NAME="Darky Green"
            DARKY_SCHEME="DarkyGreen"
            DARKY_CURSOR_PASTEL="9DD6A4"
            DARKY_BG="151C24"
            DARKY_FG="F3F7FD"
            DARKY_CURSOR="9DD6A4"
            DARKY_PALETTE=(
                "151C24" "F08282" "8CD2A0" "E6C88C"
                "9DD6A4" "AAA0E4" "76CADE" "D8E3F3"
                "263241" "FFA0A0" "AAE6B9" "F5DCA5"
                "BEEBC4" "C6BEF8" "96E1F5" "F3F7FD"
            )
            DARKY_ACCENT="9DD6A4"
            ;;
        blue-light)
            # Same accent, light paper. Dark ANSI colours stay readable on it;
            # 7/15 are the pale end, mirroring how 0 is bg-ish in the dark sets.
            DARKY_THEME="blue-light"
            DARKY_THEME_NAME="Darky Blue Light"
            DARKY_SCHEME="DarkyBlueLight"
            DARKY_CURSOR_PASTEL="5B8FE0"
            DARKY_LIGHT=1
            DARKY_BG="F4F7FC"
            DARKY_FG="1B2430"
            DARKY_CURSOR="2E6BD6"
            DARKY_PALETTE=(
                "2A3441" "B3261E" "2E7D32" "8A6A00"
                "1F6FEB" "7C4DBE" "0B7285" "DCE6F2"
                "3D4B5C" "D32F2F" "388E3C" "A87F00"
                "2E7BE8" "8E5BD0" "12869B" "FFFFFF"
            )
            DARKY_ACCENT="2E6BD6"
            ;;
        orange-light)
            DARKY_THEME="orange-light"
            DARKY_THEME_NAME="Darky Orange Light"
            DARKY_SCHEME="DarkyOrangeLight"
            DARKY_CURSOR_PASTEL="E07A45"
            DARKY_LIGHT=1
            DARKY_BG="FDF6F0"
            DARKY_FG="241A14"
            DARKY_CURSOR="C2410C"
            DARKY_PALETTE=(
                "2B201A" "B3261E" "2E7D32" "9A6B00"
                "B45309" "7C4DBE" "0B7285" "EADFD6"
                "44362D" "D32F2F" "388E3C" "B58A00"
                "D97706" "8E5BD0" "12869B" "FFFFFF"
            )
            DARKY_ACCENT="C2410C"
            ;;
        purple-light)
            DARKY_THEME="purple-light"
            DARKY_THEME_NAME="Darky Purple Light"
            DARKY_SCHEME="DarkyPurpleLight"
            DARKY_CURSOR_PASTEL="9B7BE0"
            DARKY_LIGHT=1
            DARKY_BG="F8F7FC"
            DARKY_FG="282A36"
            DARKY_CURSOR="6D4AC7"
            DARKY_PALETTE=(
                "282A36" "C7254E" "2E8B57" "A6791A"
                "6D4AC7" "B0338C" "0E7C86" "E4E1EC"
                "44475A" "E0485F" "3FA96B" "C08F1E"
                "7C5CE0" "C94BA5" "1E97A3" "FFFFFF"
            )
            DARKY_ACCENT="6D4AC7"
            ;;
        green-light)
            DARKY_THEME="green-light"
            DARKY_THEME_NAME="Darky Green Light"
            DARKY_SCHEME="DarkyGreenLight"
            DARKY_CURSOR_PASTEL="6DBB77"
            DARKY_LIGHT=1
            DARKY_BG="F4FBF5"
            DARKY_FG="15201A"
            DARKY_CURSOR="2E7D32"
            DARKY_PALETTE=(
                "243029" "B3261E" "2E7D32" "8A6A00"
                "2E9E5B" "7C4DBE" "0B7285" "DCEFE0"
                "3B4C41" "D32F2F" "3FA96B" "A87F00"
                "4BB673" "8E5BD0" "12869B" "FFFFFF"
            )
            DARKY_ACCENT="2E7D32"
            ;;
        *) return 1 ;;
    esac

    # ─── fastfetch ramp: pale tint -> pure accent ───
    # 15 steps so every module key gets its own shade (Host palest,
    # Disk = the accent itself). The username in the title line is a
    # lighter tint, and the "@" separator a dimmed accent.
    darky_hex_rgb "$DARKY_ACCENT"
    DARKY_ACCENT_R=$DARKY_HEX_R
    DARKY_ACCENT_G=$DARKY_HEX_G
    DARKY_ACCENT_B=$DARKY_HEX_B
    local ar=$DARKY_ACCENT_R ag=$DARKY_ACCENT_G ab=$DARKY_ACCENT_B
    # On a light background the ramp has to run towards black instead, or the
    # pale end would be invisible against the paper.
    local ramp_target="#ffffff" ramp_pct=68 user_target="#ffffff" user_pct=55
    if [ "$DARKY_LIGHT" -eq 1 ]; then
        ramp_target="#000000"; ramp_pct=45
        user_target="#000000"; user_pct=25
    fi

    local sr sg sb i
    darky_hex_mix "$DARKY_ACCENT" "$ramp_target" "$ramp_pct"
    sr=$DARKY_MIX_R; sg=$DARKY_MIX_G; sb=$DARKY_MIX_B

    DARKY_FF_RAMP=()
    for (( i = 0; i < 15; i++ )); do
        DARKY_FF_RAMP+=(
            "$(( sr + (ar - sr) * i / 14 ));$(( sg + (ag - sg) * i / 14 ));$(( sb + (ab - sb) * i / 14 ))"
        )
    done

    darky_hex_mix "$DARKY_ACCENT" "$user_target" "$user_pct"
    DARKY_FF_USER="${DARKY_MIX_R};${DARKY_MIX_G};${DARKY_MIX_B}"

    darky_hex_mix "$DARKY_ACCENT" "$DARKY_BG" 35
    DARKY_FF_DIM="${DARKY_MIX_R};${DARKY_MIX_G};${DARKY_MIX_B}"

    return 0
}

set_theme_palette "$DARKY_THEME" || true

# `DARKY_THEME=orange ./install.sh` works too (handy for scripts/CI).
if [ -n "$DARKY_THEME_ENV" ]; then
    if set_theme_palette "$DARKY_THEME_ENV"; then
        DARKY_THEME_CHOSEN=1
    else
        warn "Unknown DARKY_THEME '$DARKY_THEME_ENV' — ignoring it."
    fi
fi

# ─── Theme name resolution (dark / light / auto) ───
# The active theme is recorded so `darky-theme theme light|dark|auto` knows which
# base colour to keep.
darky_current_theme() {
    local dir="${DARKY_STATE_DIR:-$HOME/.config/darky-backup}"
    if [ -f "$dir/current-theme" ]; then
        head -n1 "$dir/current-theme" 2>/dev/null | tr -d '[:space:]'
    fi
    return 0
}

darky_write_current_theme() {
    local dir="${DARKY_STATE_DIR:-$HOME/.config/darky-backup}"
    mkdir -p "$dir" 2>/dev/null || return 1
    printf '%s\n' "$1" > "$dir/current-theme" 2>/dev/null || return 1
}

# blue-light -> blue, blue -> blue
darky_base_theme() {
    local t="${1:-}"
    printf '%s' "${t%-light}"
}

# Is Plasma currently using a light colour scheme? Reads BackgroundNormal from
# the active scheme file and compares its perceived brightness; falls back to
# the scheme's name when the file cannot be read.
darky_plasma_is_light() {
    local scheme="" file="" bg="" r g b lum kc
    for kc in kreadconfig6 kreadconfig5; do
        command -v "$kc" >/dev/null 2>&1 || continue
        scheme="$("$kc" --file kdeglobals --group General --key ColorScheme 2>/dev/null)"
        [ -n "$scheme" ] && break
    done
    # Plain-file fallback: minimal installs may not have kreadconfig on PATH.
    if [ -z "$scheme" ] && [ -f "$HOME/.config/kdeglobals" ]; then
        scheme="$(awk -F= '
            /^\[/ { g = $0; next }
            g == "[General]" && $1 == "ColorScheme" { print $2; exit }
        ' "$HOME/.config/kdeglobals" 2>/dev/null)"
    fi
    if [ -n "$scheme" ]; then
        for file in "$HOME/.local/share/color-schemes/${scheme}.colorscheme" \
                    "/usr/share/color-schemes/${scheme}.colorscheme"; do
            [ -f "$file" ] && break
            file=""
        done
        if [ -n "$file" ]; then
            bg="$(awk -F= '
                /^\[Colors:Window\]/ { w = 1; next }
                /^\[/ { w = 0 }
                w && /^BackgroundNormal=/ { print $2; exit }
            ' "$file" 2>/dev/null)"
        fi
    fi
    if [[ "$bg" =~ ^([0-9]+),([0-9]+),([0-9]+)$ ]]; then
        r=${BASH_REMATCH[1]}; g=${BASH_REMATCH[2]}; b=${BASH_REMATCH[3]}
        lum=$(( (r * 299 + g * 587 + b * 114) / 1000 ))
        [ "$lum" -ge 128 ]
        return
    fi
    case "$scheme" in
        *[Ll]ight*) return 0 ;;
    esac
    return 1
}

# Is GNOME (or a GNOME-family session) using the light appearance?
# Prefers org.gnome.desktop.interface color-scheme; when that is the default
# value, inspects the GTK theme name (Adwaita-dark, Yaru-dark, ...).
darky_gnome_is_light() {
    local scheme="" gtk=""
    if command -v gsettings >/dev/null 2>&1; then
        scheme="$(gsettings get org.gnome.desktop.interface color-scheme 2>/dev/null \
            | tr -d "'\"[:space:]" | tr '[:upper:]' '[:lower:]')"
        case "$scheme" in
            *prefer-dark*)  return 1 ;;
            *prefer-light*) return 0 ;;
        esac
        gtk="$(gsettings get org.gnome.desktop.interface gtk-theme 2>/dev/null \
            | tr -d "'\"[:space:]")"
        case "$gtk" in
            *[Dd]ark*) return 1 ;;
            ?*)        return 0 ;;
        esac
    fi
    # Fallback for sessions where gsettings is unavailable: GTK_THEME or the
    # GTK3 settings file.
    if [ -n "${GTK_THEME:-}" ]; then
        case "$GTK_THEME" in
            *[Dd]ark*) return 1 ;;
            *)         return 0 ;;
        esac
    fi
    if [ -f "$HOME/.config/gtk-3.0/settings.ini" ]; then
        gtk="$(awk -F= '
            /^\[/ { g = $0; next }
            g == "[Settings]" && $1 == "gtk-theme-name" { print $2; exit }
        ' "$HOME/.config/gtk-3.0/settings.ini" 2>/dev/null | tr -d '[:space:]')"
        case "$gtk" in
            *[Dd]ark*) return 1 ;;
            ?*)        return 0 ;;
        esac
    fi
    return 1
}

# Is XFCE using a light GTK theme? xfconf-query exposes the active theme name
# in xsettings; the convention is the same as GNOME (Adwaita-dark, Greybird-dark).
darky_xfce_is_light() {
    local theme=""
    if command -v xfconf-query >/dev/null 2>&1; then
        theme="$(xfconf-query -c xsettings -p /Net/ThemeName 2>/dev/null || true)"
    fi
    case "$theme" in
        *[Dd]ark*) return 1 ;;
        ?*)        return 0 ;;
    esac
    return 1
}

# Which desktop should light/dark detection follow? Uses DESKTOP when set
# (full install / retheme), otherwise the session environment (parse_args
# resolves --theme auto before detect_desktop has run).
darky_mode_desktop() {
    local d="${DESKTOP:-}" e="${XDG_CURRENT_DESKTOP:-${XDG_SESSION_DESKTOP:-${DESKTOP_SESSION:-}}}"
    if [ -n "$d" ] && [ "$d" != "unknown" ]; then
        printf '%s' "$d"
        return 0
    fi
    e="${e,,}"
    case "$e" in
        *hyprland*) printf 'hyprland' ;;
        *kde*|*plasma*) printf 'kde' ;;
        *gnome*|*unity*) printf 'gnome' ;;
        *xfce*) printf 'xfce' ;;
        *) printf '%s' "${e%%:*}" ;;
    esac
}

# Is the current desktop in light mode? Used by `darky-theme theme auto`.
darky_system_is_light() {
    case "$(darky_mode_desktop)" in
        gnome) darky_gnome_is_light ;;
        kde)   darky_plasma_is_light ;;
        xfce)  darky_xfce_is_light ;;
        *)
            # Unknown desktop: follow GNOME's settings only when they exist,
            # otherwise keep the dark default.
            if command -v gsettings >/dev/null 2>&1 \
               && gsettings list-schemas 2>/dev/null | grep -q '^org\.gnome\.desktop\.interface$'; then
                darky_gnome_is_light
            else
                return 1
            fi
            ;;
    esac
}

# Turn a user-facing name (blue, light, dark, auto, blue-light…) into a palette
# key. Returns non-zero for anything unknown.
resolve_theme_name() {
    local want="${1,,}" base cur
    case "$want" in
        blue|orange|purple|green|blue-light|orange-light|purple-light|green-light)
            printf '%s' "$want"
            ;;
        light|dark)
            cur="$(darky_current_theme)"
            base="$(darky_base_theme "$cur")"
            [ -n "$base" ] || base="blue"
            if [ "$want" = "light" ]; then printf '%s-light' "$base"; else printf '%s' "$base"; fi
            ;;
        auto)
            cur="$(darky_current_theme)"
            base="$(darky_base_theme "$cur")"
            [ -n "$base" ] || base="blue"
            if darky_system_is_light; then printf '%s-light' "$base"; else printf '%s' "$base"; fi
            ;;
        *)
            return 1
            ;;
    esac
    return 0
}

# Ask which colour to install. `--theme <name>` (or a non-interactive run)
# skips this. Enter keeps Blue, the original Darky look.
choose_theme() {
    if [ "$DARKY_THEME_CHOSEN" -eq 1 ]; then
        info "Theme: ${DARKY_THEME_NAME}"
        return 0
    fi
    if [ ! -t 0 ]; then
        info "Non-interactive run — using ${DARKY_THEME_NAME} (pass --theme to change)."
        return 0
    fi

    echo ""
    echo -e "${BOLD}━━━ Terminal colour theme ━━━${RESET}"
    echo ""
    echo "  1) Darky Blue    pastel blue  (default)"
    echo "  2) Darky Orange  Papirus deep orange"
    echo "  3) Darky Purple  Dracula purple"
    echo "  4) Darky Green   pastel green"
    echo ""
    echo "  Light variants: --theme blue-light (or run 'darky-theme theme light' later)."
    echo ""

    local ans
    while true; do
        if ! read -rp "$(echo -e "${BOLD}Pick a theme [1-4 / name, Enter = blue]:${RESET} ")" ans; then
            ans=""
        fi
        case "${ans,,}" in
            ""|1|blue|b)     set_theme_palette blue   && break ;;
            2|orange|o)      set_theme_palette orange && break ;;
            3|purple|p)      set_theme_palette purple && break ;;
            4|green|g)       set_theme_palette green  && break ;;
            *) echo "Please enter 1-4, or blue / orange / purple / green." ;;
        esac
    done
    success "Theme selected: ${DARKY_THEME_NAME}"
}

# ─── Darky config (Tauri app) ─────────
# The app is a standalone terminal (Tauri + xterm.js) that reads the selected
# theme and look preset from ~/.config/darky/config.json.
darky_terminal_config_path() {
    printf '%s/darky/config.json' "${XDG_CONFIG_HOME:-$HOME/.config}"
}

resolve_terminal_preset() {
    case "${1,,}" in
        matte|matte-glass|default) printf 'matte' ;;
        glass|clear)                printf 'glass' ;;
        solid|opaque)               printf 'solid' ;;
        *) return 1 ;;
    esac
}

terminal_preset_name() {
    case "${1:-matte}" in
        glass) printf 'Glass' ;;
        solid) printf 'Solid' ;;
        *)     printf 'Matte glass' ;;
    esac
}

terminal_preset_opacity() {
    case "${1:-matte}" in
        glass) printf '0.80' ;;
        solid) printf '1.0' ;;
        *)     printf '0.88' ;;
    esac
}

terminal_preset_percent() {
    case "${1:-matte}" in
        glass) printf '80' ;;
        solid) printf '100' ;;
        *)     printf '88' ;;
    esac
}

# Ask which Darky look to apply. `--terminal-preset <name>` skips it;
# non-interactive runs keep the matte default (or an existing app config).
choose_terminal_preset() {
    if [ "$DARKY_TERMINAL_PRESET_CHOSEN" -eq 1 ]; then
        DARKY_TERMINAL_OPACITY="$(terminal_preset_opacity "$DARKY_TERMINAL_PRESET")"
        info "Darky look: $(terminal_preset_name "$DARKY_TERMINAL_PRESET") ($(terminal_preset_percent "$DARKY_TERMINAL_PRESET")%)."
        return 0
    fi
    if [ ! -t 0 ]; then
        DARKY_TERMINAL_OPACITY="$(terminal_preset_opacity "$DARKY_TERMINAL_PRESET")"
        info "Non-interactive run — Darky look: $(terminal_preset_name "$DARKY_TERMINAL_PRESET")."
        return 0
    fi

    echo ""
    echo -e "${BOLD}━━━ Darky look ━━━${RESET}"
    echo ""
    echo "  1) Matte glass  88% opaque — subtle transparency (default)"
    echo "  2) Glass        80% opaque — more see-through"
    echo "  3) Solid        100% opaque — no transparency"
    echo ""
    local ans
    while true; do
        if ! read -rp "$(echo -e "${BOLD}Pick a look [1-3 / matte / glass / solid, Enter = matte]:${RESET} ")" ans; then
            ans=""
        fi
        case "${ans,,}" in
            ""|1|matte|m)      DARKY_TERMINAL_PRESET="matte" ;;
            2|glass|clear|g)   DARKY_TERMINAL_PRESET="glass" ;;
            3|solid|opaque|s)  DARKY_TERMINAL_PRESET="solid" ;;
            *) echo "Please enter 1-3, or matte / glass / solid."; continue ;;
        esac
        break
    done
    DARKY_TERMINAL_PRESET_CHOSEN=1
    DARKY_TERMINAL_OPACITY="$(terminal_preset_opacity "$DARKY_TERMINAL_PRESET")"
    success "Darky look: $(terminal_preset_name "$DARKY_TERMINAL_PRESET")"
}

apply_darky_terminal_config() {
    local mode="${1:-full}"
    local cfg
    cfg="$(darky_terminal_config_path)"
    if ! command -v python3 >/dev/null 2>&1; then
        warn "Darky: python3 is missing — skipping config."
        return 0
    fi
    mkdir -p "$(dirname "$cfg")" 2>/dev/null || {
        warn "Darky: could not create $(dirname "$cfg")."
        return 0
    }
    if [ "$mode" = "full" ] && [ -f "$cfg" ]; then
        backup_once "$cfg"
    fi
    DARKY_TC_CFG="$cfg" \
    DARKY_TC_MODE="$mode" \
    DARKY_TC_THEME="$DARKY_THEME" \
    DARKY_TC_PRESET="$DARKY_TERMINAL_PRESET" \
    DARKY_TC_OPACITY="$DARKY_TERMINAL_OPACITY" \
    DARKY_TC_PRESET_CHOSEN="$DARKY_TERMINAL_PRESET_CHOSEN" \
    DARKY_TC_FONT="${DARKY_FONT_FAMILY:-JetBrains Mono}" \
    python3 - <<'PY' 2>/dev/null
import json
import os

path = os.environ["DARKY_TC_CFG"]
mode = os.environ["DARKY_TC_MODE"]
existed = False
data = {}
if os.path.exists(path):
    try:
        with open(path, encoding="utf-8") as fh:
            loaded = json.load(fh)
        if isinstance(loaded, dict):
            data = loaded
            existed = True
    except Exception:
        data = {}

defaults = {
    "theme": os.environ["DARKY_TC_THEME"],
    "preset": os.environ["DARKY_TC_PRESET"],
    "opacity": float(os.environ["DARKY_TC_OPACITY"]),
    "fontFamily": os.environ["DARKY_TC_FONT"],
    "fontSize": 13,
    "lineHeight": 1.2,
    "padding": 14,
    "cursorStyle": "block",
    "cursorBlink": True,
    "shell": "",
}
for key, value in defaults.items():
    data.setdefault(key, value)

data["theme"] = os.environ["DARKY_TC_THEME"]
if mode == "full":
    explicit = os.environ.get("DARKY_TC_PRESET_CHOSEN") == "1"
    if explicit or not existed:
        data["preset"] = os.environ["DARKY_TC_PRESET"]
        data["opacity"] = float(os.environ["DARKY_TC_OPACITY"])

tmp = path + ".darky-tmp"
with open(tmp, "w", encoding="utf-8") as fh:
    json.dump(data, fh, indent=2)
    fh.write("\n")
os.replace(tmp, path)
PY
    local rc=$?
    if [ "$rc" -ne 0 ]; then
        warn "Darky: could not write ${cfg}."
        return 0
    fi
    if [ "$mode" = "full" ]; then
        success "Darky config written: ${DARKY_THEME_NAME} · $(terminal_preset_name "$DARKY_TERMINAL_PRESET")."
    else
        info "Darky theme updated: ${DARKY_THEME_NAME}."
    fi
    return 0
}

# ─── Step 7b: build + install the Darky app ───
# The Tauri app lives in terminal/ and is optional: prebuilt binaries are
# installed silently, while an interactive run can ask to build it in place.
# Never blocks a headless/scripted install.
install_darky_terminal_app() {
    echo ""
    echo -e "${BOLD}━━━ Step 7b: Darky app ━━━${RESET}"

    local app_installer="$SCRIPT_DIR/../scripts/install.sh"
    local app_bin="$HOME/.local/bin/darky"
    local built="$SCRIPT_DIR/../src-tauri/target/release/darky"

    if [ ! -f "$app_installer" ]; then
        info "scripts/install.sh not found — skipping Darky app."
        return 0
    fi

    if [ -x "$built" ]; then
        info "Installing the built Darky binary..."
        if bash "$app_installer" --no-build; then
            success "Darky installed to ${app_bin}."
        else
            warn "Could not install the built Darky binary."
        fi
        return 0
    fi

    if [ -x "$app_bin" ]; then
        info "Darky is already installed at ${app_bin}."
        info "Rebuild/update later with: bash ${app_installer}"
        return 0
    fi

    if [ ! -t 0 ]; then
        info "Darky app is not built yet — skipping."
        info "Build it later with: bash ${app_installer}"
        return 0
    fi

    local missing=() tool pkg
    for tool in cargo npm pkg-config; do
        command -v "$tool" >/dev/null 2>&1 || missing+=("$tool")
    done
    if command -v pkg-config >/dev/null 2>&1; then
        for pkg in webkit2gtk-4.1 javascriptcoregtk-4.1 libsoup-3.0 gtk+-3.0; do
            pkg-config --exists "$pkg" 2>/dev/null || missing+=("$pkg")
        done
    fi
    if [ "${#missing[@]}" -gt 0 ]; then
        warn "Darky build tools/libraries are missing: ${missing[*]}"
        info "Install the Tauri v2 Linux dependencies (see scripts/install.sh --help)."
        info "Then build it with: bash ${app_installer}"
        return 0
    fi

    if ask "  Build and install the Darky app now? (first build can take a few minutes)"; then
        if bash "$app_installer"; then
            success "Darky installed to ${app_bin}."
        else
            warn "Darky build failed — you can retry later with: bash ${app_installer}"
        fi
    else
        warn "Skipped the Darky app build (run later: bash ${app_installer})."
    fi
    return 0
}

# Konsole: one colour scheme per theme + a profile that points at it.
# The profile file keeps the name "Darky" so DefaultProfile and
# `konsole --profile Darky` keep working when the colour changes.
theme_konsole() {
    local dir="$HOME/.local/share/konsole"
    mkdir -p "$dir"

    local scheme="$TMP_DIR/themes/${DARKY_SCHEME}.colorscheme"
    local src dest installed=0
    # Install every Darky scheme (dark + light) so switching with `darky
    # theme` is instant. Each file is copied to a temp name first: a
    # missing/broken source must never leave the user with no Darky scheme.
    if [ -f "$scheme" ]; then
        for src in "$TMP_DIR"/themes/Darky*.colorscheme; do
            [ -f "$src" ] || continue
            dest="$dir/$(basename "$src")"
            if cp "$src" "$dest.darky-tmp" 2>/dev/null && mv "$dest.darky-tmp" "$dest" 2>/dev/null; then
                installed=1
            else
                rm -f "$dest.darky-tmp" 2>/dev/null || true
            fi
        done
        if [ "$installed" -eq 1 ]; then
            success "Konsole: ${DARKY_THEME_NAME} colour scheme installed."
        else
            warn "Konsole: could not install ${DARKY_SCHEME}.colorscheme."
        fi
    else
        warn "Konsole: themes/${DARKY_SCHEME}.colorscheme not found in the repo."
    fi

    if [ -f "$TMP_DIR/Darky.profile" ]; then
        local tmp="$dir/Darky.profile.darky-tmp"
        if sed -e "s/^ColorScheme=.*/ColorScheme=${DARKY_SCHEME}/" \
               -e "s|^Font=[^,]*|Font=${DARKY_FONT_FAMILY}|" \
               -e "s/^CustomCursorColor=.*/CustomCursorColor=#${DARKY_CURSOR_PASTEL}/" \
               "$TMP_DIR/Darky.profile" > "$tmp" 2>/dev/null \
           && mv "$tmp" "$dir/Darky.profile"; then
            success "Konsole: profile set to ${DARKY_THEME_NAME}."
        else
            rm -f "$tmp" 2>/dev/null || true
            warn "Konsole: could not write Darky.profile."
        fi
    fi
}

# Kitty: one .conf with colors + font
theme_kitty() {
    local dir="$HOME/.config/kitty"
    local file="$dir/darky.conf"
    mkdir -p "$dir"

    {
        echo "# Darky theme — generated by Darky installer"
        echo "background            #${DARKY_BG}"
        echo "foreground            #${DARKY_FG}"
        echo "cursor                #${DARKY_CURSOR}"
        echo "selection_background  #${DARKY_PALETTE[8]}"
        echo "selection_foreground  #${DARKY_FG}"
        local i
        for i in "${!DARKY_PALETTE[@]}"; do
            echo "color${i}              #${DARKY_PALETTE[$i]}"
        done
        echo "font_family           ${DARKY_FONT_FAMILY}"
        echo "font_size             11.0"
        echo "background_opacity    ${DARKY_GLASS_OPACITY}"
        echo "background_blur       ${DARKY_GLASS_BLUR_STRENGTH}"
    } > "$file"

    # Make sure the theme is actually loaded
    if [ -f "$dir/kitty.conf" ]; then
        if ! grep -qF "darky.conf" "$dir/kitty.conf"; then
            ensure_trailing_newline "$dir/kitty.conf"
            echo "include darky.conf" >> "$dir/kitty.conf"
            success "Kitty: theme written and included in kitty.conf."
        else
            success "Kitty: theme updated (already included)."
        fi
    else
        echo "include darky.conf" > "$dir/kitty.conf"
        success "Kitty: theme written and kitty.conf created."
    fi
}

# Alacritty: TOML colors + font
# `import` is a top-level TOML key. Appending it after a [section] (font, window,
# colors...) makes the file invalid and Alacritty refuses to start, and a
# duplicate `import` key is invalid too. So an existing import array gets our
# path appended as its last element (last import wins, i.e. Darky colours win).
alacritty_add_import() {
    local file="$1"
    local p="$2"

    awk -v p="$p" '
        BEGIN { done = 0; in_array = 0 }
        {
            if (!done && !in_array && $0 ~ /^[[:space:]]*import[[:space:]]*=[[:space:]]*\[/) {
                if ($0 ~ /\]/) {
                    line = $0
                    # Keep anything after the array (e.g. " # mine") intact.
                    pos = index(line, "]")
                    head = substr(line, 1, pos - 1)
                    tail = substr(line, pos + 1)
                    if (head ~ /\[[[:space:]]*$/)
                        print head "\"" p "\"]" tail
                    else if (head ~ /,[[:space:]]*$/)
                        print head "\"" p "\"]" tail
                    else
                        print head ", \"" p "\"]" tail
                    done = 1
                    next
                }
                in_array = 1
                print
                next
            }
            if (in_array && !done && $0 ~ /^[[:space:]]*\]/) {
                print "\"" p "\","
                print
                in_array = 0
                done = 1
                next
            }
            print
        }
        END { exit(done ? 0 : 1) }
    ' "$file" > "$file.darky-tmp" && mv "$file.darky-tmp" "$file"
}

# Extract "major.minor" from `alacritty --version` (e.g. "alacritty 0.17.0").
alacritty_version() {
    alacritty --version 2>/dev/null | head -n1 | awk '{print $2}'
}

# Alacritty >= 0.14 moved `import` into the [general] table. The old top-level
# key still works for a while, but 0.16+ prints a deprecation warning.
alacritty_supports_general_import() {
    local v major minor
    v="$(alacritty_version)"
    [ -n "$v" ] || return 1
    major="${v%%.*}"
    minor="${v#*.}"
    minor="${minor%%.*}"
    [[ "$major" =~ ^[0-9]+$ && "$minor" =~ ^[0-9]+$ ]] || return 1
    (( major > 0 || (major == 0 && minor >= 14) ))
}

# `window.blur` was added in Alacritty 0.13. Unknown versions are assumed
# modern so the generated config still asks for blur.
alacritty_supports_blur() {
    local v major minor
    v="$(alacritty_version)"
    [ -n "$v" ] || return 0
    major="${v%%.*}"
    minor="${v#*.}"
    minor="${minor%%.*}"
    [[ "$major" =~ ^[0-9]+$ && "$minor" =~ ^[0-9]+$ ]] || return 0
    (( major > 0 || (major == 0 && minor >= 13) ))
}

# True when a deprecated top-level `import = ...` key is present (top-level
# keys live before the first [table] header).
alacritty_has_top_level_import() {
    awk '
        /^[[:space:]]*\[/ { exit }
        /^[[:space:]]*import[[:space:]]*=/ { found = 1; exit }
        END { exit(found ? 0 : 1) }
    ' "$1"
}

# Move every import (the old top-level key and/or an existing
# [general].import array) into one [general].import array that also contains
# darky.toml. Everything else in the file is preserved as-is.
alacritty_ensure_general_import() {
    local file="$1"
    local p="$2"
    local tmp="$file.darky-tmp"

    awk -v p="$p" '
        # Collect the double-quoted paths of an import statement into items[].
        function collect(text,    s) {
            while (match(text, /"[^"]*"/)) {
                s = substr(text, RSTART + 1, RLENGTH - 2)
                if (!(s in seen)) {
                    seen[s] = 1
                    items[++count] = s
                }
                text = substr(text, RSTART + RLENGTH)
            }
        }
        # Last line of a TOML array that starts on `start` (bracket balance).
        function stmt_end(start,    i, j, line, ch, k, bal, opened) {
            bal = 0
            opened = 0
            for (i = start; i <= total; i++) {
                line = L[i]
                gsub(/"[^"]*"/, "", line)
                for (k = 1; k <= length(line); k++) {
                    ch = substr(line, k, 1)
                    if (ch == "[") {
                        bal++
                        opened = 1
                    } else if (ch == "]") {
                        bal--
                    }
                }
                if (opened && bal <= 0)
                    return i
            }
            return total
        }
        { L[++total] = $0 }
        END {
            # Section of every line ("" = top level).
            section = ""
            for (i = 1; i <= total; i++) {
                if (L[i] ~ /^[[:space:]]*\[[[:space:]]*[A-Za-z0-9_.-]+[[:space:]]*\]/) {
                    if (L[i] ~ /^[[:space:]]*\[[[:space:]]*general[[:space:]]*\]/ && !gen_hdr)
                        gen_hdr = i
                    section = L[i]
                }
                SEC[i] = section
            }

            # Deprecated top-level import (top-level keys come before tables).
            for (i = 1; i <= total; i++) {
                if (SEC[i] == "" && L[i] ~ /^[[:space:]]*import[[:space:]]*=/) {
                    top_s = i
                    top_e = stmt_end(i)
                    break
                }
            }

            # Existing [general].import (inside the table or as a dotted key).
            for (i = 1; i <= total; i++) {
                if (gen_hdr && i > gen_hdr && SEC[i] == "[general]" \
                    && L[i] ~ /^[[:space:]]*import[[:space:]]*=/) {
                    gi_s = i
                    gi_e = stmt_end(i)
                    break
                }
                if (L[i] ~ /^[[:space:]]*general\.import[[:space:]]*=/) {
                    gi_s = i
                    gi_e = stmt_end(i)
                    break
                }
            }
            # Never mistake the top-level statement for the general one.
            if (gi_s && top_s && gi_s >= top_s && gi_s <= top_e) {
                gi_s = 0
                gi_e = 0
            }

            if (gi_s)
                for (i = gi_s; i <= gi_e; i++)
                    collect(L[i])
            if (top_s)
                for (i = top_s; i <= top_e; i++)
                    collect(L[i])
            if (!(p in seen)) {
                seen[p] = 1
                items[++count] = p
            }

            arr = ""
            for (i = 1; i <= count; i++) {
                if (i > 1)
                    arr = arr ", "
                arr = arr "\"" items[i] "\""
            }
            assignment = "import = [" arr "]"

            inserted = 0
            for (i = 1; i <= total; i++) {
                if (top_s && i >= top_s && i <= top_e)
                    continue
                if (gi_s && i >= gi_s && i <= gi_e)
                    continue
                print L[i]
                if (gen_hdr == i) {
                    print assignment
                    inserted = 1
                }
            }
            if (!inserted) {
                print ""
                print "[general]"
                print assignment
            }
        }
    ' "$file" > "$tmp" 2>/dev/null && mv "$tmp" "$file"
}

theme_alacritty() {
    local dir="$HOME/.config/alacritty"
    local file="$dir/darky.toml"
    mkdir -p "$dir"

    {
        echo "# Darky theme — generated by Darky installer"
        echo "[colors.primary]"
        echo "background = '#${DARKY_BG}'"
        echo "foreground = '#${DARKY_FG}'"
        echo ""
        echo "[colors.cursor]"
        echo "text   = '#${DARKY_BG}'"
        echo "cursor = '#${DARKY_CURSOR}'"
        echo ""
        echo "[colors.normal]"
        echo "black   = '#${DARKY_PALETTE[0]}'"
        echo "red     = '#${DARKY_PALETTE[1]}'"
        echo "green   = '#${DARKY_PALETTE[2]}'"
        echo "yellow  = '#${DARKY_PALETTE[3]}'"
        echo "blue    = '#${DARKY_PALETTE[4]}'"
        echo "magenta = '#${DARKY_PALETTE[5]}'"
        echo "cyan    = '#${DARKY_PALETTE[6]}'"
        echo "white   = '#${DARKY_PALETTE[7]}'"
        echo ""
        echo "[colors.bright]"
        echo "black   = '#${DARKY_PALETTE[8]}'"
        echo "red     = '#${DARKY_PALETTE[9]}'"
        echo "green   = '#${DARKY_PALETTE[10]}'"
        echo "yellow  = '#${DARKY_PALETTE[11]}'"
        echo "blue    = '#${DARKY_PALETTE[12]}'"
        echo "magenta = '#${DARKY_PALETTE[13]}'"
        echo "cyan    = '#${DARKY_PALETTE[14]}'"
        echo "white   = '#${DARKY_PALETTE[15]}'"
        echo ""
        echo "[font]"
        echo "size = 11.0"
        echo "normal = { family = '${DARKY_FONT_FAMILY}' }"
        echo ""
        echo "[window]"
        echo "opacity = ${DARKY_GLASS_OPACITY}"
        if alacritty_supports_blur; then
            echo "blur = true"
        fi
    } > "$file"

    # Alacritty expands `~` itself; an absolute $HOME path would break configs
    # synced between machines.
    # shellcheck disable=SC2088
    local import_path='~/.config/alacritty/darky.toml'
    local main_cfg="$dir/alacritty.toml"
    local general=0
    alacritty_supports_general_import && general=1

    # Legacy YAML config: creating alacritty.toml would shadow (and effectively
    # wipe) the user's config, so leave it to them to migrate.
    if [ -f "$dir/alacritty.yml" ] && [ ! -f "$main_cfg" ]; then
        warn "Alacritty: legacy alacritty.yml found — not touching it."
        warn "Run 'alacritty migrate' once, then re-run the installer to theme Alacritty."
        return 0
    fi

    if [ ! -f "$main_cfg" ]; then
        if [ "$general" -eq 1 ]; then
            printf '[general]\nimport = ["%s"]\n' "$import_path" > "$main_cfg"
        else
            printf 'import = ["%s"]\n' "$import_path" > "$main_cfg"
        fi
        success "Alacritty: theme written and alacritty.toml created."
        return 0
    fi

    # Alacritty 0.14+: import belongs to the [general] table. An old top-level
    # import (ours or the user's) is migrated as well, otherwise 0.16+ keeps
    # printing the deprecation warning.
    if [ "$general" -eq 1 ]; then
        if ! alacritty_has_top_level_import "$main_cfg" \
           && grep -qF "darky.toml" "$main_cfg"; then
            success "Alacritty: theme already imported via [general].import."
            return 0
        fi
        if alacritty_ensure_general_import "$main_cfg" "$import_path"; then
            success "Alacritty: theme imported into [general].import."
        else
            warn "Alacritty: could not add the import to $main_cfg."
            warn "Add this to that file: [general] with import = [\"$import_path\"]"
        fi
        return 0
    fi

    # Older Alacritty: import is a top-level key.
    if grep -qF "darky.toml" "$main_cfg"; then
        success "Alacritty: theme updated (already imported)."
        return 0
    fi

    if grep -qE '^[[:space:]]*import[[:space:]]*=' "$main_cfg"; then
        if alacritty_add_import "$main_cfg" "$import_path"; then
            success "Alacritty: theme imported into alacritty.toml."
        else
            warn "Alacritty: could not add the import to $main_cfg."
            warn "Add this at the TOP of that file: import = [\"$import_path\"]"
        fi
    else
        # No import yet: it has to be a top-level key, so put it first.
        if { printf 'import = ["%s"]\n\n' "$import_path"; cat "$main_cfg"; } > "$main_cfg.darky-tmp" \
           && mv "$main_cfg.darky-tmp" "$main_cfg"; then
            success "Alacritty: theme imported into alacritty.toml."
        else
            rm -f "$main_cfg.darky-tmp" 2>/dev/null || true
            warn "Alacritty: could not update $main_cfg."
        fi
    fi
}

# WezTerm: Lua colors + font
# The theme file returns a plain table. Wiring it into an existing config is
# done via a tiny hook that wraps wezterm.config_builder(): appending
# `require('darky')` after the usual `return config` would be a Lua syntax
# error, and a bare require() would not apply anything anyway.
# The hook is rewritten on every run (including `--retheme`) so new Darky
# settings, like window opacity, reach configs that were already wired.
write_wezterm_hook() {
    local dir="$1"
    {
        echo "-- Darky theme hook — generated by Darky installer"
        echo "-- Merges darky.lua into whatever wezterm.config_builder() returns."
        echo "local ok, darky = pcall(require, 'darky')"
        echo "if ok then"
        echo "  local w = require('wezterm')"
        echo "  local build = w.config_builder"
        echo "  w.config_builder = function(...)"
        echo "    local cfg = build(...)"
        echo "    cfg.colors = darky.colors"
        echo "    cfg.font = darky.font"
        echo "    cfg.font_size = darky.font_size"
        echo "    cfg.window_background_opacity = darky.window_background_opacity"
        echo "    return cfg"
        echo "  end"
        echo "end"
    } > "$dir/darky-hook.lua"
}

theme_wezterm() {
    local dir="$HOME/.config/wezterm"
    mkdir -p "$dir"
    {
        echo "-- Darky theme — generated by Darky installer"
        echo "return {"
        echo "  colors = {"
        echo "    background = '#${DARKY_BG}',"
        echo "    foreground = '#${DARKY_FG}',"
        echo "    cursor_bg = '#${DARKY_CURSOR}',"
        echo "    ansi = {"
        printf "      '%s',\n" "#${DARKY_PALETTE[0]}" "#${DARKY_PALETTE[1]}" \
            "#${DARKY_PALETTE[2]}" "#${DARKY_PALETTE[3]}" "#${DARKY_PALETTE[4]}" \
            "#${DARKY_PALETTE[5]}" "#${DARKY_PALETTE[6]}" "#${DARKY_PALETTE[7]}"
        echo "    },"
        echo "    brights = {"
        printf "      '%s',\n" "#${DARKY_PALETTE[8]}" "#${DARKY_PALETTE[9]}" \
            "#${DARKY_PALETTE[10]}" "#${DARKY_PALETTE[11]}" "#${DARKY_PALETTE[12]}" \
            "#${DARKY_PALETTE[13]}" "#${DARKY_PALETTE[14]}" "#${DARKY_PALETTE[15]}"
        echo "    },"
        echo "  },"
        echo "  font = wezterm.font('${DARKY_FONT_FAMILY}'),"
        echo "  font_size = 11.0,"
        echo "  window_background_opacity = ${DARKY_GLASS_OPACITY},"
        echo "}"
    } > "$dir/darky.lua"

    local cfg="$dir/wezterm.lua"

    if [ ! -f "$cfg" ]; then
        printf "local wezterm = require('wezterm')\nreturn require('darky')\n" > "$cfg"
        success "WezTerm: theme written and wezterm.lua created."
        return 0
    fi

    if grep -qF "darky" "$cfg"; then
        if grep -qF "darky-hook.lua" "$cfg"; then
            write_wezterm_hook "$dir"
        fi
        success "WezTerm: theme updated (already wired)."
        return 0
    fi

    if ! grep -qF "config_builder" "$cfg"; then
        warn "WezTerm: wezterm.lua does not use wezterm.config_builder()."
        warn "Nothing was modified. Add these lines to apply the theme manually:"
        warn "  local darky = require('darky')"
        warn "  config.colors = darky.colors"
        warn "  config.font = darky.font"
        warn "  config.font_size = darky.font_size"
        warn "  config.window_background_opacity = darky.window_background_opacity"
        return 0
    fi

    write_wezterm_hook "$dir"

    # One single line is prepended, so it is trivial to remove again.
    if sed -i "1i dofile(os.getenv('HOME') .. '/.config/wezterm/darky-hook.lua') -- Darky theme" "$cfg" 2>/dev/null; then
        success "WezTerm: theme written and hooked into wezterm.lua."
    else
        warn "WezTerm: could not update $cfg."
    fi
}

# Ghostty: plain key=value config, loaded through config-file
# background-blur arrived in Ghostty 1.1; older builds would reject the key.
# Unknown versions are assumed modern so blur is still requested.
ghostty_supports_blur() {
    local v major minor
    v="$(ghostty +version 2>/dev/null | head -n1 \
        | grep -oE '[0-9]+\.[0-9]+(\.[0-9]+)?' | head -n1)"
    if [ -z "$v" ]; then
        v="$(ghostty --version 2>/dev/null | head -n1 \
            | grep -oE '[0-9]+\.[0-9]+(\.[0-9]+)?' | head -n1)"
    fi
    [ -n "$v" ] || return 0
    major="${v%%.*}"
    minor="${v#*.}"
    minor="${minor%%.*}"
    [[ "$major" =~ ^[0-9]+$ && "$minor" =~ ^[0-9]+$ ]] || return 0
    (( major > 1 || (major == 1 && minor >= 1) ))
}

theme_ghostty() {
    local dir="$HOME/.config/ghostty"
    mkdir -p "$dir"

    {
        echo "# Darky theme — generated by Darky installer"
        echo "background = #${DARKY_BG}"
        echo "foreground = #${DARKY_FG}"
        echo "cursor-color = #${DARKY_CURSOR}"
        local i
        for i in 0 1 2 3 4 5 6 7; do
            echo "palette = ${i}=#${DARKY_PALETTE[$i]}"
            echo "palette = $((i + 8))=#${DARKY_PALETTE[$((i + 8))]}"
        done
        echo "font-family = ${DARKY_FONT_FAMILY}"
        echo "font-size = 11"
        echo "background-opacity = ${DARKY_GLASS_OPACITY}"
        if ghostty_supports_blur; then
            echo "background-blur = true"
        fi
    } > "$dir/darky.conf"

    # Ghostty reads `config.ghostty` (new) or `config` (legacy). Use whichever
    # already exists, otherwise create the legacy name — both versions read it.
    local cfg=""
    local c
    for c in "$dir/config.ghostty" "$dir/config"; do
        if [ -f "$c" ]; then cfg="$c"; break; fi
    done

    if [ -z "$cfg" ]; then
        cfg="$dir/config"
        echo "config-file = ?darky.conf" > "$cfg"
        success "Ghostty: theme written and config created."
        return 0
    fi

    if grep -qF "darky.conf" "$cfg"; then
        success "Ghostty: theme updated (already included)."
        return 0
    fi

    # Included files are loaded after the parent config, so Darky's colours win.
    ensure_trailing_newline "$cfg"
    if echo "config-file = ?darky.conf" >> "$cfg" 2>/dev/null; then
        success "Ghostty: theme written and included in $(basename "$cfg")."
    else
        warn "Could not update $cfg."
    fi
}

# Foot: INI-style colors
# foot >= 1.17 only knows [colors-dark] / [colors-light]; older versions only
# know [colors]. Writing the wrong section (or invalid keys) makes foot refuse
# the whole config, so the section name is chosen from the installed version.
foot_colors_section() {
    local ver major minor
    ver="$(foot --version 2>/dev/null | grep -oE '[0-9]+\.[0-9]+' | head -n1)"
    [ -n "$ver" ] || { echo "colors-dark"; return; }
    major="${ver%%.*}"
    minor="${ver#*.}"
    if (( major < 1 || (major == 1 && minor < 17) )); then
        echo "colors"
    else
        echo "colors-dark"
    fi
}

# `blur` is recent (1.18+); older foot rejects unknown keys in its config.
# Unknown versions are assumed recent enough so blur is still requested.
foot_supports_blur() {
    local ver major minor
    ver="$(foot --version 2>/dev/null | grep -oE '[0-9]+\.[0-9]+' | head -n1)"
    [ -n "$ver" ] || return 0
    major="${ver%%.*}"
    minor="${ver#*.}"
    [[ "$major" =~ ^[0-9]+$ && "$minor" =~ ^[0-9]+$ ]] || return 0
    (( major > 1 || (major == 1 && minor >= 18) ))
}

theme_foot() {
    local dir="$HOME/.config/foot"
    mkdir -p "$dir"
    local section
    section="$(foot_colors_section)"

    {
        echo "# Darky theme — generated by Darky installer"
        echo "[${section}]"
        echo "background=${DARKY_BG}"
        echo "foreground=${DARKY_FG}"
        echo "alpha=${DARKY_GLASS_OPACITY}"
        if foot_supports_blur; then
            echo "blur=yes"
        fi
        local i
        for i in 0 1 2 3 4 5 6 7; do
            echo "regular${i}=${DARKY_PALETTE[$i]}"
        done
        for i in 0 1 2 3 4 5 6 7; do
            echo "bright${i}=${DARKY_PALETTE[$((i + 8))]}"
        done
        echo "[main]"
        echo "font=${DARKY_FONT_FAMILY}:size=11"
    } > "$dir/darky.ini"

    if [ ! -f "$dir/foot.ini" ]; then
        echo "include=~/.config/foot/darky.ini" > "$dir/foot.ini"
        success "Foot: theme written and foot.ini created."
        return 0
    fi

    if grep -qF "darky.ini" "$dir/foot.ini"; then
        success "Foot: theme updated (already included)."
        return 0
    fi

    # `include` is a [main] option: it must come before the first section
    # header, otherwise foot rejects it as an invalid option.
    if sed -i '1i include=~/.config/foot/darky.ini' "$dir/foot.ini" 2>/dev/null; then
        success "Foot: theme written and included in foot.ini."
    else
        warn "Could not update $dir/foot.ini."
    fi
}

# ─── Shared JSON scheme (BlackBox / Tilix) ────
# Both apps use the same tiny JSON format, so one writer serves both.
# The JSON lives in its own Darky-named file and is never merged into a
# user file; uninstall just deletes Darky*.json.
write_json_scheme() {
    local file="$1"
    local palette="" c
    for c in "${DARKY_PALETTE[@]}"; do
        palette+="\"#${c}\", "
    done
    palette="${palette%, }"

    mkdir -p "$(dirname "$file")" 2>/dev/null || return 1
    cat > "$file.darky-tmp" <<EOF
{
  "name": "${DARKY_THEME_NAME}",
  "comment": "Darky ${DARKY_THEME_NAME#Darky } — generated by the Darky installer",
  "use-theme-colors": false,
  "foreground-color": "#${DARKY_FG}",
  "background-color": "#${DARKY_BG}",
  "palette": [${palette}]
}
EOF
    if ! mv "$file.darky-tmp" "$file" 2>/dev/null; then
        rm -f "$file.darky-tmp" 2>/dev/null || true
        return 1
    fi
}

# BlackBox: JSON scheme + gsettings activation.
# BlackBox only reads schemes at startup, so a freshly themed window needs a
# restart; the gsettings write is verified to avoid claiming a false success.
theme_blackbox() {
    local flavor="native"
    local schemes_dir="$HOME/.local/share/blackbox/schemes"
    local -a gs=(gsettings)

    if ! command -v blackbox-terminal &>/dev/null; then
        if command -v flatpak &>/dev/null \
           && flatpak list 2>/dev/null | grep -qi 'com\.raggesilver\.BlackBox'; then
            flavor="flatpak"
            schemes_dir="$HOME/.var/app/com.raggesilver.BlackBox/data/blackbox/schemes"
            gs=(flatpak run --command=gsettings com.raggesilver.BlackBox)
        else
            warn "BlackBox: binary not found. Skipping."
            return 0
        fi
    fi

    mkdir -p "$schemes_dir" 2>/dev/null || {
        warn "BlackBox: cannot create $schemes_dir."
        return 0
    }
    local scheme_file="$schemes_dir/${DARKY_SCHEME}.json"
    if ! write_json_scheme "$scheme_file"; then
        warn "BlackBox: could not write the colour scheme."
        return 0
    fi
    # Drop schemes from earlier runs only after the new one is in place.
    find "$schemes_dir" -maxdepth 1 -name 'Darky*.json' ! -name "${DARKY_SCHEME}.json" \
        -delete 2>/dev/null || true
    success "BlackBox: ${DARKY_THEME_NAME} scheme installed."

    # Remember the pre-Darky values once, before the first overwrite.
    if declare -F darky_extra_save >/dev/null; then
        darky_extra_save BLACKBOX_FLAVOR "$flavor"
        darky_extra_save BLACKBOX_PREV_DARK "$("${gs[@]}" get com.raggesilver.BlackBox theme-dark 2>/dev/null)"
        darky_extra_save BLACKBOX_PREV_LIGHT "$("${gs[@]}" get com.raggesilver.BlackBox theme-light 2>/dev/null)"
        darky_extra_save BLACKBOX_PREV_OPACITY "$("${gs[@]}" get com.raggesilver.BlackBox opacity 2>/dev/null)"
    fi

    # Set both variants, so "follow system" picks Darky either way.
    "${gs[@]}" set com.raggesilver.BlackBox theme-dark "$DARKY_THEME_NAME" 2>/dev/null || true
    "${gs[@]}" set com.raggesilver.BlackBox theme-light "$DARKY_THEME_NAME" 2>/dev/null || true

    # BlackBox's own opacity + the compositor's blur give the glass look.
    # The schema type is uint32, so pass an explicit GVariant literal.
    "${gs[@]}" set com.raggesilver.BlackBox opacity \
        "uint32 ${DARKY_GLASS_OPACITY_PERCENT}" 2>/dev/null || true

    local dark light opacity
    dark="$("${gs[@]}" get com.raggesilver.BlackBox theme-dark 2>/dev/null | tr -d "'")"
    light="$("${gs[@]}" get com.raggesilver.BlackBox theme-light 2>/dev/null | tr -d "'")"
    if [[ "$dark" == "$DARKY_THEME_NAME" && "$light" == "$DARKY_THEME_NAME" ]]; then
        success "BlackBox: ${DARKY_THEME_NAME} set as the active theme."
    else
        warn "BlackBox: scheme written, but gsettings could not activate it."
        if [ "$flavor" = "flatpak" ]; then
            warn "Choose '${DARKY_THEME_NAME}' in BlackBox → Preferences → Appearance."
        else
            warn "Run: gsettings set com.raggesilver.BlackBox theme-dark \"${DARKY_THEME_NAME}\""
        fi
    fi

    opacity="$("${gs[@]}" get com.raggesilver.BlackBox opacity 2>/dev/null | awk '{print $NF}')"
    if [[ "$opacity" == "$DARKY_GLASS_OPACITY_PERCENT" ]]; then
        success "BlackBox: glass transparency enabled (${DARKY_GLASS_OPACITY_PERCENT}% opacity)."
    fi

    # Schemes are only read on startup.
    if pgrep -x blackbox-termina >/dev/null 2>&1 || pgrep -f 'blackbox-terminal' >/dev/null 2>&1; then
        info "BlackBox: restart BlackBox to see the new colours."
    fi
    return 0
}

# Tilix: same JSON scheme plus the active profile's gsettings colours.
# Tilix stores colours inside each profile (not a scheme reference), so the
# JSON alone would never show up until the user picked it manually.
theme_tilix() {
    local dirs=("$HOME/.config/tilix/schemes")
    # Older Tilix releases looked in ~/.local/share; write there only when
    # that tree already exists, to avoid duplicate entries in the UI.
    [ -d "$HOME/.local/share/tilix" ] && dirs+=("$HOME/.local/share/tilix/schemes")

    local d wrote=0
    for d in "${dirs[@]}"; do
        mkdir -p "$d" 2>/dev/null || continue
        if write_json_scheme "$d/${DARKY_SCHEME}.json"; then
            find "$d" -maxdepth 1 -name 'Darky*.json' ! -name "${DARKY_SCHEME}.json" \
                -delete 2>/dev/null || true
            wrote=1
        fi
    done

    if [ "$wrote" -eq 1 ]; then
        success "Tilix: ${DARKY_THEME_NAME} scheme installed."
    else
        warn "Tilix: could not write the colour scheme."
        return 0
    fi

    if ! command -v gsettings &>/dev/null \
       || ! gsettings list-schemas 2>/dev/null | grep -qx 'com.gexperts.Tilix.Profile'; then
        info "Tilix: pick '${DARKY_THEME_NAME}' in Preferences → Colors."
        return 0
    fi

    local uuid path
    uuid="$(darky_extra_get TILIX_PROFILE 2>/dev/null)"
    if [ -z "$uuid" ]; then
        uuid="$(gsettings get com.gexperts.Tilix.ProfilesList default 2>/dev/null | tr -d "'")"
        [ -n "$uuid" ] && darky_extra_save TILIX_PROFILE "$uuid"
    fi
    if [ -z "$uuid" ]; then
        warn "Tilix: no default profile found — choose the scheme manually."
        return 0
    fi

    path="com.gexperts.Tilix.Profile:/com/gexperts/Tilix/profiles/${uuid}/"
    if command -v dconf &>/dev/null \
       && [ -z "$(dconf read "/com/gexperts/Tilix/profiles/${uuid}/visible-name" 2>/dev/null)" ]; then
        warn "Tilix: profile ${uuid} not found — choose the scheme manually."
        return 0
    fi

    # Snapshot once (first run wins), then set all relevant colours.
    darky_extra_save TILIX_PREV_FG "$(gsettings get "$path" foreground-color 2>/dev/null)"
    darky_extra_save TILIX_PREV_BG "$(gsettings get "$path" background-color 2>/dev/null)"
    darky_extra_save TILIX_PREV_PALETTE "$(gsettings get "$path" palette 2>/dev/null)"
    darky_extra_save TILIX_PREV_USE_THEME "$(gsettings get "$path" use-theme-colors 2>/dev/null)"
    local prev_trans
    prev_trans="$(gsettings get "$path" background-transparency-percent 2>/dev/null || true)"
    [ -n "$prev_trans" ] && darky_extra_save TILIX_PREV_TRANSPARENCY "$prev_trans"

    local palette="" c
    for c in "${DARKY_PALETTE[@]}"; do
        palette+="'#${c}', "
    done
    palette="[${palette%, }]"

    gsettings set "$path" foreground-color "'#${DARKY_FG}'" 2>/dev/null || true
    gsettings set "$path" background-color "'#${DARKY_BG}'" 2>/dev/null || true
    gsettings set "$path" palette "$palette" 2>/dev/null || true
    gsettings set "$path" use-theme-colors false 2>/dev/null || true
    # Tilix stores transparency as percent transparent: 12 => 88% opacity.
    gsettings set "$path" background-transparency-percent "int32 12" 2>/dev/null || true

    if [ "$(gsettings get "$path" background-color 2>/dev/null | tr -d "'" | tr '[:upper:]' '[:lower:]')" = "#${DARKY_BG,,}" ]; then
        success "Tilix: ${DARKY_THEME_NAME} applied to profile ${uuid}."
    else
        warn "Tilix: scheme written but the profile colours could not be set."
    fi
    if [ "$(gsettings get "$path" background-transparency-percent 2>/dev/null | awk '{print $NF}')" = "12" ]; then
        success "Tilix: glass transparency enabled."
    fi
    return 0
}

# GNOME Terminal / GNOME Console: a dedicated dconf profile named "Darky".
# Creating our own profile (instead of recolouring the user's) keeps the
# original untouched and makes uninstall a clean subtree removal.
theme_gnome_terminal() {
    if ! command -v dconf &>/dev/null \
       || ! command -v gsettings &>/dev/null \
       || ! gsettings list-schemas 2>/dev/null | grep -q '^org\.gnome\.Terminal'; then
        warn "GNOME Terminal: no dconf/Terminal schema found. Skipping."
        return 0
    fi

    local base="/org/gnome/terminal/legacy/profiles:"
    local uuid
    uuid="$(darky_extra_get GNOME_TERMINAL_UUID 2>/dev/null)"
    if [ -z "$uuid" ]; then
        uuid="$(cat /proc/sys/kernel/random/uuid 2>/dev/null)"
        [ -n "$uuid" ] && darky_extra_save GNOME_TERMINAL_UUID "$uuid"
    fi
    if [ -z "$uuid" ]; then
        warn "GNOME Terminal: could not generate a profile id."
        return 0
    fi

    darky_extra_save GNOME_TERMINAL_PREV_DEFAULT "$(dconf read "${base}/default" 2>/dev/null)"

    local palette="" c
    for c in "${DARKY_PALETTE[@]}"; do
        palette+="'#${c}', "
    done
    palette="[${palette%, }]"

    dconf write "${base}/:${uuid}/visible-name" "'Darky'" 2>/dev/null || true
    dconf write "${base}/:${uuid}/foreground-color" "'#${DARKY_FG}'" 2>/dev/null || true
    dconf write "${base}/:${uuid}/background-color" "'#${DARKY_BG}'" 2>/dev/null || true
    dconf write "${base}/:${uuid}/palette" "$palette" 2>/dev/null || true
    dconf write "${base}/:${uuid}/use-theme-colors" "false" 2>/dev/null || true
    dconf write "${base}/:${uuid}/bold-is-bright" "true" 2>/dev/null || true
    # Glass transparency: only builds with these legacy keys honour them
    # (upstream GNOME Terminal removed transparency); harmless otherwise.
    dconf write "${base}/:${uuid}/background-transparency-percent" "12" 2>/dev/null || true
    dconf write "${base}/:${uuid}/use-transparent-background" "true" 2>/dev/null || true

    # Make sure the profile is in the list and is the default.
    local list
    list="$(dconf read "${base}/list" 2>/dev/null)"
    if [[ "$list" != *"${uuid}"* ]]; then
        if [[ "$list" != *"'"* ]]; then
            list="['${uuid}']"
        else
            list="${list%]}, '${uuid}']"
        fi
        dconf write "${base}/list" "$list" 2>/dev/null || true
    fi
    dconf write "${base}/default" "'${uuid}'" 2>/dev/null || true

    if [[ "$(dconf read "${base}/default" 2>/dev/null)" == *"${uuid}"* ]]; then
        success "GNOME Terminal: ${DARKY_THEME_NAME} profile set as default."
    else
        warn "GNOME Terminal: profile written but could not be set as default."
        warn "Choose 'Darky' in Preferences → Profiles."
    fi
    return 0
}

# XFCE4-terminal: a .desktop preset (shows up in Preferences) plus xfconf,
# which is the only way to actually apply colours on modern versions.
theme_xfce4_terminal() {
    local dir="$HOME/.config/xfce4/terminal/colorschemes"
    mkdir -p "$dir" 2>/dev/null || true

    local palette="" c
    for c in "${DARKY_PALETTE[@]}"; do
        palette+="#${c};"
    done
    palette="${palette%;}"

    local preset="$dir/${DARKY_SCHEME}.desktop"
    cat > "$preset.darky-tmp" 2>/dev/null <<EOF
[Scheme]
Name=${DARKY_THEME_NAME}
ColorForeground=#${DARKY_FG}
ColorBackground=#${DARKY_BG}
ColorCursor=#${DARKY_CURSOR}
ColorPalette=${palette}
EOF
    if [ -f "$preset.darky-tmp" ] && mv "$preset.darky-tmp" "$preset" 2>/dev/null; then
        find "$dir" -maxdepth 1 -name 'Darky*.desktop' ! -name "${DARKY_SCHEME}.desktop" \
            -delete 2>/dev/null || true
        success "XFCE4-terminal: ${DARKY_THEME_NAME} preset installed."
    else
        rm -f "$preset.darky-tmp" 2>/dev/null || true
        warn "XFCE4-terminal: could not write the colour preset."
        return 0
    fi

    if ! command -v xfconf-query &>/dev/null \
       || ! xfconf-query -c xfce4-terminal -l >/dev/null 2>&1; then
        info "XFCE4-terminal: pick '${DARKY_THEME_NAME}' in Preferences → Colors."
        return 0
    fi

    # xfconf arrays are hard to round-trip; snapshot each property first.
    local p
    for p in color-foreground color-background color-cursor color-palette; do
        darky_extra_save "XFCE_PREV_${p//-/_}" "$(xfconf-query -c xfce4-terminal -p "/${p}" 2>/dev/null | paste -sd';')"
    done
    # Save transparency separately; unset properties need a sentinel so
    # uninstall knows to reset them instead of writing an empty value.
    if xfconf-query -c xfce4-terminal -p /background-mode >/dev/null 2>&1; then
        darky_extra_save XFCE_PREV_background_mode \
            "$(xfconf-query -c xfce4-terminal -p /background-mode 2>/dev/null)"
    else
        darky_extra_save XFCE_PREV_background_mode "__DARKY_UNSET__"
    fi
    if xfconf-query -c xfce4-terminal -p /background-darkness >/dev/null 2>&1; then
        darky_extra_save XFCE_PREV_background_darkness \
            "$(xfconf-query -c xfce4-terminal -p /background-darkness 2>/dev/null)"
    else
        darky_extra_save XFCE_PREV_background_darkness "__DARKY_UNSET__"
    fi

    xfconf-query -c xfce4-terminal -p /color-foreground -s "#${DARKY_FG}" 2>/dev/null || true
    xfconf-query -c xfce4-terminal -p /color-background -s "#${DARKY_BG}" 2>/dev/null || true
    xfconf-query -c xfce4-terminal -p /color-cursor -s "#${DARKY_CURSOR}" 2>/dev/null || true

    # Glass look: transparent background mode + 88% opacity ("darkness").
    if xfconf-query -c xfce4-terminal -p /background-mode >/dev/null 2>&1; then
        xfconf-query -c xfce4-terminal -p /background-mode \
            -s "TERMINAL_BACKGROUND_TRANSPARENT" 2>/dev/null || true
    else
        xfconf-query -c xfce4-terminal -p /background-mode -n -t string \
            -s "TERMINAL_BACKGROUND_TRANSPARENT" 2>/dev/null || true
    fi
    if xfconf-query -c xfce4-terminal -p /background-darkness >/dev/null 2>&1; then
        xfconf-query -c xfce4-terminal -p /background-darkness \
            -s "${DARKY_GLASS_OPACITY}" 2>/dev/null || true
    else
        xfconf-query -c xfce4-terminal -p /background-darkness -n -t double \
            -s "${DARKY_GLASS_OPACITY}" 2>/dev/null || true
    fi

    local current
    current="$(xfconf-query -c xfce4-terminal -p /color-palette 2>/dev/null)"
    if [ -z "$current" ] || printf '%s' "$current" | grep -q ';'; then
        darky_extra_save XFCE_PALETTE_TYPE "string"
        # Modern xfce4-terminal stores the palette as one ;-separated string.
        xfconf-query -c xfce4-terminal -p /color-palette \
            -t string -s "$palette" 2>/dev/null || true
    else
        darky_extra_save XFCE_PALETTE_TYPE "array"
        # Older versions use a string array: rebuild it.
        xfconf-query -c xfce4-terminal -p /color-palette -r 2>/dev/null || true
        local -a pargs=()
        for c in "${DARKY_PALETTE[@]}"; do
            pargs+=(-t string -s "#${c}")
        done
        xfconf-query -c xfce4-terminal -p /color-palette "${pargs[@]}" 2>/dev/null || true
    fi

    if [ "$(xfconf-query -c xfce4-terminal -p /color-background 2>/dev/null)" = "#${DARKY_BG}" ]; then
        success "XFCE4-terminal: ${DARKY_THEME_NAME} applied."
    else
        warn "XFCE4-terminal: preset written but xfconf colours could not be set."
    fi
    return 0
}

# Terminator: INI file. Terminator is a Python app, so python3 is guaranteed
# whenever this function runs; configparser preserves all unrelated keys.
theme_terminator() {
    local cfg="$HOME/.config/terminator/config"
    if ! command -v python3 &>/dev/null; then
        warn "Terminator: python3 not found. Skipping."
        return 0
    fi

    # If Darky creates the file from scratch there is no snapshot to restore;
    # remember that so uninstall can delete it again.
    if [ ! -f "$cfg" ]; then
        darky_extra_save TERMINATOR_CREATED "yes"
    fi
    mkdir -p "$(dirname "$cfg")" 2>/dev/null || true
    local palette="" c
    for c in "${DARKY_PALETTE[@]}"; do
        palette+="#${c}:"
    done
    palette="${palette%:}"

    DARKY_TERM_CFG="$cfg" DARKY_TERM_BG="$DARKY_BG" DARKY_TERM_FG="$DARKY_FG" \
    DARKY_TERM_CURSOR="$DARKY_CURSOR" DARKY_TERM_PALETTE="$palette" \
    DARKY_TERM_GLASS="$DARKY_GLASS_OPACITY" \
    python3 - <<'PY' 2>/dev/null
import configparser, os, sys

path = os.environ["DARKY_TERM_CFG"]
cp = configparser.RawConfigParser(strict=False, allow_no_value=True)
cp.optionxform = str
if os.path.exists(path):
    with open(path, encoding="utf-8", errors="replace") as fh:
        cp.read_file(fh)

if not cp.has_section("profiles"):
    cp.add_section("profiles")
section = "[default]"
if not cp.has_section(section):
    cp.add_section(section)

values = {
    "background_color": "#" + os.environ["DARKY_TERM_BG"],
    "foreground_color": "#" + os.environ["DARKY_TERM_FG"],
    "cursor_color": "#" + os.environ["DARKY_TERM_CURSOR"],
    "palette": os.environ["DARKY_TERM_PALETTE"],
    "use_theme_colors": "False",
    "bold_is_bright": "True",
    "background_type": "transparent",
    "background_darkness": os.environ["DARKY_TERM_GLASS"],
    "background_blur": "True",
}
for key, value in values.items():
    cp.set(section, key, value)

with open(path, "w", encoding="utf-8") as fh:
    cp.write(fh, space_around_delimiters=True)
PY

    if grep -q '^[[:space:]]*background_color' "$cfg" 2>/dev/null; then
        success "Terminator: ${DARKY_THEME_NAME} written to config (glass transparency enabled)."
        info "Terminator: open a new window to see the colours."
    else
        warn "Terminator: could not update $cfg."
    fi
    return 0
}

# Generic Xresources writer: xterm, urxvt and st all read the same file.
# The block is marker-delimited so uninstall/theme switches can remove exactly
# what Darky wrote without touching the user's other resources.
theme_xterm() {
    local file="$HOME/.Xresources"
    touch "$file" 2>/dev/null || { warn "Xterm: cannot write $file."; return 0; }

    if grep -qF "! Darky theme" "$file" 2>/dev/null; then
        if grep -qF "! Darky theme end" "$file" 2>/dev/null; then
            # New marker-delimited block: remove exactly what Darky wrote.
            awk '
                $0 == "! Darky theme — generated by Darky installer" { drop = 1; next }
                $0 == "! Darky theme end" { drop = 0; next }
                !drop { print }
            ' "$file" > "$file.darky-tmp" 2>/dev/null \
                && mv "$file.darky-tmp" "$file" \
                || rm -f "$file.darky-tmp" 2>/dev/null || true
        else
            # Legacy block (no end marker). Every old block ended with the
            # URxvt font line, so stop dropping there — otherwise a user's own
            # URxvt line right below the block was deleted too.
            awk '
                $0 == "! Darky theme — generated by Darky installer" { drop = 1; next }
                drop && /^URxvt[*]font:[[:space:]]*xft:JetBrains Mono/ { drop = 0; next }
                drop && /^(XTerm|URxvt|St)[*.]/ { next }
                drop { drop = 0 }
                { print }
            ' "$file" > "$file.darky-tmp" 2>/dev/null \
                && mv "$file.darky-tmp" "$file" \
                || rm -f "$file.darky-tmp" 2>/dev/null || true
        fi
    fi

    ensure_trailing_newline "$file"
    {
        echo "! Darky theme — generated by Darky installer"
        local prefix i bg
        for prefix in "XTerm" "URxvt" "St"; do
            # urxvt understands `[percent]colour` and needs a 32-bit visual;
            # xterm/st get transparency from the compositor instead.
            bg="#${DARKY_BG}"
            [ "$prefix" = "URxvt" ] && bg="[${DARKY_GLASS_OPACITY_PERCENT}]#${DARKY_BG}"
            echo "${prefix}*background: ${bg}"
            echo "${prefix}*foreground: #${DARKY_FG}"
            echo "${prefix}*cursorColor: #${DARKY_CURSOR}"
            for i in "${!DARKY_PALETTE[@]}"; do
                echo "${prefix}*color${i}: #${DARKY_PALETTE[$i]}"
            done
        done
        echo "XTerm*faceName: ${DARKY_FONT_FAMILY}"
        echo "XTerm*faceSize: 11"
        echo "URxvt*font: xft:${DARKY_FONT_FAMILY}:size=11"
        echo "URxvt*depth: 32"
        echo "! Darky theme end"
    } >> "$file"
    command -v xrdb &>/dev/null && xrdb -merge "$file" 2>/dev/null || true
    success "Xterm/urxvt/st: ${DARKY_THEME_NAME} colours written to ~/.Xresources."
}

# Fish needs its own init line (not eval "$(...)"), so keep it in one place:
# setup_fish() runs before Starship is installed, install_starship() runs after,
# and both must be able to wire the prompt up idempotently.
add_fish_starship_init() {
    command -v fish &>/dev/null || return 0
    local cfg="$HOME/.config/fish/config.fish"

    # Nothing to initialise until the binary exists. Callers re-run this later.
    command -v starship &>/dev/null || return 0

    mkdir -p "$(dirname "$cfg")"
    if grep -qF "starship init fish" "$cfg" 2>/dev/null; then
        return 0
    fi

    ensure_trailing_newline "$cfg"
    if echo 'starship init fish | source  # Darky' >> "$cfg" 2>/dev/null; then
        success "Fish: starship init added to config.fish."
    else
        warn "Could not write to $cfg."
    fi
}

# Fish shell: prompt/theme integration
setup_fish() {
    command -v fish &>/dev/null || return 0
    local dir="$HOME/.config/fish"
    mkdir -p "$dir"

    # Fish prints "Welcome to fish..." whenever fish_greeting is unset. Define
    # it empty at the end of config.fish so user lines cannot bring it back;
    # the tag lets uninstall remove only this line.
    if ! grep -qF 'fish_greeting ""  # Darky' "$dir/config.fish" 2>/dev/null; then
        ensure_trailing_newline "$dir/config.fish"
        if echo 'set -g fish_greeting ""  # Darky' >> "$dir/config.fish" 2>/dev/null; then
            success "Fish: startup greeting disabled."
        else
            warn "Could not write to $dir/config.fish."
        fi
    fi

    # Fish needs starship init in config.fish (not .bashrc/.zshrc)
    add_fish_starship_init

    # Fish needs fastfetch startup in config.fish too
    if command -v fastfetch &>/dev/null \
       && [ -f "$HOME/.config/fastfetch/config-startup.jsonc" ]; then
        if ! grep -qF "config-startup.jsonc" "$dir/config.fish" 2>/dev/null; then
            ensure_trailing_newline "$dir/config.fish"
            echo 'fastfetch --config ~/.config/fastfetch/config-startup.jsonc  # Darky' \
                >> "$dir/config.fish"
            success "Fish: fastfetch startup added to config.fish."
        fi
    fi
}

install_terminal_theme() {
    echo ""
    echo -e "${BOLD}━━━ Step 3: Terminal Theme ━━━${RESET}"

    detect_terminals
    if [ ${#TERMINALS[@]} -eq 0 ]; then
        warn "No supported terminal found (konsole/kitty/alacritty/wezterm/foot/ghostty/blackbox/tilix/gnome-terminal/xfce4-terminal/terminator/xterm)."
        warn "Skipping terminal theme."
        return
    fi

    info "Terminals found: ${TERMINALS[*]}"
    if [ "$DARKY_THEME_CHOSEN" -eq 1 ]; then
        # --theme / DARKY_THEME already is the answer to "apply it?".
        info "Applying ${DARKY_THEME_NAME} (theme was chosen explicitly)."
    elif ! ask "  Apply the ${DARKY_THEME_NAME} theme to all of them?"; then
        warn "Skipped terminal theme."
        return
    fi

    # Snapshot the current terminal setup BEFORE touching anything, so
    # uninstall.sh can put the user's previous terminal back.
    if declare -F darky_save_terminal_state >/dev/null; then
        run_step "terminal state backup" darky_save_terminal_state "${TERMINALS[@]}"
    else
        warn "darky-state.sh not found — previous terminal will not be restored on uninstall."
    fi

    # One writer can cover several binaries (theme_xterm writes XTerm*,
    # URxvt* and St* in a single ~/.Xresources block). Resolve aliases and
    # run every writer exactly once.
    run_terminal_writers

    # Konsole only shows the colour scheme when the Darky profile is the one it
    # opens with, so wiring the default profile is part of the same step.
    if [[ " ${TERMINALS[*]} " == *" konsole "* ]]; then
        run_step "konsole profile" apply_konsole_profile
    fi

    # Only wire up fish when the user actually chose it — otherwise we would
    # silently create ~/.config/fish/config.fish for bash/zsh users.
    if [[ "$CHOSEN_SHELL" == "fish" ]]; then
        run_step "fish setup" setup_fish
    fi
    # Remember the active theme so `darky-theme theme light|dark|auto` knows which
    # base colour to keep.
    darky_write_current_theme "$DARKY_THEME" || warn "Could not record the active theme."
    DARKY_TERMINAL_THEMED=1
    success "Terminal theming done (${DARKY_THEME_NAME})."
}

# ─── Step 4: Fastfetch ────────────────────────
install_fastfetch() {
    echo ""
    echo -e "${BOLD}━━━ Step 4: Fastfetch ━━━${RESET}"

    if ! command -v fastfetch &>/dev/null; then
        if [[ "$PKG_MANAGER" == "apt" ]]; then
            if [[ "$(uname -m)" != "x86_64" ]]; then
                warn "This installer only supports x86_64. Skipping fastfetch."
            elif ask "  Install fastfetch?"; then
                info "Installing fastfetch via direct download..."
                if curl -fsSL --connect-timeout 20 \
                        "https://github.com/fastfetch-cli/fastfetch/releases/latest/download/fastfetch-linux-amd64.deb" \
                        -o /tmp/fastfetch.deb \
                   && sudo apt install -y /tmp/fastfetch.deb; then
                    success "fastfetch installed."
                else
                    warn "fastfetch could not be installed (download or apt failed). Continuing."
                fi
                rm -f /tmp/fastfetch.deb
            else
                warn "Skipped fastfetch."
            fi
        elif [[ "$PKG_MANAGER" == "pacman" ]]; then
            if ask "  Install fastfetch (pacman)?"; then
                if ! install_pkg_silent "fastfetch"; then
                    warn "fastfetch not available in repos."
                    warn "On Arch you can build it from the AUR: yay -S fastfetch"
                fi
            else
                warn "Skipped fastfetch."
            fi
        elif [[ "$PKG_MANAGER" == "nix" ]]; then
            # Config files are still copied below, so the look is ready as soon
            # as the package is added to configuration.nix and rebuilt.
            nixos_want_pkg fastfetch
            warn "fastfetch is not installed; add pkgs.fastfetch to configuration.nix."
        else
            install_pkg "fastfetch" "fastfetch" || true
        fi
    else
        success "fastfetch is already installed."
    fi

    if ask "  Copy fastfetch configs to ~/.config/fastfetch/?"; then
        mkdir -p ~/.config/fastfetch

        local f
        # Snapshot each file we are about to overwrite once (ml4w users get
        # their config.jsonc back on uninstall). First snapshot wins.
        for f in config.jsonc config-startup.jsonc bat.txt; do
            if [ -f "$HOME/.config/fastfetch/$f" ]; then
                backup_once "$HOME/.config/fastfetch/$f"
            fi
        done

        for f in config.jsonc config-startup.jsonc bat.txt; do
            if [ -f "$TMP_DIR/$f" ]; then
                cp "$TMP_DIR/$f" ~/.config/fastfetch/ 2>/dev/null \
                    || warn "Could not copy ${f}."
            else
                warn "Source file ${f} not found in the repo — skipped."
            fi
        done
        success "fastfetch configs copied (${DARKY_THEME_NAME})."

        # Rebuild the module-key colour ramp from the chosen theme accent
        # (pale at the top, pure accent on Disk).
        run_step "fastfetch theme" apply_fastfetch_theme

        # Some dotfile setups (ml4w/Hyprland) run bare `fastfetch` on shell start,
        # which reads config.jsonc — not config-startup.jsonc. Point it at our
        # logo. This runs AFTER the theme step on purpose: that step restores
        # the config template, so the logo must be enforced last.
        run_step "fastfetch logo" apply_fastfetch_logo

        STARTUP_LINE="fastfetch --config $HOME/.config/fastfetch/config-startup.jsonc  # Darky"

        # Fish gets its startup line from setup_fish() in a fish-compatible file.
        # Never add a line that would fail on every new shell: the binary and
        # the config file must both exist.
        if [[ "$CHOSEN_SHELL" == "fish" ]]; then
            run_step "fish setup" setup_fish
        elif ! command -v fastfetch &>/dev/null; then
            warn "fastfetch is not on PATH yet — startup line not added."
        elif [ ! -f "$HOME/.config/fastfetch/config-startup.jsonc" ]; then
            warn "config-startup.jsonc is missing — startup line not added."
        elif grep -qF "config-startup.jsonc" "$SHELL_RC" 2>/dev/null; then
            success "Fastfetch startup already present in $SHELL_RC."
        else
            ensure_trailing_newline "$SHELL_RC"
            echo "$STARTUP_LINE" >> "$SHELL_RC" 2>/dev/null \
                && success "Fastfetch startup added to $SHELL_RC." \
                || warn "Could not write to $SHELL_RC."
        fi
    else
        warn "Skipped fastfetch config."
    fi
}

# ─── Fastfetch logo: make bare `fastfetch` use our bat logo ───
# Dotfile setups like ml4w/Hyprland run `fastfetch` with no --config, so the
# logo comes from config.jsonc. Rewrite its "source" to point at bat.txt.
apply_fastfetch_logo() {
    local cfg="$HOME/.config/fastfetch/config.jsonc"
    # Written as a literal ~ on purpose: fastfetch expands it itself, so the
    # config keeps working if $HOME ever changes. shellcheck SC2088 is expected.
    # shellcheck disable=SC2088  # literal ~ is intentional: fastfetch expands it
    local logo='~/.config/fastfetch/bat.txt'

    [ -f "$cfg" ] || return 0

    if grep -qF "bat.txt" "$cfg"; then
        success "Fastfetch logo already points to bat.txt."
        return 0
    fi

    local tmp="$cfg.darky-tmp"
    if grep -qE '"source"[[:space:]]*:' "$cfg"; then
        # Replace the source key *inside the logo object only*: a user config
        # can have other "source" keys (modules, imports) that must stay put.
        awk -v logo="$logo" '
            {
                line = $0
                if (!inlogo && line ~ /"logo"[[:space:]]*:/) { inlogo = 1; depth = 0 }
                if (inlogo && !donesrc && line ~ /"source"[[:space:]]*:/) {
                    sub(/"source"[[:space:]]*:[[:space:]]*"[^"]*"/, "\"source\": \"" logo "\"", line)
                    donesrc = 1
                }
                print line
                if (inlogo) {
                    t = line; opens  = gsub(/\{/, "{", t)
                    t = line; closes = gsub(/\}/, "}", t)
                    depth += opens - closes
                    if (depth <= 0) { inlogo = 0; depth = 0 }
                }
            }
        ' "$cfg" > "$tmp" 2>/dev/null && mv "$tmp" "$cfg" \
            && success "Fastfetch logo replaced with bat.txt in config.jsonc." \
            && return 0
        rm -f "$tmp" 2>/dev/null || true
        warn "Could not rewrite the fastfetch logo source."
        return 0
    fi

    # No source key at all — inject one into the logo block. JSON has no
    # duplicate keys, so the existing "type" (usually "auto") is switched
    # to "file" instead of adding a second "type" entry. Type edits are
    # scoped to the logo object: a module's "type" must never be touched.
    local start first_line end
    start="$(grep -nE '"logo"[[:space:]]*:' "$cfg" 2>/dev/null | head -n1 | cut -d: -f1)"
    if [ -z "$start" ]; then
        warn "Could not find a logo block in config.jsonc. Skipping logo override."
        return 0
    fi

    first_line="$(sed -n "${start}p" "$cfg" 2>/dev/null)"
    if [[ "$first_line" == *"}"* ]]; then
        # Single-line logo object.
        if [[ "$first_line" =~ \{[[:space:]]*\}[[:space:]]*,?[[:space:]]*$ ]]; then
            sed -i "${start}s|{[[:space:]]*}|{ \"source\": \"${logo}\", \"type\": \"file\" }|" "$cfg" 2>/dev/null || true
        else
            sed -i "${start}s|\"logo\"[[:space:]]*:[[:space:]]*{|& \"source\": \"${logo}\",|" "$cfg" 2>/dev/null || true
            sed -i "${start}s|\"type\"[[:space:]]*:[[:space:]]*\"[^\"]*\"|\"type\": \"file\"|" "$cfg" 2>/dev/null || true
        fi
    else
        end="$(awk -v s="$start" '
            NR >= s {
                t = $0; o = gsub(/\{/, "{", t)
                t = $0; c = gsub(/\}/, "}", t)
                d += o - c
                if (d <= 0) { print NR; exit }
            }
        ' "$cfg" 2>/dev/null)"
        [ -n "$end" ] || end="$start"

        if sed -n "${start},${end}p" "$cfg" 2>/dev/null | grep -qE '"type"[[:space:]]*:'; then
            sed -i "${start}s|\"logo\"[[:space:]]*:[[:space:]]*{|& \"source\": \"${logo}\",|" "$cfg" 2>/dev/null || true
            sed -i "${start},${end}s|\"type\"[[:space:]]*:[[:space:]]*\"[^\"]*\"|\"type\": \"file\"|" "$cfg" 2>/dev/null || true
        else
            sed -i "${start}s|\"logo\"[[:space:]]*:[[:space:]]*{|& \"source\": \"${logo}\", \"type\": \"file\",|" "$cfg" 2>/dev/null || true
        fi
    fi

    if grep -qF "bat.txt" "$cfg" 2>/dev/null; then
        success "Fastfetch logo source injected into config.jsonc."
    else
        warn "Could not inject the logo source into config.jsonc."
    fi
}

# ─── Fastfetch theme: match the config colours to the chosen palette ───
# The repo's configs are pre-coloured for Blue, so Blue needs no rewrite. For
# every other theme the colour tokens are swapped in place: the 10-step key
# ramp (256-colour codes 75..65), the bright cyan/blue escapes of the title
# line, the separator colour and the logo colour in config-startup.jsonc.
# Running this again on a fresh copy is safe — the tokens are rewritten from
# scratch each install, so switching theme never stacks up.
apply_fastfetch_theme() {
    local cfg="$HOME/.config/fastfetch/config.jsonc"
    local startup="$HOME/.config/fastfetch/config-startup.jsonc"

    if [ ! -f "$cfg" ]; then
        warn "Fastfetch: config.jsonc not found — skipping theme."
        return 0
    fi

    # Always start from the shipped template. It carries a neutral 15-step
    # grey ramp (codes 255..241) that is replaced by the theme ramp below, so
    # this function is idempotent and switching themes never leaves a mix of
    # old and new colours behind.
    if [ -f "$TMP_DIR/config.jsonc" ]; then
        cp "$TMP_DIR/config.jsonc" "$cfg" 2>/dev/null \
            || warn "Fastfetch: could not restore the config template."
    fi

    # Module keys fade from a pale tint of the accent (Host) down to the
    # accent itself (Disk): 15 modules, 15 steps.
    local -a args=()
    local i code
    for i in "${!DARKY_FF_RAMP[@]}"; do
        code=$((255 - i))
        args+=(-e "s/38;5;${code}m/38;2;${DARKY_FF_RAMP[$i]}m/g")
    done

    # Title line: bright cyan is the user name, bright blue the host name.
    args+=(-e "s/\[96m/[38;2;${DARKY_FF_USER}m/g")
    args+=(-e "s/\[94m/[38;2;${DARKY_ACCENT_R};${DARKY_ACCENT_G};${DARKY_ACCENT_B}m/g")
    # The "@" separator and display.color.separator.
    args+=(-e "s/38;5;61m/38;2;${DARKY_FF_DIM}m/g")
    args+=(-e "s/\"separator\":[[:space:]]*\"38;5;61\"/\"separator\": \"38;2;${DARKY_FF_DIM}\"/")
    # display.color.title (any previous value -> this theme's accent).
    args+=(-e "s/\"title\":[[:space:]]*\"[^\"]*\"/\"title\": \"#${DARKY_ACCENT}\"/")

    if sed -i "${args[@]}" "$cfg" 2>/dev/null; then
        success "Fastfetch: colour ramp rebuilt for ${DARKY_THEME_NAME}."
    else
        warn "Fastfetch: could not recolour config.jsonc."
        return 0
    fi

    if [ -f "$startup" ]; then
        # Logo colour of the startup config (the bat is drawn in one colour).
        # The template uses #5B9BD5; on a re-run the previous accent may be
        # there instead, so both are replaced.
        sed -i -E -e "s/#5B9BD5/#${DARKY_ACCENT}/Ig" \
                  -e "s/#[0-9A-Fa-f]{6}/#${DARKY_ACCENT}/g" "$startup" 2>/dev/null
        if grep -qi "#${DARKY_ACCENT}" "$startup" 2>/dev/null; then
            success "Fastfetch: startup logo colour set to ${DARKY_THEME_NAME}."
        else
            warn "Fastfetch: could not recolour config-startup.jsonc."
        fi
    fi
    return 0
}

# ─── Step 5: Starship ─────────────────────────
# Last-resort installer: the official release binary from GitHub. Needed when
# the distro has no starship package and starship.rs is unreachable.
install_starship_from_github() {
    local arch url tmp
    case "$(uname -m)" in
        x86_64|amd64)   arch="x86_64-unknown-linux-musl" ;;
        aarch64|arm64)  arch="aarch64-unknown-linux-musl" ;;
        armv7l|armv7)   arch="armv7-unknown-linux-gnueabihf" ;;
        *)              return 1 ;;
    esac

    command -v curl &>/dev/null || return 1
    url="https://github.com/starship/starship/releases/latest/download/starship-${arch}.tar.gz"
    tmp="$(mktemp -d 2>/dev/null)" || return 1

    if curl -fsSL --connect-timeout 20 "$url" -o "$tmp/starship.tar.gz" 2>/dev/null \
       && tar -xzf "$tmp/starship.tar.gz" -C "$tmp" 2>/dev/null \
       && [ -f "$tmp/starship" ]; then
        mkdir -p "$HOME/.local/bin"
        if install -m755 "$tmp/starship" "$HOME/.local/bin/starship" 2>/dev/null; then
            rm -rf "$tmp"
            return 0
        fi
    fi

    rm -rf "$tmp"
    return 1
}

# Does any installed Nerd Font contain this codepoint? fontconfig can answer
# that without parsing the font, so an icon is only used when it renders.
darky_has_glyph() {
    local cp="$1"
    command -v fc-list &>/dev/null || return 1
    fc-list ":charset=${cp}" family 2>/dev/null | grep -qi 'Nerd Font'
}

# Replace the text language labels with Nerd Font glyphs when the icon font is
# installed. Each icon is checked on its own: a missing glyph keeps the plain
# text label instead of showing a tofu box.
apply_starship_icons() {
    local cfg="$1"
    [ -f "$cfg" ] || return 0
    [ "$DARKY_NERD" -eq 1 ] || return 0

    local py="py " rs="rs " go="go " js="js " br=" "
    # Classic nerd-fonts codepoints (stable across v2/v3): dev-python,
    # dev-rust, seti-go, dev-nodejs_small and pl-branch.
    darky_has_glyph e73c && py=$'\ue73c '
    darky_has_glyph e7a8 && rs=$'\ue7a8 '
    darky_has_glyph e626 && go=$'\ue626 '
    darky_has_glyph e718 && js=$'\ue718 '
    darky_has_glyph e0a0 && br=$'\ue0a0 '

    sed -i \
        -e "s|^symbol = \"py \"|symbol = \"${py}\"|" \
        -e "s|^symbol = \"rs \"|symbol = \"${rs}\"|" \
        -e "s|^symbol = \"go \"|symbol = \"${go}\"|" \
        -e "s|^symbol = \"js \"|symbol = \"${js}\"|" \
        -e "s|^symbol    = \" \"|symbol    = \"${br}\"|" \
        "$cfg" 2>/dev/null || true
    success "Starship: prompt icons applied."
}

# --retheme: switch the palette of a Darky-written starship.toml without
# touching a prompt config the user wrote themselves.
apply_starship_palette() {
    local cfg="$HOME/.config/starship.toml"
    [ -f "$cfg" ] || return 0
    grep -qF "STARSHIP PROMPT — Darky Configuration" "$cfg" 2>/dev/null || return 0
    if grep -q '^palette = ' "$cfg" 2>/dev/null; then
        sed -i "s/^palette = .*/palette = \"darky-${DARKY_THEME}\"/" "$cfg" 2>/dev/null \
            && success "Starship: palette set to darky-${DARKY_THEME}." \
            || warn "Starship: could not update ~/.config/starship.toml."
    fi
    return 0
}

install_starship() {
    echo ""
    echo -e "${BOLD}━━━ Step 5: Starship Prompt ━━━${RESET}"

    # Remember whether the user already had Starship. Uninstall must not remove
    # a package/binary Darky did not install.
    if command -v starship &>/dev/null; then
        mkdir -p "$HOME/.config/darky-backup" 2>/dev/null || true
        [ -f "$HOME/.config/darky-backup/starship-preexisting" ] \
            || : > "$HOME/.config/darky-backup/starship-preexisting" 2>/dev/null || true
    fi

    if ! command -v starship &>/dev/null; then
        if ! ask "  Install Starship prompt?"; then
            warn "Skipped Starship."
            return 0
        fi

        info "Installing Starship..."

        if [[ "$PKG_MANAGER" == "nix" ]]; then
            # starship.toml is still copied below, so only the init line waits
            # for the rebuild.
            nixos_want_pkg starship
            warn "starship is not installed; add pkgs.starship to configuration.nix."
        elif ! install_pkg_silent starship; then
            # Distro repos (notably Fedora/Debian stable) sometimes do not ship
            # starship yet. Fall back to the official install script, then the
            # GitHub release below.
            info "starship not available via ${PKG_MANAGER}. Using official install script..."
            if curl -fsSL --connect-timeout 20 https://starship.rs/install.sh | sh -s -- -y; then
                success "Starship installed via install script."
            else
                warn "The official install script failed."
            fi
        fi
    else
        success "Starship is already installed."
    fi

    if ! command -v starship &>/dev/null && [[ "$PKG_MANAGER" != "nix" ]]; then
        info "Trying the official GitHub release as a last resort..."
        if install_starship_from_github; then
            export PATH="$HOME/.local/bin:$PATH"
            success "Starship installed to ~/.local/bin."
        fi
    fi

    if ! command -v starship &>/dev/null && [[ "$PKG_MANAGER" != "nix" ]]; then
        warn "Starship is still not available on PATH after installation."
        warn "Install it manually (https://starship.rs/guide/), then re-run this installer."
        return 0
    fi

    if ask "  Copy starship.toml to ~/.config/starship.toml?"; then
        if [ -f "$TMP_DIR/starship.toml" ]; then
            mkdir -p "$HOME/.config"
            # Keep the user's previous prompt config; uninstall restores it.
            backup_once "$HOME/.config/starship.toml"
            # The file ships all four palettes; only the active one is selected
            # here, so switching theme later is just a re-run of the installer.
            local st_tmp="$HOME/.config/starship.toml.darky-tmp"
            if sed "s/^palette = .*/palette = \"darky-${DARKY_THEME}\"/" \
                   "$TMP_DIR/starship.toml" > "$st_tmp" 2>/dev/null \
               && mv "$st_tmp" "$HOME/.config/starship.toml"; then
                success "starship.toml copied (${DARKY_THEME_NAME} palette)."
                apply_starship_icons "$HOME/.config/starship.toml"
            else
                rm -f "$st_tmp" 2>/dev/null || true
                warn "Could not copy starship.toml."
            fi
        else
            warn "starship.toml not found in the repo — skipped."
        fi
    else
        warn "Skipped starship.toml."
    fi

    # NixOS without the binary: the config is in place, but an init line would
    # only print "command not found" in every new shell.
    if ! command -v starship &>/dev/null; then
        warn "Starship init was not added: the binary is not on PATH yet."
        info "Add pkgs.starship to configuration.nix, run nixos-rebuild switch, then re-run the installer."
        return 0
    fi

    if [[ "$CHOSEN_SHELL" == "fish" ]]; then
        # Fish syntax differs and lives in config.fish. setup_fish() already ran
        # earlier (during the terminal theme step), i.e. *before* Starship was
        # installed, so it could not add anything — do it now.
        if ! command -v starship &>/dev/null; then
            warn "Starship binary not found — skipping fish init line."
            warn "After installing starship, run: echo 'starship init fish | source' >> ~/.config/fish/config.fish"
            return 0
        fi
        add_fish_starship_init
        return 0
    fi

    if [[ "$CHOSEN_SHELL" == "zsh" ]]; then
        INIT_LINE='eval "$(starship init zsh)"  # Darky'
    else
        INIT_LINE='eval "$(starship init bash)"  # Darky'
    fi

    if grep -qF "starship init" "$SHELL_RC" 2>/dev/null; then
        success "Starship init already present in $SHELL_RC."
    else
        if ask "  Add Starship init to $SHELL_RC?"; then
            # Covers every place the installer may have put the binary. The
            # `# Darky` tag lets uninstall remove only lines we added.
            grep -qF '.local/bin' "$SHELL_RC" 2>/dev/null \
                || echo 'export PATH="$HOME/.local/bin:$PATH"  # Darky' >> "$SHELL_RC"
            grep -qF '/usr/local/bin' "$SHELL_RC" 2>/dev/null \
                || echo 'export PATH="/usr/local/bin:$PATH"  # Darky' >> "$SHELL_RC"
            echo "$INIT_LINE" >> "$SHELL_RC" 2>/dev/null \
                && success "Starship init added to $SHELL_RC." \
                || warn "Could not write to $SHELL_RC."
        fi
    fi
    return 0
}

# ─── Cleanup ──────────────────────────────────
cleanup() {
    if [ "$TMP_DIR" != "/tmp/darky-install" ]; then
        return
    fi
    rm -rf "$TMP_DIR"
}

# ─── Auto-apply: set Darky as default terminal profile ─────

apply_konsole_profile() {
    # Konsole can be installed on any desktop (KDE, GNOME, Hyprland…), and the
    # theme files are copied there regardless — so no desktop gate here, only
    # "is Konsole actually installed".
    if ! command -v konsole &>/dev/null; then
        info "Konsole is not installed. Skipping default-profile setup."
        return 0
    fi

    local profile_name="Darky"
    local konsolerc="$HOME/.config/konsolerc"

    mkdir -p "$(dirname "$konsolerc")" 2>/dev/null || true

    # Preferred: KDE's own tool (creates the group when it is missing).
    detect_kwrite
    if [ -n "$KWRITE" ]; then
        $KWRITE --file "$konsolerc" \
            --group "Desktop Entry" \
            --key "DefaultProfile" "${profile_name}.profile" 2>/dev/null || true
    fi

    # Verify — kwriteconfig can fail silently (read-only file, foreign format),
    # and an unverified "success" is exactly how the theme used to end up
    # written but never selected. Fall back to a plain edit if needed.
    if ! grep -qx "DefaultProfile=${profile_name}.profile" "$konsolerc" 2>/dev/null; then
        if grep -q "^DefaultProfile=" "$konsolerc" 2>/dev/null; then
            sed -i "s/^DefaultProfile=.*/DefaultProfile=${profile_name}.profile/" "$konsolerc" 2>/dev/null || true
        elif grep -q "^\[Desktop Entry\]" "$konsolerc" 2>/dev/null; then
            sed -i "/^\[Desktop Entry\]/a DefaultProfile=${profile_name}.profile" "$konsolerc" 2>/dev/null || true
        else
            printf '\n[Desktop Entry]\nDefaultProfile=%s.profile\n' "$profile_name" 2>/dev/null >> "$konsolerc" || true
        fi
    fi

    if grep -qx "DefaultProfile=${profile_name}.profile" "$konsolerc" 2>/dev/null; then
        success "${DARKY_THEME_NAME} set as default Konsole profile."
        return 0
    fi

    warn "Konsole: could not set Darky as the default profile."
    warn "Open Konsole → Settings → Configure Konsole → Profiles and pick 'Darky'."
    return 1
}

# ─── Shell: make the chosen shell actually active ─────────
# `chsh` only affects the NEXT login, and dotfile setups like ml4w open the
# terminal through ~/.config/ml4w/settings/terminal.sh, which inherits the
# session's shell. This makes the choice effective immediately and persistent.
apply_shell_default() {
    local shell_path
    case "$CHOSEN_SHELL" in
        zsh)  shell_path="$(command -v zsh  2>/dev/null)" ;;
        fish) shell_path="$(command -v fish 2>/dev/null)" ;;
        *)    shell_path="$(command -v bash 2>/dev/null)" ;;
    esac

    if [ -z "$shell_path" ]; then
        warn "Could not locate the ${CHOSEN_SHELL} binary. Skipping shell setup."
        return 0
    fi

    # Detect the previous shell FIRST — before we touch terminal.sh, otherwise
    # the launcher would already report the new shell and migration would be
    # skipped as "nothing to move". install_shell() changed the login shell and
    # the ml4w launcher already, so its pre-change snapshot is the real answer;
    # the live detection is only a fallback for an older saved state.
    local prev_shell="$PREV_SHELL_NAME"
    [ -n "$prev_shell" ] || prev_shell="$(current_shell_name)"

    # 1) Register in /etc/shells and set as login shell
    #    (on NixOS this prints the configuration.nix equivalent instead).
    # install_shell() already changed it; only retry when the live passwd entry
    # still disagrees, otherwise the user would get a second sudo/chsh prompt.
    local live_login
    live_login="$(getent passwd "$USER" 2>/dev/null | cut -d: -f7)"
    if [ -z "$live_login" ] \
       || [ "$(basename "$live_login")" != "$CHOSEN_SHELL" ]; then
        set_login_shell "$CHOSEN_SHELL"
    fi

    # 2) ml4w / Hyprland: make the terminal launcher use the chosen shell
    local ml4w_term="$HOME/.config/ml4w/settings/terminal.sh"
    if [ -f "$ml4w_term" ]; then
        # Strip any shell we (or a previous run) appended, so re-running the
        # installer can switch shells again instead of bailing out.
        local base
        base="$(head -n1 "$ml4w_term" \
            | sed -E 's/[[:space:]]+-e[[:space:]]+(bash|zsh|fish|sh).*$//' \
            | tr -d '[:space:]')"

        # Only touch it if what remains is a bare terminal name (no flags/args)
        if [[ "$base" =~ ^[a-zA-Z0-9._-]+$ ]]; then
            [ -f "$ml4w_term.darky-backup" ] \
                || cp "$ml4w_term" "$ml4w_term.darky-backup" 2>/dev/null || true
            # Bare shell name so it resolves via PATH (survives reinstalls)
            if echo "$base -e $CHOSEN_SHELL" > "$ml4w_term" 2>/dev/null; then
                chmod +x "$ml4w_term" 2>/dev/null || true
                success "ml4w terminal launcher now starts ${CHOSEN_SHELL}."
            else
                warn "Could not update $ml4w_term."
            fi
        else
            info "ml4w terminal.sh has custom flags — left unchanged."
            info "To use ${CHOSEN_SHELL}, set: $base -e $CHOSEN_SHELL"
        fi
    fi

    # 3) ml4w bash loader: bridge it to the chosen shell's rc file.
    #    Only needed when the shell actually changed — on a same-shell run the
    #    login shell is already correct, so a bridge would be pointless.
    local bridge="$HOME/.config/bashrc/99-darky-shell"
    if [ -d "$HOME/.config/bashrc" ] && [[ "$CHOSEN_SHELL" != "bash" ]] \
       && [ "$prev_shell" != "$CHOSEN_SHELL" ]; then
        {
            echo "# Darky — start ${CHOSEN_SHELL} instead of bash (generated)"
            echo "if [ -z \"\$DARKY_SHELL_BRIDGE\" ] && [ -t 1 ]; then"
            echo "    export DARKY_SHELL_BRIDGE=1"
            echo "    exec $CHOSEN_SHELL"
            echo "fi"
        } > "$bridge" 2>/dev/null && success "ml4w bash loader will hand over to ${CHOSEN_SHELL}." \
            || warn "Could not write $bridge."
    elif [ -f "$bridge" ]; then
        # Switching back to bash (or already on the chosen shell): drop the old
        # bridge, otherwise it would keep exec'ing the previous shell.
        rm -f "$bridge" 2>/dev/null || true
        success "Removed the old shell bridge."
    fi

    # 4) Make the new shell read the same starship/fastfetch setup
    if [[ "$CHOSEN_SHELL" == "zsh" ]]; then
        local zshrc="$HOME/.zshrc"
        [ -f "$zshrc" ] || touch "$zshrc" 2>/dev/null || true
        if ! grep -qF "starship init zsh" "$zshrc" 2>/dev/null \
           && command -v starship &>/dev/null; then
            grep -qF '.local/bin' "$zshrc" 2>/dev/null \
                || echo 'export PATH="$HOME/.local/bin:$PATH"  # Darky' >> "$zshrc"
            echo 'eval "$(starship init zsh)"  # Darky' >> "$zshrc" 2>/dev/null \
                && success "Starship init added to ~/.zshrc." \
                || warn "Could not write to $zshrc."
        fi
        if ! grep -qF "config-startup.jsonc" "$zshrc" 2>/dev/null \
           && command -v fastfetch &>/dev/null \
           && [ -f "$HOME/.config/fastfetch/config-startup.jsonc" ]; then
            ensure_trailing_newline "$zshrc"
            echo "fastfetch --config \$HOME/.config/fastfetch/config-startup.jsonc  # Darky" >> "$zshrc" 2>/dev/null \
                && success "Fastfetch startup added to ~/.zshrc." \
                || warn "Could not write to $zshrc."
        fi
    elif [[ "$CHOSEN_SHELL" == "fish" ]]; then
        run_step "fish setup" setup_fish
    fi

    # 5) Carry the user's personal settings across shells.
    #    Only when the shell actually changed — same shell means nothing to move.
    if [ -z "$prev_shell" ]; then
        info "Could not detect your current shell. Skipping config migration."
    elif [ "$prev_shell" == "$CHOSEN_SHELL" ]; then
        success "You are already on ${CHOSEN_SHELL} — nothing to migrate."
    else
        echo ""
        echo -e "${BOLD}━━━ Shell config migration ━━━${RESET}"
        info "Switching from $(shell_display_name "$prev_shell") to $(shell_display_name "$CHOSEN_SHELL")."
        run_step "shell migration" migrate_shell_config "$prev_shell" "$CHOSEN_SHELL"
    fi

    # A leftover optional-tool init line (zoxide removed months ago, copied
    # between shells, ...) makes Fedora's PackageKit command-not-found hook
    # ask to install the package in every new terminal. Guard it in the active
    # POSIX rc; the check is transparent when the tool is still installed.
    if [[ "$CHOSEN_SHELL" == "zsh" || "$CHOSEN_SHELL" == "bash" ]]; then
        guard_stale_zoxide_init "$SHELL_RC"
    fi
    return 0
}

# ─── Shell config migration ───────────────────
# Carries the user's personal setup (aliases, env vars, ssh/gpg agent,
# functions, PATH tweaks) from the current shell over to the chosen one,
# so switching shells does not feel like losing everything.
shell_rc_path() {
    case "$1" in
        zsh)  echo "$HOME/.zshrc" ;;
        bash) echo "$HOME/.bashrc" ;;
        fish) echo "$HOME/.config/fish/config.fish" ;;
        *)    echo "" ;;
    esac
}

shell_display_name() {
    case "$1" in
        zsh)  echo "Zsh" ;;
        bash) echo "Bash" ;;
        fish) echo "Fish" ;;
        *)    echo "$1" ;;
    esac
}

# Detect the shell the user is actually running right now
current_shell_name() {
    local p
    p="$(getent passwd "$USER" 2>/dev/null | cut -d: -f7)"
    [ -z "$p" ] && p="$SHELL"

    # On Hyprland/ml4w the terminal launcher overrides the login shell, so it
    # is the real source of truth for what the user actually sees.
    local ml4w_term="$HOME/.config/ml4w/settings/terminal.sh"
    if [ -f "$ml4w_term" ]; then
        local launcher
        launcher="$(head -n1 "$ml4w_term" 2>/dev/null)"
        if [[ "$launcher" =~ -e[[:space:]]+(bash|zsh|fish|sh) ]]; then
            p="${BASH_REMATCH[1]}"
        fi
    fi

    case "$p" in
        *zsh)  echo "zsh" ;;
        *fish) echo "fish" ;;
        *bash) echo "bash" ;;
        *)     echo "" ;;
    esac
}

# Lines that are Darky-generated or shell-init boilerplate: never migrate these
is_shell_boilerplate() {
    local line="$1"
    case "$line" in
        *"starship init"*)            return 0 ;;
        *"config-startup.jsonc"*)     return 0 ;;
        *"DARKY_SHELL_BRIDGE"*)       return 0 ;;
        *"Darky —"*)                  return 0 ;;
        *"Darky -"*)                  return 0 ;;
        *"Darky]"*)                   return 0 ;;
        *"# Darky"*)                  return 0 ;;
        *"fastfetch"*)                return 0 ;;
        "")                           return 0 ;;
    esac
    return 1
}

# Plain comments carry context for the user — keep them, just skip Darky's own
is_plain_comment() {
    case "$1" in
        \#*) return 0 ;;
        *)   return 1 ;;
    esac
}

# Multi-line shell definitions (functions and arrays) have to be moved as one
# unit. Copying them line by line corrupts them: the closing `}` / `)` is
# already present elsewhere in the destination rc, so a per-line "already
# there?" check would drop it and leave an unterminated block behind.
is_block_start() {
    local line="$1"
    # `function foo ...`, `function foo() {`
    [[ "$line" =~ ^[[:space:]]*function[[:space:]]+[A-Za-z_][A-Za-z0-9_]* ]] && return 0
    # `foo() {`
    [[ "$line" =~ ^[[:space:]]*[A-Za-z_][A-Za-z0-9_]*[[:space:]]*\(\)[[:space:]]*\{[[:space:]]*$ ]] && return 0
    # `foo=(` opening a multi-line array
    [[ "$line" =~ ^[[:space:]]*[A-Za-z_][A-Za-z0-9_]*\+?=\([[:space:]]*$ ]] && return 0
    return 1
}

is_block_end() {
    local line="$1"
    [[ "$line" =~ ^[[:space:]]*\}[[:space:]]*(#.*)?$ ]] && return 0
    [[ "$line" =~ ^[[:space:]]*end[[:space:]]*(#.*)?$ ]] && return 0
    [[ "$line" =~ ^[[:space:]]*\)[[:space:]]*(#.*)?$ ]] && return 0
    return 1
}

block_name_from_line() {
    local line="$1"
    if [[ "$line" =~ ^[[:space:]]*function[[:space:]]+([A-Za-z_][A-Za-z0-9_]*) ]]; then
        printf '%s' "${BASH_REMATCH[1]}"
        return 0
    fi
    if [[ "$line" =~ ^[[:space:]]*([A-Za-z_][A-Za-z0-9_]*)[[:space:]]*(\(\)|\+?=\() ]]; then
        printf '%s' "${BASH_REMATCH[1]}"
        return 0
    fi
    return 1
}

# Is a definition with this name already in the destination rc?
block_defined_in() {
    local rc="$1" name="$2"
    grep -qE "^[[:space:]]*(function[[:space:]]+)?${name}[[:space:]]*(\(\)|\+?=\()" "$rc" 2>/dev/null \
        || grep -qE "^[[:space:]]*function[[:space:]]+${name}([[:space:]]|$)" "$rc" 2>/dev/null
}

# bash -> fish: rewrite the syntax that actually differs
bash_line_to_fish() {
    local line="$1"
    case "$line" in
        export\ *=*)
            local kv="${line#export }"
            local key="${kv%%=*}"
            local val="${kv#*=}"
            # $VAR -> $VAR is fine in fish too; $(cmd) -> (cmd)
            val="$(printf '%s' "$val" | sed 's/\$(\([^)]*\))/(\1)/g')"
            printf 'set -gx %s %s' "$key" "$val"
            ;;
        alias\ *=*)
            local kv="${line#alias }"
            printf 'alias %s %s' "${kv%%=*}" "${kv#*=}"
            ;;
        *)
            return 1
            ;;
    esac
    return 0
}

# fish -> bash/zsh: rewrite the syntax that actually differs
fish_line_to_posix() {
    local line="$1"
    case "$line" in
        set\ -gx\ *)
            local kv="${line#set -gx }"
            local key="${kv%% *}"
            local val="${kv#* }"
            val="$(printf '%s' "$val" | sed 's/(\([^)]*\))/\$(\1)/g')"
            # A bare value with spaces is one string in fish (a list is joined
            # for bash); quote it so the exported value keeps its spaces.
            case "$val" in
                \"*\"|\'*\') ;;
                *[[:space:]]*) val="\"$val\"" ;;
            esac
            printf 'export %s=%s' "$key" "$val"
            ;;
        alias\ *)
            # fish: `alias ll 'ls -l'` or `alias ll='ls -l'`
            # POSIX: `alias ll='ls -l'`
            local rest="${line#alias }"
            local name="${rest%%[ =]*}"
            local val="${rest#"$name"}"
            val="${val#=}"
            val="${val# }"
            case "$val" in
                \'*\') val="${val#\'}"; val="${val%\'}" ;;
                \"*\") val="${val#\"}"; val="${val%\"}" ;;
            esac
            if [[ "$val" == *"'"* && "$val" != *'"'* ]]; then
                printf 'alias %s="%s"' "$name" "$val"
            else
                printf "alias %s='%s'" "$name" "${val//\'/\'\\\'\'}"
            fi
            ;;
        *)
            return 1
            ;;
    esac
    return 0
}

# Copy personal config lines from one shell rc to another.
# bash/zsh share POSIX-ish syntax so they transfer directly.
# fish has different syntax, so it is converted line by line where possible.
migrate_shell_config() {
    local from="$1" to="$2"

    # Same shell means there is nothing to move — never ask, never touch files.
    if [ "$from" == "$to" ]; then
        success "Already using $(shell_display_name "$to") — nothing to migrate."
        return 0
    fi

    local from_rc to_rc
    from_rc="$(shell_rc_path "$from")"
    to_rc="$(shell_rc_path "$to")"

    if [ -z "$from_rc" ] || [ -z "$to_rc" ]; then
        warn "Unsupported shell pair: ${from} -> ${to}. Skipping migration."
        return 0
    fi

    # Safety net: never read and write the same file
    if [ "$from_rc" == "$to_rc" ]; then
        warn "Source and destination are the same file. Skipping migration."
        return 0
    fi

    if [ ! -f "$from_rc" ]; then
        info "No ${from} config found at $from_rc. Nothing to migrate."
        return 0
    fi

    # Count what is actually worth moving
    local candidates=0
    while IFS= read -r line; do
        is_shell_boilerplate "$line" && continue
        candidates=$((candidates + 1))
    done < "$from_rc"

    if [ "$candidates" -eq 0 ]; then
        info "Nothing personal found in $from_rc. Nothing to migrate."
        return 0
    fi

    echo ""
    info "Found ${candidates} personal line(s) in $from_rc"
    info "(aliases, environment variables, PATH changes, functions...)"
    echo ""

    if ! ask "  Copy your ${from} settings into ${to}?"; then
        warn "Skipped. Your ${from} config was left untouched."
        return 0
    fi

    mkdir -p "$(dirname "$to_rc")"
    [ -f "$to_rc" ] || touch "$to_rc"

    # Back up the destination before touching it. First snapshot wins: the
    # one taken in install_shell() predates the starship/fastfetch lines, so
    # restoring it on uninstall cannot resurrect Darky's own init lines.
    backup_once "$to_rc"

    local moved=0 skipped=0
    local marker="# ── Migrated from ${from} by Darky ──"

    if ! grep -qF "$marker" "$to_rc" 2>/dev/null; then
        echo "" >> "$to_rc"
        echo "$marker" >> "$to_rc"
    fi

    local in_block=0 block="" block_name=""
    while IFS= read -r line; do
        # Inside a multi-line definition: collect everything verbatim.
        if [ "$in_block" -eq 1 ]; then
            block+="$line"$'\n'
            if is_block_end "$line"; then
                in_block=0
                if [ -n "$block_name" ] && block_defined_in "$to_rc" "$block_name"; then
                    skipped=$((skipped + 1))
                elif [[ "$to" == "fish" || "$from" == "fish" ]]; then
                    # Function bodies and arrays are shell-specific; keep the
                    # block as a visible hint instead of mangling it line by
                    # line (which could produce broken syntax).
                    printf '# [Darky] needs manual port (%s):\n' "${block_name:-block}" >> "$to_rc"
                    printf '%s' "$block" | sed 's/^/#   /' >> "$to_rc"
                    moved=$((moved + 1))
                else
                    # bash <-> zsh: verbatim is safe.
                    printf '%s' "$block" >> "$to_rc"
                    moved=$((moved + 1))
                fi
                block=""
                block_name=""
            fi
            continue
        fi

        is_shell_boilerplate "$line" && continue

        # Comments are harmless in every shell — carry them over as-is
        if is_plain_comment "$line"; then
            echo "$line" >> "$to_rc"
            moved=$((moved + 1))
            continue
        fi

        # Start of a function or multi-line array: handle the whole block.
        if is_block_start "$line"; then
            in_block=1
            block="$line"$'\n'
            block_name="$(block_name_from_line "$line" 2>/dev/null || true)"
            continue
        fi

        # Already present in the destination? Do not duplicate it.
        if grep -qF -- "$line" "$to_rc" 2>/dev/null; then
            skipped=$((skipped + 1))
            continue
        fi

        if [[ "$to" == "fish" ]]; then
            if converted="$(bash_line_to_fish "$line")"; then
                echo "$converted" >> "$to_rc"
                moved=$((moved + 1))
            else
                # Not safely translatable — keep it as a hint instead of losing it
                echo "# [Darky] needs manual port: $line" >> "$to_rc"
                skipped=$((skipped + 1))
            fi
        elif [[ "$from" == "fish" ]]; then
            if converted="$(fish_line_to_posix "$line")"; then
                echo "$converted" >> "$to_rc"
                moved=$((moved + 1))
            else
                echo "# [Darky] needs manual port: $line" >> "$to_rc"
                skipped=$((skipped + 1))
            fi
        else
            # bash <-> zsh: syntax is compatible enough to copy verbatim
            echo "$line" >> "$to_rc"
            moved=$((moved + 1))
        fi
    done < "$from_rc"

    # A block without a closing line (malformed source rc): keep it rather than
    # silently dropping the tail of the file.
    if [ -n "$block" ]; then
        printf '%s' "$block" | sed 's/^/#   /' >> "$to_rc"
        warn "Unterminated block in $from_rc — copied as a comment."
    fi

    success "Migrated ${moved} line(s) into $to_rc (${skipped} skipped)."
    info "Backup of the previous file: ${to_rc}.darky-backup"

    # ssh/gpg agent: the usual reason fingerprints "disappear"
    ensure_ssh_gpg_agent "$from" "$to" "$to_rc"
}

# Wrap an unguarded `eval "$(zoxide init zsh)"` (or bash/source variant) in a
# `command -v zoxide` check. When zoxide is still installed behaviour is
# unchanged; when it was removed, the line is skipped instead of making the
# shell's command-not-found handler prompt to install it on every startup.
# The `# Darky guard` tag lets uninstall.sh put the original line back.
guard_stale_zoxide_init() {
    local rc="$1"
    [ -f "$rc" ] || return 0

    local tmp line out indent rest guarded=0
    local re='^[[:space:]]*(eval[[:space:]]+"\$\(zoxide[[:space:]]+init[^)]*\)"|source[[:space:]]+<\(zoxide[[:space:]]+init[^)]*\))[[:space:]]*(#.*)?$'
    tmp="$(mktemp 2>/dev/null)" || return 0
    while IFS= read -r line || [ -n "$line" ]; do
        out="$line"
        if [[ "$line" =~ $re ]] \
           && [[ "$line" != *"command -v zoxide"* ]] \
           && [[ "$line" != *"# Darky guard"* ]]; then
            indent="${line%%[![:space:]]*}"
            rest="${line#"$indent"}"
            out="${indent}command -v zoxide >/dev/null 2>&1 && ${rest}  # Darky guard"
            guarded=$((guarded + 1))
        fi
        printf '%s\n' "$out" >> "$tmp"
    done < "$rc"

    if [ "$guarded" -gt 0 ]; then
        if cat "$tmp" > "$rc" 2>/dev/null; then
            success "Guarded ${guarded} stale zoxide init line(s) in $rc (skipped when zoxide is absent)."
        else
            warn "Could not update zoxide init in $rc."
        fi
    fi
    rm -f "$tmp" 2>/dev/null || true
    return 0
}

# ssh-agent / gpg-agent are per-session, so a new shell starts without them.
# Add a small block that re-attaches the agents on every new shell.
ensure_ssh_gpg_agent() {
    local from="$1" to="$2" to_rc="$3"
    local marker="Darky — ssh/gpg agent"

    grep -qF "$marker" "$to_rc" 2>/dev/null && return 0

    # Only bother if the user actually has keys
    local has_keys=0
    [ -d "$HOME/.ssh" ] && ls "$HOME/.ssh"/id_* &>/dev/null && has_keys=1
    [ -d "$HOME/.gnupg" ] && has_keys=1
    [ "$has_keys" -eq 0 ] && return 0

    echo "" >> "$to_rc"
    echo "# ${marker}" >> "$to_rc"

    if [[ "$to" == "fish" ]]; then
        {
            echo "if not set -q SSH_AUTH_SOCK"
            echo "    set -gx SSH_AUTH_SOCK (gpgconf --list-dirs agent-ssh-socket 2>/dev/null)"
            echo "end"
        } >> "$to_rc"
    else
        {
            echo 'if [ -z "$SSH_AUTH_SOCK" ] && command -v gpgconf >/dev/null 2>&1; then'
            echo '    export SSH_AUTH_SOCK="$(gpgconf --list-dirs agent-ssh-socket 2>/dev/null)"'
            echo 'fi'
            echo 'if [ -z "$SSH_AUTH_SOCK" ] && command -v ssh-agent >/dev/null 2>&1; then'
            echo '    eval "$(ssh-agent -s)" >/dev/null 2>&1'
            echo 'fi'
        } >> "$to_rc"
    fi

    success "ssh/gpg agent re-attach added to $to_rc."
}

# ─── Hyprland: font + terminal + gaps tweaks ───
# Older Hyprland releases spell the rule keyword `windowrulev2`; 0.53+
# renamed it to `windowrule`. Unknown versions use the current keyword.
hyprland_uses_legacy_windowrule() {
    local v major minor
    v="$(hyprctl version 2>/dev/null | grep -oE 'v?[0-9]+\.[0-9]+\.[0-9]+' | head -n1 | tr -d 'v')"
    [ -n "$v" ] || return 1
    major="${v%%.*}"
    minor="${v#*.}"
    minor="${minor%%.*}"
    [[ "$major" =~ ^[0-9]+$ && "$minor" =~ ^[0-9]+$ ]] || return 1
    (( major == 0 && minor < 53 ))
}

apply_hyprland_config() {
    local conf_dir="$HOME/.config/hypr"
    local conf="$conf_dir/darky.conf"

    if [[ "$DESKTOP" != "hyprland" ]]; then
        return 0
    fi

    mkdir -p "$conf_dir"
    local rule_key="windowrule"
    if hyprland_uses_legacy_windowrule; then
        rule_key="windowrulev2"
    fi
    {
        echo "# Darky — generated by Darky installer"
        echo "# Terminal + font + rounded-corner + glass look for Hyprland"
        echo "\$terminal = ${TERMINALS[0]:-kitty}"
        echo ""
        echo "# Slightly rounded windows + blur behind translucent terminals"
        echo "decoration {"
        echo "    rounding = 10"
        echo "    blur {"
        echo "        enabled = true"
        echo "        size = ${DARKY_GLASS_BLUR_STRENGTH}"
        echo "        passes = 2"
        echo "    }"
        echo "}"
        echo ""
        echo "# Glass look: terminals with native transparency stay at ${DARKY_GLASS_OPACITY};"
        echo "# these give the same opacity to terminals that have no alpha option."
        echo "${rule_key} = opacity ${DARKY_GLASS_OPACITY} ${DARKY_GLASS_INACTIVE_OPACITY}, class:^(xterm|XTerm|urxvt|URxvt|st|st-256color|gnome-terminal-server|org\\.gnome\\.Terminal)$"
    } > "$conf"

    # Make sure hyprland.conf actually sources it
    local main="$conf_dir/hyprland.conf"
    if [ -f "$main" ]; then
        if ! grep -qF "darky.conf" "$main"; then
            printf '\nsource = ~/.config/hypr/darky.conf\n' >> "$main"
            success "Hyprland: darky.conf created and sourced from hyprland.conf."
        else
            success "Hyprland: darky.conf updated (already sourced)."
        fi
    else
        warn "$HOME/.config/hypr/hyprland.conf not found. Add manually:"
        warn "  source = ~/.config/hypr/darky.conf"
    fi
}

# ─── Auto-apply: source shell rc ──────────────
apply_shell_rc() {
    # Fish syntax cannot be sourced by bash (this script); native check instead.
    if [[ "$CHOSEN_SHELL" == "fish" ]]; then
        if command -v fish &>/dev/null && [ -f "$SHELL_RC" ]; then
            if fish -n "$SHELL_RC" 2>/dev/null; then
                success "Shell config checked ($SHELL_RC)."
            else
                warn "Fish config has errors — check $SHELL_RC."
            fi
        fi
        return 0
    fi

    if [ ! -f "$SHELL_RC" ]; then
        return 0
    fi

    # zsh: syntax-check with zsh itself. Sourcing a zsh rc in bash would flag
    # valid zsh code (autoload, setopt…) as an error.
    if [[ "$CHOSEN_SHELL" == "zsh" ]]; then
        if command -v zsh &>/dev/null; then
            if zsh -n "$SHELL_RC" 2>/dev/null; then
                success "Shell config checked ($SHELL_RC)."
            else
                warn "Zsh config has errors — check $SHELL_RC."
            fi
        fi
        return 0
    fi

    # The rc is read by the parent shell and by the terminal we relaunch, so
    # this installer does not need its side effects. Still source it once in a
    # throwaway subshell to catch syntax errors after our edits: a stray
    # `exit` or an interactive prompt can then never end the installation, and
    # stdin is closed so nothing can block waiting for input.
    # shellcheck disable=SC1090
    if ( source "$SHELL_RC" ) >/dev/null 2>&1 </dev/null; then
        success "Shell config checked ($SHELL_RC)."
    else
        warn "Shell config reported errors — check $SHELL_RC."
    fi
}

# ─── Relaunch terminal with Darky profile ──────

relaunch_terminal() {
    # Prefer the emulator this installer was actually started from; the first
    # entry in TERMINALS is only a fallback (e.g. when run from a TTY).
    local term=""
    if declare -F darky_detect_current_terminal >/dev/null; then
        term="$(darky_detect_current_terminal)"
    fi
    [ -n "$term" ] || term="${TERMINALS[0]:-}"
    if [ -z "$term" ]; then
        warn "No terminal found. Please restart your terminal manually."
        return 0
    fi

    info "Relaunching ${term} with Darky theme..."
    case "$term" in
        konsole)
            nohup konsole --profile "Darky" &>/dev/null &
            ;;
        kitty)
            nohup kitty &>/dev/null &
            ;;
        alacritty)
            nohup alacritty &>/dev/null &
            ;;
        wezterm)
            nohup wezterm &>/dev/null &
            ;;
        foot)
            nohup foot &>/dev/null &
            ;;
        ghostty)
            nohup ghostty &>/dev/null &
            ;;
        blackbox)
            if command -v blackbox-terminal &>/dev/null; then
                nohup blackbox-terminal &>/dev/null &
            else
                nohup flatpak run com.raggesilver.BlackBox &>/dev/null &
            fi
            ;;
        tilix)
            nohup tilix &>/dev/null &
            ;;
        gnome-terminal)
            nohup gnome-terminal &>/dev/null &
            ;;
        xfce4-terminal)
            nohup xfce4-terminal &>/dev/null &
            ;;
        terminator)
            nohup terminator &>/dev/null &
            ;;
        xterm)
            nohup xterm &>/dev/null &
            ;;
        urxvt)
            nohup urxvt &>/dev/null &
            ;;
        st)
            nohup st &>/dev/null &
            ;;
        *)
            warn "Don't know how to relaunch '${term}'. Restart it manually."
            return 0
            ;;
    esac
    disown 2>/dev/null || true
    success "New terminal window opened with Darky theme."

    # Close the old window only if we were launched from that same terminal.
    # `comm` is truncated to 15 chars, so compare the prefix.
    local parent_name
    parent_name="$(ps -o comm= -p $PPID 2>/dev/null || true)"
    if [[ -n "$parent_name" && "$parent_name" == "$term"* ]]; then
        sleep 1
        kill -TERM $PPID 2>/dev/null || true
    fi
}

# ─── Terminal writers (shared by install and --retheme) ───
# One writer can cover several binaries (theme_xterm writes XTerm*, URxvt*
# and St* in a single ~/.Xresources block). Resolve aliases and run every
# writer exactly once.
run_terminal_writers() {
    local t fn entry
    local -a writers=()
    for t in "${TERMINALS[@]}"; do
        fn="theme_${t//-/_}"
        for entry in "${DARKY_TERMINAL_WRITER_ALIASES[@]}"; do
            [ "${entry%%:*}" = "$t" ] && fn="theme_${entry#*:}"
        done
        case " ${writers[*]} " in
            *" $fn "*) continue ;;
        esac
        writers+=("$fn")
    done

    for fn in "${writers[@]}"; do
        if declare -F "$fn" >/dev/null; then
            run_step "${fn#theme_} theme" "$fn"
        else
            warn "No theme writer for '${fn#theme_}'. Skipping."
        fi
    done
}

# ─── --retheme: what the installed `darky` command runs ───
# Applies the chosen palette to every terminal that is present and updates
# fastfetch/starship colours. Installs nothing, asks nothing, never touches
# shell config or backups.
retheme_main() {
    if [ -z "$SCRIPT_DIR" ] || [ ! -d "$SCRIPT_DIR/themes" ] \
       || [ ! -f "$SCRIPT_DIR/Darky.profile" ]; then
        error "Darky's theme files are missing from ${SCRIPT_DIR:-?}. Re-run ./install.sh to restore them."
    fi
    TMP_DIR="$SCRIPT_DIR"
    detect_desktop
    detect_font_family
    detect_terminals

    local dt_cfg dt_present=0
    dt_cfg="$(darky_terminal_config_path)"
    [ -f "$dt_cfg" ] && dt_present=1
    if [ ${#TERMINALS[@]} -eq 0 ] && [ "$dt_present" -eq 0 ]; then
        warn "No supported terminal found — nothing to re-theme."
        return 0
    fi

    info "Switching to ${DARKY_THEME_NAME}..."
    if [ ${#TERMINALS[@]} -gt 0 ]; then
        run_terminal_writers
    fi
    run_step "desktop glass" apply_desktop_glass
    if [[ "$DESKTOP" == "hyprland" ]]; then
        run_step "hyprland config" apply_hyprland_config
    fi
    if [[ " ${TERMINALS[*]} " == *" konsole "* ]]; then
        run_step "konsole profile" apply_konsole_profile
    fi
    if [ -f "$HOME/.config/fastfetch/config.jsonc" ]; then
        run_step "fastfetch theme" apply_fastfetch_theme
    fi
    run_step "starship palette" apply_starship_palette
    if [ "$dt_present" -eq 1 ]; then
        run_step "darky terminal config" apply_darky_terminal_config theme
    fi

    darky_write_current_theme "$DARKY_THEME" || warn "Could not record the active theme."
    success "Theme switched to ${DARKY_THEME_NAME}."
    info "Open a new terminal tab to see it — open windows keep their old colours."
    return 0
}

# ─── Step 6: zsh plugins ──────────────────────
# zsh-autosuggestions + zsh-syntax-highlighting are the two add-ons users
# recommend the most. Cloned into ~/.local/share/darky/zsh and sourced from
# ~/.zshrc with tagged lines so uninstall removes them cleanly.
install_zsh_plugins() {
    echo ""
    echo -e "${BOLD}━━━ Step 6: zsh plugins ━━━${RESET}"

    if ! command -v zsh >/dev/null 2>&1; then
        info "zsh is not installed — skipping zsh plugins."
        return 0
    fi
    if [[ "$CHOSEN_SHELL" != "zsh" && ! -f "$HOME/.zshrc" ]]; then
        info "zsh is not your shell — skipping zsh plugins."
        return 0
    fi
    if ! ask "  Install zsh-autosuggestions + zsh-syntax-highlighting?"; then
        info "Skipped zsh plugins."
        return 0
    fi

    local base="$HOME/.local/share/darky/zsh"
    mkdir -p "$base" 2>/dev/null || { warn "Could not create $base."; return 0; }

    local name dir
    for name in zsh-autosuggestions zsh-syntax-highlighting; do
        dir="$base/$name"
        if [ -f "$dir/$name.zsh" ]; then
            success "zsh: $name already installed."
            continue
        fi
        if ! command -v git >/dev/null 2>&1; then
            warn "git is missing — cannot install $name."
            continue
        fi
        rm -rf "$dir"
        if git clone --depth=1 --quiet "https://github.com/zsh-users/${name}.git" "$dir" 2>/dev/null; then
            success "zsh: $name installed."
        else
            rm -rf "$dir"
            warn "Could not download $name (no network?). Skipping."
        fi
    done

    local rc="$HOME/.zshrc" added=0 have_auto=0 have_syn=0
    [ -f "$base/zsh-autosuggestions/zsh-autosuggestions.zsh" ] && have_auto=1
    [ -f "$base/zsh-syntax-highlighting/zsh-syntax-highlighting.zsh" ] && have_syn=1
    if [ "$have_auto" -eq 0 ] && [ "$have_syn" -eq 0 ]; then
        warn "zsh plugins could not be installed."
        return 0
    fi
    ensure_trailing_newline "$rc"

    if [ "$have_auto" -eq 1 ] \
       && ! grep -qF 'darky/zsh/zsh-autosuggestions' "$rc" 2>/dev/null; then
        echo '[ -r "$HOME/.local/share/darky/zsh/zsh-autosuggestions/zsh-autosuggestions.zsh" ] && source "$HOME/.local/share/darky/zsh/zsh-autosuggestions/zsh-autosuggestions.zsh"  # Darky' >> "$rc"
        added=1
    fi
    # Syntax highlighting must be sourced after the other plugins.
    if [ "$have_syn" -eq 1 ] \
       && ! grep -qF 'darky/zsh/zsh-syntax-highlighting' "$rc" 2>/dev/null; then
        echo '[ -r "$HOME/.local/share/darky/zsh/zsh-syntax-highlighting/zsh-syntax-highlighting.zsh" ] && source "$HOME/.local/share/darky/zsh/zsh-syntax-highlighting/zsh-syntax-highlighting.zsh"  # Darky' >> "$rc"
        added=1
    fi
    if [ "$added" -eq 1 ]; then
        success "zsh: plugin lines added to ~/.zshrc."
    else
        success "zsh: plugin lines already present in ~/.zshrc."
    fi
    return 0
}

# ─── Step 7: the `darky-theme` command ────────
# A snapshot of the repo goes to ~/.local/share/darky so `darky-theme theme
# <name>` keeps working even if the checkout is deleted. ~/.local/bin/darky-
# theme is a thin wrapper around `install.sh --retheme`; the `darky` command
# itself belongs to the Darky terminal app.
write_darky_cli() {
    local bin="$1"
    mkdir -p "$(dirname "$bin")" 2>/dev/null || true
    cat > "$bin" <<'DARKY_EOF'
#!/usr/bin/env bash
# darky-theme — switch the Darky shell theme. Generated by the Darky installer.
set -u

LIB="$HOME/.local/share/darky"
INSTALLER="$LIB/install.sh"
STATE="$HOME/.config/darky-backup/current-theme"
AUTOSTART="$HOME/.config/autostart/darky-lightdark.desktop"
THEMES="blue orange purple green blue-light orange-light purple-light green-light"

usage() {
    cat <<'EOT'
darky-theme — switch the Darky shell theme

Usage:
  darky-theme list              show every theme (the active one is marked *)
  darky-theme theme <name>      switch to: blue, orange, purple, green or a -light variant
  darky-theme theme light       switch the current theme to its light variant
  darky-theme theme dark        switch the current theme to its dark variant
  darky-theme theme auto        match the desktop's light/dark mode right now
  darky-theme auto on|off       follow the desktop's light/dark mode automatically
  darky-theme update            re-apply the active theme (e.g. after editing files)
  darky-theme help              this text
EOT
}

active() {
    local t=""
    if [ -f "$STATE" ]; then
        t="$(head -n1 "$STATE" 2>/dev/null | tr -d '[:space:]')"
    fi
    printf '%s' "${t:-blue}"
}

apply() {
    local name="${1:-}"
    case "$name" in
        auto|light|dark|blue|orange|purple|green|blue-light|orange-light|purple-light|green-light) ;;
        *)
            echo "darky-theme: unknown theme '${name}'" >&2
            echo "Run 'darky-theme list' to see the available themes." >&2
            return 2
            ;;
    esac
    if [ ! -f "$INSTALLER" ]; then
        echo "darky-theme: $INSTALLER is missing — run ./install.sh again to restore it." >&2
        return 1
    fi
    bash "$INSTALLER" --retheme --theme "$name"
}

list() {
    local cur t
    cur="$(active)"
    echo "Darky themes (active: ${cur})"
    echo ""
    for t in $THEMES; do
        if [ "$t" = "$cur" ]; then
            printf '  * %s\n' "$t"
        else
            printf '    %s\n' "$t"
        fi
    done
}

auto_switch() {
    local want="${1:-status}"
    local script="$LIB/darky-lightdark.sh"
    local desktop="$LIB/darky-lightdark.desktop"
    case "$want" in
        on)
            if [ ! -f "$script" ] || [ ! -f "$desktop" ]; then
                echo "darky-theme: auto-switch files are missing — run ./install.sh again." >&2
                return 1
            fi
            mkdir -p "$(dirname "$AUTOSTART")" || return 1
            cp "$desktop" "$AUTOSTART" || return 1
            if ! pgrep -f "darky-lightdark.sh" >/dev/null 2>&1; then
                nohup bash "$script" >/dev/null 2>&1 &
            fi
            echo "Darky now follows your desktop's light/dark mode."
            ;;
        off)
            rm -f "$AUTOSTART"
            pkill -f "darky-lightdark.sh" 2>/dev/null || true
            echo "Darky no longer follows your desktop's light/dark mode."
            ;;
        status)
            if [ -f "$AUTOSTART" ]; then
                echo "auto-switch: on"
            else
                echo "auto-switch: off"
            fi
            ;;
        *)
            echo "Usage: darky-theme auto on|off|status" >&2
            return 2
            ;;
    esac
}

case "${1:-}" in
    ""|list|ls) list ;;
    theme|use)
        shift
        if [ $# -eq 0 ]; then
            usage
            exit 2
        fi
        apply "$1"
        ;;
    auto) shift; auto_switch "${1:-status}" ;;
    update) apply "$(active)" ;;
    help|-h|--help) usage ;;
    *)
        echo "darky-theme: unknown command '$1'" >&2
        usage >&2
        exit 2
        ;;
esac
DARKY_EOF
    chmod +x "$bin" 2>/dev/null || true
}

# Background watcher + autostart entry for following the desktop's light/dark
# mode (KDE Plasma, GNOME, XFCE). Polls the active appearance setting every
# 10s and calls `darky-theme theme auto` only when it changes.
write_lightdark_watcher() {
    local lib="$HOME/.local/share/darky"
    mkdir -p "$lib" 2>/dev/null || true
    cat > "$lib/darky-lightdark.sh" <<'WATCH_EOF'
#!/usr/bin/env bash
# Follow the desktop's light/dark mode — generated by the Darky installer.
set -u

bin="$HOME/.local/bin/darky-theme"
[ -x "$bin" ] || exit 0

session="${XDG_CURRENT_DESKTOP:-${XDG_SESSION_DESKTOP:-${DESKTOP_SESSION:-}}}"
session="${session,,}"
mode=""
case "$session" in
    *kde*|*plasma*)  mode="kde" ;;
    *gnome*|*unity*) mode="gnome" ;;
    *xfce*)          mode="xfce" ;;
esac
[ -n "$mode" ] || exit 0

if [ "$mode" = "kde" ]; then
    if command -v kreadconfig6 >/dev/null 2>&1; then
        read_scheme() { kreadconfig6 --file kdeglobals --group General --key ColorScheme 2>/dev/null; }
    elif command -v kreadconfig5 >/dev/null 2>&1; then
        read_scheme() { kreadconfig5 --file kdeglobals --group General --key ColorScheme 2>/dev/null; }
    elif [ -f "$HOME/.config/kdeglobals" ]; then
        read_scheme() {
            awk -F= '
                /^\[/ { g = $0; next }
                g == "[General]" && $1 == "ColorScheme" { print $2; exit }
            ' "$HOME/.config/kdeglobals" 2>/dev/null
        }
    else
        exit 0
    fi
elif [ "$mode" = "gnome" ]; then
    command -v gsettings >/dev/null 2>&1 || exit 0
    read_scheme() {
        gsettings get org.gnome.desktop.interface color-scheme 2>/dev/null
        gsettings get org.gnome.desktop.interface gtk-theme 2>/dev/null
    }
else
    command -v xfconf-query >/dev/null 2>&1 || exit 0
    read_scheme() {
        xfconf-query -c xsettings -p /Net/ThemeName 2>/dev/null
    }
fi

last=""
while :; do
    scheme="$(read_scheme)"
    if [ -n "$scheme" ] && [ "$scheme" != "$last" ]; then
        last="$scheme"
        "$bin" theme auto >/dev/null 2>&1 || true
    fi
    sleep 10
done
WATCH_EOF
    chmod +x "$lib/darky-lightdark.sh" 2>/dev/null || true

    cat > "$lib/darky-lightdark.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=Darky Light/Dark Sync
Comment=Keep the Darky terminal theme in sync with desktop light/dark mode
Exec=$HOME/.local/share/darky/darky-lightdark.sh
Terminal=false
NoDisplay=true
X-GNOME-Autostart-enabled=true
EOF
}

install_darky_cli() {
    echo ""
    echo -e "${BOLD}━━━ Step 7: darky-theme command ━━━${RESET}"

    local lib="$HOME/.local/share/darky" bin="$HOME/.local/bin"
    if ! mkdir -p "$lib/themes" "$bin" 2>/dev/null; then
        warn "Could not create $lib or $bin — skipping the darky-theme command."
        return 0
    fi

    local f
    for f in install.sh uninstall.sh darky-state.sh Darky.profile \
             config.jsonc config-startup.jsonc starship.toml bat.txt; do
        [ -f "$SCRIPT_DIR/$f" ] && cp "$SCRIPT_DIR/$f" "$lib/$f" 2>/dev/null
    done
    cp "$SCRIPT_DIR"/themes/*.colorscheme "$lib/themes/" 2>/dev/null || true
    chmod +x "$lib/install.sh" "$lib/uninstall.sh" 2>/dev/null || true

    # Very old installs put the theme wrapper at ~/.local/bin/darky, which is
    # now the terminal app's command. Remove that wrapper (and only that
    # wrapper) so it can never shadow the app binary.
    if [ -f "$bin/darky" ] && grep -qF 'switch the Darky terminal theme' "$bin/darky" 2>/dev/null; then
        rm -f "$bin/darky" 2>/dev/null || true
        info "Removed the old theme wrapper at ~/.local/bin/darky (reserved for the Darky app)."
    fi

    write_darky_cli "$bin/darky-theme"
    write_lightdark_watcher

    # The command lives in ~/.local/bin — make sure the shell finds it.
    local rc=""
    case "$CHOSEN_SHELL" in
        zsh)  rc="$HOME/.zshrc" ;;
        bash) rc="$HOME/.bashrc" ;;
    esac
    if [ -n "$rc" ]; then
        if ! grep -qF '.local/bin' "$rc" 2>/dev/null; then
            ensure_trailing_newline "$rc"
            echo 'export PATH="$HOME/.local/bin:$PATH"  # Darky' >> "$rc" 2>/dev/null || true
        fi
    elif [[ "$CHOSEN_SHELL" == "fish" ]]; then
        local frc="$HOME/.config/fish/config.fish"
        if [ -f "$frc" ] && ! grep -qF '.local/bin' "$frc" 2>/dev/null; then
            ensure_trailing_newline "$frc"
            echo 'fish_add_path "$HOME/.local/bin"  # Darky' >> "$frc" 2>/dev/null || true
        fi
    fi

    success "darky-theme command installed to ~/.local/bin/darky-theme."
    info "Switch themes any time: darky-theme theme purple | darky-theme theme light | darky-theme list"
    return 0
}

# ─── Step 8: Desktop light/dark sync ──────────
install_darky_autoswitch() {
    echo ""
    echo -e "${BOLD}━━━ Step 8: Desktop light/dark sync ━━━${RESET}"

    local desktop_name=""
    case "${DESKTOP:-}" in
        kde)   desktop_name="KDE Plasma" ;;
        gnome) desktop_name="GNOME" ;;
        xfce)  desktop_name="XFCE" ;;
        *)
            info "Not a KDE, GNOME or XFCE session — skipping automatic light/dark sync."
            return 0
            ;;
    esac
    if [ ! -f "$HOME/.local/share/darky/darky-lightdark.sh" ]; then
        warn "darky helper files are missing — skipping light/dark sync."
        return 0
    fi
    if ! ask "  Keep Darky in sync with ${desktop_name}'s light/dark mode automatically?"; then
        info "Skipped automatic sync (switch by hand with: darky-theme theme light / dark)."
        return 0
    fi

    mkdir -p "$HOME/.config/autostart" 2>/dev/null
    if cp "$HOME/.local/share/darky/darky-lightdark.desktop" \
          "$HOME/.config/autostart/darky-lightdark.desktop" 2>/dev/null; then
        if ! pgrep -f "darky-lightdark.sh" >/dev/null 2>&1; then
            nohup bash "$HOME/.local/share/darky/darky-lightdark.sh" >/dev/null 2>&1 &
            disown 2>/dev/null || true
        fi
        success "${desktop_name} light/dark sync enabled (turn off with: darky-theme auto off)."
    else
        warn "Could not enable ${desktop_name} light/dark sync."
    fi
    return 0
}

# ─── Command line ─────────────────────────────
usage() {
    cat <<'EOF'
Darky installer

Usage: ./install.sh [options]

Options:
  --theme <name>   Terminal colour theme. Dark: blue (default), orange, purple,
                   green. Light: blue-light, orange-light, purple-light,
                   green-light. Also: light, dark (variant of the current
                   theme) and auto (follow the desktop's light/dark mode).
  --preset <name>
                   Darky surface preset: matte (88%, default), glass
                   (80%) or solid (100%). Written to
                   ~/.config/darky/config.json.
  --terminal-preset <name>
                   Alias of --preset.
  --retheme        Re-apply the theme only, without installing or asking
                   anything. This is what the `darky-theme` command runs.
  -h, --help       Show this help and exit

Examples:
  ./install.sh                       # asks for a theme
  ./install.sh --theme purple        # installs the Dracula purple theme
  ./install.sh --theme=orange        # same, other spelling
  ./install.sh --theme blue-light    # light variant of the blue theme
  ./install.sh --terminal-preset glass  # more see-through Darky

Without --theme, the installer asks. A non-interactive run (no TTY, e.g. in a
script) installs the default blue theme instead of waiting for input.

The Tauri-based Darky app in this repository is built and installed on
request (or later with: bash scripts/install.sh).
EOF
}

parse_args() {
    while [ $# -gt 0 ]; do
        case "$1" in
            --retheme)
                DARKY_RETHEME=1
                ;;
            --theme=*)
                local _tn
                _tn="$(resolve_theme_name "${1#*=}")" \
                    || error "Unknown theme '${1#*=}'. Use: blue, orange, purple, green (or a -light variant)."
                set_theme_palette "$_tn" \
                    || error "Unknown theme '${1#*=}'. Use: blue, orange, purple, green (or a -light variant)."
                DARKY_THEME_CHOSEN=1
                ;;
            --theme)
                shift
                [ $# -gt 0 ] || error "--theme needs a value: blue, orange, purple, green (or a -light variant)."
                local _tn2
                _tn2="$(resolve_theme_name "$1")" \
                    || error "Unknown theme '$1'. Use: blue, orange, purple, green (or a -light variant)."
                set_theme_palette "$_tn2" \
                    || error "Unknown theme '$1'. Use: blue, orange, purple, green (or a -light variant)."
                DARKY_THEME_CHOSEN=1
                ;;
            --preset=*|--terminal-preset=*)
                local _tp
                _tp="$(resolve_terminal_preset "${1#*=}")" \
                    || error "Unknown terminal preset '${1#*=}'. Use: matte, glass or solid."
                DARKY_TERMINAL_PRESET="$_tp"
                DARKY_TERMINAL_OPACITY="$(terminal_preset_opacity "$_tp")"
                DARKY_TERMINAL_PRESET_CHOSEN=1
                ;;
            --preset|--terminal-preset)
                shift
                [ $# -gt 0 ] || error "--terminal-preset needs a value: matte, glass or solid."
                local _tp2
                _tp2="$(resolve_terminal_preset "$1")" \
                    || error "Unknown terminal preset '$1'. Use: matte, glass or solid."
                DARKY_TERMINAL_PRESET="$_tp2"
                DARKY_TERMINAL_OPACITY="$(terminal_preset_opacity "$_tp2")"
                DARKY_TERMINAL_PRESET_CHOSEN=1
                ;;
            -h|--help)
                usage
                exit 0
                ;;
            *)
                warn "Unknown option: $1 (see --help)"
                ;;
        esac
        shift
    done
}

# ─── Main ─────────────────────────────────────
main() {
    if [ "$DARKY_RETHEME" -eq 1 ]; then
        retheme_main
        return $?
    fi

    echo ""
    echo -e "${BOLD}${CYAN}╔════════════════════════════════╗${RESET}"
    echo -e "${BOLD}${CYAN}║     Darky-Plasma Installer     ║${RESET}"
    echo -e "${BOLD}${CYAN}╚════════════════════════════════╝${RESET}"
    echo ""

    # These two are the only fatal prerequisites: without a known distro or
    # without the repo files there is nothing to install.
    detect_distro
    detect_desktop
    check_git
    clone_repo

    # Needs the repo (themes/) but nothing else, so it runs before any writes.
    choose_theme
    choose_terminal_preset

    # Everything below is optional: a failing step warns and the run continues.
    run_step "shell"            install_shell            # Step 0
    run_step "font"             install_fonts            # Step 1 + 1b — Mono + Nerd Font
    run_step "rounded corners"  install_rounded_corners  # Step 2 — KDE/Hyprland only
    run_step "terminal theme"   install_terminal_theme   # Step 3 — any terminal
    run_step "darky app config" apply_darky_terminal_config full  # app config
    run_step "desktop glass"    apply_desktop_glass      # KDE/KWin blur + opacity rules
    run_step "fastfetch"        install_fastfetch        # Step 4
    run_step "starship"         install_starship         # Step 5
    run_step "zsh plugins"      install_zsh_plugins      # Step 6 — zsh only
    run_step "darky-theme command" install_darky_cli     # Step 7 — ~/.local/bin/darky-theme
    run_step "darky app"         install_darky_terminal_app # Step 7b — Tauri app
    run_step "light/dark sync"  install_darky_autoswitch # Step 8 — Plasma only

    cleanup

    run_step "hyprland config"  apply_hyprland_config
    run_step "shell default"    apply_shell_default   # chsh + ml4w terminal launcher + rc wiring + migration
    run_step "shell rc"         apply_shell_rc        # validate the rc after all wiring is in place

    echo ""
    echo -e "${GREEN}${BOLD}✔ Installation complete!${RESET}  (${DARKY_THEME_NAME} theme)"
    echo ""

    # Only open a new window when there is a display and something was themed.
    # Piped/headless runs (CI, ssh, `</dev/null`) must not spawn terminals or
    # stall for three seconds pretending a window appeared.
    if [ "$DARKY_TERMINAL_THEMED" -eq 1 ] \
       && [ -t 0 ] && [ -n "${DISPLAY:-}${WAYLAND_DISPLAY:-}" ]; then
        info "Relaunching terminal with ${DARKY_THEME_NAME} in 3 seconds..."
        sleep 3
        run_step "terminal relaunch" relaunch_terminal
    else
        info "Open a new terminal to see the ${DARKY_THEME_NAME} theme."
    fi

    # NixOS: one copy-paste block for every package this run could not install.
    print_nixos_hint
    return 0
}

parse_args "$@"
main
