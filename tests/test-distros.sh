#!/usr/bin/env bash
# Distro detection and package manager dispatch across the supported
# families. Exercises the compiled Rust binary; works inside minimal distro
# containers where only bash/coreutils/awk are available.
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"

BASE_PATH="$ROOT/tests/fakebin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin"
export PATH="$BASE_PATH"

BIN="${DARKY_LEGACY_BIN:-}"
if [ -z "$BIN" ]; then
    BIN="$ROOT/crates/darky-legacy/target/release/darky-legacy"
    if [ ! -x "$BIN" ]; then
        cargo build --release --manifest-path "$ROOT/crates/darky-legacy/Cargo.toml" --quiet >/dev/null 2>&1 || true
    fi
fi
if [ ! -x "$BIN" ]; then
    echo "SKIP: darky-legacy binary not built (set DARKY_LEGACY_BIN or run cargo build)"
    finish
fi

last_line() {
    local line="" last=""
    while IFS= read -r line || [ -n "$line" ]; do
        last="$line"
    done
    printf '%s' "$last"
}

contains_line() {
    local needle="$1" file="$2" line
    while IFS= read -r line || [ -n "$line" ]; do
        [ "$line" = "$needle" ] && return 0
    done < "$file"
    return 1
}

make_pkg_bin() {
    local bin="$1" dir="$TEST_TMP/bin-pkg-$1"
    rm -rf "$dir"
    mkdir -p "$dir"
    cat > "$dir/$bin" <<'EOF'
#!/bin/sh
name="${0##*/}"
echo "$name $*" >> "${DARKY_TEST_LOG:-/dev/null}"
exit 0
EOF
    chmod +x "$dir/$bin"
    cat > "$dir/sudo" <<'EOF'
#!/bin/sh
exec "$@"
EOF
    chmod +x "$dir/sudo"
    if [ "$bin" = "apt" ]; then
        cp "$dir/apt" "$dir/apt-get"
    fi
    printf '%s' "$dir"
}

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

# ── install: fixture -> package manager + install dispatch ──
while IFS=$'\t' read -r name fixture pm expected; do
    [ -n "$name" ] || continue
    newhome "install-$name"
    bin="$(manager_for_bin "$pm")"
    d="$(make_pkg_bin "$bin")"
    export PATH="$d:$BASE_PATH"
    detected="$(DARKY_OS_RELEASE="$ROOT/tests/fixtures/$fixture.os-release" "$BIN" __distro-detect 2>/dev/null | last_line)"
    ck "$name detected as $pm" '[[ "'"$detected"'" == "'"$pm"'" ]]'
    "$BIN" __install-pkg "$detected" fastfetch >/dev/null 2>&1; rc=$?
    ck "$name installs via $bin" '[[ $rc -eq 0 ]] && contains_line "'"$expected"'" "$DARKY_TEST_LOG"'
    export PATH="$BASE_PATH"
done < "$ROOT/tests/fixtures/matrix.tsv"

# NixOS records missing packages instead of touching the system.
newhome install-nixos
detected="$(DARKY_OS_RELEASE="$ROOT/tests/fixtures/nixos.os-release" "$BIN" __distro-detect 2>/dev/null | last_line)"
ck "nixos detected as nix" '[[ "'"$detected"'" == "nix" ]]'
"$BIN" __install-pkg nix fastfetch >/dev/null 2>&1; rc=$?
ck "nixos records missing package" '[[ $rc -eq 1 ]]'

# Unsupported distro exits non-zero.
out="$(DARKY_OS_RELEASE="$ROOT/tests/fixtures/qubes.os-release" "$BIN" __distro-detect 2>&1)"; rc=$?
ck "qubes is unsupported" '[[ $rc -ne 0 && "$out" == *"Unsupported distro"* ]]'

