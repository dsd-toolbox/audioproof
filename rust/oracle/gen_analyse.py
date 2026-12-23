"""Vectors for analyse.py: every analyser on small synthetic records."""
import json, math, sys
import numpy as np
from scipy import signal as sg_
sys.path.insert(0, "/src")
from dsd_measure import analyse as an, signals as sg
from vec import Store

S = Store()
rng = np.random.default_rng(1219)

def clean(o):
    if isinstance(o, dict):
        return {k: clean(v) for k, v in o.items()}
    if isinstance(o, (list, tuple)):
        return [clean(v) for v in o]
    if isinstance(o, (np.floating, float)):
        return float(o) if math.isfinite(o) else None
    if isinstance(o, (np.integer,)):
        return int(o)
    if isinstance(o, np.bool_):
        return bool(o)
    if isinstance(o, np.ndarray):
        return clean(o.tolist())
    return o

def rec(fn, args, inputs, result, arrays=None):
    c = S.case(fn, args, inputs=inputs, outputs=arrays or {})
    c["result"] = clean(result)

fs, nfft = 352800.0, 1 << 12
f0 = sg.coherent_freq(1000, fs, nfft)
n = nfft * 6
t = np.arange(n) / fs
x = 0.5 * np.sin(2 * np.pi * f0 * t) + 0.5 * 10**(-100/20) * np.sin(2 * np.pi * 2 * f0 * t + 0.3) + 0.5 * 10**(-110/20) * np.sin(2 * np.pi * 3 * f0 * t) + rng.standard_normal(n) * 3e-7
for w in ("bh7", "rect"):
    rec("power_spectrum", {"nfft": nfft, "window": w}, {"x": x}, None, {"p": an.power_spectrum(x, nfft, w)})
