#!/usr/bin/env python3
"""Write the stored coefficients of the reference modulator (src/dsd_measure/data/ntf.json).

    python3 scripts/make-ntf.py --write     compute every design of the ladders on this machine and store it
    python3 scripts/make-ntf.py --check     exit 1 when this machine computes other numbers

The stored set was computed once, on x86-64 with the NumPy and SciPy of requirements.lock, because the published
figures were made there. It was not chosen by its results; do not write it again to get better ones (docs/accuracy.md).
"""

import json
import platform
import sys

import numpy as np
import scipy

from dsd_measure import encode as enc

RATES = [base * m for base in (2822400, 3072000) for m in (1, 2, 4, 8, 16)]


def designs():
    for fs in RATES:
        for order, hinf in enc.LADDERS.get(max(1, fs // enc.DSD_BASE), enc.LADDERS[4]):
            b, a = enc.compute_ntf(order, hinf, fs)
            yield {"order": order, "hinf": hinf, "fs": fs, "b": [float(v).hex() for v in b], "a": [float(v).hex() for v in a]}


def main(arg):
    new = {"about": "noise transfer functions of the reference modulator, polynomials in z^-1; written by scripts/make-ntf.py",
           "made_with": {"machine": platform.machine(), "numpy": np.__version__, "scipy": scipy.__version__,
                         "simd": np.show_config(mode="dicts")["SIMD Extensions"]["found"]},
           "designs": list(designs())}
    if arg == "--write":
        enc.NTF_FILE.write_text(json.dumps(new, indent=1) + "\n", encoding="utf-8")
        return 0
    same = json.loads(enc.NTF_FILE.read_text(encoding="utf-8"))["designs"] == new["designs"]
    print("this machine computes " + ("the stored numbers" if same else "other numbers in the last places"))
    return 0 if same else 1


if __name__ == "__main__":
    if sys.argv[1:] not in (["--write"], ["--check"]):
        sys.exit(__doc__)
    sys.exit(main(sys.argv[1]))
