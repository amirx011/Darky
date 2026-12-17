#!/usr/bin/env python3
"""Pure-stdlib package writers for Darky's cross-architecture artifacts.

Used by packaging/build-packages.sh so every supported architecture can be
packaged without installing the target distro's packaging toolchain:

  apk     Alpine apk v2 (concatenated gzip streams)
  xbps    Void Linux xbps package (zstd-compressed tar with plists)
  eopkg   Solus eopkg (zip with metadata/files XML and xz install archive)
  gpkg    Gentoo binary package (GLEP 78 gpkg.tar with metadata/image + Manifest)
  nar     Nix Archive of the staged filesystem tree

Only Python's standard library and the `zstd` binary (for Python < 3.14) are
required. All archive timestamps come from --timestamp (or SOURCE_DATE_EPOCH)
for reproducible output.
"""

import argparse
import datetime
import gzip
import hashlib
import io
import lzma
import os
import plistlib
import stat
import subprocess
import sys
import tarfile
import time
import zipfile

DESCRIPTION = "Native GPU terminal with themes, tabs and matte glass"
LONG_DESCRIPTION = (
    "Darky is a native Linux terminal emulator written in Rust with a custom "
    "wgpu/winit GPU renderer, a Kitty-parity VT emulator and no WebKit or "
    "browser dependency. It ships twelve colour palettes across six colour "
    "families with Light, Dark and Follow system appearance modes, three "
    "surface presets, tabs that follow the shell's working directory and an "
    "English-first interface that switches to right-to-left Persian on "
    "Persian system locales."
)
HOMEPAGE = "https://github.com/amirx011/Darky"
MAINTAINER_NAME = "amirx011"
MAINTAINER_EMAIL = "amirx011@users.noreply.github.com"
MAINTAINER = f"{MAINTAINER_NAME} <{MAINTAINER_EMAIL}>"
LICENSE = "MIT"

ALPINE_DEPS = [
    "so:libwayland-client.so.0",
    "so:libwayland-egl.so.1",
    "so:libxkbcommon.so.0",
    "so:libxkbcommon-x11.so.0",
    "so:libxcb.so.1",
    "so:libX11.so.6",
    "so:libXcursor.so.1",
    "so:libXi.so.6",
    "so:libXrandr.so.2",
    "so:libvulkan.so.1",
    "so:libEGL.so.1",
    "so:libGL.so.1",
    "so:libfontconfig.so.1",
    "so:libfreetype.so.6",
    "hicolor-icon-theme",
]
VOID_DEPS = [
    "libwayland-client>=0",
    "libwayland-egl>=0",
    "libxkbcommon>=0",
    "libxkbcommon-x11>=0",
    "libxcb>=0",
    "libX11>=0",
    "libXcursor>=0",
    "libXi>=0",
    "libXrandr>=0",
    "vulkan-loader>=0",
    "mesa>=0",
    "fontconfig>=0",
    "freetype>=0",
    "hicolor-icon-theme>=0",
]
SOLUS_DEPS = [
    "wayland",
    "libxkbcommon",
    "libxkbcommon-x11",
    "libxcb",
    "libx11",
    "libxcursor",
    "libxi",
    "libxrandr",
    "fontconfig",
    "freetype2",
    "mesa",
    "vulkan-loader",
    "hicolor-icon-theme",
]
GENTOO_RDEPEND = (
    "gui-libs/wayland "
    "x11-libs/libxkbcommon "
    "x11-libs/libxcb "
    "x11-libs/libX11 "
    "x11-libs/libXcursor "
    "x11-libs/libXi "
    "x11-libs/libXrandr "
    "media-libs/vulkan-loader "
    "media-libs/mesa "
    "media-libs/fontconfig "
    "media-libs/freetype "
    "x11-themes/hicolor-icon-theme"
)

