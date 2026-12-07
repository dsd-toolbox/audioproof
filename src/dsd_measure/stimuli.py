"""A table of the SHA-256 of every test signal, and a check that a machine makes the same ones.

"Anyone gets the same signals bit for bit" is a claim about SciPy, NumPy, a compiler and a CPU, not about
this code. ``dsd-measure stimuli --write FILE`` makes every signal of the quick profile (the PCM files that
go to a class B device, and the DSD files the reference modulator makes for a class A device) and records
the SHA-256 of each file with the versions it was made with. ``--check FILE`` makes them again and compares.

Two kinds of signal, two rules:

* ``pcm``: sines, noise and two-tone signals made by NumPy from fixed seeds. They must be identical wherever the
  check runs, so a difference is a failure.
* ``dsd``: the reference modulator's bitstream. The modulator is chaotic (a change of one part in 10^14 at its input
  writes another stream with the same statistics, see docs/accuracy.md "Repeatability"), so the same code on a
  different SciPy, compiler or CPU may write other bits. A difference is reported and is a failure only with
  ``--strict-dsd``; what it means is that the figures of a class A device read near the floor are another draw,
  not that they are wrong.
"""

import hashlib
import platform
import tempfile
from pathlib import Path

import numpy
import scipy

from . import REFERENCE_CHAIN_VERSION, __version__
from .adapters import write_signal_set

HEADER = "# dsd-measure stimuli.sha256"


def kind_of(name):
    return "dsd" if name.endswith((".dsf", ".dff")) else "pcm"


def collect(profile="quick", in_rate=88200, log=lambda *_: None):
    """``{"A/levels.dsf": sha256, ...}`` for both classes; the files are made in a temporary folder and removed."""
    from . import stimcache
    stimcache.set_enabled(False)  # a hash of a cached stream says nothing about this machine
    out = {}
    with tempfile.TemporaryDirectory(prefix="dsd-measure-stimuli-") as d:
        for klass in ("A", "B"):
            log(f"making the class {klass} signals")
            m = write_signal_set(Path(d) / klass, klass=klass, profile=profile, in_rate=in_rate)
            for e in m["files"]:
                out[f"{klass}/{e['file']}"] = e["sha256"]
    return dict(sorted(out.items()))


def environment():
    return {"dsd-measure": __version__, "reference-chain": REFERENCE_CHAIN_VERSION, "python": platform.python_version(),
            "numpy": numpy.__version__, "scipy": scipy.__version__, "machine": platform.machine(), "system": platform.system()}


def render(table, env):
    lines = [HEADER] + [f"# {k}: {v}" for k, v in env.items()]
    lines += [f"{h}  {name}" for name, h in table.items()]
    return "\n".join(lines) + "\n"


def parse(text):
    """``(table, header comments)`` from the text of a table."""
    table, env = {}, {}
    for ln in text.splitlines():
        if ln.startswith("# ") and ": " in ln:
            k, v = ln[2:].split(": ", 1)
            env[k] = v
        elif ln and not ln.startswith("#"):
            h, name = ln.split("  ", 1)
            table[name] = h
    return table, env


def compare(expected, got):
    """``{"same": [...], "different": [(name, kind)], "missing": [...], "extra": [...]}`` by file name."""
    names = set(expected) | set(got)
    r = {"same": [], "different": [], "missing": [], "extra": []}
    for n in sorted(names):
        if n not in got:
            r["missing"].append(n)
        elif n not in expected:
            r["extra"].append(n)
        elif expected[n] == got[n]:
            r["same"].append(n)
        else:
            r["different"].append(n)
    return r


def verdict(result, strict_dsd=False):
    """``(ok, lines)``: PCM must match; DSD must match only with ``strict_dsd``."""
    lines, ok = [], True
    for key in ("missing", "extra"):
        for n in result[key]:
            ok = False
            lines.append(f"{key}: {n}")
    for n in result["different"]:
        if kind_of(n) == "pcm" or strict_dsd:
            ok = False
            lines.append(f"DIFFERENT {kind_of(n)}: {n}")
        else:
            lines.append(f"different dsd (informational): {n}")
    pcm = [n for n in result["same"] if kind_of(n) == "pcm"]
    dsd = [n for n in result["same"] if kind_of(n) == "dsd"]
    lines.append(f"same: {len(pcm)} pcm, {len(dsd)} dsd; different: {sum(kind_of(n) == 'pcm' for n in result['different'])} pcm, "
                 f"{sum(kind_of(n) == 'dsd' for n in result['different'])} dsd")
    return ok, lines


def sha256_text(text):
    return hashlib.sha256(text.encode()).hexdigest()
