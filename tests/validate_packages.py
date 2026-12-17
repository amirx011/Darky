#!/usr/bin/env python3
"""Structural validation of Darky cross-architecture package artifacts."""
import argparse
import hashlib
import io
import lzma
import os
import plistlib
import re
import shutil
import struct
import subprocess
import sys
import tarfile
import zipfile
import zlib
import xml.etree.ElementTree as ET

ALL_FORMATS = ["deb", "rpm", "arch", "appimage", "tarball", "apk", "xbps", "ebuild", "eopkg", "nix"]
ALIASES = {"gpkg": "ebuild", "nar": "nix"}

ARCH = {
    "x86_64": dict(deb="amd64", rpm="x86_64", arch="x86_64", appimage="x86_64",
                   apk="x86_64", xbps="x86_64", eopkg="x86_64", nix="x86_64-linux",
                   gpkg="amd64"),
    "aarch64": dict(deb="arm64", rpm="aarch64", arch="aarch64", appimage="aarch64",
                    apk="aarch64", xbps="aarch64", eopkg="aarch64", nix="aarch64-linux",
                    gpkg="arm64"),
    "armv7l": dict(deb="armhf", rpm="armv7hl", arch="armv7h", appimage="armhf",
                   apk="armv7", xbps="armv7l", eopkg="armv7l", nix="armv7l-linux",
                   gpkg="arm"),
}

CORE_PATHS = [
    "usr/bin/darky",
    "usr/share/applications/darky.desktop",
    "usr/share/metainfo/dev.darky.Darky.metainfo.xml",
    "usr/share/icons/hicolor/32x32/apps/darky.png",
    "usr/share/icons/hicolor/48x48/apps/darky.png",
    "usr/share/icons/hicolor/128x128/apps/darky.png",
    "usr/share/icons/hicolor/256x256/apps/darky.png",
    "usr/share/icons/hicolor/512x512/apps/darky.png",
    "usr/share/licenses/darky/LICENSE",
    "usr/share/doc/darky/README.md",
]


def fail(msg):
    raise AssertionError(msg)


def expected_names(version, arch, formats):
    a = ARCH[arch]
    names = {
        "deb": f"darky_{version}_{a['deb']}.deb",
        "rpm": f"darky-{version}-1.{a['rpm']}.rpm",
        "arch": f"darky-{version}-1-{a['arch']}.pkg.tar.zst",
        "appimage": f"Darky-{version}-{a['appimage']}.AppImage",
        "tarball": f"darky-{version}-linux-{arch}.tar.gz",
        "apk": f"darky-{version}-r0.{a['apk']}.apk",
        "xbps": f"darky-{version}_1.{a['xbps']}.xbps",
        "ebuild": f"darky-{version}-1.gpkg.tar",
        "eopkg": f"darky-{version}-1-1-{a['eopkg']}.eopkg",
        "nix": f"darky-{version}-{a['nix']}.nar",
    }
    return {fmt: names[fmt] for fmt in formats}


def check_file_list(out, version, arch, formats):
    names = expected_names(version, arch, formats)
    actual = sorted(n for n in os.listdir(out) if not n.startswith("."))
    expected = sorted(list(names.values()) + ["SHA256SUMS"])
    if actual != expected:
        fail(f"output list mismatch: actual={actual} expected={expected}")
    sums = {}
    for line in open(os.path.join(out, "SHA256SUMS"), encoding="utf-8"):
        line = line.strip()
        if not line:
            continue
        digest, name = line.split(None, 1)
        sums[name] = digest
    if set(sums) != set(names.values()):
        fail(f"SHA256SUMS entries mismatch: {sorted(sums)} vs {sorted(names.values())}")
    for name in names.values():
        data = open(os.path.join(out, name), "rb").read()
        if hashlib.sha256(data).hexdigest() != sums.get(name):
            fail(f"SHA256SUMS mismatch for {name}")
    return names


def run(cmd, **kw):
    return subprocess.run(cmd, check=True, capture_output=True, **kw)