ARCH_ALIASES = {
    "x86_64": "x86_64",
    "amd64": "x86_64",
    "aarch64": "aarch64",
    "arm64": "aarch64",
    "armv7l": "armv7l",
    "armv7": "armv7l",
}


def canonical_arch(value):
    try:
        return ARCH_ALIASES[value]
    except KeyError:
        raise SystemExit(f"package-writers: unsupported architecture '{value}'")


def zstd_compress(data):
    try:
        import compression.zstd as zstd  # Python 3.14+
        return zstd.compress(data, level=19)
    except ImportError:
        try:
            return subprocess.run(
                ["zstd", "-q", "-c", "-19"],
                input=data,
                stdout=subprocess.PIPE,
                check=True,
            ).stdout
        except FileNotFoundError:
            raise SystemExit("package-writers: zstd is required for zstd compression")


def xml_escape(value):
    return (
        str(value)
        .replace("&", "&amp;")
        .replace("<", "&lt;")
        .replace(">", "&gt;")
    )


class Entry:
    def __init__(self, rel, path, kind, mode, size=0, data=None, link=None):
        self.rel = rel
        self.path = path
        self.kind = kind  # dir, file, symlink
        self.mode = mode
        self.size = size
        self.data = data
        self.link = link

    @property
    def installed_size(self):
        if self.kind == "symlink":
            return len(os.fsencode(self.link or ""))
        return self.size


def collect_entries(stage, include_dirs=True):
    """Return deterministic entries under stage keyed by relative path."""
    stage = os.path.abspath(stage)
    entries = []

    def walk(directory, relbase):
        for name in sorted(os.listdir(directory)):
            full = os.path.join(directory, name)
            rel = f"{relbase}/{name}" if relbase else name
            st = os.lstat(full)
            if stat.S_ISDIR(st.st_mode):
                if include_dirs:
                    entries.append(
                        Entry(rel, full, "dir", stat.S_IMODE(st.st_mode))
                    )
                walk(full, rel)
            elif stat.S_ISLNK(st.st_mode):
                target = os.readlink(full)
                entries.append(
                    Entry(
                        rel,
                        full,
                        "symlink",
                        stat.S_IMODE(st.st_mode),
                        size=len(os.fsencode(target)),
                        link=target,
                    )
                )
            elif stat.S_ISREG(st.st_mode):
                with open(full, "rb") as fh:
                    data = fh.read()
                entries.append(
                    Entry(
                        rel,
                        full,
                        "file",
                        stat.S_IMODE(st.st_mode),
                        size=len(data),
                        data=data,
                    )
                )
            else:
                raise SystemExit(f"package-writers: unsupported file type: {full}")

    walk(stage, "")
    return entries


def tarinfo_for(entry, name, timestamp):
    info = tarfile.TarInfo(name)
    info.uid = 0
    info.gid = 0
    info.uname = "root"
    info.gname = "root"
    info.mtime = timestamp
    if entry.kind == "dir":
        info.type = tarfile.DIRTYPE
        info.mode = entry.mode or 0o755
        info.size = 0
        return info, None
    if entry.kind == "symlink":
        info.type = tarfile.SYMTYPE
        info.linkname = entry.link or ""
        info.mode = 0o777
        info.size = 0
        return info, None
    info.type = tarfile.REGTYPE
    info.mode = entry.mode or 0o644
    info.size = entry.size
    return info, io.BytesIO(entry.data or b"")


def build_tar(members, timestamp, fmt=tarfile.USTAR_FORMAT, exact=False):
    """members: list of (archive_name, Entry, extra_pax_headers or None).

    exact=True omits the end-of-archive zero blocks and record padding; apk
    streams are concatenated tarballs without EOF markers.
    """
    buf = io.BytesIO()
    last_end = 0
    with tarfile.open(fileobj=buf, mode="w", format=fmt) as tar:
        for archive_name, entry, pax in members:
            info, fileobj = tarinfo_for(entry, archive_name, timestamp)
            if pax:
                info.pax_headers = dict(pax)
            tar.addfile(info, fileobj)
            last_end = tar.offset
    data = buf.getvalue()
    return data[:last_end] if exact else data


