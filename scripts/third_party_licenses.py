#!/usr/bin/env python3
"""Print the licence notices of the crates that are built into the program.

    python3 -I scripts/third_party_licenses.py > THIRD-PARTY-LICENSES

release.yml puts the result into every archive. The crates are those that `cargo tree` names for the system it runs on, and each
one gets its licence and notice files. Ends with an error when a crate has no such file and is not listed in NO_FILE.
"""

import json
import re
import subprocess
import sys
from pathlib import Path

PROGRAM = "dsd-measure"
# File names, without what follows a dot, dash or underscore, that carry a licence or a notice.
STEMS = {"LICENSE", "LICENCE", "COPYING", "NOTICE", "UNLICENSE", "COPYRIGHT"}
# Crates whose package has no licence file, looked at by a person: the licence is named in their Cargo.toml only.
NO_FILE = set()


def cargo(*args):
    return subprocess.run(["cargo", *args], check=True, capture_output=True, encoding="utf-8").stdout


def main():
    tree = cargo("tree", "--locked", "-p", PROGRAM, "-e", "normal,build", "--prefix", "none", "--format", "{p}")
    used = {tuple(line.split()[:2]) for line in tree.splitlines() if line.strip()}
    packages = json.loads(cargo("metadata", "--locked", "--format-version", "1"))["packages"]
    crates = sorted(
        (p for p in packages if p["source"] and (p["name"], "v" + p["version"]) in used),
        key=lambda p: (p["name"], p["version"]),
    )
    if not crates:
        sys.exit("no crates found")
    texts, bare = {}, []
    for p in crates:
        folder = Path(p["manifest_path"]).parent
        files = [f for f in sorted(folder.iterdir()) if f.is_file() and re.split(r"[._-]", f.name.upper())[0] in STEMS]
        if p["license_file"] and folder / p["license_file"] not in files:
            files.append(folder / p["license_file"])
        name = f"{p['name']} {p['version']}"
        if not files:
            bare.append(name)
        for f in files:
            text = f.read_text(encoding="utf-8", errors="replace").replace("\r\n", "\n").strip()
            who = texts.setdefault(text, [])
            if name not in who:
                who.append(name)
    unknown = [n for n in bare if n.split()[0] not in NO_FILE]
    if unknown:
        sys.exit("no licence file in: " + ", ".join(unknown))
    out = [f"{PROGRAM} contains these Rust crates, each under its own licence. The texts follow.\n"]
    out += [f"{p['name']} {p['version']}: {p['license'] or 'see its licence file'}" for p in crates]
    for text, who in sorted(texts.items(), key=lambda kv: (kv[1], kv[0])):
        out += ["", "=" * 78, *who, "=" * 78, "", text]
    sys.stdout.reconfigure(encoding="utf-8", newline="\n")
    print("\n".join(out))


if __name__ == "__main__":
    main()
