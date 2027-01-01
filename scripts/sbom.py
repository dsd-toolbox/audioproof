#!/usr/bin/env python3
"""Print the software bill of materials of a built program: CycloneDX 1.6, as JSON.

    python3 -I scripts/sbom.py target/release/audioproof > audioproof.cdx.json

scripts/release-file.sh writes one beside every archive. It names the crates that `cargo tree` names for the system it runs on (the
ones in the program and the ones that only help to compile it), each with its version, licence, and the SHA-256 of its package from
Cargo.lock; which crate needs which; and the compiler and, on Red Hat systems, the packages the linker takes files from.
It has no time and no random number in it (its serial number is made from its content), so the same build gives the same text.
"""

import hashlib
import json
import re
import shutil
import subprocess
import sys
import uuid
from pathlib import Path

PROGRAM = "audioproof"
REPOSITORY = "dsd-toolbox/audioproof"
# What the linker copies into a Linux program, or decides how it is laid out.
PACKAGES = ("rust", "rust-std-static", "gcc", "binutils", "glibc-devel")


def run(*args):
    return subprocess.run(args, check=True, capture_output=True, encoding="utf-8").stdout


def purl(package):
    if package["source"]:
        return f"pkg:cargo/{package['name']}@{package['version']}"
    # the crates of this repository are not on crates.io
    return f"pkg:github/{REPOSITORY}@v{package['version']}#crates/{package['name']}"


def component(package, kind, hashes):
    out = {"type": kind, "bom-ref": purl(package), "name": package["name"], "version": package["version"], "purl": purl(package)}
    if hashes:
        out["hashes"] = [{"alg": "SHA-256", "content": hashes}]
    if package["license"]:
        # "MIT/Apache-2.0" is the old way to write OR
        out["licenses"] = [{"expression": re.sub(r"\s*/\s*", " OR ", package["license"])}]
    return out


def tools(rustc):
    out = [{"type": "application", "name": "rustc", "version": re.search(r"^release: (.*)$", rustc, re.MULTILINE).group(1)}]
    if shutil.which("rpm"):
        for name in PACKAGES:
            found = subprocess.run(["rpm", "-q", "--qf", "%{VERSION}-%{RELEASE}\n", name], capture_output=True, encoding="utf-8")
            if found.returncode == 0:
                out.append({"type": "application", "name": f"rpm:{name}", "version": found.stdout.split()[0]})
    return out


def main():
    program = Path(sys.argv[1])
    rustc = run("rustc", "-vV")
    target = re.search(r"^host: (.*)$", rustc, re.MULTILINE).group(1)
    tree = run("cargo", "tree", "--locked", "-p", PROGRAM, "-e", "normal,build", "--prefix", "none", "--format", "{p}")
    used = {tuple(line.split()[:2]) for line in tree.splitlines() if line.strip()}
    meta = json.loads(run("cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", target))
    packages = {p["id"]: p for p in meta["packages"] if (p["name"], "v" + p["version"]) in used}
    if len(packages) != len(used):
        sys.exit(f"cargo tree names {len(used)} crates, cargo metadata has {len(packages)} of them")

    lock = Path("Cargo.lock").read_text(encoding="utf-8")
    sums = dict(((n, v), c) for n, v, c in re.findall(r'name = "(.*)"\nversion = "(.*)"\nsource = ".*"\nchecksum = "(.*)"', lock))
    missing = [p["name"] for p in packages.values() if p["source"] and (p["name"], p["version"]) not in sums]
    if missing:
        sys.exit("no checksum in Cargo.lock: " + ", ".join(missing))

    root = next(p for p in packages.values() if p["name"] == PROGRAM)
    rest = sorted((p for p in packages.values() if p is not root), key=purl)
    needs = {}
    for node in meta["resolve"]["nodes"]:
        if node["id"] in packages:
            # `kind` is null for a normal dependency; one for the tests only is left out
            deps = {d["pkg"] for d in node["deps"] if any(k["kind"] in (None, "build") for k in d["dep_kinds"])}
            needs[purl(packages[node["id"]])] = sorted(purl(packages[d]) for d in deps if d in packages)

    whole = component(root, "application", hashlib.sha256(program.read_bytes()).hexdigest())
    whole["properties"] = [{"name": "target", "value": target}]
    bom = {
        "$schema": "http://cyclonedx.org/schema/bom-1.6.schema.json",
        "bomFormat": "CycloneDX",
        "specVersion": "1.6",
        "version": 1,
        "metadata": {"tools": {"components": tools(rustc)}, "component": whole},
        "components": [component(p, "library", sums.get((p["name"], p["version"]))) for p in rest],
        "dependencies": [{"ref": ref, "dependsOn": needs[ref]} for ref in sorted(needs)],
    }
    # optional in CycloneDX, but actions/attest takes no file without it
    bom["serialNumber"] = f"urn:uuid:{uuid.uuid5(uuid.NAMESPACE_URL, json.dumps(bom, sort_keys=True))}"
    sys.stdout.reconfigure(encoding="utf-8", newline="\n")
    print(json.dumps(bom, indent=1))


if __name__ == "__main__":
    main()
