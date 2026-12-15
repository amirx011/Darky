#!/usr/bin/env bash

# ╔══════════════════════════════════════════════╗
# ║         Darky-Plasma Uninstaller             ║
# ║  Supports: Arch, Fedora, RHEL, Debian, NixOS ║
# ╚══════════════════════════════════════════════╝

# NOTE: `set -e` is deliberately NOT used — same rule as install.sh.
# Removing an optional piece (package already gone, config file missing,
# no permission, no network) must never abort the whole uninstall. Every
# step goes through run_step and only reports a warning on failure.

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
# Run an optional step: report and continue, never abort the uninstaller.
run_step() {
    local name="$1"; shift
    if ! "$@"; then
        warn "Step '${name}' did not finish cleanly — continuing with the rest."
    fi
    return 0
}

ask() {
    while true; do
        read -rp "$(echo -e "${BOLD}$1 [y/N]${RESET} ")" ans
        case "${ans,,}" in
            y|yes) return 0 ;;
            n|no|"") return 1 ;;
            *) echo "Please enter y or n." ;;
        esac
    done
}

# ─── Shared terminal state module ─────────────
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" 2>/dev/null && pwd)"
if [ -n "$SCRIPT_DIR" ] && [ -f "$SCRIPT_DIR/darky-state.sh" ]; then
    # shellcheck source=darky-state.sh
    . "$SCRIPT_DIR/darky-state.sh"
fi
if ! declare -F darky_extra_get >/dev/null; then
    darky_extra_get() { :; }
fi
if ! declare -F darky_extra_save >/dev/null; then
    darky_extra_save() { :; }
fi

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

    # Same classification as install.sh so package removal uses the right tool.
    if [[ "$DISTRO_ID" == "nixos" || "$DISTRO_LIKE" == *"nixos"* ]]; then
        PKG_MANAGER="nix"
    elif [[ "$DISTRO_ID" == "arch" || "$DISTRO_LIKE" == *"arch"* ]]; then
        PKG_MANAGER="pacman"
    elif [[ "$DISTRO_ID" == "fedora" || "$DISTRO_ID" == "rhel" || \
            "$DISTRO_ID" == "centos" || "$DISTRO_ID" == "almalinux" || \
            "$DISTRO_ID" == "rocky" || "$DISTRO_ID" == "ol" || \
            "$DISTRO_ID" == "oracle" || "$DISTRO_ID" == "mageia" || \
            "$DISTRO_ID" == "openmandriva" || "$DISTRO_ID" == "amzn" || \
            "$DISTRO_ID" == "nobara" || "$DISTRO_ID" == "bazzite" || \
            "$DISTRO_LIKE" == *"rhel"* || "$DISTRO_LIKE" == *"fedora"* || \
            "$DISTRO_LIKE" == *"centos"* || "$DISTRO_LIKE" == *"mageia"* ]]; then
        PKG_MANAGER="dnf"
    elif [[ "$DISTRO_ID" == "debian" || "$DISTRO_ID" == "ubuntu" || \
            "$DISTRO_ID" == "kali" || "$DISTRO_ID" == "linuxmint" || \
            "$DISTRO_ID" == "pop" || "$DISTRO_ID" == "elementary" || \
            "$DISTRO_ID" == "zorin" || "$DISTRO_ID" == "deepin" || \
            "$DISTRO_ID" == "raspbian" || "$DISTRO_ID" == "devuan" || \
            "$DISTRO_ID" == "parrot" || "$DISTRO_ID" == "neon" || \
            "$DISTRO_LIKE" == *"debian"* || "$DISTRO_LIKE" == *"ubuntu"* ]]; then
        PKG_MANAGER="apt"
    elif [[ "$DISTRO_ID" == opensuse* || "$DISTRO_ID" == sles* || \
            "$DISTRO_ID" == sled* || "$DISTRO_ID" == "suse" || \
            "$DISTRO_LIKE" == *"suse"* || "$DISTRO_LIKE" == *"opensuse"* ]]; then
        PKG_MANAGER="zypper"
    elif [[ "$DISTRO_ID" == "alpine" || "$DISTRO_ID" == "postmarketos" || \
            "$DISTRO_LIKE" == *"alpine"* ]]; then
        PKG_MANAGER="apk"
    elif [[ "$DISTRO_ID" == "void" || "$DISTRO_LIKE" == *"void"* ]]; then
        PKG_MANAGER="xbps"
    elif [[ "$DISTRO_ID" == "gentoo" || "$DISTRO_ID" == "funtoo" || \
            "$DISTRO_LIKE" == *"gentoo"* ]]; then
        PKG_MANAGER="emerge"
    elif [[ "$DISTRO_ID" == "solus" || "$DISTRO_LIKE" == *"solus"* ]]; then
        PKG_MANAGER="eopkg"
    else
        error "Unsupported distro: ${DISTRO_PRETTY:-$DISTRO_ID}"
    fi

    if [[ "$PKG_MANAGER" == "dnf" ]]; then
        if command -v dnf &>/dev/null; then
            DNF_CMD="dnf"
        elif command -v tdnf &>/dev/null; then
            DNF_CMD="tdnf"
        elif command -v microdnf &>/dev/null; then
            DNF_CMD="microdnf"
        else
            DNF_CMD="dnf"
        fi
    fi
    info "Detected distro: ${DISTRO_PRETTY}"
}

# Gentoo atoms are category/name; mirror install.sh's translation.
uninstall_pkg_name() {
    local pkg="$1"
    if [[ "$PKG_MANAGER" == "emerge" ]]; then
        case "$pkg" in
            starship) echo "app-misc/starship" ;;
            fastfetch) echo "app-misc/fastfetch" ;;
            *) echo "$pkg" ;;
        esac
        return 0
    fi
    echo "$pkg"
}

