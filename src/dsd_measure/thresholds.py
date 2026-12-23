"""Measured mode: pass/fail thresholds on the figures of one device report.

``dsd-measure limits RESULTS --thresholds FILE`` judges one ``results.json`` (or a device report
folder) against absolute limits, for codecs, resamplers and DSD/PCM converters that cannot be
proven bit-exact. The gate (``gate.py``) compares two runs; this module needs only one.

A thresholds file is TOML. Each limit is a table named after a figure key from ``metrics``
(dotted path, as in ``results.json``)::

    [limits."tone_0dbsacd.sinad_db"]
    min = 100.0

    [limits."noise.a_weighted_dbfs"]
    max = -110.0

A figure that is not measured (absent, NaN, infinite) fails: a limit never passes silently.
``PRESETS`` hold starting limits for common cases; a file may name one with ``preset = "..."``
and override single limits.
"""

import math
import tomllib
from pathlib import Path

from .gate import _get, load_metrics

PRESETS = {
    # Conservative starting points, not claims about any product: tighten them to the device.
    "lossy": {
        "tone_0dbsacd.sinad_db": {"min": 60.0},
        "tone_0dbsacd.thd_db": {"max": -60.0},
        "gain_error_db": {"abs_max": 0.5},
    },
    "resampler": {
        "tone_0dbsacd.sinad_db": {"min": 100.0},
        "tone_0dbsacd.thd_db": {"max": -100.0},
        "alias_tones.worst_image_db": {"max": -90.0},
        "gain_error_db": {"abs_max": 0.01},
    },
    "dsd-pcm": {
        "tone_0dbsacd.sinad_db": {"min": 90.0},
        "dynamic_range.dr_a_db": {"min": 110.0},
        "noise.a_weighted_dbfs": {"max": -110.0},
        "gain_error_db": {"abs_max": 0.1},
    },
}

_BOUNDS = ("min", "max", "abs_max")


def load_thresholds(path):
    """``{key: {"min"|"max"|"abs_max": float}}`` from a TOML file; ValueError on a bad file."""
    p = Path(path)
    if not p.is_file():
        raise FileNotFoundError(f"{p}: thresholds file not found")
    try:
        data = tomllib.loads(p.read_text(encoding="utf-8"))
    except tomllib.TOMLDecodeError as e:
        raise ValueError(f"{p}: not valid TOML: {e}") from None
    limits = {}
    preset = data.get("preset")
    if preset is not None:
        if preset not in PRESETS:
            raise ValueError(f"{p}: unknown preset {preset!r} (known: {', '.join(sorted(PRESETS))})")
        limits.update({k: dict(v) for k, v in PRESETS[preset].items()})
    unknown = set(data) - {"preset", "limits"}
    if unknown:
        raise ValueError(f"{p}: unknown key(s): {', '.join(sorted(unknown))}")
    for key, lim in (data.get("limits") or {}).items():
        if not isinstance(lim, dict) or not lim or set(lim) - set(_BOUNDS):
            raise ValueError(f"{p}: limit {key!r} needs one or more of {', '.join(_BOUNDS)}")
        for b, v in lim.items():
            if isinstance(v, bool) or not isinstance(v, (int, float)) or not math.isfinite(v):
                raise ValueError(f"{p}: limit {key!r}.{b} must be a finite number")
        limits[key] = {b: float(v) for b, v in lim.items()}
    if not limits:
        raise ValueError(f"{p}: no limits (give a preset or a [limits] table)")
    return limits


def check(metrics, limits):
    """Rows ``{"key", "value", "bound", "limit", "verdict"}``; verdict "pass", "fail" or "not measured"."""
    rows = []
    for key in sorted(limits):
        value = _get(metrics, tuple(key.split(".")))
        for bound, limit in sorted(limits[key].items()):
            if value is None:
                verdict = "not measured"
            else:
                ok = {"min": value >= limit, "max": value <= limit, "abs_max": abs(value) <= limit}[bound]
                verdict = "pass" if ok else "fail"
            rows.append({"key": key, "value": value, "bound": bound, "limit": limit, "verdict": verdict})
    return rows


def passed(rows):
    return bool(rows) and all(r["verdict"] == "pass" for r in rows)


def text(rows):
    head = ("Figure", "value", "limit", "verdict")
    body = [(r["key"], "-" if r["value"] is None else f"{r['value']:.3f}", f"{r['bound']} {r['limit']:g}", r["verdict"])
            for r in rows]
    w = [max(len(x[i]) for x in [head] + body) for i in range(4)]
    lines = ["  ".join(c.ljust(w[i]) if i in (0, 2) else c.rjust(w[i]) for i, c in enumerate(row)) for row in [head] + body]
    bad = [f"{r['key']} ({r['verdict']})" for r in rows if r["verdict"] != "pass"]
    end = "FAIL: " + "; ".join(bad) if bad else "PASS: every figure is within its limit"
    return "\n".join(lines + ["", end])


def run(results, thresholds, json_out=None, log=print):
    """Check one report against a thresholds file; True when every limit holds."""
    import json
    rows = check(load_metrics(results), load_thresholds(thresholds))
    log(text(rows))
    if json_out:
        Path(json_out).write_text(json.dumps({"passed": passed(rows), "rows": rows}, indent=2) + "\n", encoding="utf-8")
    return passed(rows)
