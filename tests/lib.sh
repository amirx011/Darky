#!/usr/bin/env bash
# Darky headless test helpers. All tests run against a throwaway $HOME and
# fake desktop/terminal/package-manager binaries — never the real system.
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
LEGACY="$ROOT/legacy"
TEST_TMP="$(mktemp -d "${TMPDIR:-/tmp}/darky-tests.XXXXXX")"
export TEST_TMP ROOT LEGACY
trap 'rm -rf "$TEST_TMP"' EXIT

fails=0
ck() {
    if eval "$2"; then
        echo "ok: $1"
    else
        echo "FAIL: $1"
        fails=$((fails + 1))
    fi
}

newhome() {
    local H="$TEST_TMP/home-$1"
    rm -rf "$H"
    mkdir -p "$H"
    export HOME="$H"
    export DARKY_TEST_LOG="$H/test.log"
    : > "$DARKY_TEST_LOG"
}

# Source install.sh without running parse_args/main (last two lines).
load_install() {
    source <(head -n -2 "$LEGACY/install.sh")
    source "$LEGACY/darky-state.sh"
    SCRIPT_DIR="$LEGACY"
}

# Source uninstall.sh without running main (last line).
load_uninstall() {
    source <(head -n -1 "$LEGACY/uninstall.sh")
    source "$LEGACY/darky-state.sh"
    SCRIPT_DIR="$LEGACY"
}

# Build a temp bin dir with only the named terminal/desktop fakes plus common
# helpers. Usage: make_fakebin <dir> <binary>...
make_fakebin() {
    local dir="$1"; shift
    rm -rf "$dir"
    mkdir -p "$dir"
    local b
    for b in "$@"; do
        if [ -f "$ROOT/tests/fakebin/$b" ]; then
            cp "$ROOT/tests/fakebin/$b" "$dir/$b"
            chmod +x "$dir/$b"
        fi
    done
    echo "$dir"
}

finish() {
    echo "FAILS=$fails"
    exit "$fails"
}