def raw_file_entry(name, data, mode=0o644):
    return Entry(name, "", "file", mode, size=len(data), data=data)


# ── Alpine APK v2 ──────────────────────────────────────────────────────────
def write_apk(stage, version, arch, out, timestamp):
    arch = canonical_arch(arch)
    apk_arch = {"x86_64": "x86_64", "aarch64": "aarch64", "armv7l": "armv7"}[arch]
    entries = collect_entries(stage, include_dirs=True)

    data_members = []
    for entry in entries:
        pax = None
        if entry.kind == "file":
            pax = {
                "APK-TOOLS.checksum.SHA1": hashlib.sha1(entry.data or b"").hexdigest()
            }
        data_members.append(("./" + entry.rel, entry, pax))
    data_tar = build_tar(data_members, timestamp, fmt=tarfile.PAX_FORMAT, exact=False)
    data_gz = gzip.compress(data_tar, compresslevel=9, mtime=0)
    datahash = hashlib.sha256(data_gz).hexdigest()

    installed_size = sum(e.installed_size for e in entries if e.kind == "file")
    lines = [
        "# Generated by Darky build-packages.sh",
        "pkgname = darky",
        f"pkgver = {version}-r0",
        f"pkgdesc = {DESCRIPTION}",
        f"url = {HOMEPAGE}",
        f"builddate = {timestamp}",
        f"packager = {MAINTAINER}",
        f"size = {installed_size}",
        f"arch = {apk_arch}",
        "origin = darky",
        f"license = {LICENSE}",
    ]
    lines.extend(f"depend = {dep}" for dep in ALPINE_DEPS)
    lines.append(f"datahash = {datahash}")
    pkginfo = ("\n".join(lines) + "\n").encode("utf-8")
    control_entry = raw_file_entry(".PKGINFO", pkginfo, 0o644)
    control_tar = build_tar([(".PKGINFO", control_entry, None)], timestamp, tarfile.USTAR_FORMAT, exact=True)
    control_gz = gzip.compress(control_tar, compresslevel=9, mtime=0)

    with open(out, "wb") as fh:
        fh.write(control_gz)
        fh.write(data_gz)


# ── Void Linux xbps ────────────────────────────────────────────────────────
def plist_xml(body):
    return (
        '<?xml version="1.0" encoding="UTF-8"?>\n'
        '<!DOCTYPE plist PUBLIC "-//Apple Computer//DTD PLIST 1.0//EN" '
        '"http://www.apple.com/DTDs/PropertyList-1.0.dtd">\n'
        '<plist version="1.0">\n'
        f"{body}"
        "</plist>\n"
    )


def plist_dict(entries):
    out = ["<dict>\n"]
    for key, kind, value in entries:
        out.append(f"\t<key>{xml_escape(key)}</key>\n")
        if kind == "string":
            out.append(f"\t<string>{xml_escape(value)}</string>\n")
        elif kind == "integer":
            out.append(f"\t<integer>{int(value)}</integer>\n")
        elif kind == "array":
            out.append("\t<array>\n")
            for item in value:
                out.append(f"\t\t<string>{xml_escape(item)}</string>\n")
            out.append("\t</array>\n")
        elif kind == "dict-array":
            out.append("\t<array>\n")
            for item in value:
                out.append("\t\t<dict>\n")
                for ik, iv in item:
                    if isinstance(iv, int):
                        out.append(f"\t\t\t<key>{xml_escape(ik)}</key>\n")
                        out.append(f"\t\t\t<integer>{iv}</integer>\n")
                    else:
                        out.append(f"\t\t\t<key>{xml_escape(ik)}</key>\n")
                        out.append(f"\t\t\t<string>{xml_escape(iv)}</string>\n")
                out.append("\t\t</dict>\n")
            out.append("\t</array>\n")
        else:
            raise ValueError(kind)
    out.append("</dict>\n")
    return "".join(out)


