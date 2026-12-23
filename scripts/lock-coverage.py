#!/usr/bin/env python3
"""Does requirements.lock hold the SHA-256 of a wheel for every runner the gate action supports?

For each locked package version the script reads the list of files PyPI publishes (the public JSON API; needs HTTPS)
and, for each combination of Python (3.11, 3.12, 3.13, 3.14) and platform (Linux x86-64, macOS arm64), finds the wheels
that install there and checks that their SHA-256 is in the lock. A package that has no wheel for a combination is
reported as "source only" (pip would build it; with --require-hashes the sdist hash must be locked, which is checked too).
Exit status 1 when a wheel's hash is missing. Standard library only.
"""

import json
import re
import sys
import urllib.request
from pathlib import Path

LOCK = Path(__file__).resolve().parents[1] / "requirements.lock"
PLATFORMS = {"linux-x86_64": lambda p: "manylinux" in p and "x86_64" in p,
             "macos-arm64": lambda p: p.startswith("macosx") and ("arm64" in p or "universal2" in p)}
PYTHONS = ["cp311", "cp312", "cp313", "cp314"]


def entries(text):
    out, cur = [], None
    for ln in text.splitlines():
        m = re.match(r"^([A-Za-z0-9_.-]+)==([^ ;\\]+)(?: ; (.*?))?(?: \\)?$", ln)
        if m:
            cur = {"name": m.group(1), "version": m.group(2), "marker": m.group(3) or "", "hashes": set()}
            out.append(cur)
        elif cur is not None:
            cur["hashes"].update(re.findall(r"--hash=sha256:([0-9a-f]{64})", ln))
    return out


def applies(marker, py):
    n = int(py[3:])
    m = re.search(r"python_full_version (<|>=) '3\.(\d+)'", marker)
    if m:
        lim = int(m.group(2))
        return n < lim if m.group(1) == "<" else n >= lim
    return True  # other markers (platform) are not used by this lock for wheels we look at


def wheel_ok(fn, py, plat):
    m = re.match(r"^.+?-.+?(?:-\d[^-]*)?-([^-]+)-([^-]+)-([^-]+)\.whl$", fn)
    if not m:
        return False
    pytag, abi, plattag = m.groups()
    pys = pytag.split(".")
    if "py3" in pys or "py2.py3" in pytag or any(t in ("py3", "py2") for t in pys):
        return True
    cp_ok = py in pys or (abi == "abi3" and any(t.startswith("cp3") and int(t[3:] or 0) <= int(py[3:]) for t in pys))
    return cp_ok and any(PLATFORMS[plat](t) for t in plattag.split(".")) or (py in pys and plattag == "any")


def main():
    bad, rows = 0, []
    for e in entries(LOCK.read_text(encoding="utf-8")):
        url = f"https://pypi.org/pypi/{e['name']}/{e['version']}/json"
        with urllib.request.urlopen(url, timeout=60) as r:  # noqa: S310 (fixed https host)
            files = json.load(r)["urls"]
        for py in PYTHONS:
            if not applies(e["marker"], py):
                continue
            for plat in PLATFORMS:
                wheels = [f for f in files if f["packagetype"] == "bdist_wheel" and wheel_ok(f["filename"], py, plat)]
                if not wheels:
                    sd = [f for f in files if f["packagetype"] == "sdist"]
                    ok = bool(sd) and all(f["digests"]["sha256"] in e["hashes"] for f in sd)
                    rows.append(f"{e['name']}=={e['version']} {py} {plat}: source only, sdist hash {'in the lock' if ok else 'MISSING'}")
                    bad += not ok
                    continue
                miss = [f["filename"] for f in wheels if f["digests"]["sha256"] not in e["hashes"]]
                bad += bool(miss)
                rows.append(f"{e['name']}=={e['version']} {py} {plat}: {len(wheels)} wheel(s), "
                            + ("all hashed" if not miss else "MISSING " + ", ".join(miss)))
    print("\n".join(rows))
    print(f"{'FAIL' if bad else 'OK'}: {len(rows)} package/Python/platform cells checked, {bad} with a missing hash")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