# ─── Helper: check if package installed ───────
pkg_installed() {
    local pkg
    pkg="$(uninstall_pkg_name "$1")"
    case "$PKG_MANAGER" in
        pacman) pacman -Qi "$pkg" &>/dev/null ;;
        dnf)    rpm -q "$pkg" &>/dev/null ;;
        apt)    dpkg -l "$pkg" 2>/dev/null | grep -q "^ii" ;;
        zypper) rpm -q "$pkg" &>/dev/null ;;
        apk)    apk info -e "$pkg" &>/dev/null ;;
        xbps)   xbps-query -l 2>/dev/null | awk '{print $2}' | grep -qx "$pkg" ;;
        emerge)
            [ -d "/var/db/pkg/${pkg}" ] && return 0
            command -v qlist &>/dev/null \
                && qlist -IC 2>/dev/null | grep -qx "$pkg"
            ;;
        eopkg)  eopkg list-installed 2>/dev/null | awk '{print $1}' | grep -qx "$pkg" ;;
        # NixOS: packages come from configuration.nix; there is nothing to query
        # and nothing to remove from here.
        nix)    return 1 ;;
        *)      return 1 ;;
    esac
}

# ─── Helper: remove package ───────────────────
remove_pkg() {
    local pkg
    pkg="$(uninstall_pkg_name "$1")"
    case "$PKG_MANAGER" in
        pacman) sudo pacman -Rns --noconfirm "$pkg" ;;
        dnf)    sudo "${DNF_CMD:-dnf}" remove -y "$pkg" ;;
        apt)    sudo apt remove -y --autoremove "$pkg" ;;
        zypper) sudo zypper --non-interactive remove "$pkg" ;;
        apk)    sudo apk del "$pkg" ;;
        xbps)   sudo xbps-remove -y "$pkg" ;;
        emerge) sudo emerge --unmerge "$pkg" ;;
        eopkg)  sudo eopkg remove -y "$pkg" ;;
        nix)    return 1 ;;
        *)      return 1 ;;
    esac
}