def write_xbps(stage, version, arch, out, timestamp):
    arch = canonical_arch(arch)
    entries = collect_entries(stage, include_dirs=True)
    files = [e for e in entries if e.kind == "file"]
    dirs = [e for e in entries if e.kind == "dir"]

    installed_size = sum(e.installed_size for e in files)
    props_body = plist_dict(
        [
            ("architecture", "string", arch),
            ("homepage", "string", HOMEPAGE),
            ("installed_size", "integer", installed_size),
            ("license", "string", LICENSE),
            ("maintainer", "string", MAINTAINER),
            ("pkgname", "string", "darky"),
            ("pkgver", "string", f"darky-{version}_1"),
            ("run_depends", "array", VOID_DEPS),
            ("short_desc", "string", DESCRIPTION),
            ("version", "string", f"{version}_1"),
        ]
    )
    props_xml = plist_xml(props_body)

    dir_items = [("file", "/" + e.rel) for e in sorted(dirs, key=lambda x: x.rel)]
    file_items = []
    for entry in sorted(files, key=lambda x: x.rel):
        file_items.append(
            [
                ("file", "/" + entry.rel),
                ("sha256", hashlib.sha256(entry.data or b"").hexdigest()),
                ("size", entry.size),
            ]
        )
    # Build files.plist explicitly so both arrays use the same indentation.
    lines = ["<dict>\n", "\t<key>dirs</key>\n", "\t<array>\n"]
    for key, value in dir_items:
        lines.append("\t\t<dict>\n")
        lines.append(f"\t\t\t<key>{xml_escape(key)}</key>\n")
        lines.append(f"\t\t\t<string>{xml_escape(value)}</string>\n")
        lines.append("\t\t</dict>\n")
    lines.append("\t</array>\n")
    lines.append("\t<key>files</key>\n")
    lines.append("\t<array>\n")
    for item in file_items:
        lines.append("\t\t<dict>\n")
        for ik, iv in item:
            lines.append(f"\t\t\t<key>{xml_escape(ik)}</key>\n")
            if isinstance(iv, int):
                lines.append(f"\t\t\t<integer>{iv}</integer>\n")
            else:
                lines.append(f"\t\t\t<string>{xml_escape(iv)}</string>\n")
        lines.append("\t\t</dict>\n")
    lines.append("\t</array>\n")
    lines.append("</dict>\n")
    files_xml = plist_xml("".join(lines))

    members = [
        ("./props.plist", raw_file_entry("./props.plist", props_xml.encode()), None),
        ("./files.plist", raw_file_entry("./files.plist", files_xml.encode()), None),
    ]
    for entry in sorted(files, key=lambda x: x.rel):
        members.append(("./" + entry.rel, entry, None))
    payload = build_tar(members, timestamp, tarfile.USTAR_FORMAT)
    with open(out, "wb") as fh:
        fh.write(zstd_compress(payload))


# ── Solus eopkg ────────────────────────────────────────────────────────────
def eopkg_file_type(rel):
    path = "/" + rel
    if path.startswith(("/usr/bin/", "/bin/", "/usr/sbin/", "/sbin/", "/usr/libexec/")):
        return "executable"
    if path.startswith(("/usr/lib/", "/lib/")):
        return "library"
    if path.startswith("/usr/share/man/"):
        return "man"
    if path.startswith(("/usr/share/doc/", "/usr/share/help/", "/usr/share/gtk-doc/")):
        return "doc"
    if path.startswith("/usr/share/info/"):
        return "info"
    if path.startswith("/usr/share/locale/"):
        return "localedata"
    if path.startswith("/usr/include/"):
        return "header"
    if path.startswith("/etc/"):
        return "config"
    return "data"