def check_deb(path, version, arch):
    fields = {}
    out = run(["dpkg-deb", "-f", path]).stdout.decode()
    for line in out.splitlines():
        if ":" in line:
            k, v = line.split(":", 1)
            fields[k.strip()] = v.strip()
    if fields.get("Package") != "darky":
        fail(f"deb package name: {fields.get('Package')}")
    if fields.get("Version") != version:
        fail(f"deb version: {fields.get('Version')}")
    if fields.get("Architecture") != ARCH[arch]["deb"]:
        fail(f"deb arch: {fields.get('Architecture')}")
    for dep in ["libwayland-client0", "libwayland-egl1", "libxkbcommon0",
                "libvulkan1", "libegl1", "libgl1", "libfontconfig1", "libfreetype6"]:
        if dep not in fields.get("Depends", ""):
            fail(f"deb Depends missing {dep}")
    contents = run(["dpkg-deb", "-c", path]).stdout.decode()
    for rel in CORE_PATHS:
        if rel not in contents:
            fail(f"deb missing {rel}")
    import tempfile
    with tempfile.TemporaryDirectory() as td:
        run(["dpkg-deb", "-e", path, td])
        for name in ["control", "postinst", "postrm", "md5sums"]:
            if not os.path.isfile(os.path.join(td, name)):
                fail(f"deb control missing {name}")


def check_rpm(path, version, arch):
    if not shutil.which("rpm"):
        fail("rpm command missing for validation")
    fmt = "%{NAME}|%{VERSION}|%{RELEASE}|%{ARCH}"
    out = run(["rpm", "-qp", "--queryformat", fmt, path]).stdout.decode().strip()
    if out != f"darky|{version}|1|{ARCH[arch]['rpm']}":
        fail(f"rpm metadata: {out}")
    files = run(["rpm", "-qlp", path]).stdout.decode().splitlines()
    for rel in CORE_PATHS:
        want = "/" + rel
        if want not in files:
            fail(f"rpm missing {want}")
    desc = run(["rpm", "-qp", "--queryformat", "%{DESCRIPTION}", path]).stdout.decode()
    if "twelve" not in desc or "colour" not in desc:
        fail("rpm description not updated")
    if "webkit" in desc.lower() and "no webkit" not in desc.lower():
        fail("rpm description mentions webkit incorrectly")


def check_arch(path, version, arch):
    listing = run(["bsdtar", "-tf", path]).stdout.decode().splitlines()
    for name in [".PKGINFO", ".MTREE"] + CORE_PATHS:
        if name not in listing:
            fail(f"arch package missing {name}")
    pkginfo = run(["bsdtar", "-xOf", path, ".PKGINFO"]).stdout.decode()
    if f"pkgver = {version}-1" not in pkginfo:
        fail("arch PKGINFO pkgver")
    if f"arch = {ARCH[arch]['arch']}" not in pkginfo:
        fail("arch PKGINFO arch")
    for dep in ["depend = wayland", "depend = vulkan-icd-loader", "depend = hicolor-icon-theme"]:
        if dep not in pkginfo:
            fail(f"arch PKGINFO missing {dep}")


def check_tarball(path, version, arch, fake_bytes):
    with tarfile.open(path, "r:gz") as tf:
        names = tf.getnames()
        prefix = f"darky-{version}/"
        for rel in ["darky", "install.sh", "darky.png", "darky-128.png",
                    "darky.desktop", "README.md", "LICENSE"]:
            if prefix + rel not in names:
                fail(f"tarball missing {prefix + rel}")
        info = tf.getmember(prefix + "darky")
        if not (info.mode & 0o111):
            fail("tarball binary not executable")
        if tf.extractfile(prefix + "darky").read() != fake_bytes:
            fail("tarball binary content mismatch")
        install = tf.extractfile(prefix + "install.sh").read().decode()
        if "HERE=" not in install:
            fail("tarball install.sh not standalone")


def check_appimage(out, version, arch, appimage_log):
    path = os.path.join(out, f"Darky-{version}-{ARCH[arch]['appimage']}.AppImage")
    payload = open(path, "rb").read()
    want = f"FAKE-APPIMAGE {ARCH[arch]['appimage']}\n".encode()
    if payload != want:
        fail(f"AppImage fake payload: {payload!r}")
    log = open(appimage_log, encoding="utf-8").read()
    needle = f"ARCH={ARCH[arch]['appimage']} ARGS=--no-appstream "
    if needle not in log:
        fail(f"appimagetool did not run with {needle!r}: {log!r}")
    appdir = os.path.join(out, ".work", "appimage", "Darky.AppDir")
    for rel in ["AppRun", "darky.png", "darky.desktop"] + CORE_PATHS:
        target = os.path.join(appdir, rel)
        if rel == ".DirIcon":
            target = os.path.join(appdir, rel)
        if not os.path.exists(target):
            fail(f"AppDir missing {rel}")
    if not os.access(os.path.join(appdir, "AppRun"), os.X_OK):
        fail("AppExec not executable")
    apprun = open(os.path.join(appdir, "AppRun"), encoding="utf-8").read()
    if "usr/bin/darky" not in apprun:
        fail("AppRun does not launch darky")


