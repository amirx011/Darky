#!/usr/bin/env python3
"""Build the bundled Termux runtime assets used by Darky's Android APK.

Darky embeds the official Termux bootstrap plus the host-side proot runtime
(proot, libtalloc and libandroid-shmem). All artifacts are pinned by version
and SHA-256 so builds are reproducible and license obligations stay auditable.

The script downloads missing artifacts into a cache directory, verifies every
checksum (including cached files), and writes per-ABI APK assets:

    <out>/<abi>/bootstrap.zip
    <out>/<abi>/runtime.zip
    <out>/<abi>/version

Only aarch64 and x86_64 are supported because those are the ABIs for which
Darky pins verified bootstrap/proot artifacts.
"""

from __future__ import annotations

import argparse
import hashlib
import io
import os
import pathlib
import shutil
import sys
import tarfile
import tempfile
import urllib.parse
import urllib.request
import zipfile
from dataclasses import dataclass

BOOTSTRAP_RELEASE = "bootstrap-2026.12.13-r1+apt.android-7"
# Bump this revision whenever Darky changes runtime overrides written by the
# Android app (scripts, am wrappers, shell integration) so existing installs
# re-extract the bundled prefix on upgrade.
DARKY_RUNTIME_REVISION = 1
BOOTSTRAP_VERSION = f"darky-termux-{DARKY_RUNTIME_REVISION}+{BOOTSTRAP_RELEASE}"
BOOTSTRAP_BASE_URL = (
    "https://github.com/termux/termux-packages/releases/download/"
    + urllib.parse.quote(BOOTSTRAP_RELEASE, safe="")
)

DEB_BASE_URL = "https://packages-cf.termux.dev/apt/termux-main/pool/main"
DEB_DIRS = {
    "libandroid-shmem": "liba/libandroid-shmem",
    "libtalloc": "libt/libtalloc",
    "proot": "p/proot",
}

BOOTSTRAP_SHA256 = {
    "aarch64": "0a8e54d74183e906585d81e00fb12366b0ded42deb1ff19d43ca3250cb5d1639",
    "x86_64": "bc203962f5e4ce5d2874ad4ec8cbec645b1de46fd2c6d638e6cfa4384edde51b",
}

DEB_SHA256 = {
    "aarch64": {
        "libandroid-shmem": "0da3a24d558b93c92bcf8d611e0826a99ff96e396b148e6cdf33b47c47c57ff6",
        "libtalloc": "556591f43bb773ad8777e1a29522640866a55f95dab71914418b94a8c58ad5a7",
        "proot": "da329490a50b9708d3be17357013cb3cd1c20b84c1849b51d437cb19ea2b1439",
    },
    "x86_64": {
        "libandroid-shmem": "ffa9e4c87467b158b148d0ff92dda796aa038276c2075af3269cdcdb06f25797",
        "libtalloc": "b8c6d95f20075dc1f9ec6573575b2444e8d526e48e0d8d6d5cf4e071e6e06530",
        "proot": "34ffe5451db21351365202c4932b0713d668628c34aad4a04046fe2dacc9e388",
    },
}

DEB_VERSIONS = {
    "libandroid-shmem": "0.7",
    "libtalloc": "2.5.0",
    "proot": "5.1.107.105",
}

DEB_ORDER = ("proot", "libtalloc", "libandroid-shmem")
SUPPORTED_ABIS = ("aarch64", "x86_64")
TERMUX_GUEST_PREFIX = "data/data/com.termux/files/usr/"
_NOTICE_NAME = "share/doc/termux-darky/NOTICE.txt"
_ARTIFACTS_NAME = "share/doc/termux-darky/artifacts.txt"
_ZIP_EPOCH = (1980, 1, 1, 0, 0, 0)


@dataclass(frozen=True)
class Artifact:
    name: str
    url: str
    sha256: str
    path: pathlib.Path


def bootstrap_artifact(abi: str, cache: pathlib.Path) -> Artifact:
    return Artifact(
        name=f"bootstrap-{abi}.zip",
        url=f"{BOOTSTRAP_BASE_URL}/bootstrap-{abi}.zip",
        sha256=BOOTSTRAP_SHA256[abi],
        path=cache / f"bootstrap-{abi}.zip",
    )


def deb_artifact(abi: str, package: str, cache: pathlib.Path) -> Artifact:
    version = DEB_VERSIONS[package]
    url = (
        f"{DEB_BASE_URL}/{DEB_DIRS[package]}/"
        f"{package}_{version}_{abi}.deb"
    )
    return Artifact(
        name=f"{package}.deb",
        url=url,
        sha256=DEB_SHA256[abi][package],
        path=cache / f"debs-{abi}" / f"{package}.deb",
    )