def write_eopkg(stage, version, arch, out, timestamp):
    arch = canonical_arch(arch)
    entries = collect_entries(stage, include_dirs=True)
    files = sorted([e for e in entries if e.kind == "file"], key=lambda x: x.rel)
    installed_size = sum(e.size for e in files)
    date = datetime.datetime.fromtimestamp(timestamp, datetime.timezone.utc).strftime(
        "%Y-%m-%d"
    )

    source_xml = (
        "    <Source>\n"
        "        <Name>darky</Name>\n"
        f"        <Homepage>{xml_escape(HOMEPAGE)}</Homepage>\n"
        "        <Packager>\n"
        f"            <Name>{xml_escape(MAINTAINER_NAME)}</Name>\n"
        f"            <Email>{xml_escape(MAINTAINER_EMAIL)}</Email>\n"
        "        </Packager>\n"
        "    </Source>\n"
    )
    deps_xml = ""
    if SOLUS_DEPS:
        deps_xml = "        <RuntimeDependencies>\n" + "".join(
            f"            <Dependency>{xml_escape(dep)}</Dependency>\n"
            for dep in SOLUS_DEPS
        ) + "        </RuntimeDependencies>\n"
    nested_source = (
        "        <Source>\n"
        "            <Name>darky</Name>\n"
        f"            <Homepage>{xml_escape(HOMEPAGE)}</Homepage>\n"
        "            <Packager>\n"
        f"                <Name>{xml_escape(MAINTAINER_NAME)}</Name>\n"
        f"                <Email>{xml_escape(MAINTAINER_EMAIL)}</Email>\n"
        "            </Packager>\n"
        "        </Source>\n"
    )
    metadata = (
        "<PISI>\n"
        + source_xml
        + "    <Package>\n"
        "        <Name>darky</Name>\n"
        f'        <Summary xml:lang="en">{xml_escape(DESCRIPTION)}</Summary>\n'
        f'        <Description xml:lang="en">{xml_escape(LONG_DESCRIPTION)}</Description>\n'
        "        <PartOf>system.utils</PartOf>\n"
        f"        <License>{LICENSE}</License>\n"
        + deps_xml
        + "        <History>\n"
        '            <Update release="1">\n'
        f"                <Date>{date}</Date>\n"
        f"                <Version>{xml_escape(version)}</Version>\n"
        f"                <Comment>Darky {xml_escape(version)}</Comment>\n"
        f"                <Name>{xml_escape(MAINTAINER_NAME)}</Name>\n"
        f"                <Email>{xml_escape(MAINTAINER_EMAIL)}</Email>\n"
        "            </Update>\n"
        "        </History>\n"
        "        <BuildHost>solus</BuildHost>\n"
        "        <Distribution>Solus</Distribution>\n"
        "        <DistributionRelease>1</DistributionRelease>\n"
        f"        <Architecture>{arch}</Architecture>\n"
        f"        <InstalledSize>{installed_size}</InstalledSize>\n"
        "        <PackageFormat>1.2</PackageFormat>\n"
        + nested_source
        + "    </Package>\n"
        "</PISI>\n"
    )

    file_lines = ["<Files>\n"]
    for entry in files:
        file_lines.extend(
            [
                "    <File>\n",
                f"        <Path>{xml_escape(entry.rel)}</Path>\n",
                f"        <Type>{eopkg_file_type(entry.rel)}</Type>\n",
                f"        <Size>{entry.size}</Size>\n",
                "        <Uid>0</Uid>\n",
                "        <Gid>0</Gid>\n",
                f"        <Mode>{entry.mode:04o}</Mode>\n",
                f"        <Hash>{hashlib.sha1(entry.data or b'').hexdigest()}</Hash>\n",
                "    </File>\n",
            ]
        )
    file_lines.append("</Files>\n")
    files_xml = "".join(file_lines)

    members = []
    for entry in files:
        members.append((entry.rel, entry, None))
    install_tar = build_tar(members, timestamp, tarfile.USTAR_FORMAT)
    install_xz = lzma.compress(install_tar, format=lzma.FORMAT_XZ, preset=6)

    def add_bytes(zf, name, data, compress_type):
        zi = zipfile.ZipInfo(name)
        zi.date_time = (
            datetime.datetime.fromtimestamp(timestamp, datetime.timezone.utc).timetuple()[:6]
        )
        zi.create_system = 3
        zi.external_attr = (0o100644 & 0xFFFF) << 16
        zf.writestr(zi, data, compress_type=compress_type)

    with zipfile.ZipFile(out, "w") as zf:
        add_bytes(zf, "metadata.xml", metadata.encode("utf-8"), zipfile.ZIP_DEFLATED)
        add_bytes(zf, "files.xml", files_xml.encode("utf-8"), zipfile.ZIP_DEFLATED)
        add_bytes(zf, "install.tar.xz", install_xz, zipfile.ZIP_STORED)


