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
import datetime
import pathlib
import re
import sys

root = pathlib.Path(sys.argv[1])
new = sys.argv[2]
today = datetime.date.today().isoformat()

files = {}


def read(rel):
    if rel not in files:
        files[rel] = (root / rel).read_text(encoding="utf-8")
    return files[rel]


def write(rel, text):
    files[rel] = text


def sub(rel, pattern, replacement, count=0, flags=re.M):
    text = read(rel)
    updated, n = re.subn(pattern, replacement, text, count=count, flags=flags)
    if n == 0:
        raise SystemExit(f"bump-version: pattern not found in {rel}: {pattern}")
    write(rel, updated)


write("VERSION", new + "\n")

for rel in [
    "crates/darky-app/Cargo.toml",
    "crates/darky-core/Cargo.toml",
    "crates/darky-term/Cargo.toml",
    "crates/darky-render/Cargo.toml",
    "crates/darky-legacy/Cargo.toml",
]:
    sub(rel, r'^version\s*=\s*"[^"]+"', f'version = "{new}"', count=1)

for rel in [
    "crates/darky-app/Cargo.toml",
    "crates/darky-render/Cargo.toml",
    "crates/darky-legacy/Cargo.toml",
]:
    sub(
        rel,
        r'(darky-(?:core|term|render)\s*=\s*\{[^}]*version\s*=\s*")[^"]+(")',
        rf'\g<1>{new}\g<2>',
    )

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
sub("packaging/alpine/APKBUILD", r'^pkgver=.*$', f'pkgver={new}', count=1)
sub("packaging/void/template", r'^version=.*$', f'version={new}', count=1)
sub("packaging/solus/package.yml", r'^version\s*:.*$', f'version    : {new}', count=1)
sub(
    "packaging/solus/package.yml",
    r'/refs/tags/v[^/]+\.tar\.gz',
    f'/refs/tags/v{new}.tar.gz',
)
sub(
    "packaging/nix/package.nix",
    r'^(\s*version\s*=\s*)"[^"]+"',
    rf'\g<1>"{new}"',
    count=1,
)

meta_rel = "packaging/common/dev.darky.Darky.metainfo.xml"
meta = read(meta_rel)
if not re.search(r'<release\b[^>]*\bversion="' + re.escape(new) + r'"', meta):
    match = re.search(r'(?m)^([ \t]*)<release\b', meta)
    if not match:
        raise SystemExit(f"bump-version: no <release> entry in {meta_rel}")
    indent = match.group(1)
    block = (
        f'{indent}<release version="{new}" date="{today}">\n'
        f"{indent}  <description>\n"
        f"{indent}    <p>Darky {new}.</p>\n"
        f"{indent}  </description>\n"
        f"{indent}</release>\n"
    )
    write(meta_rel, meta[: match.start()] + block + meta[match.start() :])

sub("docs/DARKY-SKILL.md", r'^(\s*version:\s*).*$', rf'\g<1>{new}', count=1)
sub("docs/DARKY-SKILL.md", r'^(\s*updated:\s*).*$', rf'\g<1>{today}', count=1)

gentoo_dir = root / "packaging/gentoo"
ebuilds = sorted(gentoo_dir.glob("darky-*.ebuild"))
if len(ebuilds) != 1:
    raise SystemExit(
        f"bump-version: expected one packaging/gentoo/darky-*.ebuild, found {len(ebuilds)}"
    )
old_ebuild = ebuilds[0]
new_ebuild = gentoo_dir / f"darky-{new}.ebuild"
if old_ebuild != new_ebuild and new_ebuild.exists():
    raise SystemExit(f"bump-version: {new_ebuild} already exists")

# Everything validated and staged in memory; only now touch the tree.
for rel, text in files.items():
    path = root / rel
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf-8")

if old_ebuild != new_ebuild:
    old_ebuild.rename(new_ebuild)

print(f"Updated Darky version metadata to {new}")
print(
    "Reminder: refresh source checksums in packaging/alpine/APKBUILD, "
    "packaging/void/template, packaging/solus/package.yml, "
    "packaging/arch/PKGBUILD and packaging/arch/.SRCINFO once the new "
    "tag archive exists."
)
PY
