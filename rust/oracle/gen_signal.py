"""Record scipy/numpy results for every call shape dsd-measure uses (scipy 1.18.1, numpy 2.5.5)."""
import math
import sys
import numpy as np
from scipy import signal, optimize, ndimage
from vec import Store

S = Store()
rng = np.random.default_rng(20261219)

# ---- windows
for n in (64, 65, 255):
    for sym in (False, True):
        S.case("hann", {"n": n, "sym": sym}, outputs={"y": signal.windows.hann(n, sym=sym)})
for n in (256, 1000):
    S.case("get_window_hann", {"n": n}, outputs={"y": signal.get_window("hann", n)})
for k in (100, 37, 512):
    S.case("tukey", {"n": 2 * k, "alpha": 0.2}, outputs={"y": signal.windows.tukey(2 * k, 0.2)})
for n, b in ((51, 8.6), (2047, 16.667), (31, 5.0)):
    S.case("kaiser", {"n": n, "beta": b}, outputs={"y": signal.windows.kaiser(n, b)})
S.case("get_window_kaiser", {"n": 31, "beta": 5.0}, outputs={"y": signal.get_window(("kaiser", 5.0), 31)})

# ---- firwin (all call shapes)
beta160 = 0.1102 * (160.0 - 8.7)
for nt, cut, beta in ((2047, 0.93 / 2, beta160), (255, 1 / 2, beta160), (255, 1 / 3, beta160), (255, 1 / 5, beta160),
                      (255, 1 / 7, beta160), (1201, 0.5 * (20000 + 24100) / (2822400 / 2), beta160), (4001, 0.0731, beta160)):
    S.case("firwin_lp_kaiser", {"numtaps": nt, "cutoff": cut, "beta": beta}, outputs={"h": signal.firwin(nt, cut, window=("kaiser", beta))})
for fs, nt in ((96000.0, 1113), (352800.0, 4097), (44100.0, 513)):
    S.case("firwin_bp_kaiser", {"numtaps": nt, "lo": 300.0, "hi": 20000.0, "fs": fs, "beta": 8.0},
           outputs={"h": signal.firwin(nt, [300.0, 20000.0], pass_zero=False, fs=fs, window=("kaiser", 8.0))})
for nt, f in ((101, 0.2), (41, 0.45)):
    S.case("firwin_lp_default", {"numtaps": nt, "cutoff": f}, outputs={"h": signal.firwin(nt, f)})
# default resample_poly window design
for up, down in ((8, 1), (2, 1), (1, 4), (3, 2), (5, 7)):
    mr = max(up, down)
    S.case("firwin_lp_kaiser", {"numtaps": 20 * mr + 1, "cutoff": 1 / mr, "beta": 5.0},
           outputs={"h": signal.firwin(20 * mr + 1, 1 / mr, window=("kaiser", 5.0))})

# ---- butter
for order, wn in ((5, 0.0005), (5, 0.3), (7, 0.01), (8, 0.0123), (8, 0.5), (3, 0.9)):
    z, p, k = signal.butter(order, wn, "high", output="zpk")
    S.case("butter_high_zpk", {"order": order, "wn": wn, "k": float(k)},
           outputs={"z_re": z.real, "z_im": z.imag, "p_re": p.real, "p_im": p.imag})
for order, wn, typ in ((4, 0.2, "high"), (8, 0.1, "high"), (6, 0.3, "low"), (5, 0.45, "low"), (7, 0.02, "high")):
    sos = signal.butter(order, wn, typ, output="sos")
    S.case("butter_sos", {"order": order, "wn": wn, "type": typ, "nsec": len(sos)}, outputs={"sos": sos})

# ---- sosfilt
def kfilt(fs):
    f0, g, q = 1681.974450955533, 3.999843853973347, 0.7071752369554196
    k = math.tan(math.pi * f0 / fs); vh = 10 ** (g / 20); vb = vh ** 0.4996667741545416
    a0 = 1 + k / q + k * k
    b1 = [(vh + vb * k / q + k * k) / a0, 2 * (k * k - vh) / a0, (vh - vb * k / q + k * k) / a0]
    a1 = [1.0, 2 * (k * k - 1) / a0, (1 - k / q + k * k) / a0]
    f0, q = 38.13547087602444, 0.5003270373238773
    k = math.tan(math.pi * f0 / fs); a0 = 1 + k / q + k * k
    return np.array([b1 + a1, [1.0, -2.0, 1.0, 1.0, 2 * (k * k - 1) / a0, (1 - k / q + k * k) / a0]])
