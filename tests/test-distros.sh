#!/usr/bin/env bash
# Distro detection, package manager dispatch (install + uninstall) across the
# supported families, and optional verification against the real /etc/os-release.
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"

BASE_PATH="$ROOT/tests/fakebin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin"
export PATH="$BASE_PATH"
load_install

make_pkg_bin() {
    local bin="$1" dir="$TEST_TMP/bin-pkg-$1"
    rm -rf "$dir"
    mkdir -p "$dir"
    cat > "$dir/$bin" <<'EOF'
#!/usr/bin/env bash
echo "$(basename "$0") $*" >> "${DARKY_TEST_LOG:-/dev/null}"
exit 0
EOF
    chmod +x "$dir/$bin"
    cat > "$dir/sudo" <<'EOF'
#!/usr/bin/env bash
exec "$@"
EOF
    chmod +x "$dir/sudo"
    # apt detection accepts apt-get or apt
    if [ "$bin" = "apt" ]; then
        cp "$dir/apt" "$dir/apt-get"
    fi
    printf '%s' "$dir"
}

# ── install: fixture -> package manager + install_pkg_silent dispatch ──
manager_for_bin() {
    case "$1" in
        pacman) echo pacman ;;
        dnf) echo dnf ;;
        apt) echo apt ;;
        zypper) echo zypper ;;
        apk) echo apk ;;
        xbps) echo xbps-install ;;
        emerge) echo emerge ;;
        eopkg) echo eopkg ;;
    esac
}

while IFS=$'\t' read -r name fixture pm expected; do
    [ -n "$name" ] || continue
    newhome "install-$name"
    bin="$(manager_for_bin "$pm")"
    d="$(make_pkg_bin "$bin")"
    export PATH="$d:$BASE_PATH"
    DARKY_OS_RELEASE="$ROOT/tests/fixtures/$fixture.os-release" detect_distro >/dev/null 2>&1
    ck "$name detected as $pm" '[[ "$PKG_MANAGER" == "'"$pm"'" ]]'
    install_pkg_silent fastfetch >/dev/null 2>&1; rc=$?
    ck "$name installs via $bin" '[[ $rc -eq 0 ]] && grep -qxF "'"$expected"'" "$DARKY_TEST_LOG"'
    export PATH="$BASE_PATH"
done < "$ROOT/tests/fixtures/matrix.tsv"

# NixOS records missing packages instead of touching the system.
newhome install-nixos
load_install
DARKY_OS_RELEASE="$ROOT/tests/fixtures/nixos.os-release" detect_distro >/dev/null 2>&1
ck "nixos detected as nix" '[[ "$PKG_MANAGER" == nix ]]'
install_pkg_silent fastfetch >/dev/null 2>&1; rc=$?
ck "nixos records missing package" '[[ $rc -eq 1 && " ${DARKY_NIX_MISSING[*]} " == *" fastfetch "* ]]'

# Unsupported distro exits non-zero only inside its own invocation.
out="$( ( DARKY_OS_RELEASE="$ROOT/tests/fixtures/qubes.os-release" detect_distro ) 2>&1 )"; rc=$?
ck "qubes is unsupported" '[[ $rc -ne 0 && "$out" == *"Unsupported distro"* ]]'

# Font package names + Gentoo atom translation.
check_font() {
    local pm="$1" want="$2"
    PKG_MANAGER="$pm"
    local got
    got="$(font_package_name)"
    ck "font package for $pm" '[[ "'"$got"'" == "'"$want"'" ]]'
}
check_font pacman ttf-jetbrains-mono
check_font dnf jetbrains-mono-fonts-all
check_font apt ""
check_font zypper jetbrains-mono-fonts
check_font apk font-jetbrains-mono
check_font xbps font-jetbrains-mono
check_font emerge media-fonts/jetbrains-mono
check_font eopkg font-jetbrains-mono-ttf

PKG_MANAGER=emerge
ck "gentoo zsh atom" '[[ "$(darky_pkg_name zsh)" == app-shells/zsh ]]'
ck "gentoo fish atom" '[[ "$(darky_pkg_name fish)" == app-shells/fish ]]'
ck "gentoo git atom" '[[ "$(darky_pkg_name git)" == dev-vcs/git ]]'
ck "gentoo fastfetch atom" '[[ "$(darky_pkg_name fastfetch)" == app-misc/fastfetch ]]'
ck "gentoo starship atom" '[[ "$(darky_pkg_name starship)" == app-misc/starship ]]'
ck "gentoo font atom" '[[ "$(darky_pkg_name jetbrains-mono-fonts-all)" == media-fonts/jetbrains-mono ]]'

# ── uninstall mirror: detection, query and removal dispatch ──
load_uninstall
while IFS=$'\t' read -r name fixture pm expected; do
    [ -n "$name" ] || continue
    PKG_MANAGER=""
    DARKY_OS_RELEASE="$ROOT/tests/fixtures/$fixture.os-release" detect_distro >/dev/null 2>&1
    ck "uninstall detects $name as $pm" '[[ "$PKG_MANAGER" == "'"$pm"'" ]]'
done < "$ROOT/tests/fixtures/matrix.tsv"

while IFS=$'\t' read -r pm bin expected; do
    [ -n "$pm" ] || continue
    newhome "uninstall-$pm"
    d="$(make_pkg_bin "$bin")"
    export PATH="$d:/usr/bin:/bin"
    PKG_MANAGER="$pm"
    DNF_CMD=dnf
    remove_pkg starship >/dev/null 2>&1
    ck "uninstall remove_pkg for $pm" 'grep -qxF "'"$expected"'" "$DARKY_TEST_LOG"'
    export PATH="$BASE_PATH"
done <<'EOF'
pacman	pacman	pacman -Rns --noconfirm starship
dnf	dnf	dnf remove -y starship
apt	apt	apt remove -y --autoremove starship
zypper	zypper	zypper --non-interactive remove starship
apk	apk	apk del starship
xbps	xbps-remove	xbps-remove -y starship
emerge	emerge	emerge --unmerge app-misc/starship
eopkg	eopkg	eopkg remove -y starship
EOF

# Optional: verify detection against the container's real os-release.
if [ -n "${DARKY_EXPECT_PM:-}" ]; then
    newhome real-os
    load_install
    unset DARKY_OS_RELEASE
    export PATH="$BASE_PATH"
    detect_distro >/dev/null 2>&1
    ck "real /etc/os-release -> $DARKY_EXPECT_PM" '[[ "$PKG_MANAGER" == "'"$DARKY_EXPECT_PM"'" ]]'
    load_uninstall
    PKG_MANAGER=""
    detect_distro >/dev/null 2>&1
    ck "uninstall real /etc/os-release -> $DARKY_EXPECT_PM" '[[ "$PKG_MANAGER" == "'"$DARKY_EXPECT_PM"'" ]]'
fi

finish
