"""A stand-in modulator for the tests (run as a script): a WAV or a DSF in, a DSF out at ``--rate``.

It modulates with the reference modulator (a DSF input is decoded with the reference decoder
first), so its figures are the reference chain's. ``--noise-dbfs`` adds seeded white noise before
the modulator (a modulator that got worse), ``--random`` adds noise that differs on every call (a
modulator that is not deterministic), ``--wrong-rate`` writes DSD64 whatever was asked for.
"""

import argparse

import numpy as np

from dsd_measure import decode, encode
from dsd_measure.dsf import read_dsf, write_dsf
from dsd_measure.wavio import read_wav

ap = argparse.ArgumentParser()
ap.add_argument("input")
ap.add_argument("output")
ap.add_argument("--rate", type=int, required=True)
ap.add_argument("--noise-dbfs", type=float)
ap.add_argument("--random", action="store_true")
ap.add_argument("--wrong-rate", action="store_true")
a = ap.parse_args()

if a.input.endswith(".dsf"):
    bits, r = read_dsf(a.input)
    x, fs = np.array([decode.decode(b, r, 88200) for b in bits]), 88200
else:
    x, fs = read_wav(a.input)
if a.noise_dbfs is not None:
    x = x + 10 ** (a.noise_dbfs / 20) * np.random.default_rng(1).standard_normal(x.shape)
if a.random:
    x = x + 1e-6 * np.random.default_rng().standard_normal(x.shape)
rate = 2822400 if a.wrong_rate else a.rate
one = encode.encode(np.clip(x[0], -0.71, 0.71), fs, rate)[0]  # both channels carry the same signal
write_dsf(a.output, np.array([one, one]), rate)