# ─── Desktop glass (KDE / KWin) cleanup helpers ─
# Read one key from a KConfig file when kreadconfig is unavailable.
uninstall_kwin_cfg_get() {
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

# Remove only Darky's fixed glass rule groups and their [General] Order ids.
uninstall_kwin_strip_glass_rules() {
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

remove_kwin_glass() {
    local kwc=""
    if command -v kwriteconfig6 &>/dev/null; then
        kwc="kwriteconfig6"
    elif command -v kwriteconfig5 &>/dev/null; then
        kwc="kwriteconfig5"
    fi
    [ -n "$kwc" ] || return 0

    local rc="$HOME/.config/kwinrc"
    local rules="$HOME/.config/kwinrulesrc"
    local prev
    prev="$(darky_extra_get KWIN_BLUR_PREV 2>/dev/null)"
    if [ "$prev" = "__DARKY_UNSET__" ]; then
        "$kwc" --file "$rc" --group Plugins --key blurEnabled --delete 2>/dev/null || true
        success "KWin: blur effect restored (previous default kept)."
    elif [ -n "$prev" ]; then
        "$kwc" --file "$rc" --group Plugins --key blurEnabled "$prev" 2>/dev/null || true
        success "KWin: blur effect restored to previous setting (${prev})."
    fi

    if [ -f "$rules" ] && grep -qE '9cc4209d-5d83-49c7-ae6e-85aed8132fb4|a29bfe55-2f89-4cfa-a803-6a7557ff0a20|f6ff8154-690a-4d09-9298-f28ec90f0f33|4cab248e-09ba-4a4c-a1b0-4bc16e23e110' "$rules" 2>/dev/null; then
        uninstall_kwin_strip_glass_rules "$rules"
        success "KWin: Darky glass opacity rules removed."
    fi
    return 0
}

# ─── Step 1: KDE Rounded Corners ──────────────
# The installer no longer adds a COPR repo for this, but older runs may have
# left the package behind — so clean it up if it is there.
remove_rounded_corners() {
    echo ""
    echo -e "${BOLD}━━━ Step 1: KDE Rounded Corners ━━━${RESET}"

    if ! command -v kwriteconfig6 &>/dev/null && ! command -v kwriteconfig5 &>/dev/null; then
        info "KDE not detected. Skipping rounded corners cleanup."
        return 0
    fi

    local kwc=""
    if command -v kwriteconfig6 &>/dev/null; then
        kwc="kwriteconfig6"
    elif command -v kwriteconfig5 &>/dev/null; then
        kwc="kwriteconfig5"
    fi

    # Restore the built-in Breeze rounding we enabled
    if [ -n "$kwc" ]; then
        $kwc --file kwinrc --group Effect-Breeze --key RoundedCorners --delete 2>/dev/null || true
        # The Plugins/roundcornersEnabled key belongs to the old COPR effect,
        # not to Breeze. Only touch it when that effect is actually installed.
        if pkg_installed "kwin-effect-roundcorners" 2>/dev/null; then
            $kwc --file kwinrc --group Plugins --key roundcornersEnabled "false" 2>/dev/null || true
        fi
        $kwc --file breezerc \
            --group "Windeco Exception 0" \
            --key OutlineIntensity --delete 2>/dev/null || true
        success "KWin rounded-corner config restored."
    fi

    # Restore the blur plugin state + drop Darky's glass opacity rules before
    # the reconfigure below applies everything in one go.
    remove_kwin_glass

    # Leftover COPR package from an older version of this installer
    if [[ "$PKG_MANAGER" == "dnf" ]] && pkg_installed "kwin-effect-roundcorners"; then
        if ask "  Remove the leftover 'kwin-effect-roundcorners' package?"; then
            remove_pkg "kwin-effect-roundcorners" \
                && success "kwin-effect-roundcorners removed." \
                || warn "Could not remove kwin-effect-roundcorners."
        fi
    fi

    for bus in qdbus qdbus6; do
        if command -v "$bus" &>/dev/null; then
            if "$bus" org.kde.KWin /KWin reconfigure 2>/dev/null; then
                success "KWin reconfigured live."
                break
            fi
        fi
    done
    return 0
}

# ─── Step 2: Terminal theme (all terminals) ────
remove_terminal_theme() {
    echo ""
    echo -e "${BOLD}━━━ Step 2: Terminal Theme ━━━${RESET}"

    local konsole_dir="$HOME/.local/share/konsole"
    local konsolerc="$HOME/.config/konsolerc"
    local found=0

    # Detect what the installer actually wrote
    [ -f "$konsole_dir/Darky.profile" ] && found=1
    ls "$konsole_dir"/Darky*.colorscheme >/dev/null 2>&1 && found=1
    [ -f "$HOME/.config/kitty/darky.conf" ]       && found=1
    [ -f "$HOME/.config/alacritty/darky.toml" ]   && found=1
    [ -f "$HOME/.config/wezterm/darky.lua" ]      && found=1
    [ -f "$HOME/.config/wezterm/darky-hook.lua" ] && found=1
    [ -f "$HOME/.config/foot/darky.ini" ]         && found=1
    [ -f "$HOME/.config/ghostty/darky.conf" ]     && found=1
    grep -qF "Darky theme" "$HOME/.Xresources" 2>/dev/null && found=1
    ls "$HOME/.local/share/blackbox/schemes"/Darky*.json >/dev/null 2>&1 && found=1
    ls "$HOME/.var/app/com.raggesilver.BlackBox/data/blackbox/schemes"/Darky*.json >/dev/null 2>&1 && found=1
    ls "$HOME/.config/tilix/schemes"/Darky*.json >/dev/null 2>&1 && found=1
    ls "$HOME/.local/share/tilix/schemes"/Darky*.json >/dev/null 2>&1 && found=1
    ls "$HOME/.config/xfce4/terminal/colorschemes"/Darky*.desktop >/dev/null 2>&1 && found=1
    [ -f "$HOME/.config/darky-backup/terminator-config.darky-orig" ] && found=1
    [ "$(darky_extra_get TERMINATOR_CREATED 2>/dev/null)" = "yes" ] && [ -f "$HOME/.config/terminator/config" ] && found=1
    [ -n "$(darky_extra_get GNOME_TERMINAL_UUID 2>/dev/null)" ] && found=1
    [ -n "$(darky_extra_get BLACKBOX_PREV_OPACITY 2>/dev/null)" ] && found=1
    [ -n "$(darky_extra_get TILIX_PREV_TRANSPARENCY 2>/dev/null)" ] && found=1
    [ -n "$(darky_extra_get XFCE_PREV_background_mode 2>/dev/null)" ] && found=1
    [ -n "$(darky_extra_get XFCE_PREV_background_darkness 2>/dev/null)" ] && found=1

    if [ "$found" -eq 0 ]; then
        info "No Darky terminal theme found. Skipping."
        return 0
    fi

    if ! ask "  Remove Darky terminal theme?"; then
        warn "Skipped terminal theme removal."
        return 0
    fi

    # Konsole — every Darky colour scheme (blue/orange/purple/green) + profile
    if [ -f "$konsole_dir/Darky.profile" ] || ls "$konsole_dir"/Darky*.colorscheme >/dev/null 2>&1; then
        rm -f "$konsole_dir/Darky.profile" "$konsole_dir"/Darky*.colorscheme 2>/dev/null || true
        success "Konsole: theme files removed."
    fi

    # Kitty
    if [ -f "$HOME/.config/kitty/darky.conf" ]; then
        rm -f "$HOME/.config/kitty/darky.conf" 2>/dev/null || true
        sed -i '/include darky.conf/d' "$HOME/.config/kitty/kitty.conf" 2>/dev/null || true
        success "Kitty: theme removed."
    fi

    # Alacritty — remove only the Darky entry, never the user's other imports
    if [ -f "$HOME/.config/alacritty/darky.toml" ]; then
        rm -f "$HOME/.config/alacritty/darky.toml" 2>/dev/null || true
        local acfg="$HOME/.config/alacritty/alacritty.toml"
        if [ -f "$acfg" ]; then
            sed -i -E \
                -e '/^[[:space:]]*"[^"]*darky\.toml"[[:space:]]*,?[[:space:]]*$/d' \
                -e 's/"[^"]*darky\.toml"[[:space:]]*,[[:space:]]*//g' \
                -e 's/,[[:space:]]*"[^"]*darky\.toml"//g' \
                -e 's/"[^"]*darky\.toml"//g' \
                "$acfg" 2>/dev/null || true
            # Drop an import list that only existed because of Darky
            sed -i -E '/^[[:space:]]*import[[:space:]]*=[[:space:]]*\[[[:space:]]*\][[:space:]]*$/d' "$acfg" 2>/dev/null || true
            # If nothing but an empty [general] table is left, the file only
            # existed because of Darky — remove it.
            if ! grep -qvE '^[[:space:]]*(\[general\])?[[:space:]]*$' "$acfg" 2>/dev/null; then
                rm -f "$acfg" 2>/dev/null || true
            fi
        fi
        success "Alacritty: theme removed."
    fi

    # WezTerm: drop the hook line, the hook file and the theme file
    if [ -f "$HOME/.config/wezterm/darky.lua" ] || [ -f "$HOME/.config/wezterm/darky-hook.lua" ]; then
        rm -f "$HOME/.config/wezterm/darky.lua" "$HOME/.config/wezterm/darky-hook.lua" 2>/dev/null || true
        local wcfg="$HOME/.config/wezterm/wezterm.lua"
        sed -i '/darky-hook\.lua/d' "$wcfg" 2>/dev/null || true
        sed -i "/require('darky')/d" "$wcfg" 2>/dev/null || true
        # The installer creates this stub when no wezterm.lua existed; once the
        # darky require is gone it is dead weight, so remove it if it is empty.
        if [ -f "$wcfg" ] && ! grep -qvE '^[[:space:]]*(--.*)?$|^local wezterm[[:space:]]*=[[:space:]]*require\(.wezterm.\)[[:space:]]*$' "$wcfg" 2>/dev/null; then
            rm -f "$wcfg" 2>/dev/null || true
        fi
        success "WezTerm: theme removed."
    fi

    # Foot
    if [ -f "$HOME/.config/foot/darky.ini" ]; then
        rm -f "$HOME/.config/foot/darky.ini" 2>/dev/null || true
        sed -i '/darky.ini/d' "$HOME/.config/foot/foot.ini" 2>/dev/null || true
        success "Foot: theme removed."
    fi

    # Ghostty
    if [ -f "$HOME/.config/ghostty/darky.conf" ]; then
        rm -f "$HOME/.config/ghostty/darky.conf" 2>/dev/null || true
        sed -i '/darky\.conf/d' "$HOME/.config/ghostty/config" \
                                  "$HOME/.config/ghostty/config.ghostty" 2>/dev/null || true
        success "Ghostty: theme removed."
    fi

    # Xterm / urxvt / st (one shared Xresources block)
    if grep -qF "Darky theme" "$HOME/.Xresources" 2>/dev/null; then
        if grep -qF "! Darky theme end" "$HOME/.Xresources" 2>/dev/null; then
            awk '
                $0 == "! Darky theme — generated by Darky installer" { drop = 1; next }
                $0 == "! Darky theme end" { drop = 0; next }
                !drop { print }
            ' "$HOME/.Xresources" > "$HOME/.Xresources.darky-tmp" 2>/dev/null \
                && mv "$HOME/.Xresources.darky-tmp" "$HOME/.Xresources" \
                || rm -f "$HOME/.Xresources.darky-tmp" 2>/dev/null || true
        else
            # Legacy block (no end marker). Every old block ended with the
            # URxvt font line, so stop dropping there and keep user lines.
            awk '
                $0 == "! Darky theme — generated by Darky installer" { drop = 1; next }
                drop && /^URxvt[*]font:[[:space:]]*xft:JetBrains Mono/ { drop = 0; next }
                drop && /^(XTerm|URxvt|St)[*.]/ { next }
                drop { drop = 0 }
                { print }
            ' "$HOME/.Xresources" > "$HOME/.Xresources.darky-tmp" 2>/dev/null \
                && mv "$HOME/.Xresources.darky-tmp" "$HOME/.Xresources" \
                || rm -f "$HOME/.Xresources.darky-tmp" 2>/dev/null || true
        fi
        command -v xrdb &>/dev/null && xrdb -merge "$HOME/.Xresources" 2>/dev/null || true
        success "Xterm/urxvt/st: theme removed from ~/.Xresources."
    fi

    # BlackBox (native and/or Flatpak)
    local bbdir bbflat=0
    for bbdir in "$HOME/.local/share/blackbox/schemes" \
                  "$HOME/.var/app/com.raggesilver.BlackBox/data/blackbox/schemes"; do
        if ls "$bbdir"/Darky*.json >/dev/null 2>&1; then
            rm -f "$bbdir"/Darky*.json 2>/dev/null || true
            [ "$bbdir" = "$HOME/.var/app/com.raggesilver.BlackBox/data/blackbox/schemes" ] && bbflat=1
            success "BlackBox: theme removed."
        fi
    done
    # Without a saved snapshot, at least stop pointing at the deleted scheme.
    if [ "$bbflat" -eq 0 ] && [ -z "$(darky_extra_get BLACKBOX_FLAVOR 2>/dev/null)" ] \
       && command -v gsettings &>/dev/null; then
        gsettings reset com.raggesilver.BlackBox theme-dark 2>/dev/null || true
        gsettings reset com.raggesilver.BlackBox theme-light 2>/dev/null || true
    fi

    # Tilix (scheme JSON in either location)
    local tilix_removed=0
    for bbdir in "$HOME/.config/tilix/schemes" "$HOME/.local/share/tilix/schemes"; do
        if ls "$bbdir"/Darky*.json >/dev/null 2>&1; then
            rm -f "$bbdir"/Darky*.json 2>/dev/null || true
            tilix_removed=1
        fi
    done
    [ "$tilix_removed" -eq 1 ] && success "Tilix: theme removed."

    # XFCE4-terminal preset
    if ls "$HOME/.config/xfce4/terminal/colorschemes"/Darky*.desktop >/dev/null 2>&1; then
        rm -f "$HOME/.config/xfce4/terminal/colorschemes"/Darky*.desktop 2>/dev/null || true
        success "XFCE4-terminal: theme preset removed."
    fi

    # GNOME Terminal: drop the dedicated Darky profile
    local gnome_uuid gnome_base="/org/gnome/terminal/legacy/profiles:"
    gnome_uuid="$(darky_extra_get GNOME_TERMINAL_UUID 2>/dev/null)"
    if [ -n "$gnome_uuid" ] && command -v dconf &>/dev/null; then
        local glist gnew
        glist="$(dconf read "${gnome_base}/list" 2>/dev/null)"
        gnew="$glist"
        if [[ "$glist" == *"$gnome_uuid"* ]]; then
            gnew="${glist//\'$gnome_uuid\'/}"
            gnew="$(printf '%s' "$gnew" | sed -e 's/\[[[:space:]]*,/[/' \
                                                 -e 's/,[[:space:]]*\]/]/' \
                                                 -e 's/,[[:space:]]*,/,/g' \
                                                 -e 's/\[[[:space:]]*\]/[]/')"
            dconf write "${gnome_base}/list" "$gnew" 2>/dev/null || true
        fi
        # If Darky's profile was the default, point at whatever remains (or
        # drop the key) so the terminal does not open with a missing profile.
        if [[ "$(dconf read "${gnome_base}/default" 2>/dev/null)" == *"$gnome_uuid"* ]]; then
            local new_default
            new_default="$(printf '%s' "$gnew" \
                | grep -oE '[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}' \
                | head -n1)"
            if [ -n "$new_default" ]; then
                dconf write "${gnome_base}/default" "'${new_default}'" 2>/dev/null || true
            else
                dconf reset "${gnome_base}/default" 2>/dev/null || true
            fi
        fi
        dconf reset -r "${gnome_base}/:${gnome_uuid}/" 2>/dev/null || true
        success "GNOME Terminal: Darky profile removed."
    fi

    # Terminator and the settings-daemon terminals get their saved values
    # back (this also restores the GNOME/Tilix/XFCE colours).
    if declare -F darky_restore_extras >/dev/null; then
        darky_restore_extras
    fi

    # Reset Konsole default profile — the saved pre-Darky profile is put back
    # later by restore_terminal_setup(), so here we only drop the Darky one.
    # Never touch a different default the user chose after installing Darky.
    if [ -f "$konsolerc" ] \
       && grep -q '^DefaultProfile=Darky\.profile' "$konsolerc" 2>/dev/null; then
        if command -v kwriteconfig6 &>/dev/null; then
            kwriteconfig6 --file "$konsolerc" \
                --group "Desktop Entry" \
                --key "DefaultProfile" --delete 2>/dev/null || true
        elif command -v kwriteconfig5 &>/dev/null; then
            kwriteconfig5 --file "$konsolerc" \
                --group "Desktop Entry" \
                --key "DefaultProfile" --delete 2>/dev/null || true
        else
            sed -i '/^DefaultProfile=Darky\.profile/d' "$konsolerc" 2>/dev/null || true
        fi
        success "Default terminal profile reset."
    fi
    return 0
}

# ─── Hyprland config ──────────────────────────
remove_hyprland_config() {
    local conf="$HOME/.config/hypr/darky.conf"
    local main="$HOME/.config/hypr/hyprland.conf"

    if [ ! -f "$conf" ]; then
        return 0
    fi

    echo ""
    echo -e "${BOLD}━━━ Hyprland config ━━━${RESET}"
    if ! ask "  Remove Darky Hyprland config?"; then
        warn "Skipped Hyprland config removal."
        return 0
    fi

    rm -f "$conf" 2>/dev/null || true
    sed -i '/darky.conf/d' "$main" 2>/dev/null || true
    success "Hyprland: darky.conf removed."
    return 0
}

# ─── Step 3: Starship ─────────────────────────
remove_starship() {
    echo ""
    echo -e "${BOLD}━━━ Step 3: Starship Prompt ━━━${RESET}"

    local fish_rc="$HOME/.config/fish/config.fish"
    local present=0
    command -v starship &>/dev/null && present=1
    for bin in /usr/local/bin/starship "$HOME/.local/bin/starship" "$HOME/.cargo/bin/starship"; do
        [ -e "$bin" ] && present=1
    done
    grep -qs "starship init" "$HOME/.bashrc" "$HOME/.zshrc" "$fish_rc" 2>/dev/null && present=1
    [ -f "$HOME/.config/starship.toml.darky-backup" ] && present=1

    if [ "$present" -eq 0 ]; then
        info "Starship is not installed. Skipping."
        return 0
    fi

    if ! ask "  Remove Starship prompt?"; then
        warn "Skipped Starship removal."
        return 0
    fi

    local preexisting=0
    [ -f "$HOME/.config/darky-backup/starship-preexisting" ] && preexisting=1

    if [ "$preexisting" -eq 1 ]; then
        info "Starship was already installed before Darky — keeping the package/binary."
    elif [[ "$PKG_MANAGER" == "nix" ]]; then
        info "NixOS: if you added pkgs.starship to configuration.nix, remove it there."
    elif pkg_installed "starship" 2>/dev/null; then
        remove_pkg "starship" \
            && success "Starship removed via ${PKG_MANAGER}." \
            || warn "Could not remove the starship package."
    fi

    # Covers script-installed binaries (official installer / cargo / user-local)
    local bin
    if [ "$preexisting" -eq 0 ]; then
        for bin in /usr/local/bin/starship "$HOME/.local/bin/starship" "$HOME/.cargo/bin/starship"; do
            if [ -e "$bin" ]; then
                # Try without sudo first: user-local installs (~/.local/bin) don't need it.
                if rm -f "$bin" 2>/dev/null || sudo rm -f "$bin" 2>/dev/null; then
                    success "Removed binary: $bin"
                else
                    warn "Could not remove $bin"
                fi
            fi
        done
    fi

    # bash, zsh and fish — the init line lives in a different file for fish.
    # `# Darky`-tagged lines are definitely ours. Untagged ones are removed too
    # unless Starship existed before Darky: then the user's own init line must
    # survive, because uninstall keeps the binary in that case.
    local rc
    for rc in "$HOME/.bashrc" "$HOME/.zshrc" "$fish_rc"; do
        if [ -f "$rc" ]; then
            sed -i '/starship init.*# Darky/d' "$rc" 2>/dev/null || true
            sed -i '/^export PATH=".*".*# Darky$/d' "$rc" 2>/dev/null || true
            if [ "$preexisting" -eq 0 ]; then
                sed -i '/starship init/d' "$rc" 2>/dev/null || true
            fi
            success "Starship init removed from $(basename "$rc")."
        fi
    done

    # Give back the prompt config that existed before Darky, if there was one.
    if [ -f "$HOME/.config/starship.toml.darky-backup" ]; then
        mv "$HOME/.config/starship.toml.darky-backup" "$HOME/.config/starship.toml" 2>/dev/null \
            && success "Previous starship.toml restored."
    elif [ -f "$HOME/.config/starship.toml" ] \
         && grep -q 'Darky Configuration' "$HOME/.config/starship.toml" 2>/dev/null; then
        rm -f "$HOME/.config/starship.toml" 2>/dev/null || true
        success "Darky starship.toml removed."
    elif [ -f "$HOME/.config/starship.toml" ]; then
        info "Keeping your own starship.toml (it was not written by Darky)."
    fi
    return 0
}

# ─── Step 4: Darky fastfetch configs ──────────
remove_darky_cli() {
    echo ""
    echo -e "${BOLD}━━━ Step 4b: darky-theme command ━━━${RESET}"

    local lib="$HOME/.local/share/darky"
    local bin="$HOME/.local/bin/darky-theme"
    local old_bin="$HOME/.local/bin/darky"
    local autostart="$HOME/.config/autostart/darky-lightdark.desktop"

    # Stop the light/dark watcher and drop its autostart entry.
    if [ -f "$autostart" ] && grep -qF 'darky-lightdark.sh' "$autostart" 2>/dev/null; then
        rm -f "$autostart" 2>/dev/null || true
    fi
    pkill -f "darky-lightdark.sh" 2>/dev/null || true

    local found=0
    if [ -f "$bin" ] && grep -qF 'Darky installer' "$bin" 2>/dev/null; then found=1; fi
    if [ -f "$old_bin" ] && grep -qF 'switch the Darky terminal theme' "$old_bin" 2>/dev/null; then found=1; fi
    if [ -f "$lib/install.sh" ] && grep -qF 'Darky-Plasma Installer' "$lib/install.sh" 2>/dev/null; then found=1; fi
    if [ -d "$lib/themes" ] || [ -d "$lib/zsh" ]; then found=1; fi

    if [ "$found" -eq 0 ]; then
        info "No Darky command found. Skipping."
        return 0
    fi

    if ! ask "  Remove the darky command and its ~/.local/share/darky files?"; then
        warn "Skipped darky command removal."
        return 0
    fi

    if [ -f "$bin" ] && grep -qF 'Darky installer' "$bin" 2>/dev/null; then
        rm -f "$bin" 2>/dev/null || true
        success "Removed ~/.local/bin/darky-theme."
    fi
    if [ -f "$old_bin" ] && grep -qF 'switch the Darky terminal theme' "$old_bin" 2>/dev/null; then
        rm -f "$old_bin" 2>/dev/null || true
        success "Removed legacy theme wrapper ~/.local/bin/darky."
    fi
    if [ -d "$lib" ] && { [ -d "$lib/themes" ] || [ -d "$lib/zsh" ] \
       || { [ -f "$lib/install.sh" ] && grep -qF 'Darky-Plasma Installer' "$lib/install.sh" 2>/dev/null; }; }; then
        rm -rf "$lib" 2>/dev/null || true
        success "Removed ~/.local/share/darky (theme snapshot and zsh plugins)."
    fi
    return 0
}

remove_darky_configs() {
    echo ""
    echo -e "${BOLD}━━━ Step 4: Darky Config Files ━━━${RESET}"

    local ffdir="$HOME/.config/fastfetch"
    local has_files=0
    local f

    # Only claim files that are actually Darky's. A user config.jsonc that
    # never referenced the Darky bat (because the copy step was declined)
    # must survive the uninstall.
    for f in config.jsonc config-startup.jsonc; do
        [ -f "$ffdir/$f" ] || continue
        grep -qF 'bat.txt' "$ffdir/$f" 2>/dev/null && has_files=1
    done
    if [ -f "$ffdir/bat.txt" ]; then
        if [ ! -f "$SCRIPT_DIR/bat.txt" ] \
           || cmp -s "$ffdir/bat.txt" "$SCRIPT_DIR/bat.txt" 2>/dev/null; then
            has_files=1
        fi
    fi

    if [[ "$has_files" == "0" ]]; then
        info "No Darky fastfetch config files found. Skipping."
        return 0
    fi

    if ! ask "  Remove Darky fastfetch config files?"; then
        warn "Skipped config cleanup."
        return 0
    fi

    # Remove only the Darky-owned files (see ownership check above).
    for f in config.jsonc config-startup.jsonc; do
        if [ -f "$ffdir/$f" ] && grep -qF 'bat.txt' "$ffdir/$f" 2>/dev/null; then
            rm -f "$ffdir/$f" 2>/dev/null || true
        fi
    done
    if [ -f "$ffdir/bat.txt" ] \
       && { [ ! -f "$SCRIPT_DIR/bat.txt" ] \
            || cmp -s "$ffdir/bat.txt" "$SCRIPT_DIR/bat.txt" 2>/dev/null; }; then
        rm -f "$ffdir/bat.txt" 2>/dev/null || true
    fi
    success "Darky fastfetch configs removed."

    # Give back whatever belonged to another dotfile setup (e.g. ml4w). The
    # installer snapshots each file it overwrites, so restore all three.
    local base
    for base in config.jsonc config-startup.jsonc bat.txt; do
        if [ -f "$ffdir/${base}.darky-backup" ]; then
            mv "$ffdir/${base}.darky-backup" "$ffdir/${base}" 2>/dev/null \
                && success "Previous ${base} restored (ml4w or other setup)."
        fi
    done

    # Drop the fastfetch startup line from every shell we may have touched
    local rc
    for rc in "$HOME/.bashrc" "$HOME/.zshrc" "$HOME/.config/fish/config.fish"; do
        if [ -f "$rc" ]; then
            sed -i '/config-startup\.jsonc/d' "$rc" 2>/dev/null || true
        fi
    done
    success "Fastfetch startup line removed from shell rc files."
    return 0
}

# ─── Step 4c: Darky app + config ─────
remove_darky_terminal() {
    echo ""
    echo -e "${BOLD}━━━ Step 4c: Darky app ━━━${RESET}"

    local cfg_dir cfg backup
    cfg_dir="${XDG_CONFIG_HOME:-$HOME/.config}/darky"
    cfg="$cfg_dir/config.json"
    backup="${cfg}.darky-backup"
    local app_bin="$HOME/.local/bin/darky"
    local desktop="$HOME/.local/share/applications/darky.desktop"
    local icon_dir="$HOME/.local/share/icons/hicolor"

    local found=0
    [ -f "$cfg" ] && found=1
    [ -f "$backup" ] && found=1
    [ -e "$app_bin" ] && found=1
    [ -f "$desktop" ] && found=1
    [ -f "$icon_dir/128x128/apps/darky.png" ] && found=1
    [ -f "$icon_dir/512x512/apps/darky.png" ] && found=1

    if [ "$found" -eq 0 ]; then
        info "No Darky app or config found. Skipping."
        return 0
    fi

    if ! ask "  Remove Darky config and installed app files?"; then
        warn "Skipped Darky cleanup."
        return 0
    fi

    rm -f "$cfg" 2>/dev/null || true
    if [ -f "$backup" ]; then
        if mv "$backup" "$cfg" 2>/dev/null; then
            success "Previous Darky config restored."
        else
            warn "Could not restore ${cfg}.darky-backup."
        fi
    else
        rmdir "$cfg_dir" 2>/dev/null || true
    fi

    rm -f "$app_bin" 2>/dev/null || true
    if [ -f "$desktop" ] && grep -qF 'darky' "$desktop" 2>/dev/null; then
        rm -f "$desktop" 2>/dev/null || true
    fi
    rm -f "$icon_dir/128x128/apps/darky.png" 2>/dev/null || true
    rm -f "$icon_dir/512x512/apps/darky.png" 2>/dev/null || true

    if command -v update-desktop-database >/dev/null 2>&1; then
        update-desktop-database "$HOME/.local/share/applications" >/dev/null 2>&1 || true
    fi
    if command -v gtk-update-icon-cache >/dev/null 2>&1; then
        gtk-update-icon-cache -q -t "$icon_dir" >/dev/null 2>&1 || true
    fi

    success "Darky config and app files removed."
    return 0
}

# ─── Step 5: Restore original shell ───────────
remove_shell() {
    echo ""
    echo -e "${BOLD}━━━ Step 5: Restore Original Shell ━━━${RESET}"

    local backup_file="$HOME/.config/darky-backup/old-shell"
    local restore_login_shell=1

    if [ ! -f "$backup_file" ]; then
        info "No shell backup found — leaving your login shell unchanged."
        restore_login_shell=0
    else
        OLD_SHELL="$(cat "$backup_file" 2>/dev/null)"

        if [ -z "$OLD_SHELL" ] || [ ! -x "$OLD_SHELL" ]; then
            warn "Original shell (${OLD_SHELL:-unknown}) not found. Leaving your login shell unchanged."
            restore_login_shell=0
        else
            CURRENT_SHELL="$(getent passwd "$USER" 2>/dev/null | cut -d: -f7)"
            if [ "$CURRENT_SHELL" = "$OLD_SHELL" ]; then
                success "Shell is already set to original ($OLD_SHELL)."
                rm -f "$backup_file" 2>/dev/null || true
                restore_login_shell=0
            elif ! ask "  Restore original shell ($OLD_SHELL)?"; then
                warn "Skipped shell restore."
                restore_login_shell=0
            fi
        fi
    fi

    if [ "$restore_login_shell" -eq 1 ]; then
        # Never abort the uninstall just because chsh was refused.
        # NixOS owns /etc/passwd, so point at configuration.nix instead.
        if [[ "$PKG_MANAGER" == "nix" ]]; then
            local old_name
            old_name="$(basename "$OLD_SHELL")"
            case "$old_name" in
                zsh|fish|bash)
                    info "NixOS: set the login shell back in configuration.nix:"
                    info "  users.users.${USER}.shell = pkgs.${old_name};"
                    ;;
                *)
                    info "NixOS: set your login shell back in configuration.nix."
                    info "Original shell was: $OLD_SHELL"
                    ;;
            esac
            info "Then run: sudo nixos-rebuild switch"
            rm -f "$backup_file" 2>/dev/null || true
        elif sudo chsh -s "$OLD_SHELL" "$USER" 2>/dev/null; then
            success "Default shell restored to $OLD_SHELL. Takes effect on next login."
            rm -f "$backup_file" 2>/dev/null || true
        else
            warn "Could not restore the shell automatically."
            warn "Run manually: chsh -s $OLD_SHELL"
        fi
    fi

    # Undo the ml4w terminal launcher override
    local ml4w_term="$HOME/.config/ml4w/settings/terminal.sh"
    if [ -f "$ml4w_term.darky-backup" ]; then
        mv "$ml4w_term.darky-backup" "$ml4w_term" 2>/dev/null \
            && chmod +x "$ml4w_term" 2>/dev/null \
            && success "ml4w terminal launcher restored."
    fi

    remove_migrated_config

    # Remove the bash -> other-shell bridge
    rm -f "$HOME/.config/bashrc/99-darky-shell" 2>/dev/null || true
    success "Shell bridge removed."
    return 0
}

