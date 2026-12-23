"""measure_device on the built-in reference modulator as a class B device, tiny profile, DSD64, two realisations."""
import json, sys
sys.path.insert(0, "/src")
from dsd_measure import adapters, measure
from dsd_measure import encode as enc
out = sys.argv[1]
measure.PROFILES["tiny"] = dict(seg_s=1.0, step_db=30.0, fr_every=8, noise_s=3.0, mt_periods=2, imd_s=1.0, hold_s=2.5, jtest_s=3.0, tone_s=1.0)
real = enc.encode
res = {}
for k in range(2):
    enc.encode = lambda x, fs, r, order=None, hinf=None, headroom=1.0, _k=k: real(x, fs, r, order, hinf, headroom * (1 + _k * 1e-12))
    ad = adapters.Reference("ref", klass="B", dsd_rate=2822400)
    r = measure.measure_device(ad, "tiny", in_rate=44100, log=lambda m, end="\n": print(m, end=end, flush=True))
    res[f"v{k}"] = {"metrics": r["metrics"], "not_run": r["not_run"], "errors": r["errors"], "notes": r["notes"]}
json.dump(res, open(out + ".json", "w"), default=float)
print("saved")
