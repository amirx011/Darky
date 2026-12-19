#!/usr/bin/env python3
"""Build the bundled Debian 13 guest rootfs and proot runtime assets.

Darky embeds an official Debian 13 (trixie) minimal root filesystem and a
host-side runtime (proot, talloc and a vendored shared-memory shim). Both
base image and source archives are pinned by digest/checksum so builds are
reproducible and license obligations stay auditable.

The script stages per-ABI APK assets:

    <out>/<abi>/rootfs.zip
    <out>/<abi>/runtime.zip
    <out>/<abi>/version

Only aarch64 and x86_64 are supported. Downloads and all base/runtime build
outputs are cached under DARKY_ANDROID_CACHE (default
~/.cache/darky/android). With --offline the script never touches the network
or invokes package/source downloads; it only uses verified cached artifacts.
"""

from __future__ import annotations

import argparse
import hashlib
import os
import pathlib
import shutil
import stat
import subprocess
import sys
import tarfile
import tempfile
import zipfile
from dataclasses import dataclass

ROOT = pathlib.Path(__file__).resolve().parent.parent
SUPPORTED_ABIS = ("aarch64", "x86_64")
DEBIAN_ARCH = {"aarch64": "arm64", "x86_64": "amd64"}
DEBIAN_RELEASE = "13"
DEBIAN_CODENAME = "trixie"
DEBIAN_ARCHIVE = "http://deb.debian.org/debian"
DEBIAN_SECURITY_ARCHIVE = "http://deb.debian.org/debian-security"
# Multi-architecture manifest list digest of docker.io/library/debian:13-slim.
BASE_IMAGE = (
    "docker.io/library/debian@"
    "sha256:353279db7fe205451ab3aaf24621c31ce51c344b72fc8a1e9e8003dc03833747"
)
ROOTFS_FORMAT_REVISION = 2
RUNTIME_REVISION = 5
HELPER_REVISION = 1
# The host-side proot used to prepare a freshly exported Debian base is built
# from the same pinned sources as the Android runtime. Ubuntu 24.04's proot
# 5.1.0 does not translate faccessat2(2), which dpkg and newer glibc call on
# arm64 guests.
HOST_PROOT_REVISION = 2
PROOT_VERSION = "5.4.0"
PROOT_URL = f"https://github.com/proot-me/proot/archive/refs/tags/v{PROOT_VERSION}.tar.gz"
PROOT_SHA256 = "29248aac2a7ce10c3bd5ee5602742ec33b2532310ff9cf73b79f3c133e5a5f68"
TALLOC_VERSION = "2.4.3"
TALLOC_URL = f"https://download.samba.org/pub/talloc/talloc-{TALLOC_VERSION}.tar.gz"
TALLOC_SHA256 = "dc46c40b9f46bb34dd97fe41f548b0e8b247b77a918576733c528e83abd854dd"
BASE_PACKAGES = (
    "bash",
    "coreutils",
    "apt",
    "ca-certificates",
    "debian-archive-keyring",
    "curl",
    "git",
    "less",
    "nano",
    "procps",
)
_ZIP_EPOCH = (1980, 1, 1, 0, 0, 0)
_DEFAULT_CACHE = pathlib.Path.home() / ".cache" / "darky" / "android"

APT_SOURCES = f"""Types: deb
URIs: {DEBIAN_ARCHIVE}
Suites: {DEBIAN_CODENAME} {DEBIAN_CODENAME}-updates
Components: main
Signed-By: /usr/share/keyrings/debian-archive-keyring.pgp

Types: deb
URIs: {DEBIAN_SECURITY_ARCHIVE}
Suites: {DEBIAN_CODENAME}-security
Components: main
Signed-By: /usr/share/keyrings/debian-archive-keyring.pgp
"""

APT_CONF = """APT::Sandbox::User "root";
Acquire::Retries "3";
DPkg::Options { "--force-confdef"; "--force-confold"; };
DPkg::Post-Invoke { "/usr/local/sbin/darky-dpkg-hook"; };
"""

POLICY_RC_D = """#!/bin/sh
exit 101
"""

DPKG_HOOK_SH = r"""#!/bin/sh
# Darky: keep the zsh OSC 7 hook included after apt/dpkg installs or upgrades.
zshrc=/etc/zsh/zshrc
hook_dir=/etc/zsh/zshrc.d
hook="$hook_dir/00-darky-osc7.zsh"
if [ -f "$zshrc" ] && ! grep -q 'Darky shell integration' "$zshrc"; then
  {
    printf '\n# Darky shell integration: 00-darky-osc7.zsh\n'
    printf 'for __darky_hook in /etc/zsh/zshrc.d/*.zsh; do\n'
    printf '  [ -r "$__darky_hook" ] && source "$__darky_hook"\n'
    printf 'done\n'
    printf 'unset __darky_hook\n'
  } >>"$zshrc"
fi
if [ -d "$hook_dir" ] && [ ! -e "$hook" ]; then
  cat >"$hook" <<'ZSH'
# Darky: report the guest working directory via OSC 7.
__darky_osc7() {
  printf '\033]7;file://%s\033\\' "$PWD"
}
autoload -Uz add-zsh-hook 2>/dev/null && add-zsh-hook precmd __darky_osc7
ZSH
fi
exit 0
"""