# Remove the shell init lines the installer itself added. Even an old backup
# can contain them (snapshots taken after install), so run this after every
# restore before declaring the rc clean.
strip_darky_shell_lines() {
    local rc="$1"
    [ -f "$rc" ] || return 0
    local preexisting=0
    [ -f "$HOME/.config/darky-backup/starship-preexisting" ] && preexisting=1

    sed -i '/starship init.*# Darky/d' "$rc" 2>/dev/null || true
    sed -i '/fish_greeting.*# Darky/d' "$rc" 2>/dev/null || true
    sed -i '/^export PATH=".*".*# Darky$/d' "$rc" 2>/dev/null || true
    sed -i '/darky\/zsh\/.*# Darky/d' "$rc" 2>/dev/null || true
    sed -i '/fish_add_path.*# Darky/d' "$rc" 2>/dev/null || true
    # Undo the command -v guard the installer added around an existing zoxide
    # init line, restoring the user's original line verbatim.
    sed -i -E 's/^([[:space:]]*)command -v zoxide >\/dev\/null 2>&1 && (.*)  # Darky guard$/\1\2/' "$rc" 2>/dev/null || true
    # Legacy untagged init line: only ours when Starship was not there first.
    if [ "$preexisting" -eq 0 ]; then
        sed -i '/starship init/d' "$rc" 2>/dev/null || true
    fi
    sed -i '/config-startup\.jsonc/d' "$rc" 2>/dev/null || true
}

