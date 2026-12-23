"""Reference floor, design floor and numpy RNG draws."""
import json, os, sys
import numpy as np
sys.path.insert(0, os.environ.get("DSDM_PY_SRC", "/src"))
from dsd_measure import floor
from vec import Store
out = sys.argv[1]
st = Store()
for seed in (7, 11):
    rng = np.random.default_rng(seed)
    st.case("rng", args={"seed": seed}, outputs={"r": rng.random(1000)})
res = {}
from dsd_measure import encode as enc
real = enc.encode
# The modulator is chaotic: a last-bit change of the input gives another bit stream with the same statistics.
# Python itself is recorded with the input scaled by 1 + k * 1e-12 for k = 0..3; a Rust figure must lie inside
# the spread of those four (plus a margin, see tests/floor.rs).
for rate in (2822400, 5644800):
    for k in range(4):
        floor.reference_floor.cache_clear()
        enc.encode = lambda x, fs, r, order=None, hinf=None, headroom=1.0, _k=k: real(x, fs, r, order, hinf, headroom * (1 + _k * 1e-12))
        res[f"ref_{rate}_{k}"] = floor.reference_floor(rate)
# Design floor: median and min-max range over 8 input-scaled realisations (matching Rust's design_floor).
# Also record the 8-run NTF +-2 ulp spread so the Rust-vs-Python test derives its tolerance from measured
# modulator variation (about +-1 dB in THD) rather than a hard-coded constant.
from dsd_measure import stimcache
real_cache = stimcache.enabled
stimcache.enabled = lambda: False
rows = []
for k in range(8):
    floor.design_floor.cache_clear()
    enc.encode = lambda x, fs, r, order=None, hinf=None, headroom=1.0, _k=k: real(x, fs, r, order, hinf, headroom * (1 + _k * 1e-12))
    rows.append(floor.design_floor(2822400, 8, 1.3))
enc.encode = real

def _agg(rs, key, nd):
    vals = sorted(float(r[key]) for r in rs)
    return round(float(np.median(vals)), nd), [vals[0], vals[-1]]

thdn_db, thdn_r = _agg(rows, "thdn_db", 2)
thd_db, thd_r = _agg(rows, "thd_db", 2)
sinad_db, sinad_r = _agg(rows, "sinad_db", 2)
lobe_db, lobe_r = _agg(rows, "lobe_noise_db", 1)
text = (f"THD {thd_db:.1f} dB (range {thd_r[0]:.1f}..{thd_r[1]:.1f}, 8 runs); "
        f"THD+N {thdn_db:.1f} dB (range {thdn_r[0]:.1f}..{thdn_r[1]:.1f}, 8 runs)")
res["design_2822400_8_1.3"] = {
    "order": 8,
    "hinf": 1.3,
    "ntf": "order 8, max gain 1.3",
    "stable": all(r["stable"] for r in rows),
    "level_dbfs": rows[0]["level_dbfs"],
    "runs": 8,
    "thdn_db": thdn_db,
    "thd_db": thd_db,
    "sinad_db": sinad_db,
    "lobe_noise_db": lobe_db,
    "ranges": {
        "thdn_db": thdn_r,
        "thd_db": thd_r,
        "sinad_db": sinad_r,
        "lobe_noise_db": lobe_r,
    },
    "text": text,
}

# NTF coefficient +-2 ulp sensitivity (same PRNG sequence as tests/floor.rs::peak_ntf_ulp).
real_ntf = enc.design_ntf
b0, a0 = real_ntf(8, 1.3, 2822400)
_seed = 12345
def _mv_ulp(arr):
    global _seed
    out_a = arr.copy()
    for i in range(1, len(out_a)):
        _seed = (_seed * 6364136223846793005 + 1442695040888963407) & ((1 << 64) - 1)
        d = ((_seed >> 33) % 5) - 2
        out_a[i] = np.frombuffer(np.uint64(int(out_a[i].view(np.uint64)) + d).tobytes(), dtype=np.float64)[0]
    return out_a

ulp_rows = []
for k in range(8):
    b, a = _mv_ulp(b0), _mv_ulp(a0)
    enc.design_ntf = lambda o, h, fs=2822400, _b=b, _a=a: (_b, _a)
    floor.design_floor.cache_clear()
    ulp_rows.append(floor.design_floor(2822400, 8, 1.3))
enc.design_ntf = real_ntf
stimcache.enabled = real_cache
res["design_2822400_8_1.3_ntf_ulp"] = {
    k: _agg(ulp_rows, k, nd)[1]
    for k, nd in (("thdn_db", 2), ("thd_db", 2), ("sinad_db", 2), ("lobe_noise_db", 1))
}
json.dump(res, open(out + "_floor.json", "w"), default=float, indent=0)
st.save(out)
print(list(res))
# identical bits: the decoder and the analysers on the Python modulator's own output
from dsd_measure import decode as dec, analyse as an, signals as sg
from dsd_measure.levels import REF_DBFS
st2 = Store()
f0 = sg.coherent_freq(1000, 352800, 2**18)
x = sg.sine(f0, REF_DBFS, 88200, int(2.2 * 88200))
bits, _ = enc.encode(x, 88200, 2822400)
y = dec.decode(bits, 2822400, 352800)
m = an.tone_metrics(y[-2**18 - 3000:-3000], 352800, f0, 2**18)
st2.case("bits_tone", args={"f0": f0, "n": len(bits), "metrics": m}, inputs={}, outputs={"y": y})
st2.buf += np.packbits(bits > 0, bitorder="little").tobytes()
st2.cases[0]["bits"] = {"off": len(st2.buf) - (len(bits) + 7) // 8, "len": (len(bits) + 7) // 8}
st2.save(out + "_bits")