# ── Gentoo GPKG (GLEP 78) ──────────────────────────────────────────────────
def write_gpkg(stage, version, arch, out, timestamp):
    arch = canonical_arch(arch)
    stem = f"darky-{version}-1"
    pf = f"darky-{version}"
    category = "x11-terms"
    keywords = {"x86_64": "amd64", "aarch64": "arm64", "armv7l": "arm"}[arch]
    entries = collect_entries(stage, include_dirs=True)

    metadata = {
        "BDEPEND": "virtual/pkgconfig",
        "BUILD_ID": "1",
        "CATEGORY": category,
        "DEFINED_PHASES": "compile install test",
        "DEPEND": GENTOO_RDEPEND.replace(" ", "\n"),
        "DESCRIPTION": DESCRIPTION,
        "EAPI": "8",
        "HOMEPAGE": HOMEPAGE,
        "IUSE": "",
        "KEYWORDS": keywords,
        "LICENSE": LICENSE,
        "PF": pf,
        "PN": "darky",
        "PV": version,
        "PVR": version,
        "RDEPEND": GENTOO_RDEPEND.replace(" ", "\n"),
        "SLOT": "0",
        "SRC_URI": f"https://github.com/amirx011/Darky/archive/refs/tags/v{version}.tar.gz -> {pf}.tar.gz",
        "USE": "",
    }

    metadata_members = []
    for key in sorted(metadata):
        value = metadata[key].encode("utf-8")
        entry = raw_file_entry(f"metadata/{key}", value, 0o644)
        metadata_members.append((f"metadata/{key}", entry, None))
    metadata_tar = build_tar(metadata_members, timestamp, tarfile.USTAR_FORMAT)
    metadata_zst = zstd_compress(metadata_tar)

    image_members = [
        ("image", Entry("image", "", "dir", 0o755), None),
    ]
    for entry in entries:
        image_members.append((f"image/{entry.rel}", entry, None))
    image_tar = build_tar(image_members, timestamp, tarfile.USTAR_FORMAT)
    image_zst = zstd_compress(image_tar)

    contents = [
        ("gpkg-1", b""),
        ("metadata.tar.zst", metadata_zst),
        ("image.tar.zst", image_zst),
    ]
    manifest_lines = []
    for name, data in contents:
        manifest_lines.append(
            "DATA {name} {size} BLAKE2B {blake} SHA512 {sha}".format(
                name=name,
                size=len(data),
                blake=hashlib.blake2b(data).hexdigest(),
                sha=hashlib.sha512(data).hexdigest(),
            )
        )
    manifest = ("\n".join(manifest_lines) + "\n").encode("utf-8")

    members = [
        (f"{stem}/gpkg-1", raw_file_entry(f"{stem}/gpkg-1", b"", 0o644), None),
        (
            f"{stem}/metadata.tar.zst",
            raw_file_entry(f"{stem}/metadata.tar.zst", metadata_zst, 0o644),
            None,
        ),
        (
            f"{stem}/image.tar.zst",
            raw_file_entry(f"{stem}/image.tar.zst", image_zst, 0o644),
            None,
        ),
        (
            f"{stem}/Manifest",
            raw_file_entry(f"{stem}/Manifest", manifest, 0o644),
            None,
        ),
    ]
    outer = build_tar(members, timestamp, tarfile.USTAR_FORMAT)
    with open(out, "wb") as fh:
        fh.write(outer)