# Font package names + Gentoo atom translation.
check_font() {
    local pm="$1" want="$2" got
    got="$("$BIN" __font-pkg "$pm")"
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

ck "gentoo zsh atom" '[[ "$("$BIN" __pkg-name emerge zsh)" == app-shells/zsh ]]'
ck "gentoo fish atom" '[[ "$("$BIN" __pkg-name emerge fish)" == app-shells/fish ]]'
ck "gentoo git atom" '[[ "$("$BIN" __pkg-name emerge git)" == dev-vcs/git ]]'
ck "gentoo fastfetch atom" '[[ "$("$BIN" __pkg-name emerge fastfetch)" == app-misc/fastfetch ]]'
ck "gentoo starship atom" '[[ "$("$BIN" __pkg-name emerge starship)" == app-misc/starship ]]'
ck "gentoo font atom" '[[ "$("$BIN" __pkg-name emerge jetbrains-mono-fonts-all)" == media-fonts/jetbrains-mono ]]'

# Void xbps-query -l output uses "ii pkg-version_rev description" lines.
newhome xbps-installed
ck "xbps installed package parsed from -l" 'FAKE_XBPS_LIST="ii  starship-1.21.2_1  The minimal, blazing-fast prompt" "$BIN" __pkg-installed xbps starship >/dev/null 2>&1'
ck "xbps installed hyphenated package parsed" 'FAKE_XBPS_LIST="ii  jetbrains-mono-2.304_1  Font" "$BIN" __pkg-installed xbps jetbrains-mono >/dev/null 2>&1'
ck "xbps only lines with ii count as installed" '! FAKE_XBPS_LIST="un  starship-1.21.2_1  removed" "$BIN" __pkg-installed xbps starship >/dev/null 2>&1'
ck "xbps exact package name is required" '! FAKE_XBPS_LIST="ii  starship-git-1.0_1  git build" "$BIN" __pkg-installed xbps starship >/dev/null 2>&1'
ck "xbps query uses package manager list" 'grep -q "^xbps-query -l$" "$DARKY_TEST_LOG"'

# ── uninstall mirror: detection + removal dispatch ──
while IFS=$'\t' read -r name fixture pm expected; do
    [ -n "$name" ] || continue
    newhome "detect-$name"
    bin="$(manager_for_bin "$pm")"
    d="$(make_pkg_bin "$bin")"
    detected="$(PATH="$d:$BASE_PATH" DARKY_OS_RELEASE="$ROOT/tests/fixtures/$fixture.os-release" "$BIN" __distro-detect 2>/dev/null | last_line)"
    ck "uninstall detects $name as $pm" '[[ "'"$detected"'" == "'"$pm"'" ]]'
done < "$ROOT/tests/fixtures/matrix.tsv"

while IFS=$'\t' read -r pm bin expected; do
    [ -n "$pm" ] || continue
    newhome "uninstall-$pm"
    d="$(make_pkg_bin "$bin")"
    export PATH="$d:/usr/bin:/bin"
    "$BIN" __remove-pkg "$pm" starship >/dev/null 2>&1
    ck "uninstall remove_pkg for $pm" 'contains_line "'"$expected"'" "$DARKY_TEST_LOG"'
    export PATH="$BASE_PATH"
done <<'EOF'
pacman	pacman	pacman -Rns --noconfirm starship
dnf	dnf	dnf remove -y starship
apt	apt	apt remove -y starship
zypper	zypper	zypper --non-interactive remove starship
apk	apk	apk del starship
xbps	xbps-remove	xbps-remove -y starship
emerge	emerge	emerge --unmerge app-misc/starship
eopkg	eopkg	eopkg remove -y starship
EOF

if [ -n "${DARKY_EXPECT_PM:-}" ] && [ -r /etc/os-release ]; then
    newhome real-os
    export PATH="$BASE_PATH"
    unset DARKY_OS_RELEASE
    detected="$("$BIN" __distro-detect 2>/dev/null | last_line)"
    ck "real /etc/os-release -> $DARKY_EXPECT_PM" '[[ "'"$detected"'" == "'"$DARKY_EXPECT_PM"'" ]]'
fi

finish