# ─── Undo shell config migration ──────────────
# Strips the block Darky appended when carrying settings between shells.
remove_migrated_config() {
    local found=0
    local rc

    for rc in "$HOME/.zshrc" "$HOME/.bashrc" "$HOME/.config/fish/config.fish"; do
        [ -f "$rc" ] || continue
        if grep -qF "Migrated from" "$rc" 2>/dev/null; then
            found=1
            if [ -f "${rc}.darky-backup" ]; then
                cp "${rc}.darky-backup" "$rc" 2>/dev/null \
                    && success "Restored $rc from backup (migrated settings removed)." \
                    || warn "Could not restore $rc from backup."
            else
                # No backup: drop the migrated block and the agent section
                sed -i '/Migrated from .* by Darky/,/^$/d' "$rc" 2>/dev/null || true
                sed -i '/Darky — ssh\/gpg agent/,/^fi$/d' "$rc" 2>/dev/null || true
                success "Removed migrated block from $rc."
            fi
            rm -f "${rc}.darky-backup" 2>/dev/null || true
        fi
        # Tagged lines the installer added (fastfetch, starship, PATH, zsh
        # plugins) belong to Darky even when no shell migration happened.
        strip_darky_shell_lines "$rc"
    done

    if [ "$found" -eq 0 ]; then
        info "No migrated shell settings found."
    fi
    return 0
}

