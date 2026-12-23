"""WAV files and what content.analyse says about them."""
import json, math, sys
import numpy as np
sys.path.insert(0, "/src")
from dsd_measure import content, wavio
out = sys.argv[1]
rng = np.random.default_rng(7)
def music(fs, secs, ch):
    n = int(fs * secs); t = np.arange(n) / fs
    env = 0.3 + 0.7 * np.abs(np.sin(2 * np.pi * 0.37 * t)) ** 2
    rows = []
    for c in range(ch):
        x = env * (0.4 * np.sin(2 * np.pi * (220 + 7 * c) * t) + 0.25 * np.sin(2 * np.pi * 1760 * t + c) + 0.05 * rng.standard_normal(n))
        x[int(fs * 5.0):int(fs * 5.0) + 40] = 1.2  # clipped
        rows.append(np.clip(x * 0.9, -1, 1))
    return np.array(rows)
res = {}
for name, fs, ch in (("st32", 32000, 2), ("mono48", 48000, 1)):
    wavio.write_wav(f"{out}_{name}.wav", music(fs, 7.0, ch), fs, "pcm16")
    res[name] = content.analyse(f"{out}_{name}.wav")
json.dump(res, open(out + ".json", "w"), indent=0, default=float)
print(json.dumps(res["st32"]))
