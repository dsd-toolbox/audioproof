"""A small mono DSD64 file and what fileanalysis.analyse_file says about it."""
import json, sys
import numpy as np
sys.path.insert(0, "/src")
from dsd_measure import signals, encode, dsf, fileanalysis, stimcache
stimcache.set_enabled(False)
fs = 44100
n = int(3.1 * fs)
x = signals.sine(1000.0, -10.0, fs, n) + signals.sine(5300.0, -22.0, fs, n)
x *= np.linspace(0.3, 1.0, n)
bits, info = encode.encode(x, fs, 2822400)
out = sys.argv[1]
dsf.write_dsf(out + ".dsf", bits, 2822400)
res = fileanalysis.analyse_file(out + ".dsf", name="t")
json.dump({"result": res, "encode_info": info}, open(out + ".json", "w"), indent=0, default=float)
print(len(bits), res["dr"]["dr_db"], res["levels"])
