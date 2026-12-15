#!/usr/bin/env bash
# Darky headless test helpers. All tests run against a throwaway $HOME and
# fake desktop/terminal/package-manager binaries — never the real system.
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
LEGACY="$ROOT/legacy"
TEST_TMP="$(mktemp -d "${TMPDIR:-/tmp}/darky-tests.XXXXXX")"
export TEST_TMP ROOT LEGACY
trap 'rm -rf "$TEST_TMP"' EXIT

# The legacy ecosystem is a Rust binary. Tests invoke the compiled binary's
# hidden `__test` helpers (or its user-facing CLI) against throwaway $HOME.
export BIN="${DARKY_LEGACY_BIN:-$ROOT/crates/darky-legacy/target/release/darky-legacy}"
if [ ! -x "$BIN" ]; then
    cargo build --release --manifest-path "$ROOT/crates/darky-legacy/Cargo.toml" --quiet >/dev/null 2>&1 || true
fi
export DARKY_LEGACY_BIN="$BIN"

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
    # CI runners can pre-set XDG_* vars outside the throwaway HOME; keep every
    # XDG lookup inside the temp home so tests are isolated there too.
    export XDG_CONFIG_HOME="$H/.config"
    export XDG_DATA_HOME="$H/.local/share"
    export XDG_CACHE_HOME="$H/.cache"
    export XDG_STATE_HOME="$H/.local/state"
    export DARKY_TEST_LOG="$H/test.log"
    : > "$DARKY_TEST_LOG"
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