# ─── Step 6: Bring back the user's previous terminal ───
# The installer saved the terminal setup in ~/.config/darky-backup before
# theming anything. This puts the config files, the Konsole default profile
# and the ml4w launcher back, then reopens the original emulator.
restore_terminal_setup() {
    echo ""
    echo -e "${BOLD}━━━ Step 6: Restore Previous Terminal ━━━${RESET}"

    if ! declare -F darky_restore_terminal_state >/dev/null; then
        warn "darky-state.sh not found — cannot restore the previous terminal."
        return 0
    fi

    if [ ! -f "$HOME/.config/darky-backup/terminal-state" ]; then
        info "No saved terminal state found (Darky may predate this feature). Skipping."
        return 0
    fi

    local prev
    prev="$(darky_state_get CURRENT_TERMINAL)"
    info "Previous terminal: ${prev:-unknown}"

    if ! ask "  Restore your previous terminal setup?"; then
        warn "Skipped terminal restore. The saved state is kept in ~/.config/darky-backup."
        KEEP_STATE=1
        return 0
    fi

    # Offer the narrow choice: only colours, or the whole config.
    if declare -F darky_restore_theme_only >/dev/null \
       && [ -f "$HOME/.config/darky-backup/terminal-themes/themes" ]; then
        local scheme
        scheme="$(darky_theme_get KONSOLE_SCHEME)"
        info "Saved colour theme: ${scheme:-unknown}"
        if ask "  Restore ONLY the old colours (keep the rest of the config)?"; then
            run_step "colour theme restore" darky_restore_theme_only
            # Colour-only is a partial restore: keep the state directory so the
            # user can still do the full config restore later.
            KEEP_STATE=1
            # Colours are back; still reopen the emulator below.
            local term
            term="$(darky_state_get CURRENT_TERMINAL)"
            if [ -n "$term" ] && command -v "$term" >/dev/null 2>&1 \
               && [ -n "${DISPLAY:-}${WAYLAND_DISPLAY:-}" ]; then
                info "Reopening your previous terminal ($term)..."
                nohup "$term" >/dev/null 2>&1 &
                disown 2>/dev/null || true
                success "Previous terminal reopened: $term"
            fi
            return 0
        fi
    fi

    darky_restore_terminal_state
    return 0
}