def split_gzip(data):
    members = []
    pos = 0
    while pos < len(data):
        d = zlib.decompressobj(16 + zlib.MAX_WBITS)
        out = d.decompress(data[pos:]) + d.flush()
        consumed = len(data) - pos - len(d.unused_data)
        if consumed <= 0:
            fail("gzip member parse made no progress")
        members.append((out, data[pos:pos + consumed]))
        pos += consumed
    return members


def check_apk(path, version, arch):
    data = open(path, "rb").read()
    members = split_gzip(data)
    if len(members) != 2:
        fail(f"apk expected 2 gzip members, got {len(members)}")
    control_tar, _ = members[0]
    data_tar, data_raw = members[1]
    with tarfile.open(fileobj=io.BytesIO(control_tar), mode="r:") as tf:
        names = tf.getnames()
        if ".PKGINFO" not in names:
            fail(f"apk control missing .PKGINFO: {names}")
        pkginfo = tf.extractfile(".PKGINFO").read().decode()
    for line in ["pkgname = darky", f"pkgver = {version}-r0",
                 f"arch = {ARCH[arch]['apk']}", "license = MIT",
                 f"datahash = {hashlib.sha256(data_raw).hexdigest()}"]:
        if line not in pkginfo:
            fail(f"apk .PKGINFO missing {line!r}")
    if "depend = so:libwayland-client.so.0" not in pkginfo:
        fail("apk .PKGINFO missing wayland dependency")
    with tarfile.open(fileobj=io.BytesIO(data_tar), mode="r:") as tf:
        names = tf.getnames()
        for rel in CORE_PATHS:
            if "./" + rel not in names:
                fail(f"apk data missing ./{rel}")


def zstd_decompress(path):
    return run(["zstd", "-dc", path]).stdout


def check_xbps(path, version, arch):
    raw = zstd_decompress(path)
    with tarfile.open(fileobj=io.BytesIO(raw), mode="r:") as tf:
        names = tf.getnames()
        for name in ["./props.plist", "./files.plist"] + ["./" + p for p in CORE_PATHS]:
            if name not in names:
                fail(f"xbps missing {name}")
        props = plistlib.loads(tf.extractfile("./props.plist").read())
        files = plistlib.loads(tf.extractfile("./files.plist").read())
        binary = tf.extractfile("./usr/bin/darky").read()
    if props.get("pkgname") != "darky":
        fail("xbps pkgname")
    if props.get("version") != f"{version}_1" or props.get("pkgver") != f"darky-{version}_1":
        fail("xbps version")
    if props.get("architecture") != ARCH[arch]["xbps"]:
        fail(f"xbps architecture: {props.get('architecture')}")
    deps = props.get("run_depends", [])
    if "libwayland-client>=0" not in deps or "vulkan-loader>=0" not in deps:
        fail("xbps run_depends")
    if not all(re.fullmatch(r"[A-Za-z0-9_+.-]+>=0", d) for d in deps):
        fail(f"xbps unversioned run_depends: {deps}")
    entries = {item["file"]: item for item in files.get("files", [])}
    if "/usr/bin/darky" not in entries:
        fail("xbps files.plist missing /usr/bin/darky")
    if entries["/usr/bin/darky"]["sha256"] != hashlib.sha256(binary).hexdigest():
        fail("xbps files.plist sha256 mismatch")
    if "/usr/bin" not in [d["file"] for d in files.get("dirs", [])]:
        fail("xbps files.plist dirs missing /usr/bin")


