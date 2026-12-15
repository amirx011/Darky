#!/usr/bin/env bash
# Run every Darky headless test. No root, no real $HOME, no network.
set -u
cd "$(dirname "${BASH_SOURCE[0]}")/.."

status=0
for t in tests/test-*.sh; do
    echo ""
    echo "━━━ $t ━━━"
    if ! bash "$t"; then
        status=1
    fi
done
exit "$status"
