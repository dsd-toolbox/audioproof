#!/usr/bin/env python3
"""How far the figures of the reference chain move when only the last bits of its modulator's coefficients change.

    python3 scripts/chain-range.py [--runs 32] [--jobs 4]      rewrites src/dsd_measure/data/chain_range.json

Run 0 is the chain as it is. In each other run every coefficient but the leading 1 moves by -2 to +2 units in the last
place (seeded). The file keeps the lowest and highest of all runs.
"""

import argparse
import json
import os
from concurrent.futures import ProcessPoolExecutor

os.environ.update(DSD_MEASURE_NO_CACHE="1", OMP_NUM_THREADS="1")

import numpy as np  # noqa: E402

from dsd_measure import encode as enc  # noqa: E402
from dsd_measure import floor  # noqa: E402

REAL = enc.design_ntf


def moved(k):
    def design(*args, **kw):
        rng, out = np.random.default_rng(1000 + k), []
        for c in REAL(*args, **kw):
            step = rng.integers(-2, 3, len(c)) if k else np.zeros(len(c), int)
            step[0] = 0
            out.append(c + step * np.spacing(np.abs(c)))
        return tuple(out)
    return design


def one(job):
    rate, k = job
    enc.design_ntf = moved(k)
    floor.reference_floor.cache_clear()
    chain = dict(floor.reference_floor(rate)["chain"])
    chain.update(chain.pop("metric_floors"))
    return rate, chain


def collect(rows, runs):
    """The file's content from ``(rate, figures)`` rows."""
    out = {"about": "lowest and highest of the reference chain's own figures; written by scripts/chain-range.py", "runs": runs, "rates": {}}
    for rate in sorted({r for r, _ in rows}):
        figs = [f for r, f in rows if r == rate]
        out["rates"][str(rate)] = {k: [min(f[k] for f in figs), max(f[k] for f in figs)] for k in figs[0]}
    return out


if __name__ == "__main__":
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--runs", type=int, default=32, help="runs with moved coefficients per DSD rate, besides run 0")
    ap.add_argument("--jobs", type=int, default=4)
    a = ap.parse_args()
    jobs = [(m * enc.DSD_BASE, k) for m in (1, 2, 4) for k in range(a.runs + 1)]
    with ProcessPoolExecutor(a.jobs) as ex:
        rows = list(ex.map(one, jobs))
    floor.RANGE_FILE.write_text(json.dumps(collect(rows, a.runs + 1), indent=1) + "\n", encoding="utf-8")