OSC7_SH = r"""# Darky: report the guest working directory via OSC 7.
__darky_osc7() {
  printf '\033]7;file://%s\033\\' "$PWD"
}
if [ -n "${BASH_VERSION-}" ]; then
  case ";${PROMPT_COMMAND-};" in
    *";__darky_osc7;"*) ;;
    *) PROMPT_COMMAND="__darky_osc7${PROMPT_COMMAND:+;$PROMPT_COMMAND}" ;;
  esac
elif [ -n "${ZSH_VERSION-}" ]; then
  autoload -Uz add-zsh-hook 2>/dev/null && add-zsh-hook precmd __darky_osc7
fi
"""

OSC7_ZSH = r"""# Darky: report the guest working directory via OSC 7.
__darky_osc7() {
  printf '\033]7;file://%s\033\\' "$PWD"
}
autoload -Uz add-zsh-hook 2>/dev/null && add-zsh-hook precmd __darky_osc7
"""

OSC7_FISH = r"""# Darky: report the guest working directory via OSC 7.
function __darky_osc7 --on-event fish_prompt
    printf '\e]7;file://%s\e\\' $PWD
end
"""

HELPER_SYMLINKS = (
    "darky-open-url",
    "darky-clipboard-get",
    "darky-clipboard-set",
    "darky-setup-storage",
    "darky-wake-lock",
    "darky-wake-unlock",
)

RUNTIME_FILES = (
    "bin/proot",
    "libexec/proot/loader",
    "lib/libtalloc.so.2",
    "lib/libandroid-shmem.so",
    "share/doc/darky-android/THIRD_PARTY_NOTICES.txt",
    "share/doc/darky-android/artifacts.txt",
)


@dataclass(frozen=True)
class RootfsInfo:
    debian_version: str
    content_digest: str


