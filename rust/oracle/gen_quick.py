"""The quick profile on the built-in reference as a class A, B and C device: every figure of eight Python runs.

The modulator is chaotic: a last-bit change of its input gives another bit stream. Both programs use the same stored
coefficients (data/ntf.json), so what differs between them is such a change of the input: run k scales it by
1 + k * 1e-12, k = 0..7. Each figure is kept as the list of its
eight values (one value when all runs agree). tests/parity_quick.rs holds the Rust figures against that spread.
usage: gen_quick.py OUT.json [CLASSES] [RUNS]"""
import json, math, os, sys
sys.path.insert(0, os.environ.get("DSDM_PY_SRC", "/src"))
from dsd_measure import adapters, floor, measure
from dsd_measure import encode as enc

out, classes, runs = sys.argv[1], (sys.argv[2:] or ["ABC"])[0], int((sys.argv[3:] or ["8"])[0])
real = enc.encode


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


res = {}
for c in classes:
    rows = []
    for k in range(runs):
        enc.encode = lambda x, fs, r, order=None, hinf=None, headroom=1.0, _k=k: real(x, fs, r, order, hinf, headroom * (1 + _k * 1e-12))
        for f in (floor.reference_floor, floor.design_floor):
            f.cache_clear()
        r = measure.measure_device(adapter(c), "quick", in_rate=88200, log=lambda *a, **b: None)
        assert not r["errors"], r["errors"]
        rows.append(dict(flat(r["metrics"])))
        print(c, k, len(rows[-1]), flush=True)
    assert all(set(x) == set(rows[0]) for x in rows)
    res[c] = {k: ([rows[0][k]] if all(x[k] == rows[0][k] for x in rows) else [x[k] for x in rows]) for k in sorted(rows[0])}
json.dump(res, open(out, "w"), default=float, indent=0, sort_keys=True)
print("saved")
