"""The quick profile on the built-in reference as a class A, B and C device: every figure of eight Python runs.

The modulator is chaotic: a last-bit change of the input or of a filter coefficient gives another bit stream. The
coefficients come from a root finder, so their last bits differ between NumPy builds, processors and the Rust port, and
distortion moves by up to 3 dB with them. So run 0 is Python as it is, and runs 1 to 7 scale the input by
1 + k * 1e-12 and move every coefficient by -2 to +2 units in the last place. Each figure is kept as the list of its
eight values (one value when all runs agree). tests/parity_quick.rs holds the Rust figures against that spread.
usage: gen_quick.py OUT.json [CLASSES] [RUNS] [PROCESSES]; every run is independent, so the processes only change the time"""
import json, math, multiprocessing, os, sys
import numpy as np
sys.path.insert(0, os.environ.get("DSDM_PY_SRC", "/src"))
from dsd_measure import adapters, floor, measure
from dsd_measure import encode as enc

out, classes, runs = sys.argv[1], (sys.argv[2:] or ["ABC"])[0], int((sys.argv[3:] or ["8"])[0])
processes = int((sys.argv[4:] or ["1"])[0])
real, real_ntf = enc.encode, enc.design_ntf


def moved(k):
    """The design with every coefficient but the leading 1 moved by -2..2 units in the last place (run 0: as it is)."""
    def design(*a, **b):
        rng = np.random.default_rng(1000 + k)
        out = []
        for c in real_ntf(*a, **b):
            c = np.array(c, dtype=np.float64)
            step = rng.integers(-2, 3, len(c)) if k else np.zeros(len(c), int)
            step[0] = 0
            out.append(c + step * np.spacing(np.abs(c)))
        return tuple(out)
    return design


def flat(o, k=""):
    if isinstance(o, dict):
        for a, b in o.items():
            yield from flat(b, f"{k}/{a}")
    elif isinstance(o, (list, tuple)):
        for i, b in enumerate(o):
            yield from flat(b, f"{k}[{i}]")
    elif isinstance(o, float) and not math.isfinite(o):
        yield k, None
    else:
        yield k, o


def adapter(c):
    if c == "C":
        return adapters.RateConverter("ref")
    return adapters.Reference("ref", klass=c, **({"out_rate": 44100} if c == "A" else {"dsd_rate": 2822400}))


def run(job):
    """Every figure of run k of class c, as a flat dict."""
    c, k = job
    enc.encode = lambda x, fs, r, order=None, hinf=None, headroom=1.0: real(x, fs, r, order, hinf, headroom * (1 + k * 1e-12))
    enc.design_ntf = moved(k)
    for f in (floor.reference_floor, floor.design_floor):
        f.cache_clear()
    r = measure.measure_device(adapter(c), "quick", in_rate=88200, log=lambda *a, **b: None)
    assert not r["errors"], r["errors"]
    print(c, k, len(r["metrics"]), flush=True)
    return dict(flat(r["metrics"]))


if __name__ == "__main__":
    res = {}
    with multiprocessing.get_context("fork").Pool(processes, maxtasksperchild=1) as pool:
        for c in classes:
            rows = pool.map(run, [(c, k) for k in range(runs)], chunksize=1)
            assert all(set(x) == set(rows[0]) for x in rows)
            res[c] = {k: ([rows[0][k]] if all(x[k] == rows[0][k] for x in rows) else [x[k] for x in rows]) for k in sorted(rows[0])}
    with open(out, "w") as f:
        json.dump(res, f, default=float, indent=0, sort_keys=True)
    print("saved")