for fs in (48000.0, 44100.0, 192000.0):
    x = rng.standard_normal((2, 3000)) * 0.3
    sos = kfilt(fs)
    S.case("sosfilt_axis1", {"ch": 2, "n": 3000}, inputs={"sos": sos, "x": x}, outputs={"y": signal.sosfilt(sos, x, axis=1)})
sos = signal.butter(8, 0.1, "high", output="sos")
x = rng.standard_normal(4000)
S.case("sosfilt_axis1", {"ch": 1, "n": 4000}, inputs={"sos": sos, "x": x}, outputs={"y": signal.sosfilt(sos, x)})

# ---- convolution
for na, nb, mode in ((1000, 101, "full"), (1000, 101, "same"), (1000, 101, "valid"), (777, 4097, "same"), (4097, 777, "same"),
                     (5000, 1001, "valid"), (64, 64, "full"), (9000, 63, "full")):
    a, b = rng.standard_normal(na), rng.standard_normal(nb)
    S.case("fftconvolve", {"mode": mode}, inputs={"a": a, "b": b}, outputs={"y": signal.fftconvolve(a, b, mode=mode)})
for na, nb in ((20000, 255), (50000, 2047), (3000, 255), (255, 3000), (100, 100)):
    a, b = rng.standard_normal(na), rng.standard_normal(nb)
    S.case("oaconvolve", {}, inputs={"a": a, "b": b}, outputs={"y": signal.oaconvolve(a, b)})

# ---- resample_poly
def rp(name, x, up, down, window=None):
    kw = {} if window is None else {"window": window}
    y = signal.resample_poly(x, up, down, **kw)
    ins = {"x": x}
    if window is not None:
        ins["window"] = np.asarray(window)
    S.case("resample_poly", {"up": up, "down": down, "default_window": window is None}, inputs=ins, outputs={"y": y}, note=name)
for L, nt in ((2, 255), (3, 255), (5, 255), (7, 255), (2, 2047)):
    x = rng.standard_normal(700)
    h = signal.firwin(nt, 1 / L, window=("kaiser", beta160))
    rp("encode stage", x, L, 1, h)
for q, nt in ((8, 1601), (4, 801), (2, 401), (3, 301), (7, 1001)):
    x = rng.standard_normal(3000)
    h = signal.firwin(nt, 0.5 / q * 1.7, window=("kaiser", beta160))
    rp("decode stage", x, 1, q, h)
for p, q in ((3, 2), (160, 147), (147, 160), (2, 3)):
    x = rng.standard_normal(1500)
    nt = 801 | 1
    h = signal.firwin(nt, 0.9 / max(p, q), window=("kaiser", 12.0)) * p
    rp("nulltest rational", x, p, q, h)
for up, down in ((8, 1), (4, 1), (2, 1), (1, 4), (3, 2), (5, 7)):
    rp("default window", rng.standard_normal(400), up, down)
rp("short input", rng.standard_normal(7), 8, 1)

# ---- welch
for n, nper in ((40000, 8192), (3000, 256), (9000, 1024), (500, 256)):
    t = np.arange(n) / 44100.0
    x = np.sin(2 * np.pi * 1000 * t) * 0.5 + rng.standard_normal(n) * 0.01
    f, p = signal.welch(x, 44100.0, nperseg=nper)
    S.case("welch", {"fs": 44100.0, "nperseg": nper}, inputs={"x": x}, outputs={"f": f, "p": p})

# ---- freqz
for order, wn in ((5, 0.002), (8, 0.05)):
    z, p, k = signal.butter(order, wn, "high", output="zpk")
    b = np.real(np.poly(z)); a = np.real(np.poly(p))
    w, h = signal.freqz(b, a, worN=1 << 14)
    S.case("freqz", {"n": 1 << 14}, inputs={"b": b, "a": a}, outputs={"w": w, "h_re": h.real, "h_im": h.imag})