# ── Nix NAR ───────────────────────────────────────────────────────────────
def nar_str(value):
    if isinstance(value, str):
        value = value.encode("utf-8")
    pad = (-len(value)) % 8
    return len(value).to_bytes(8, "little") + value + b"\x00" * pad


def nar_node(entry):
    if entry.kind == "dir":
        parts = [nar_str("("), nar_str("type"), nar_str("directory")]
        children = []
        for name in sorted(os.listdir(entry.path)):
            full = os.path.join(entry.path, name)
            st = os.lstat(full)
            if stat.S_ISDIR(st.st_mode):
                child = Entry(name, full, "dir", stat.S_IMODE(st.st_mode))
            elif stat.S_ISLNK(st.st_mode):
                target = os.readlink(full)
                child = Entry(
                    name,
                    full,
                    "symlink",
                    stat.S_IMODE(st.st_mode),
                    size=len(os.fsencode(target)),
                    link=target,
                )
            elif stat.S_ISREG(st.st_mode):
                with open(full, "rb") as fh:
                    data = fh.read()
                child = Entry(
                    name,
                    full,
                    "file",
                    stat.S_IMODE(st.st_mode),
                    size=len(data),
                    data=data,
                )
            else:
                raise SystemExit(f"package-writers: unsupported NAR file: {full}")
            children.append(child)
        for child in children:
            parts.extend(
                [
                    nar_str("entry"),
                    nar_str("("),
                    nar_str("name"),
                    nar_str(child.rel),
                    nar_str("node"),
                    nar_node(child),
                    nar_str(")"),
                ]
            )
        parts.append(nar_str(")"))
        return b"".join(parts)
    if entry.kind == "symlink":
        return b"".join(
            [
                nar_str("("),
                nar_str("type"),
                nar_str("symlink"),
                nar_str("target"),
                nar_str(entry.link or ""),
                nar_str(")"),
            ]
        )
    parts = [nar_str("("), nar_str("type"), nar_str("regular")]
    if entry.mode & 0o111:
        parts.extend([nar_str("executable"), nar_str("")])
    parts.extend(
        [
            nar_str("contents"),
            nar_str(entry.data or b""),
            nar_str(")"),
        ]
    )
    return b"".join(parts)


def write_nar(stage, version, arch, out, timestamp):
    arch = canonical_arch(arch)
    root = Entry("", os.path.abspath(stage), "dir", 0o755)
    nar = nar_str("nix-archive-1") + nar_node(root)
    with open(out, "wb") as fh:
        fh.write(nar)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="format", required=True)
    for fmt in ["apk", "xbps", "eopkg", "gpkg", "nar"]:
        p = sub.add_parser(fmt)
        p.add_argument("--stage", required=True)
        p.add_argument("--version", required=True)
        p.add_argument("--arch", required=True)
        p.add_argument("--out", required=True)
        p.add_argument("--timestamp", type=int, default=None)
    args = parser.parse_args()
    timestamp = args.timestamp
    if timestamp is None:
        timestamp = int(os.environ.get("SOURCE_DATE_EPOCH", time.time()))
    writers = {
        "apk": write_apk,
        "xbps": write_xbps,
        "eopkg": write_eopkg,
        "gpkg": write_gpkg,
        "nar": write_nar,
    }
    os.makedirs(os.path.dirname(os.path.abspath(args.out)), exist_ok=True)
    writers[args.format](args.stage, args.version, args.arch, args.out, timestamp)


if __name__ == "__main__":
    main()
