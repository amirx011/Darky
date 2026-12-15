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
import json
import pathlib
import re
import sys

root = pathlib.Path(sys.argv[1])
new = sys.argv[2]

def update_json(rel, keys):
    path = root / rel
    document = json.loads(path.read_text(encoding="utf-8"))
    data = document
    for key in keys[:-1]:
        data = data[key]
    data[keys[-1]] = new
    path.write_text(json.dumps(document, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")

def sub(rel, pattern, replacement, count=0, flags=re.M):
    path = root / rel
    text = path.read_text(encoding="utf-8")
    updated, n = re.subn(pattern, replacement, text, count=count, flags=flags)
    if n == 0:
        raise SystemExit(f"bump-version: pattern not found in {rel}: {pattern}")
    path.write_text(updated, encoding="utf-8")

update_json("package.json", ["version"])
update_json("package-lock.json", ["version"])
update_json("package-lock.json", ["packages", "", "version"])
update_json("src-tauri/tauri.conf.json", ["version"])

sub("src-tauri/Cargo.toml", r'^version\s*=\s*"[^"]+"', f'version = "{new}"', count=1)
sub("crates/darky-core/Cargo.toml", r'^version\s*=\s*"[^"]+"', f'version = "{new}"', count=1)
sub("crates/darky-legacy/Cargo.toml", r'^version\s*=\s*"[^"]+"', f'version = "{new}"', count=1)
sub("src-tauri/Cargo.lock", r'(name = "darky"\nversion = ")[^"]+(")', rf'\g<1>{new}\g<2>', count=1)
sub("src-tauri/Cargo.lock", r'(name = "darky-core"\nversion = ")[^"]+(")', rf'\g<1>{new}\g<2>', count=1)
sub("crates/darky-core/Cargo.lock", r'(name = "darky-core"\nversion = ")[^"]+(")', rf'\g<1>{new}\g<2>', count=1)
sub("crates/darky-legacy/Cargo.lock", r'(name = "darky-legacy"\nversion = ")[^"]+(")', rf'\g<1>{new}\g<2>', count=1)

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
