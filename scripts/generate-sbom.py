#!/usr/bin/env python3
"""Generate a deterministic CycloneDX 1.5 JSON SBOM from Cargo.lock.

The generator uses only the Python standard library so release pipelines do
not need extra tooling. Output is byte-for-byte deterministic for a given
Cargo.lock and VERSION: components and dependencies are sorted, and the BOM
serial number is derived from a SHA-256 digest instead of a random UUID.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import sys
import tomllib
from pathlib import Path


def deterministic_uuid(seed: bytes) -> str:
    digest = bytearray(hashlib.sha256(seed).digest()[:16])
    digest[6] = (digest[6] & 0x0F) | 0x50
    digest[8] = (digest[8] & 0x3F) | 0x80
    hex_digest = digest.hex()
    return (
        f"{hex_digest[0:8]}-{hex_digest[8:12]}-{hex_digest[12:16]}-"
        f"{hex_digest[16:20]}-{hex_digest[20:32]}"
    )


def purl(name: str, version: str) -> str:
    return f"pkg:cargo/{name}@{version}"


def build_bom(lock_bytes: bytes, version: str) -> dict:
    lock = tomllib.loads(lock_bytes.decode("utf-8"))
    packages = lock.get("package", [])
    if not isinstance(packages, list):
        raise ValueError("Cargo.lock has no [[package]] entries")

    # Index package names to all matching (name, version) pairs so ambiguous
    # dependency entries such as "bitflags 2.13.2" resolve deterministically.
    by_name: dict[str, list[str]] = {}
    records: list[dict] = []
    for pkg in packages:
        if not isinstance(pkg, dict) or "name" not in pkg or "version" not in pkg:
            raise ValueError("malformed package entry in Cargo.lock")
        name = str(pkg["name"])
        pkg_version = str(pkg["version"])
        source = pkg.get("source")
        ref = purl(name, pkg_version)
        record = {
            "name": name,
            "version": pkg_version,
            "source": source,
            "checksum": pkg.get("checksum"),
            "dependencies": [str(dep) for dep in pkg.get("dependencies", [])],
            "ref": ref,
        }
        records.append(record)
        by_name.setdefault(name, []).append(ref)

    def resolve(dep: str) -> str | None:
        parts = dep.split()
        if len(parts) == 2:
            candidate = purl(parts[0], parts[1])
            return candidate if candidate in refs else None
        candidates = by_name.get(dep, [])
        if len(candidates) == 1:
            return candidates[0]
        if candidates:
            return sorted(candidates)[0]
        return None

    refs = {record["ref"] for record in records}
    components = []
    dependencies = []

    for record in sorted(records, key=lambda r: (r["name"], r["version"], r["ref"])):
        name = record["name"]
        pkg_version = record["version"]
        ref = record["ref"]
        is_workspace = record["source"] is None
        component_type = (
            "application" if is_workspace and name == "darky" else "library"
        )
        component = {
            "type": component_type,
            "bom-ref": ref,
            "name": name,
            "version": pkg_version,
            "purl": ref,
        }
        if is_workspace:
            component["properties"] = [
                {"name": "darky:workspace", "value": "true"},
            ]
        else:
            component["externalReferences"] = [
                {
                    "type": "distribution",
                    "url": f"https://crates.io/crates/{name}/{pkg_version}",
                }
            ]
        if record["checksum"]:
            component["hashes"] = [
                {"alg": "SHA-256", "content": str(record["checksum"])}
            ]
        components.append(component)

        depends_on = sorted(
            {
                resolved
                for dep in record["dependencies"]
                if (resolved := resolve(dep)) is not None
            }
        )
        dependencies.append({"ref": ref, "dependsOn": depends_on})

    root_ref = purl("darky", version)
    metadata = {
        "tools": {
            "components": [
                {
                    "type": "application",
                    "name": "darky-sbom-generator",
                    "version": "1.0.0",
                }
            ]
        },
        "component": {
            "type": "application",
            "bom-ref": root_ref,
            "name": "darky",
            "version": version,
        },
    }

    serial_input = lock_bytes + b"\0" + version.encode("utf-8")
    return {
        "$schema": "http://cyclonedx.org/schema/bom-1.5.schema.json",
        "bomFormat": "CycloneDX",
        "specVersion": "1.5",
        "serialNumber": f"urn:uuid:{deterministic_uuid(serial_input)}",
        "version": 1,
        "metadata": metadata,
        "components": components,
        "dependencies": dependencies,
    }


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description="Generate a deterministic CycloneDX 1.5 SBOM from Cargo.lock"
    )
    parser.add_argument("--lockfile", default="Cargo.lock")
    parser.add_argument("--version-file", default="VERSION")
    parser.add_argument("--output", "-o", default="-")
    args = parser.parse_args(argv)

    lock_path = Path(args.lockfile)
    version_path = Path(args.version_file)
    lock_bytes = lock_path.read_bytes()
    version = version_path.read_text(encoding="utf-8").strip()
    if not version:
        raise SystemExit(f"empty version file: {version_path}")

    bom = build_bom(lock_bytes, version)
    text = json.dumps(bom, indent=2, sort_keys=True) + "\n"
    if args.output == "-":
        sys.stdout.write(text)
    else:
        out = Path(args.output)
        out.parent.mkdir(parents=True, exist_ok=True)
        out.write_text(text, encoding="utf-8")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