# ─── --restore-only: put the terminal back, remove nothing ───
restore_only() {
    echo ""
    echo -e "${BOLD}${CYAN}╔══════════════════════════════════════╗${RESET}"
    echo -e "${BOLD}${CYAN}║   Darky — restore terminal only      ║${RESET}"
    echo -e "${BOLD}${CYAN}╚══════════════════════════════════════╝${RESET}"
    echo ""
    echo -e "  ${CYAN}Nothing will be uninstalled. Only your previous${RESET}"
    echo -e "  ${CYAN}terminal setup is put back.${RESET}"
    echo ""

    if ! declare -F darky_restore_terminal_state >/dev/null; then
        error "darky-state.sh not found next to this script."
    fi

    if [ ! -f "$HOME/.config/darky-backup/terminal-state" ]; then
        error "No saved terminal state in ~/.config/darky-backup — nothing to restore."
    fi

    local prev
    prev="$(darky_state_get CURRENT_TERMINAL)"
    info "Saved previous terminal: ${prev:-unknown}"
    info "Saved at: $(darky_state_get SAVED_AT)"

    if ! ask "  Restore the previous terminal setup now?"; then
        info "Cancelled."
        exit 0
    fi

    run_step "terminal restore" darky_restore_terminal_state

    echo ""
    success "Terminal restored. Darky itself is still installed."
    echo ""
    return 0
}