w, h = signal.freqz([1.0, -1.5, 0.7, 0.2], [1.0, -0.3, 0.1], worN=512)
S.case("freqz", {"n": 512}, inputs={"b": [1.0, -1.5, 0.7, 0.2], "a": [1.0, -0.3, 0.1]}, outputs={"w": w, "h_re": h.real, "h_im": h.imag})

# ---- find_peaks(height)
for n in (500, 2000):
    y = rng.standard_normal(n) * 8 - 60
    y[100:103] = -20.0   # plateau
    y[200] = -10.0; y[300:304] = -15.0
    for hgt in (-45.0, -80.0):
        pk, props = signal.find_peaks(y, height=hgt)
        S.case("find_peaks_height", {"height": hgt}, inputs={"y": y}, outputs={"peaks": pk.astype(float)})

# ---- minimize_scalar bounded
for name, fn, lo, hi, xatol in (("quad_cos", lambda x: (x - 1.3) ** 2 + 0.1 * math.cos(5 * x), -1.0, 3.0, 1e-9),
                                ("neg_abs_sinc", lambda x: -abs(np.sinc(x - 0.0123)), -0.05, 0.05, 1e-9),
                                ("neg_abs_sinc2", lambda x: -abs(np.sinc(0.7 * (x - 0.31))), 0.26, 0.36, 1e-9),
                                ("default_tol", lambda x: (x - 2.2) ** 4 - x, 0.0, 5.0, 1e-5)):
    r = optimize.minimize_scalar(fn, bounds=(lo, hi), method="bounded", options={"xatol": xatol})
    S.case("fminbound", {"fn": name, "lo": lo, "hi": hi, "xatol": xatol, "x": float(r.x), "fun": float(r.fun), "nfev": int(r.nfev)})

# ---- median_filter 1-D nearest
for n, size in ((400, 5), (400, 21), (50, 9)):
    x = rng.standard_normal(n)
    S.case("median_filter", {"size": size}, inputs={"x": x}, outputs={"y": ndimage.median_filter(x, size=size, mode="nearest")})

# ---- numpy: rfft / irfft / leggauss / poly / unwrap / lstsq
for n in (8, 100, 1000, 1001, 4096, 3 * 5 * 7 * 11 * 13, 7919):
    x = rng.standard_normal(n)
    X = np.fft.rfft(x)
    S.case("rfft", {"n": n}, inputs={"x": x}, outputs={"re": X.real, "im": X.imag})
    S.case("irfft", {"n": n}, inputs={"re": X.real, "im": X.imag}, outputs={"x": np.fft.irfft(X, n)})
x = rng.standard_normal(300)
S.case("rfft_zeropad", {"n": 512}, inputs={"x": x}, outputs={"re": np.fft.rfft(x, 512).real, "im": np.fft.rfft(x, 512).imag})
for order in (2, 5, 7, 8):
    S.case("leggauss", {"order": order}, outputs={"x": np.polynomial.legendre.leggauss(order)[0]})
r = np.exp(1j * rng.uniform(0, 3, 6)); r = np.concatenate([r, r.conj(), [1.0 + 0j]])
S.case("poly_real", {}, inputs={"re": r.real, "im": r.imag}, outputs={"c": np.real(np.poly(r))})
ph = np.cumsum(rng.standard_normal(200)) * 2
S.case("unwrap", {}, inputs={"p": np.angle(np.exp(1j * ph))}, outputs={"y": np.unwrap(np.angle(np.exp(1j * ph)))})
basis = np.column_stack([np.sin(np.arange(220) * 0.3), np.cos(np.arange(220) * 0.3), np.ones(220)])
y = basis @ [0.4, -0.2, 0.05] + rng.standard_normal(220) * 0.01
c = np.linalg.lstsq(basis, y, rcond=None)[0]
S.case("lstsq3", {"n": 220}, inputs={"basis": basis, "y": y}, outputs={"coef": c})

S.save(sys.argv[1] if len(sys.argv) > 1 else "signal_vectors")