def check_eopkg(path, version, arch):
    with zipfile.ZipFile(path) as zf:
        names = sorted(zf.namelist())
        if names != ["files.xml", "install.tar.xz", "metadata.xml"]:
            fail(f"eopkg members: {names}")
        meta = ET.fromstring(zf.read("metadata.xml"))
        files_xml = ET.fromstring(zf.read("files.xml"))
        install_xz = zf.read("install.tar.xz")
    pkg = meta.find("Package")
    if pkg.findtext("Name") != "darky":
        fail("eopkg name")
    if pkg.findtext("Architecture") != ARCH[arch]["eopkg"]:
        fail(f"eopkg arch: {pkg.findtext('Architecture')}")
    if pkg.findtext("PartOf") != "system.utils":
        fail(f"eopkg PartOf: {pkg.findtext('PartOf')}")
    if pkg.findtext("History/Update/Version") != version:
        fail("eopkg version")
    update = pkg.find("History/Update")
    if update is None or update.get("release") != "1":
        fail("eopkg update release")
    dep_els = pkg.findall("RuntimeDependencies/Dependency")
    if any(el.get("release") is not None for el in dep_els):
        fail("eopkg RuntimeDependencies must not pin exact release=")
    dep_names = {el.text for el in dep_els}
    if "vulkan-loader" not in dep_names or "vulkan" in dep_names:
        fail(f"eopkg RuntimeDependencies invalid: {sorted(dep_names)}")
    paths = {el.findtext("Path") for el in files_xml.findall("File")}
    for rel in CORE_PATHS:
        if rel not in paths:
            fail(f"eopkg files.xml missing {rel}")
    install_raw = lzma.decompress(install_xz)
    with tarfile.open(fileobj=io.BytesIO(install_raw), mode="r:") as tf:
        names = tf.getnames()
        for rel in CORE_PATHS:
            if rel not in names:
                fail(f"eopkg install.tar.xz missing {rel}")


def parse_nar(data):
    pos = 0

    def read_str():
        nonlocal pos
        if pos + 8 > len(data):
            fail("nar truncated string length")
        n = struct.unpack("<Q", data[pos:pos + 8])[0]
        pos += 8
        if pos + n > len(data):
            fail("nar truncated string body")
        value = data[pos:pos + n]
        pos += n + ((-n) % 8)
        if pos > len(data):
            fail("nar truncated padding")
        return value

    if read_str() != b"nix-archive-1":
        fail("nar missing magic")

    def parse_node():
        if read_str() != b"(":
            fail("nar node missing (")
        if read_str() != b"type":
            fail("nar node missing type")
        kind = read_str()
        if kind == b"directory":
            entries = {}
            while True:
                tok = read_str()
                if tok == b")":
                    return ("dir", entries)
                if tok != b"entry":
                    fail(f"nar directory token {tok!r}")
                if read_str() != b"(" or read_str() != b"name":
                    fail("nar entry header")
                name = read_str().decode()
                if read_str() != b"node":
                    fail("nar entry missing node")
                entries[name] = parse_node()
                if read_str() != b")":
                    fail("nar entry missing )")
        if kind == b"symlink":
            if read_str() != b"target":
                fail("nar symlink missing target")
            target = read_str().decode()
            if read_str() != b")":
                fail("nar symlink missing )")
            return ("symlink", target)
        if kind == b"regular":
            tok = read_str()
            executable = False
            if tok == b"executable":
                if read_str() != b"":
                    fail("nar executable marker")
                executable = True
                tok = read_str()
            if tok != b"contents":
                fail(f"nar regular token {tok!r}")
            contents = read_str()
            if read_str() != b")":
                fail("nar regular missing )")
            return ("file", contents, executable)
        fail(f"nar unknown kind {kind!r}")

    root = parse_node()
    if pos != len(data):
        fail(f"nar trailing bytes: {len(data) - pos}")
    return root


def nar_lookup(node, path):
    cur = node
    for part in path.split("/"):
        if cur[0] != "dir":
            fail(f"nar path {path} not a directory at {part}")
        if part not in cur[1]:
            fail(f"nar missing {path} (at {part})")
        cur = cur[1][part]
    return cur


def check_nar(path, version, arch, fake_bytes):
    root = parse_nar(open(path, "rb").read())
    if root[0] != "dir":
        fail("nar root not directory")
    for rel in CORE_PATHS:
        node = nar_lookup(root, rel)
        if node[0] != "file":
            fail(f"nar {rel} not a regular file")
    binary = nar_lookup(root, "usr/bin/darky")
    if binary[1] != fake_bytes:
        fail("nar binary content mismatch")
    if not binary[2]:
        fail("nar binary not executable")