def sha256_file(path: pathlib.Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def fetch_verified(artifact: Artifact, offline: bool) -> None:
    if artifact.path.is_file():
        actual = sha256_file(artifact.path)
        if actual != artifact.sha256:
            if offline:
                raise SystemExit(
                    f"android-termux: checksum mismatch for cached {artifact.path}: "
                    f"expected {artifact.sha256}, got {actual}"
                )
            print(
                f"android-termux: cached {artifact.path} has wrong checksum; re-downloading",
                file=sys.stderr,
            )
            artifact.path.unlink()
        else:
            return
    if offline:
        raise SystemExit(
            f"android-termux: missing cached artifact {artifact.path} ({artifact.url})"
        )
    artifact.path.parent.mkdir(parents=True, exist_ok=True)
    tmp = artifact.path.with_name(artifact.path.name + ".download")
    print(f"android-termux: downloading {artifact.url}", file=sys.stderr)
    request = urllib.request.Request(
        artifact.url,
        headers={"User-Agent": "Darky-Android-Build/1.0"},
    )
    digest = hashlib.sha256()
    try:
        with urllib.request.urlopen(request, timeout=120) as response, tmp.open("wb") as out:
            while True:
                chunk = response.read(1024 * 1024)
                if not chunk:
                    break
                digest.update(chunk)
                out.write(chunk)
        actual = digest.hexdigest()
        if actual != artifact.sha256:
            raise SystemExit(
                f"android-termux: checksum mismatch for {artifact.url}: "
                f"expected {artifact.sha256}, got {actual}"
            )
        tmp.replace(artifact.path)
    except BaseException:
        tmp.unlink(missing_ok=True)
        raise


def read_ar_member(deb_path: pathlib.Path, wanted_prefix: str) -> bytes:
    """Return the first ar member whose name starts with wanted_prefix."""
    with deb_path.open("rb") as handle:
        if handle.read(8) != b"!<arch>\n":
            raise ValueError(f"{deb_path} is not an ar archive")
        while True:
            header = handle.read(60)
            if not header:
                break
            if len(header) != 60:
                raise ValueError(f"truncated ar header in {deb_path}")
            name = header[:16].decode("ascii", errors="replace").strip().rstrip("/")
            size_field = header[48:58].decode("ascii", errors="replace").strip()
            if not size_field:
                raise ValueError(f"invalid ar size field in {deb_path}")
            size = int(size_field)
            data = handle.read(size)
            if len(data) != size:
                raise ValueError(f"truncated ar member {name} in {deb_path}")
            if size % 2:
                handle.read(1)
            if name.startswith(wanted_prefix):
                return data
    raise ValueError(f"{deb_path} has no {wanted_prefix} member")


def zip_info(name: str, mode: int) -> zipfile.ZipInfo:
    info = zipfile.ZipInfo(name, date_time=_ZIP_EPOCH)
    info.compress_type = zipfile.ZIP_DEFLATED
    info.create_system = 3  # Unix, so unix_mode()/permissions are preserved.
    file_type = 0o120000 if (mode & 0o170000) == 0o120000 else 0o100000
    info.external_attr = ((file_type | (mode & 0o777)) << 16)
    return info


def add_runtime_members(
    zf: zipfile.ZipFile,
    seen: set[str],
    artifact: Artifact,
) -> None:
    data = read_ar_member(artifact.path, "data.tar")
    with tarfile.open(fileobj=io.BytesIO(data), mode="r:*") as tar:
        for member in tar.getmembers():
            raw = member.name
            if raw.startswith("./"):
                raw = raw[2:]
            prefix_index = raw.find(TERMUX_GUEST_PREFIX)
            if prefix_index != -1:
                raw = raw[prefix_index + len(TERMUX_GUEST_PREFIX) :]
            elif raw.startswith(TERMUX_GUEST_PREFIX):
                raw = raw[len(TERMUX_GUEST_PREFIX) :]
            elif not raw.startswith(TERMUX_GUEST_PREFIX) and member.name.startswith("./"):
                # Debian packages from Termux use ./data/data/com.termux/files/usr/...
                continue
            raw = raw.lstrip("/")
            if not raw or raw.startswith("..") or "/../" in raw:
                continue
            if member.isdir():
                continue
            if member.issym():
                link = member.linkname
                if not link or link.startswith("/"):
                    raise ValueError(f"unsafe symlink in {artifact.name}: {raw} -> {link}")
                if raw in seen:
                    continue
                info = zip_info(raw, 0o120777)
                zf.writestr(info, link.encode("utf-8"))
                seen.add(raw)
                continue
            if not member.isfile():
                continue
            if raw in seen:
                continue
            source = tar.extractfile(member)
            if source is None:
                continue
            content = source.read()
            mode = 0o755 if member.mode & 0o111 else 0o644
            info = zip_info(raw, mode)
            zf.writestr(info, content)
            seen.add(raw)


def build_runtime_zip(
    abi: str,
    artifacts: list[Artifact],
    notice_path: pathlib.Path,
    dest: pathlib.Path,
) -> None:
    dest.parent.mkdir(parents=True, exist_ok=True)
    tmp = dest.with_name(dest.name + ".tmp")
    tmp.unlink(missing_ok=True)
    notice = notice_path.read_text(encoding="utf-8")
    artifact_lines = [f"ABI: {abi}", f"Bootstrap release: {BOOTSTRAP_RELEASE}"]
    for artifact in artifacts:
        artifact_lines.append(
            f"{artifact.name}: {artifact.url} sha256={artifact.sha256}"
        )
    artifacts_text = "\n".join(artifact_lines) + "\n"
    with zipfile.ZipFile(tmp, "w", compression=zipfile.ZIP_DEFLATED) as zf:
        seen: set[str] = set()
        for artifact in artifacts:
            if artifact.name.startswith("bootstrap-"):
                continue
            add_runtime_members(zf, seen, artifact)
        zf.writestr(zip_info(_NOTICE_NAME, 0o644), notice.encode("utf-8"))
        zf.writestr(zip_info(_ARTIFACTS_NAME, 0o644), artifacts_text.encode("utf-8"))
    tmp.replace(dest)


def stage_abi(
    abi: str,
    out_dir: pathlib.Path,
    cache: pathlib.Path,
    notice_path: pathlib.Path,
    offline: bool,
) -> None:
    bootstrap = bootstrap_artifact(abi, cache)
    debs = [deb_artifact(abi, package, cache) for package in DEB_ORDER]
    artifacts = [bootstrap, *debs]
    for artifact in artifacts:
        fetch_verified(artifact, offline)

    abi_dir = out_dir / abi
    if abi_dir.exists():
        shutil.rmtree(abi_dir)
    abi_dir.mkdir(parents=True)
    target = abi_dir / "bootstrap.zip"
    tmp = target.with_name(target.name + ".tmp")
    shutil.copyfile(bootstrap.path, tmp)
    tmp.replace(target)
    runtime_zip = abi_dir / "runtime.zip"
    build_runtime_zip(abi, artifacts, notice_path, runtime_zip)
    runtime_digest = sha256_file(runtime_zip)
    # Include a digest of the generated runtime so any change to Darky's
    # runtime overlays forces the app to re-extract the bundled prefix.
    version = f"{BOOTSTRAP_VERSION}+r{runtime_digest[:16]}"
    (abi_dir / "version").write_text(version + "\n", encoding="utf-8")
    print(
        f"android-termux: staged {abi} "
        f"(bootstrap {target.stat().st_size} bytes, "
        f"runtime {runtime_zip.stat().st_size} bytes, version {version})",
        file=sys.stderr,
    )


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--abi",
        action="append",
        choices=(*SUPPORTED_ABIS, "all"),
        help="Termux ABI to stage (repeatable; default: all supported)",
    )
    parser.add_argument(
        "--out",
        required=True,
        type=pathlib.Path,
        help="output directory receiving <abi>/{bootstrap.zip,runtime.zip,version}",
    )
    parser.add_argument(
        "--cache",
        type=pathlib.Path,
        default=pathlib.Path(
            os.environ.get(
                "DARKY_TERMUX_CACHE",
                pathlib.Path.home() / ".cache" / "darky" / "termux",
            )
        ),
        help="artifact cache (default: $DARKY_TERMUX_CACHE or ~/.cache/darky/termux)",
    )
    parser.add_argument(
        "--notice",
        type=pathlib.Path,
        default=pathlib.Path(__file__).resolve().parent.parent
        / "packaging/termux/NOTICE.txt",
        help="third-party notice embedded in runtime.zip",
    )
    parser.add_argument(
        "--offline",
        action="store_true",
        help="never download; fail if a pinned artifact is missing",
    )
    args = parser.parse_args(argv)

    abis: list[str]
    if not args.abi or "all" in args.abi:
        abis = list(SUPPORTED_ABIS)
    else:
        abis = list(dict.fromkeys(args.abi))
    notice = args.notice.resolve()
    if not notice.is_file():
        parser.error(f"notice file not found: {notice}")
    cache = args.cache.resolve()
    out = args.out.resolve()
    for abi in abis:
        stage_abi(abi, out, cache, notice, args.offline)
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