def sha256_file(path: pathlib.Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def log(message: str) -> None:
    print(f"android-rootfs: {message}", file=sys.stderr)


def fetch_verified(url: str, expected: str, dest: pathlib.Path, offline: bool) -> None:
    if dest.is_file():
        actual = sha256_file(dest)
        if actual == expected:
            return
        if offline:
            raise SystemExit(
                f"android-rootfs: checksum mismatch for cached {dest}: expected {expected}, got {actual}"
            )
        log(f"cached source {dest.name} failed checksum; re-downloading")
        dest.unlink()
    if offline:
        raise SystemExit(f"android-rootfs: missing cached source {dest} ({url})")
    dest.parent.mkdir(parents=True, exist_ok=True)
    tmp = dest.with_name(dest.name + ".download")
    remove_path(tmp)
    log(f"downloading {url}")
    try:
        subprocess.run(
            ["curl", "-fsSL", "--retry", "3", "--connect-timeout", "30", url, "-o", str(tmp)],
            check=True,
        )
    except FileNotFoundError as err:
        raise SystemExit("android-rootfs: curl is required to download pinned sources") from err
    except subprocess.CalledProcessError as err:
        remove_path(tmp)
        raise SystemExit(f"android-rootfs: download failed: {url}") from err
    actual = sha256_file(tmp)
    if actual != expected:
        remove_path(tmp)
        raise SystemExit(
            f"android-rootfs: checksum mismatch for {url}: expected {expected}, got {actual}"
        )
    tmp.replace(dest)


def remove_path(path: pathlib.Path) -> None:
    if path.is_symlink() or path.is_file():
        path.unlink()
    elif path.is_dir():
        shutil.rmtree(path)


def write_file(path: pathlib.Path, content: str, mode: int = 0o644) -> None:
    remove_path(path)
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(content.encode("utf-8"))
    os.chmod(path, mode)


def safe_relative(name: str) -> pathlib.Path | None:
    raw = name
    while raw.startswith("./"):
        raw = raw[2:]
    raw = raw.rstrip("/")
    if not raw or raw == ".":
        return None
    if raw.startswith("/") or "\\" in raw:
        raise ValueError(f"unsafe archive path: {name}")
    parts = raw.split("/")
    if any(part in ("", ".", "..") for part in parts):
        raise ValueError(f"unsafe archive path: {name}")
    return pathlib.Path(*parts)


def ensure_safe_parent(dest: pathlib.Path, relative: pathlib.Path) -> pathlib.Path:
    target = dest
    for part in relative.parts[:-1]:
        target = target / part
        if target.is_symlink():
            raise ValueError(f"archive path traverses symlink: {relative}")
        if target.exists() and not target.is_dir():
            raise ValueError(f"archive parent is not a directory: {relative}")
        if not target.exists():
            target.mkdir(mode=0o755)
    return dest / relative


def extract_tar_stream(stream, dest: pathlib.Path) -> None:
    dest.mkdir(parents=True, exist_ok=True)
    pending_links: list[tuple[pathlib.Path, pathlib.Path, int]] = []
    with tarfile.open(fileobj=stream, mode="r|") as tar:
        for member in tar:
            relative = safe_relative(member.name)
            if relative is None:
                continue
            target = ensure_safe_parent(dest, relative)
            if member.isdir():
                if target.is_symlink() or target.is_file():
                    remove_path(target)
                target.mkdir(mode=0o755, exist_ok=True)
                continue
            if member.issym():
                if not member.linkname:
                    raise ValueError(f"empty symlink target at {relative}")
                if target.is_symlink() or target.is_file():
                    target.unlink()
                elif target.is_dir():
                    shutil.rmtree(target)
                os.symlink(member.linkname, target)
                continue
            if member.islnk():
                link_relative = safe_relative(member.linkname)
                if link_relative is None:
                    raise ValueError(f"unsafe hardlink target {member.linkname}")
                source = dest / link_relative
                if source.is_file() and not source.is_symlink():
                    if target.exists() or target.is_symlink():
                        remove_path(target)
                    shutil.copyfile(source, target)
                    os.chmod(target, (member.mode & 0o7777) & ~0o6000)
                else:
                    pending_links.append((target, source, member.mode))
                continue
            if member.isreg():
                if target.is_symlink() or target.is_file():
                    target.unlink()
                elif target.is_dir():
                    shutil.rmtree(target)
                source = tar.extractfile(member)
                if source is None:
                    raise ValueError(f"could not read archive member {member.name}")
                with target.open("wb") as handle:
                    shutil.copyfileobj(source, handle, length=1024 * 1024)
                os.chmod(target, (member.mode & 0o7777) & ~0o6000)
                continue
            raise ValueError(
                f"unsafe archive entry type for {member.name}: "
                f"mode {oct(member.mode)}"
            )
    for target, source, mode in pending_links:
        if not source.is_file():
            raise ValueError(f"missing hardlink source: {source}")
        if target.exists() or target.is_symlink():
            remove_path(target)
        shutil.copyfile(source, target)
        os.chmod(target, (mode & 0o7777) & ~0o6000)


def base_cache_dir(cache: pathlib.Path, debian_arch: str) -> pathlib.Path:
    return cache / "base" / debian_arch


def base_source_marker(cache: pathlib.Path, debian_arch: str) -> str:
    marker = base_cache_dir(cache, debian_arch) / "source.txt"
    try:
        return marker.read_text(encoding="utf-8").strip()
    except OSError:
        return ""


def installed_dpkg_packages(tree: pathlib.Path) -> set[str]:
    status = tree / "var/lib/dpkg/status"
    try:
        text = status.read_text(encoding="utf-8", errors="replace")
    except OSError:
        return set()
    installed: set[str] = set()
    for stanza in text.split("\n\n"):
        name = ""
        state = ""
        for line in stanza.splitlines():
            if line.startswith("Package: "):
                name = line[len("Package: "):].strip()
            elif line.startswith("Status: "):
                state = line[len("Status: "):].strip()
        if name and "install ok installed" in state:
            installed.add(name)
    return installed


def base_packages_missing(tree: pathlib.Path) -> list[str]:
    if not tree.is_dir():
        return list(BASE_PACKAGES)
    installed = installed_dpkg_packages(tree)
    return [name for name in BASE_PACKAGES if name not in installed]


def base_tree_ready(tree: pathlib.Path) -> bool:
    return (
        tree.is_dir()
        and (tree / "etc/os-release").is_file()
        and (tree / "usr/bin/apt-get").is_file()
        and (tree / "usr/bin/dpkg").is_file()
        and (tree / "bin/bash").exists()
        and not base_packages_missing(tree)
    )


def run_build_step(
    argv: list[str],
    cwd: pathlib.Path,
    env: dict[str, str],
    log_path: pathlib.Path,
    label: str,
) -> None:
    with log_path.open("w", encoding="utf-8", errors="replace") as handle:
        result = subprocess.run(argv, cwd=cwd, env=env, stdout=handle, stderr=subprocess.STDOUT)
    if result.returncode != 0:
        lines = log_path.read_text(encoding="utf-8", errors="replace").splitlines()
        for line in lines[-60:]:
            print(f"android-rootfs: {line}", file=sys.stderr)
        raise SystemExit(f"android-rootfs: {label} failed")


def ensure_host_proot(cache: pathlib.Path, offline: bool) -> pathlib.Path:
    dest_dir = cache / "host-proot"
    binary = dest_dir / "bin" / "proot"
    marker = dest_dir / "source.txt"
    marker_text = (
        f"revision={HOST_PROOT_REVISION}\n"
        f"proot={PROOT_VERSION}\n"
        f"proot_sha256={PROOT_SHA256}\n"
        f"talloc={TALLOC_VERSION}\n"
        f"talloc_sha256={TALLOC_SHA256}\n"
    )
    try:
        if (
            binary.is_file()
            and os.access(binary, os.X_OK)
            and (dest_dir / "lib" / "libtalloc.so.2").is_file()
            and marker.read_text(encoding="utf-8") == marker_text
        ):
            return binary
    except OSError:
        pass
    if offline:
        raise SystemExit(
            "android-rootfs: cached host proot is missing; cannot build it in --offline mode"
        )
    for tool in ("gcc", "make", "tar"):
        if not shutil.which(tool):
            raise SystemExit(f"android-rootfs: {tool} is required to build the host proot helper")
    sources = cache / "sources"
    proot_tar = sources / f"proot-{PROOT_VERSION}.tar.gz"
    talloc_tar = sources / f"talloc-{TALLOC_VERSION}.tar.gz"
    fetch_verified(PROOT_URL, PROOT_SHA256, proot_tar, offline)
    fetch_verified(TALLOC_URL, TALLOC_SHA256, talloc_tar, offline)
    log(f"building host proot {PROOT_VERSION} into cache")
    work = cache / f".host-proot.tmp-{os.getpid()}"
    remove_path(work)
    work.mkdir(parents=True)
    try:
        for archive in (proot_tar, talloc_tar):
            run_build_step(
                ["tar", "-xzf", str(archive), "-C", str(work)],
                work,
                os.environ.copy(),
                work / "extract.log",
                f"extracting {archive.name}",
            )
        talloc_src = work / f"talloc-{TALLOC_VERSION}"
        proot_src = work / f"proot-{PROOT_VERSION}"
        env = os.environ.copy()
        env["SOURCE_DATE_EPOCH"] = "1797465600"
        jobs = str(os.cpu_count() or 2)
        run_build_step(
            [
                "./configure",
                "--disable-python",
                "--disable-rpath",
                "--without-gettext",
                "--disable-symbol-versions",
                f"--prefix={work / 'talloc-prefix'}",
            ],
            talloc_src,
            env,
            work / "talloc-configure.log",
            "host talloc configure",
        )
        run_build_step(
            ["make", f"-j{jobs}"],
            talloc_src,
            env,
            work / "talloc-make.log",
            "host talloc build",
        )
        talloc_bin = talloc_src / "bin" / "default"
        makefile = proot_src / "src" / "GNUmakefile"
        makefile_text = makefile.read_text(encoding="utf-8")
        # GNU ld separates code and rodata segments by default, which breaks
        # the tiny high-address proot loader's PC-relative relocations.  Keep
        # the upstream -Ttext layout and disable segment separation.
        old_link = "-Wl$(BUILD_ID_NONE),-Ttext=$(LOADER_ADDRESS$1),-z,noexecstack"
        new_link = "-Wl$(BUILD_ID_NONE),-Ttext=$(LOADER_ADDRESS$1),-z,noseparate-code,-z,noexecstack"
        if old_link not in makefile_text:
            raise SystemExit("android-rootfs: expected proot loader link rule not found")
        makefile.write_text(makefile_text.replace(old_link, new_link), encoding="utf-8")
        run_build_step(
            [
                "make",
                "-f",
                "GNUmakefile",
                f"-j{jobs}",
                "CC=gcc",
                "LD=gcc",
                "STRIP=strip",
                "HAS_SWIG=",
                f"GIT_VERSION=v{PROOT_VERSION}",
                "GIT_COMMIT=source",
                f"CFLAGS=-O2 -g0 -Wall -Wextra -I{talloc_src} -I{talloc_bin}",
                "CPPFLAGS=-D_FILE_OFFSET_BITS=64 -D_GNU_SOURCE -I. -I../lib/uthash/include",
                (
                    f"LDFLAGS=-L{talloc_bin} -ltalloc "
                    "-Wl,-rpath,'$$ORIGIN/../lib' -Wl,-z,noexecstack"
                ),
                "proot",
            ],
            proot_src / "src",
            env,
            work / "proot-make.log",
            "host proot build",
        )
        built = proot_src / "src" / "proot"
        talloc_so = talloc_bin / "libtalloc.so.2"
        if not built.is_file() or not talloc_so.is_file():
            raise SystemExit("android-rootfs: host proot build did not produce its outputs")
        (work / "bin").mkdir()
        (work / "lib").mkdir()
        shutil.copy2(built, work / "bin" / "proot")
        shutil.copy2(talloc_so, work / "lib" / "libtalloc.so.2")
        os.chmod(work / "bin" / "proot", 0o755)
        (work / "source.txt").write_text(marker_text, encoding="utf-8")
        for child in list(work.iterdir()):
            if child.name not in ("bin", "lib", "source.txt"):
                remove_path(child)
        remove_path(dest_dir)
        work.rename(dest_dir)
    finally:
        remove_path(work)
    return dest_dir / "bin" / "proot"


def host_proot(cache: pathlib.Path, offline: bool) -> str:
    override = os.environ.get("DARKY_HOST_PROOT", "").strip()
    if override:
        if os.access(override, os.X_OK):
            return override
        raise SystemExit(f"android-rootfs: DARKY_HOST_PROOT is not executable: {override}")
    return str(ensure_host_proot(cache, offline))


def host_qemu_for(debian_arch: str) -> str | None:
    if debian_arch != "arm64":
        return None
    override = os.environ.get("DARKY_QEMU_AARCH64", "").strip()
    if override:
        if os.access(override, os.X_OK):
            return override
        raise SystemExit(f"android-rootfs: DARKY_QEMU_AARCH64 is not executable: {override}")
    for candidate in ("qemu-aarch64-static", "qemu-aarch64"):
        found = shutil.which(candidate)
        if found:
            return found
    raise SystemExit(
        "android-rootfs: qemu-aarch64-static is required to add packages to an "
        "arm64 Debian base (install qemu-user-static or set DARKY_QEMU_AARCH64)"
    )


def run_rootfs_command(
    proot: str,
    rootfs: pathlib.Path,
    qemu: str | None,
    argv: list[str],
) -> None:
    command = [proot, "-0", "-r", str(rootfs), "-b", "/dev", "-b", "/proc", "-b", "/sys", "-w", "/"]
    if qemu:
        command += ["-q", qemu]
    command.append("/usr/bin/env")
    command += [
        "-i",
        "PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin",
        "HOME=/root",
        "LANG=C.UTF-8",
        "DEBIAN_FRONTEND=noninteractive",
    ]
    command += argv
    env = os.environ.copy()
    env["PROOT_NO_SECCOMP"] = "1"
    subprocess.run(command, env=env, check=True)


def prepare_base_packages(
    tree: pathlib.Path, debian_arch: str, cache: pathlib.Path, offline: bool
) -> None:
    missing = base_packages_missing(tree)
    if not missing:
        return
    proot = host_proot(cache, offline)
    qemu = host_qemu_for(debian_arch)
    log(f"installing Debian base packages ({debian_arch}): {' '.join(missing)}")
    write_file(
        tree / "etc/resolv.conf",
        "# Written by Darky at runtime.\nnameserver 1.1.1.1\nnameserver 8.8.8.8\n",
    )
    write_file(tree / "etc/apt/sources.list.d/debian.sources", APT_SOURCES)
    write_file(tree / "etc/apt/apt.conf.d/99-darky", APT_CONF)
    write_file(tree / "usr/sbin/policy-rc.d", POLICY_RC_D, 0o755)
    write_file(tree / "usr/local/sbin/darky-dpkg-hook", DPKG_HOOK_SH, 0o755)
    for rel in ("dev", "proc", "sys", "tmp", "root"):
        (tree / rel).mkdir(parents=True, exist_ok=True)
    os.chmod(tree / "tmp", 0o1777)
    attempts = 3
    for attempt in range(1, attempts + 1):
        try:
            run_rootfs_command(proot, tree, qemu, ["/usr/bin/apt-get", "update"])
            run_rootfs_command(
                proot,
                tree,
                qemu,
                [
                    "/usr/bin/apt-get",
                    "install",
                    "-y",
                    "--no-install-recommends",
                    *BASE_PACKAGES,
                ],
            )
            break
        except subprocess.CalledProcessError:
            if attempt == attempts:
                raise
            log(
                "retrying Debian base package setup after transient failure "
                f"(attempt {attempt}/{attempts})"
            )
    for rel in ("var/lib/apt/lists", "var/cache/apt", "tmp"):
        clear_directory(tree / rel)
    (tree / "var/cache/apt/archives/partial").mkdir(parents=True, exist_ok=True)
    (tree / "var/lib/apt/lists/partial").mkdir(parents=True, exist_ok=True)
    write_file(
        tree / "etc/resolv.conf",
        "# Written by Darky at runtime.\nnameserver 1.1.1.1\nnameserver 8.8.8.8\n",
    )
    missing = base_packages_missing(tree)
    if missing:
        raise SystemExit(
            f"android-rootfs: Debian base is missing packages after install: {' '.join(missing)}"
        )


def ensure_base_tree(cache: pathlib.Path, debian_arch: str, offline: bool) -> pathlib.Path:
    base_dir = base_cache_dir(cache, debian_arch)
    tree = base_dir / "rootfs"
    if base_tree_ready(tree) and base_source_marker(cache, debian_arch) == BASE_IMAGE:
        return tree
    if (
        tree.is_dir()
        and base_source_marker(cache, debian_arch) == BASE_IMAGE
        and (tree / "etc/os-release").is_file()
        and (tree / "usr/bin/apt-get").is_file()
        and (tree / "usr/bin/dpkg").is_file()
        and (tree / "bin/bash").exists()
    ):
        if offline:
            missing = " ".join(base_packages_missing(tree))
            raise SystemExit(
                f"android-rootfs: cached Debian base for {debian_arch} is missing "
                f"packages ({missing}); cannot install them in --offline mode"
            )
        prepare_base_packages(tree, debian_arch, cache, offline)
        return tree
    if offline:
        raise SystemExit(
            f"android-rootfs: missing cached Debian base for {debian_arch} at {tree}; "
            "cannot export it in --offline mode"
        )
    podman = shutil.which("podman")
    if not podman:
        raise SystemExit(
            "android-rootfs: podman is required to export the pinned Debian "
            "base image when it is not cached"
        )
    base_dir.mkdir(parents=True, exist_ok=True)
    tmp = base_dir / f".rootfs.tmp-{os.getpid()}"
    remove_path(tmp)
    tmp.mkdir(parents=True)
    container = f"darky-rootfs-{debian_arch}-{os.getpid()}"
    log(f"exporting {BASE_IMAGE} ({debian_arch}) into cache")
    try:
        subprocess.run(
            [podman, "pull", "--arch", debian_arch, "--quiet", BASE_IMAGE],
            check=True,
        )
        subprocess.run(
            [podman, "create", "--pull=never", "--arch", debian_arch,
             "--name", container, BASE_IMAGE],
            check=True,
            stdout=subprocess.DEVNULL,
        )
        proc = subprocess.Popen(
            [podman, "export", container],
            stdout=subprocess.PIPE,
        )
        assert proc.stdout is not None
        try:
            extract_tar_stream(proc.stdout, tmp)
        finally:
            proc.stdout.close()
            rc = proc.wait()
        if rc != 0:
            raise SystemExit(f"android-rootfs: podman export failed with status {rc}")
    finally:
        subprocess.run(
            [podman, "rm", "-f", container],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            check=False,
        )
    if not base_tree_ready(tmp):
        if not (
            (tmp / "etc/os-release").is_file()
            and (tmp / "usr/bin/apt-get").is_file()
            and (tmp / "usr/bin/dpkg").is_file()
            and (tmp / "bin/bash").exists()
        ):
            raise SystemExit("android-rootfs: exported Debian base is incomplete")
        prepare_base_packages(tmp, debian_arch, cache, offline)
    if not base_tree_ready(tmp):
        raise SystemExit("android-rootfs: exported Debian base is incomplete")
    old = base_dir / ".rootfs.old"
    remove_path(old)
    if tree.exists() or tree.is_symlink():
        tree.rename(old)
    tmp.rename(tree)
    remove_path(old)
    (base_dir / "source.txt").write_text(BASE_IMAGE + "\n", encoding="utf-8")
    return tree


def runtime_tree_ready(tree: pathlib.Path) -> bool:
    if not all((tree / rel).is_file() for rel in RUNTIME_FILES):
        return False
    manifest = tree / "share/doc/darky-android/artifacts.txt"
    try:
        text = manifest.read_text(encoding="utf-8")
    except OSError:
        return False
    return f"Runtime revision: {RUNTIME_REVISION}\n" in text


def ensure_runtime_tree(cache: pathlib.Path, abi: str, offline: bool) -> pathlib.Path:
    tree = cache / "runtime" / abi
    if runtime_tree_ready(tree):
        return tree
    if offline:
        raise SystemExit(
            f"android-rootfs: missing cached Android runtime for {abi} at {tree}; "
            "cannot build it in --offline mode"
        )
    script = ROOT / "scripts" / "build-android-runtime.sh"
    if not script.is_file():
        raise SystemExit(f"android-rootfs: runtime build script not found: {script}")
    log(f"building Android runtime for {abi} into cache")
    subprocess.run(
        ["bash", str(script), "--abi", abi, "--out", str(cache / "runtime"),
         "--cache", str(cache)],
        check=True,
    )
    if not runtime_tree_ready(tree):
        raise SystemExit(f"android-rootfs: runtime build did not produce {tree}")
    return tree


def ensure_helper_tree(cache: pathlib.Path, abi: str, offline: bool) -> pathlib.Path:
    binary = cache / "helper" / abi / "darky"
    if binary.is_file():
        try:
            magic = binary.read_bytes()[:4]
        except OSError as err:
            raise SystemExit(f"android-rootfs: cannot read cached helper {binary}: {err}") from err
        if magic == b"\x7fELF":
            return binary
        if offline:
            raise SystemExit(
                f"android-rootfs: cached Android helper is invalid: {binary}"
            )
        remove_path(binary)
    if offline:
        raise SystemExit(
            f"android-rootfs: missing cached Android helper for {abi} at {binary}; "
            "cannot build it in --offline mode"
        )
    script = ROOT / "scripts" / "build-android-helper.sh"
    if not script.is_file():
        raise SystemExit(f"android-rootfs: helper build script not found: {script}")
    log(f"building static Darky guest helper for {abi} into cache")
    subprocess.run(
        ["bash", str(script), "--abi", abi, "--out", str(cache / "helper"),
         "--cache", str(cache)],
        check=True,
    )
    if not binary.is_file() or binary.read_bytes()[:4] != b"\x7fELF":
        raise SystemExit(f"android-rootfs: helper build did not produce {binary}")
    return binary


def install_file(source: pathlib.Path, dest: pathlib.Path, mode: int = 0o755) -> None:
    remove_path(dest)
    dest.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(source, dest)
    os.chmod(dest, mode)


def ensure_root_entry(path: pathlib.Path, prefix: str, desired: str, fallback: str) -> None:
    if not path.is_file():
        write_file(path, desired + "\n", 0o644)
        return
    lines = path.read_text(encoding="utf-8").splitlines()
    for index, line in enumerate(lines):
        if line.startswith(prefix):
            if line != desired and prefix == "root:x:0:0:":
                lines[index] = desired
            break
    else:
        lines.insert(0, desired)
    write_file(path, "\n".join(lines) + "\n", 0o644)


def clear_directory(path: pathlib.Path) -> None:
    if path.is_symlink() or path.is_file():
        path.unlink()
        path.mkdir(mode=0o755)
        return
    path.mkdir(parents=True, exist_ok=True)
    for child in path.iterdir():
        if child.is_dir() and not child.is_symlink():
            shutil.rmtree(child)
        else:
            child.unlink()


def write_symlink(path: pathlib.Path, target: str) -> None:
    remove_path(path)
    path.parent.mkdir(parents=True, exist_ok=True)
    os.symlink(target, path)


def apply_rootfs_config(rootfs: pathlib.Path, abi: str, debian_arch: str) -> None:
    for stray in (".dockerenv", "etc/darky/rootfs-version"):
        remove_path(rootfs / stray)
    write_file(rootfs / "etc/apt/sources.list.d/debian.sources", APT_SOURCES)
    write_file(rootfs / "etc/apt/apt.conf.d/99-darky", APT_CONF)
    write_file(rootfs / "usr/sbin/policy-rc.d", POLICY_RC_D, 0o755)
    write_file(rootfs / "usr/local/sbin/darky-dpkg-hook", DPKG_HOOK_SH, 0o755)
    write_file(
        rootfs / "etc/resolv.conf",
        "# Written by Darky at runtime.\nnameserver 1.1.1.1\nnameserver 8.8.8.8\n",
    )
    write_file(rootfs / "etc/hostname", "darky\n")
    write_file(rootfs / "etc/hosts", "127.0.0.1 localhost\n::1 localhost\n")
    ensure_root_entry(
        rootfs / "etc/passwd",
        "root:",
        "root:x:0:0:root:/root:/bin/bash",
        "root:x:0:0:root:/root:/bin/bash",
    )
    ensure_root_entry(rootfs / "etc/group", "root:", "root:x:0:", "root:x:0:")
    write_file(rootfs / "etc/default/locale", "LANG=C.UTF-8\n")
    write_file(rootfs / "etc/environment", "LANG=C.UTF-8\n")

    write_file(rootfs / "etc/profile.d/00-darky-osc7.sh", OSC7_SH)
    write_file(rootfs / "etc/zsh/zshrc.d/00-darky-osc7.zsh", OSC7_ZSH)
    write_file(rootfs / "etc/fish/conf.d/darky-osc7.fish", OSC7_FISH)
    zshrc = rootfs / "etc/zsh/zshrc"
    if zshrc.is_file() and not zshrc.is_symlink():
        text = zshrc.read_text(encoding="utf-8")
        marker = "00-darky-osc7.zsh"
        if marker not in text:
            if text and not text.endswith("\n"):
                text += "\n"
            text += (
                "# Darky shell integration: 00-darky-osc7.zsh\n"
                "for __darky_hook in /etc/zsh/zshrc.d/*.zsh; do\n"
                "  [ -r \"$__darky_hook\" ] && source \"$__darky_hook\"\n"
                "done\n"
                "unset __darky_hook\n"
            )
            write_file(zshrc, text, stat.S_IMODE(zshrc.stat().st_mode))

    bind_dirs = (
        "sdcard",
        "root",
        "run/darky",
        "var/cache/darky",
        "tmp",
        "usr/local/bin",
        "etc/darky",
    )
    for rel in bind_dirs:
        (rootfs / rel).mkdir(parents=True, exist_ok=True)
    os.chmod(rootfs / "tmp", 0o1777)
    for name in HELPER_SYMLINKS:
        write_symlink(rootfs / "usr/local/bin" / name, "darky")

    for rel in ("var/lib/apt/lists", "var/cache/apt", "tmp", "var/tmp"):
        clear_directory(rootfs / rel)
    (rootfs / "var/cache/apt/archives/partial").mkdir(parents=True, exist_ok=True)
    (rootfs / "var/lib/apt/lists/partial").mkdir(parents=True, exist_ok=True)

    for dirpath, dirnames, filenames in os.walk(rootfs, followlinks=False):
        for name in list(dirnames):
            path = pathlib.Path(dirpath) / name
            if path.is_symlink():
                dirnames.remove(name)
                continue
            st = path.lstat()
            mode = stat.S_IMODE(st.st_mode) & ~0o6000
            if mode != stat.S_IMODE(st.st_mode):
                os.chmod(path, mode)
        for name in filenames:
            path = pathlib.Path(dirpath) / name
            if path.is_symlink():
                continue
            st = path.lstat()
            if stat.S_ISREG(st.st_mode):
                mode = stat.S_IMODE(st.st_mode) & ~0o6000
                if mode != stat.S_IMODE(st.st_mode):
                    os.chmod(path, mode)


def iter_tree(root: pathlib.Path):
    for dirpath, dirnames, filenames in os.walk(root, followlinks=False):
        current = pathlib.Path(dirpath)
        dirnames.sort()
        filenames.sort()
        real_dirs = []
        for name in dirnames:
            path = current / name
            if path.is_symlink():
                yield path.relative_to(root), path
            else:
                real_dirs.append(name)
                yield path.relative_to(root), path
        dirnames[:] = real_dirs
        for name in filenames:
            path = current / name
            yield path.relative_to(root), path


def canonical_tree_digest(root: pathlib.Path, exclude: set[str]) -> str:
    digest = hashlib.sha256()
    entries: list[tuple[str, str]] = []
    for relative, path in iter_tree(root):
        name = relative.as_posix()
        if name in exclude:
            continue
        st = path.lstat()
        mode = stat.S_IMODE(st.st_mode)
        if stat.S_ISLNK(st.st_mode):
            payload = f"L\0{mode:o}\0{os.readlink(path)}"
        elif stat.S_ISDIR(st.st_mode):
            payload = f"D\0{mode:o}"
        elif stat.S_ISREG(st.st_mode):
            payload = f"F\0{mode:o}\0{st.st_size}\0{sha256_file(path)}"
        else:
            raise ValueError(f"unsupported special file in rootfs: {path}")
        entries.append((name, payload))
    entries.sort(key=lambda item: item[0].encode("utf-8"))
    for name, payload in entries:
        encoded = payload.encode("utf-8", errors="surrogateescape")
        digest.update(name.encode("utf-8") + b"\0")
        digest.update(str(len(encoded)).encode("ascii") + b"\0")
        digest.update(encoded + b"\n")
    return digest.hexdigest()


def zip_info(name: str, mode: int, file_type: int) -> zipfile.ZipInfo:
    info = zipfile.ZipInfo(name, date_time=_ZIP_EPOCH)
    info.create_system = 3
    info.compress_type = zipfile.ZIP_DEFLATED
    info.external_attr = (file_type | (mode & 0o7777)) << 16
    return info


def build_rootfs_zip(rootfs: pathlib.Path, dest: pathlib.Path) -> None:
    dest.parent.mkdir(parents=True, exist_ok=True)
    tmp = dest.with_name(dest.name + ".tmp")
    tmp.unlink(missing_ok=True)
    entries: list[tuple[str, pathlib.Path, os.stat_result]] = []
    for relative, path in iter_tree(rootfs):
        name = relative.as_posix()
        if name.startswith("/") or ".." in relative.parts:
            raise ValueError(f"unsafe rootfs path: {name}")
        entries.append((name, path, path.lstat()))
    entries.sort(key=lambda item: item[0].encode("utf-8"))
    with zipfile.ZipFile(tmp, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=9) as zf:
        for name, path, st in entries:
            mode = stat.S_IMODE(st.st_mode)
            if stat.S_ISDIR(st.st_mode):
                info = zip_info(name + "/", mode, stat.S_IFDIR)
                zf.writestr(info, b"")
            elif stat.S_ISLNK(st.st_mode):
                info = zip_info(name, mode, stat.S_IFLNK)
                zf.writestr(info, os.readlink(path).encode("utf-8"))
            elif stat.S_ISREG(st.st_mode):
                info = zip_info(name, mode, stat.S_IFREG)
                with path.open("rb") as source, zf.open(info, "w") as target:
                    shutil.copyfileobj(source, target, length=1024 * 1024)
            else:
                raise ValueError(f"unsafe special file in rootfs: {path}")
    tmp.replace(dest)


def build_runtime_zip(runtime_tree: pathlib.Path, dest: pathlib.Path) -> None:
    dest.parent.mkdir(parents=True, exist_ok=True)
    tmp = dest.with_name(dest.name + ".tmp")
    tmp.unlink(missing_ok=True)
    entries: list[tuple[str, pathlib.Path]] = []
    for relative, path in iter_tree(runtime_tree):
        st = path.lstat()
        if stat.S_ISDIR(st.st_mode):
            continue
        if not stat.S_ISREG(st.st_mode):
            raise ValueError(f"runtime tree must contain regular files only: {path}")
        entries.append((relative.as_posix(), path))
    entries.sort(key=lambda item: item[0].encode("utf-8"))
    with zipfile.ZipFile(tmp, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=9) as zf:
        for name, path in entries:
            mode = stat.S_IMODE(path.lstat().st_mode) & 0o777
            info = zip_info(name, mode, stat.S_IFREG)
            with path.open("rb") as source, zf.open(info, "w") as target:
                shutil.copyfileobj(source, target, length=1024 * 1024)
    tmp.replace(dest)


def stage_abi(
    abi: str,
    out_dir: pathlib.Path,
    cache: pathlib.Path,
    offline: bool,
) -> None:
    debian_arch = DEBIAN_ARCH[abi]
    base_tree = ensure_base_tree(cache, debian_arch, offline)
    runtime_tree = ensure_runtime_tree(cache, abi, offline)
    helper_binary = ensure_helper_tree(cache, abi, offline)
    abi_dir = out_dir / abi
    if abi_dir.exists():
        shutil.rmtree(abi_dir)
    abi_dir.mkdir(parents=True)

    log(f"staging Debian {DEBIAN_RELEASE} rootfs for {abi} ({debian_arch})")
    with tempfile.TemporaryDirectory(prefix=f"darky-rootfs-{abi}-") as tmp_name:
        staging = pathlib.Path(tmp_name) / "rootfs"
        shutil.copytree(base_tree, staging, symlinks=True)
        apply_rootfs_config(staging, abi, debian_arch)
        install_file(helper_binary, staging / "usr/local/bin/darky", 0o755)
        exclude = {"etc/darky/rootfs-version"}
        content_digest = canonical_tree_digest(staging, exclude)
        os_release = (staging / "etc/os-release").read_text(encoding="utf-8")
        release_version = DEBIAN_RELEASE
        for line in os_release.splitlines():
            if line.startswith("DEBIAN_VERSION_FULL="):
                release_version = line.split("=", 1)[1].strip().strip('"')
        rootfs_version = (
            f"DARKY_ROOTFS_FORMAT={ROOTFS_FORMAT_REVISION}\n"
            f"BUILD_ID=darky-debian-{DEBIAN_RELEASE}+r{ROOTFS_FORMAT_REVISION}\n"
            f"DEBIAN_VERSION={release_version}\n"
            f"DEBIAN_CODENAME={DEBIAN_CODENAME}\n"
            f"DEBIAN_ARCH={debian_arch}\n"
            f"BASE_IMAGE={BASE_IMAGE}\n"
            f"HELPER_SHA256={sha256_file(helper_binary)}\n"
            f"ROOTFS_CONTENT_SHA256={content_digest}\n"
        )
        write_file(staging / "etc/darky/rootfs-version", rootfs_version)
        rootfs_zip = abi_dir / "rootfs.zip"
        build_rootfs_zip(staging, rootfs_zip)

    runtime_zip = abi_dir / "runtime.zip"
    build_runtime_zip(runtime_tree, runtime_zip)
    rootfs_digest = sha256_file(rootfs_zip)
    runtime_digest = sha256_file(runtime_zip)
    version = (
        f"darky-debian-{DEBIAN_RELEASE}+r{ROOTFS_FORMAT_REVISION}"
        f".rr{RUNTIME_REVISION}"
        f"+rootfs.{rootfs_digest}+runtime.{runtime_digest}"
    )
    (abi_dir / "version").write_text(version + "\n", encoding="utf-8")
    log(
        f"staged {abi}: rootfs {rootfs_zip.stat().st_size} bytes, "
        f"runtime {runtime_zip.stat().st_size} bytes"
    )


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(
        description=__doc__,
        formatter_class=argparse.RawDescriptionHelpFormatter,
    )
    parser.add_argument(
        "--abi",
        action="append",
        choices=(*SUPPORTED_ABIS, "all"),
        help="guest ABI to stage (repeatable; default: all supported)",
    )
    parser.add_argument(
        "--out",
        required=True,
        type=pathlib.Path,
        help="output directory receiving <abi>/{rootfs.zip,runtime.zip,version}",
    )
    parser.add_argument(
        "--cache",
        type=pathlib.Path,
        default=pathlib.Path(os.environ.get("DARKY_ANDROID_CACHE", str(_DEFAULT_CACHE))),
        help=(
            "artifact cache (default: $DARKY_ANDROID_CACHE or "
            "~/.cache/darky/android)"
        ),
    )
    parser.add_argument(
        "--offline",
        action="store_true",
        help="never use the network or rebuild; require verified cached artifacts",
    )
    args = parser.parse_args(argv)

    if not args.abi or "all" in args.abi:
        abis = list(SUPPORTED_ABIS)
    else:
        abis = list(dict.fromkeys(args.abi))
    cache = args.cache.resolve()
    cache.mkdir(parents=True, exist_ok=True)
    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=True)
    for abi in abis:
        stage_abi(abi, out, cache, args.offline)
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
