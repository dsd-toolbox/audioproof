#!/usr/bin/env python3
"""Read the numeric packages' locked versions from requirements.lock (standard library only).

``lockinfo.py``            print them as JSON;
``lockinfo.py --write F``  write that JSON (the package ships it as ``src/dsd_measure/data/locked.json``);
``lockinfo.py --pins``     print the ``dependencies`` lines for pyproject.toml.

Only the markers ``python_full_version < 'X'`` and ``>= 'X'`` that ``uv pip compile --universal`` writes for
these packages are understood; anything else stops the script, so a changed lock cannot be misread.
"""

import json
import re
import sys
from pathlib import Path

PACKAGES = ("numpy", "scipy", "matplotlib")
LINE = re.compile(r"^([A-Za-z0-9_.-]+)==([0-9][^ ;\\]*)(?: ; (.+?))?(?: \\)?$")
MARKER = re.compile(r"^python_full_version (<|>=) '([0-9.]+)'$")


def parse(text):
    out = {p: [] for p in PACKAGES}
    for ln in text.splitlines():
        m = LINE.match(ln.strip())
        if not m or m.group(1).lower() not in PACKAGES:
            continue
        entry = {"version": m.group(2)}
        if m.group(3):
            mk = MARKER.match(m.group(3).strip())
            if not mk:
                raise SystemExit(f"lockinfo: cannot read the marker {m.group(3)!r}")
            entry["python_" + ("lt" if mk.group(1) == "<" else "gte")] = mk.group(2)
        out[m.group(1).lower()].append(entry)
    missing = [p for p, v in out.items() if not v]
    if missing:
        raise SystemExit(f"lockinfo: not in the lock: {', '.join(missing)}")
    return out


def pins(info):
    lines = []
    for pkg in PACKAGES:
        for e in info[pkg]:
            mark = ""
            if "python_lt" in e:
                mark = f"; python_version<'{e['python_lt']}'"
            elif "python_gte" in e:
                mark = f"; python_version>='{e['python_gte']}'"
            lines.append(f"{pkg}=={e['version']}{mark}")
    return lines


def main(argv):
    info = parse((Path(__file__).resolve().parents[1] / "requirements.lock").read_text(encoding="utf-8"))
    if argv[:1] == ["--pins"]:
        print("\n".join(pins(info)))
    elif argv[:1] == ["--write"] and len(argv) == 2:
        Path(argv[1]).write_text(json.dumps(info, indent=1) + "\n", encoding="utf-8")
    else:
        print(json.dumps(info, indent=1))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
