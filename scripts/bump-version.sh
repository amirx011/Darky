#!/usr/bin/env bash
# Update Darky's version everywhere it is recorded. Usage: scripts/bump-version.sh 0.3.0
set -euo pipefail

if [ $# -ne 1 ] || ! [[ "$1" =~ ^[0-9]+\.[0-9]+\.[0-9]+([.-][0-9A-Za-z.-]+)?$ ]]; then
    echo "Usage: scripts/bump-version.sh <version>   (for example 0.3.0)" >&2
    exit 2
fi

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
NEW="$1"

python3 - "$ROOT" "$NEW" <<'PY'
import pathlib
import re
import sys

root = pathlib.Path(sys.argv[1])
new = sys.argv[2]

def sub(rel, pattern, replacement, count=0, flags=re.M):
    path = root / rel
    text = path.read_text(encoding="utf-8")
    updated, n = re.subn(pattern, replacement, text, count=count, flags=flags)
    if n == 0:
        raise SystemExit(f"bump-version: pattern not found in {rel}: {pattern}")
    path.write_text(updated, encoding="utf-8")

(root / "VERSION").write_text(new + "\n", encoding="utf-8")

for rel in [
    "crates/darky-app/Cargo.toml",
    "crates/darky-core/Cargo.toml",
    "crates/darky-term/Cargo.toml",
    "crates/darky-render/Cargo.toml",
    "crates/darky-legacy/Cargo.toml",
]:
    sub(rel, r'^version\s*=\s*"[^"]+"', f'version = "{new}"', count=1)

for package in ["darky", "darky-core", "darky-term", "darky-render", "darky-legacy"]:
    sub(
        "Cargo.lock",
        rf'(name = "{re.escape(package)}"\nversion = ")[^"]+(")',
        rf'\g<1>{new}\g<2>',
        count=1,
    )

sub("packaging/arch/PKGBUILD", r'^pkgver=.*$', f'pkgver={new}', count=1)
sub("packaging/arch/PKGBUILD", r'/refs/tags/v[^/]+\.tar\.gz', f'/refs/tags/v{new}.tar.gz')
sub("packaging/arch/.SRCINFO", r'^(\tpkgver = ).*$', rf'\g<1>{new}', count=1)
sub("packaging/arch/.SRCINFO", r'darky-[^/\s]+\.tar\.gz::', f'darky-{new}.tar.gz::')
sub("packaging/arch/.SRCINFO", r'/refs/tags/v[^/]+\.tar\.gz', f'/refs/tags/v{new}.tar.gz')
sub(
    "packaging/common/dev.darky.Darky.metainfo.xml",
    r'<release version="[^"]+"',
    f'<release version="{new}"',
    count=1,
)
print(f"Updated Darky version metadata to {new}")
PY