# ─── Main ─────────────────────────────────────
main() {
    KEEP_STATE=0

    # Argument handling — unknown flags are ignored on purpose (no hard exit).
    local arg
    for arg in "$@"; do
        case "$arg" in
            --restore-only|-r)
                restore_only
                exit 0
                ;;
            --help|-h)
                echo "Usage: ./uninstall.sh [--restore-only]"
                echo ""
                echo "  (no flag)        Remove Darky and restore the previous terminal."
                echo "  --restore-only   Only put the previous terminal back; remove nothing."
                echo "  --help           Show this help."
                exit 0
                ;;
        esac
    done

    echo ""
    echo -e "${BOLD}${RED}╔════════════════════════════════╗${RESET}"
    echo -e "${BOLD}${RED}║    Darky-Plasma Uninstaller    ║${RESET}"
    echo -e "${BOLD}${RED}╚════════════════════════════════╝${RESET}"
    echo ""
    echo -e "  ${YELLOW}This will revert Darky changes step by step.${RESET}"
    echo -e "  ${CYAN}Fastfetch and JetBrains Mono will NOT be touched.${RESET}"
    echo -e "  ${CYAN}Your previous terminal setup will be restored.${RESET}"
    echo ""

    if ! ask "  Continue with uninstall?"; then
        info "Uninstall cancelled."
        exit 0
    fi

    # Fatal only when the distro is unknown: package steps need it.
    detect_distro

    # Every step below is optional — a failure warns and the run continues.
    run_step "rounded corners"  remove_rounded_corners    # Step 1
    run_step "terminal theme"   remove_terminal_theme     # Step 2 — all terminals
    run_step "starship"         remove_starship           # Step 3
    run_step "darky configs"    remove_darky_configs      # Step 4
    run_step "darky command"    remove_darky_cli          # Step 4b
    run_step "darky app"        remove_darky_terminal     # Step 4c — Darky app + config
    run_step "shell restore"    remove_shell              # Step 5
    run_step "hyprland config"  remove_hyprland_config    # Step 6 — Hyprland only
    run_step "terminal restore" restore_terminal_setup    # Step 7 — previous terminal

    # Only drop the backup folder when the user actually restored it.
    if [ "$KEEP_STATE" -eq 0 ]; then
        rm -rf "$HOME/.config/darky-backup" 2>/dev/null || true
    else
        warn "Kept ~/.config/darky-backup so you can restore the terminal later:"
        warn "  re-run uninstall.sh and answer 'y' at the restore step."
    fi

    echo ""
    echo -e "${GREEN}${BOLD}✔ Darky has been removed. System restored.${RESET}"
    echo ""
    warn "Fastfetch and JetBrains Mono were intentionally kept."
    warn "Re-login or restart your terminal for all changes to take effect."
    echo ""
    if [[ "$PKG_MANAGER" == "nix" ]]; then
        info "NixOS: Darky never installed system packages. If you added any of"
        info "pkgs.fastfetch, pkgs.starship or jetbrains-mono to configuration.nix"
        info "for this setup, remove them there and run: sudo nixos-rebuild switch"
    fi
    return 0
}

main "$@"