rec("bh7", {"n": 1000}, {}, None, {"w": an.bh7(1000)})
rec("tone_metrics", {"fs": fs, "f0": f0, "nfft": nfft, "wide": None}, {"x": x}, an.tone_metrics(x, fs, f0, nfft))
rec("tone_metrics", {"fs": fs, "f0": f0, "nfft": nfft, "wide": 100000.0}, {"x": x}, an.tone_metrics(x, fs, f0, nfft, thd_wide_hz=100000.0))
f1 = sg.coherent_freq(10000, fs, nfft)
x1 = 0.5 * np.sin(2 * np.pi * f1 * t) + 0.5*1e-5 * np.sin(2 * np.pi * 2 * f1 * t) + rng.standard_normal(n) * 1e-6
rec("tone_metrics", {"fs": fs, "f0": f1, "nfft": nfft, "wide": 100000.0}, {"x": x1}, an.tone_metrics(x1, fs, f1, nfft, thd_wide_hz=100000.0))
x60 = 0.0005 * np.sin(2 * np.pi * f0 * t) + rng.standard_normal(n) * 2e-7
rec("dynamic_range", {"fs": fs, "f0": f0, "nfft": nfft}, {"x": x60}, an.dynamic_range(x60, fs, f0, nfft))
rec("dynamic_range_windows", {"fs": fs, "f0": f0, "nfft": nfft}, {"x": x60}, an.dynamic_range_windows(x60, fs, f0, nfft))
noise = rng.standard_normal(n) * 1e-6 + 1e-7 * np.sin(2*np.pi*50000*t)
nf, ff, pp = an.noise_floor(noise, fs, nfft, 8)
rec("noise_floor", {"fs": fs, "nfft": nfft}, {"x": noise}, nf, {"p": pp, "f": ff})
rec("ultrasonic_peak", {"fs": fs, "nfft": nfft}, {"x": noise}, an.ultrasonic_peak(noise, fs, nfft, 8))
fa, fb = sg.coherent_freq(60, fs, nfft), sg.coherent_freq(7000, fs, nfft)
xs, _ = sg.smpte(fs, n, nfft)
xs = xs + 1e-5 * np.sin(2*np.pi*(fb+fa)*t) + rng.standard_normal(n)*1e-7
rec("imd_smpte", {"fs": fs, "nfft": nfft, "f1": fa, "f2": fb}, {"x": xs}, an.imd_smpte(xs, fs, nfft, fa, fb))
xc, (g1, g2) = sg.ccif(fs, n, nfft)
xc = xc + 1e-5 * np.sin(2*np.pi*(g2-g1)*t) + rng.standard_normal(n)*1e-7
rec("imd_ccif", {"fs": fs, "nfft": nfft, "f1": g1, "f2": g2}, {"x": xc}, an.imd_ccif(xc, fs, nfft, g1, g2))
fsm, nm = 48000.0, 1 << 12
fr, bins = sg.multitone_freqs(fsm, nm)
tm = np.arange(nm * 8) / fsm
xm = sum(np.sin(2*np.pi*f*tm + 0.7*i) for i, f in enumerate(fr)) * 0.01 + rng.standard_normal(len(tm)) * 1e-7
rec("multitone_metrics", {"fs": fsm, "nfft": nm, "bins": [int(b) for b in bins]}, {"x": xm}, an.multitone_metrics(xm, fsm, nm, bins))
xj = sg.jtest(48000.0, 1 << 15) + rng.standard_normal(1 << 15) * 1e-9
rec("jtest_metrics", {"fs": 48000.0, "nfft": 1 << 12}, {"x": xj}, an.jtest_metrics(xj, 48000.0, 1 << 12, 8))
lv, marks = sg.level_steps(1000.0, 48000.0, 1 << 12, -6.0, -30.0, 6.0, 0.1)
lv = lv + rng.standard_normal(len(lv)) * 1e-6
rec("linearity", {"fs": 48000.0, "f0": sg.coherent_freq(1000.0, 48000.0, 1 << 12), "nfft": 1 << 12, "marks": [list(m) for m in marks]}, {"x": lv}, an.linearity(lv, marks, 48000.0, sg.coherent_freq(1000.0, 48000.0, 1 << 12), 1 << 12))
sil = rng.standard_normal(n) * 1e-7 + 1e-7*np.sin(2*np.pi*f0*t)
rec("crosstalk", {"fs": fs, "f0": f0, "nfft": nfft}, {"driven": x, "silent": sil}, {"v": an.crosstalk(x, sil, fs, f0, nfft)})
xb = 0.49 * np.sin(2 * np.pi * f0 * t + 0.01)
rec("channel_match", {"fs": fs, "f0": f0, "nfft": nfft}, {"a": x, "b": xb}, an.channel_match(x, xb, fs, f0, nfft))
rec("dc_offset", {}, {"x": x + 1e-6}, an.dc_offset(x + 1e-6))
pi_, po_ = np.zeros(100), np.zeros(100); pi_[50] = 0.5; po_[53] = -0.4
rec("polarity", {}, {"o": po_, "i": pi_}, {"v": an.polarity(po_, pi_)})
rec("gain_error_db", {"fs": fs, "expected": -6.0206}, {"x": x}, {"v": an.gain_error_db(x, fs, -6.0206)})
h = sg_.firwin(255, 0.4, window=("kaiser", 8.0)); h = np.concatenate([np.zeros(300), h, np.zeros(300)]) + rng.standard_normal(855) * 1e-6
rec("impulse_metrics", {"fs": 96000.0}, {"h": h}, an.impulse_metrics(h, 96000.0))
hm = np.concatenate([np.zeros(10), sg_.minimum_phase(sg_.firwin(127, 0.3, window="hamming"), method="homomorphic")[:60], np.zeros(400)])
rec("impulse_metrics", {"fs": 96000.0}, {"h": hm}, an.impulse_metrics(hm, 96000.0))
st = np.cumsum(h) ; rec("step_metrics", {"fs": 96000.0}, {"s": st}, an.step_metrics(st, 96000.0))
fr_, mag, ph = an.response_from_impulse(h, 96000.0, 4096)
rec("response_from_impulse", {"fs": 96000.0, "nfft": 4096}, {"h": h}, None, {"f": fr_, "mag": mag, "ph": ph})
fg, gd = an.group_delay_us(h, 96000.0, 4096)
rec("group_delay_us", {"fs": 96000.0, "nfft": 4096}, {"h": h}, None, {"f": fg, "gd": gd})
rec("response_metrics", {}, {"f": fr_, "mag": mag}, an.response_metrics(fr_, mag))
xa = 0.5 * np.sin(2*np.pi*f0*t) + 1e-4*np.sin(2*np.pi*sg.coherent_freq(33333.0, fs, nfft)*t) + rng.standard_normal(n)*1e-7
rec("alias_images", {"fs": fs, "f0": f0, "nfft": nfft}, {"x": xa}, an.alias_images(xa, fs, f0, nfft))
rec("spur_report", {"fs": fs, "f0": f0, "nfft": nfft}, {"x": xa}, an.spur_report(xa, fs, f0, nfft))
bits = np.where(rng.random(300000) > 0.45, 1, -1).astype(np.int8); bits[1000:1100] = 1
rec("bit_density", {"window": 28}, {"b": bits.astype(float)}, None, {"d": an.bit_density(bits)})
rec("longest_run", {}, {"b": bits.astype(float)}, {"v": an.longest_run(bits)})
rec("stability", {"window": 28}, {"b": bits.astype(float)}, an.stability_report(bits, 2822400))
S.save(sys.argv[1])
