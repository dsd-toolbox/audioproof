"""Are NumPy, SciPy and matplotlib the versions of ``requirements.lock``?

The reference modulator is chaotic: the same code on another NumPy or SciPy writes another bitstream
with the same statistics (docs/reproduce.md). A report therefore records the versions it was made with
and whether they are the locked ones. ``data/locked.json`` is made from ``requirements.lock`` by
``scripts/lockinfo.py --write``; a test keeps the two equal.
"""

import json
import sys
from importlib import resources

import matplotlib
import numpy
import scipy


def _tuple(v):
    return tuple(int(x) for x in v.split(".")[:2])


def locked_version(entries, python=None):
    """The locked version of one package for this Python, or ``None``."""
    py = python or sys.version_info[:2]
    for e in entries:
        if "python_lt" in e and not py < _tuple(e["python_lt"]):
            continue
        if "python_gte" in e and not py >= _tuple(e["python_gte"]):
            continue
        return e["version"]
    return None


def load():
    return json.loads(resources.files("dsd_measure").joinpath("data/locked.json").read_text(encoding="utf-8"))


def numeric_stack(installed=None, locked=None, python=None):
    """``"locked"`` or a sentence naming each package that is not the locked version."""
    installed = installed or {"numpy": numpy.__version__, "scipy": scipy.__version__,
                              "matplotlib": matplotlib.__version__}
    locked = locked or load()
    off = []
    for pkg, have in installed.items():
        want = locked_version(locked[pkg], python)
        if want is not None and have != want:
            off.append(f"{pkg} {have} (locked {want})")
    return "locked" if not off else "not the locked versions: " + ", ".join(off)