def check_gpkg(path, version, arch):
    with tarfile.open(path, "r:") as tf:
        stem = f"darky-{version}-1"
        names = set(tf.getnames())
        expected = {f"{stem}/gpkg-1", f"{stem}/metadata.tar.zst",
                    f"{stem}/image.tar.zst", f"{stem}/Manifest"}
        if names != expected:
            fail(f"gpkg outer members: {sorted(names)}")
        blobs = {name: tf.extractfile(name).read() for name in names}
    params = {}
    for line in blobs[f"{stem}/Manifest"].decode().splitlines():
        if not line.startswith("DATA "):
            fail(f"gpkg manifest line: {line}")
        match = re.fullmatch(
            r"DATA (\S+) (\d+) BLAKE2B ([0-9a-f]{128}) SHA512 ([0-9a-f]{128})", line)
        if not match:
            fail(f"gpkg manifest format: {line}")
        name, size, blake, sha = match.groups()
        payload = blobs[f"{stem}/{name}"]
        if len(payload) != int(size):
            fail(f"gpkg manifest size mismatch for {name}")
        if hashlib.blake2b(payload).hexdigest() != blake:
            fail(f"gpkg blake2b mismatch for {name}")
        if hashlib.sha512(payload).hexdigest() != sha:
            fail(f"gpkg sha512 mismatch for {name}")
        params[name] = payload

    meta_raw = run(["zstd", "-dc"], input=params["metadata.tar.zst"]).stdout
    metadata = {}
    with tarfile.open(fileobj=io.BytesIO(meta_raw), mode="r:") as tf:
        for member in tf.getmembers():
            if member.name.startswith("metadata/"):
                metadata[member.name[len("metadata/"):]] = tf.extractfile(member).read().decode()
    expected_meta = {
        "PF": f"darky-{version}",
        "PN": "darky",
        "PV": version,
        "PVR": version,
        "BUILD_ID": "1",
        "CATEGORY": "x11-terms",
        "KEYWORDS": ARCH[arch]["gpkg"],
        "EAPI": "8",
        "LICENSE": "MIT",
    }
    for key, value in expected_meta.items():
        if metadata.get(key) != value:
            fail(f"gpkg metadata {key}: {metadata.get(key)!r} != {value!r}")
    if "wayland" not in metadata.get("RDEPEND", ""):
        fail("gpkg RDEPEND missing wayland")

    image_raw = run(["zstd", "-dc"], input=params["image.tar.zst"]).stdout
    with tarfile.open(fileobj=io.BytesIO(image_raw), mode="r:") as tf:
        names = tf.getnames()
        for rel in CORE_PATHS:
            if "image/" + rel not in names:
                fail(f"gpkg image missing image/{rel}")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--version", required=True)
    ap.add_argument("--arch", required=True, choices=sorted(ARCH))
    ap.add_argument("--out", required=True)
    ap.add_argument("--appimage-log")
    ap.add_argument("--formats", default=",".join(ALL_FORMATS))
    ap.add_argument("--fake-binary")
    args = ap.parse_args()

    formats = []
    for item in args.formats.split(","):
        item = item.strip()
        if not item:
            continue
        item = ALIASES.get(item, item)
        if item not in ALL_FORMATS:
            fail(f"unknown format in validator: {item}")
        if item not in formats:
            formats.append(item)
    version, arch, out = args.version, args.arch, args.out
    names = check_file_list(out, version, arch, formats)
    fake_bytes = None
    if args.fake_binary:
        fake_bytes = open(args.fake_binary, "rb").read()

    if "deb" in formats:
        check_deb(os.path.join(out, names["deb"]), version, arch)
    if "rpm" in formats:
        check_rpm(os.path.join(out, names["rpm"]), version, arch)
    if "arch" in formats:
        check_arch(os.path.join(out, names["arch"]), version, arch)
    if "tarball" in formats:
        if fake_bytes is None:
            fail("validator needs --fake-binary for tarball checks")
        check_tarball(os.path.join(out, names["tarball"]), version, arch, fake_bytes)
    if "appimage" in formats:
        if not args.appimage_log:
            fail("validator needs --appimage-log for appimage checks")
        check_appimage(out, version, arch, args.appimage_log)
    if "apk" in formats:
        check_apk(os.path.join(out, names["apk"]), version, arch)
    if "xbps" in formats:
        check_xbps(os.path.join(out, names["xbps"]), version, arch)
    if "eopkg" in formats:
        check_eopkg(os.path.join(out, names["eopkg"]), version, arch)
    if "ebuild" in formats:
        check_gpkg(os.path.join(out, names["ebuild"]), version, arch)
    if "nix" in formats:
        if fake_bytes is None:
            fail("validator needs --fake-binary for nar checks")
        check_nar(os.path.join(out, names["nix"]), version, arch, fake_bytes)
    print(f"ok: {arch} ({', '.join(formats)})")


if __name__ == "__main__":
    try:
        main()
    except Exception as exc:
        print(f"validation failed: {exc}", file=sys.stderr)
        sys.exit(1)
