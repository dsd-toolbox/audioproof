"""M2 vectors: stimulus generators, file I/O, NTF design, interpolation, the C modulator, encode (dsd-measure 0.1.4)."""
import hashlib
import os
import sys
import tempfile
import numpy as np
sys.path.insert(0, "/src")
from dsd_measure import signals, wavio, aiffio, dsf, dsdstream, encode, stimcache
from dsd_measure import levels
from vec import Store

stimcache.set_enabled(False)
S = Store()
rng = np.random.default_rng(886)

def bits_pack(b):
    return np.packbits((np.asarray(b) > 0).astype(np.uint8), bitorder="little")

# ---- signals
fs = 44100.0
for n in (512,):
    S.case("sine", {"f": 1000.0, "level": -6.0206, "fs": fs, "n": n, "phase": 0.3}, outputs={"y": signals.sine(1000.0, -6.0206, fs, n, 0.3)})
    S.case("sine", {"f": 19123.4, "level": -20.0, "fs": 352800.0, "n": 4096, "phase": 0.0}, outputs={"y": signals.sine(19123.4, -20.0, 352800.0, 4096)})
for f in (1000, 60, 7000, 15000, 20, 19000):
    S.case("coherent_freq", {"f": f, "fs": 352800.0, "nfft": 1 << 18, "out": signals.coherent_freq(f, 352800.0, 1 << 18)})
x = signals.sine(1000.0, -6.0, fs, 8000)
S.case("with_lead", {"fs": fs}, inputs={"x": x}, outputs={"y": signals.with_lead(x, fs)})
S.case("trim", {"fs": fs}, inputs={"x": signals.with_lead(x, fs)}, outputs={"y": signals.trim(signals.with_lead(x, fs), fs)})
xs, inv = signals.sweep(20.0, 20000.0, -6.0, 48000.0, 0.25)
S.case("sweep", {"f0": 20.0, "f1": 20000.0, "level": -6.0, "fs": 48000.0, "dur": 0.25}, outputs={"x": xs, "inv": inv})
S.case("impulse", {"n": 100}, outputs={"y": signals.impulse(100)})
S.case("step", {"n": 100}, outputs={"y": signals.step(100)})
S.case("two_tone", {"fs": fs}, outputs={"y": signals.two_tone(1000.0, 1100.0, -10.0, -12.0, fs, 600)})
for nm, fn in (("smpte", lambda: signals.smpte(fs, 700, 4096)), ("ccif", lambda: signals.ccif(fs, 700, 4096)), ("tone_15k", lambda: signals.tone_15k(fs, 700, 4096))):
    r = fn()
    S.case(nm, {"fs": fs, "n": 700, "nfft": 4096, "freqs": list(np.atleast_1d(r[1]).astype(float))}, outputs={"y": r[0]})
fr, bins = signals.multitone_freqs(48000.0, 1 << 14)
S.case("multitone_freqs", {"fs": 48000.0, "nfft": 1 << 14}, outputs={"f": fr, "bins": bins.astype(float)})
mt, f, b = signals.multitone_standard(n=4096)
S.case("multitone_standard", {"n": 4096}, outputs={"y": mt, "f": f, "bins": b.astype(float)})
S.case("jtest", {"fs": 48000.0, "n": 1000}, outputs={"y": signals.jtest(48000.0, 1000)})
lv, marks = signals.level_steps(1000.0, 8000.0, 1 << 12, start_dbfs=-6.0, stop_dbfs=-18.0, step_db=3.0, seg_s=0.01)
S.case("level_steps", {"marks": [list(m) for m in marks]}, outputs={"y": lv})
S.case("polarity_pulse", {}, outputs={"y": signals.polarity_pulse()})
S.case("peak_sine", {"fs": fs}, outputs={"y": signals.peak_sine(1000.0, fs, 300)})

# ---- WAV / AIFF
d = tempfile.mkdtemp()
data = np.stack([np.sin(np.arange(300) * 0.1) * 0.8, np.cos(np.arange(300) * 0.07) * 0.5])
for sub in ("pcm16", "pcm24", "pcm32", "float32", "float64"):
    p = os.path.join(d, sub + ".wav")
    wavio.write_wav(p, data, 48000, sub)
    raw = open(p, "rb").read()
    back, rate = wavio.read_wav(p)
    c = S.case("wav", {"subtype": sub, "rate": rate, "ch": 2, "n": 300, "sha256": hashlib.sha256(raw).hexdigest()},
               inputs={"data": data}, outputs={"back": back})
    c["file_u8"] = S.arr(np.frombuffer(raw, np.uint8), "|u1")
# AIFF files are made by hand (reader only): 16-bit BE, 24-bit BE, sowt 16-bit LE, fl32
import struct
def ext80(v):
    import math
    m, e = math.frexp(v)
    mant = int(m * (1 << 64)) if v else 0
    return struct.pack(">HQ", (e - 1 + 16383) if v else 0, mant)
def aiff(path, ch, frames, bits, rate, payload, comp=None):
    comm = struct.pack(">HIH", ch, frames, bits) + ext80(rate)
    if comp:
        comm += comp + b"\x00"
        form = b"AIFC"
    else:
        form = b"AIFF"
    ssnd = struct.pack(">II", 0, 0) + payload
    def ck(i, b):
        return i + struct.pack(">I", len(b)) + b + (b"\x00" if len(b) % 2 else b"")
    body = form + ck(b"COMM", comm) + ck(b"SSND", ssnd)
    open(path, "wb").write(b"FORM" + struct.pack(">I", len(body)) + body)
x16 = (data.T * 32767).astype(">i2")
p = os.path.join(d, "a16.aif"); aiff(p, 2, 300, 16, 44100.0, x16.tobytes())
b, r = aiffio.read_aiff(p); c = S.case("aiff", {"kind": "be16", "rate": r}, outputs={"back": b}); c["file_u8"] = S.arr(np.frombuffer(open(p, "rb").read(), np.uint8), "|u1")
x24 = (data.T * 8388607).astype(np.int32); raw24 = b"".join(struct.pack(">i", v)[1:] for v in x24.ravel())
p = os.path.join(d, "a24.aif"); aiff(p, 2, 300, 24, 96000.0, raw24)
b, r = aiffio.read_aiff(p); c = S.case("aiff", {"kind": "be24", "rate": r}, outputs={"back": b}); c["file_u8"] = S.arr(np.frombuffer(open(p, "rb").read(), np.uint8), "|u1")
p = os.path.join(d, "sowt.aif"); aiff(p, 2, 300, 16, 48000.0, x16.astype("<i2").tobytes(), b"sowt")
b, r = aiffio.read_aiff(p); c = S.case("aiff", {"kind": "sowt16", "rate": r}, outputs={"back": b}); c["file_u8"] = S.arr(np.frombuffer(open(p, "rb").read(), np.uint8), "|u1")
p = os.path.join(d, "fl32.aif"); aiff(p, 2, 300, 32, 48000.0, data.T.astype(">f4").tobytes(), b"fl32")
b, r = aiffio.read_aiff(p); c = S.case("aiff", {"kind": "fl32", "rate": r}, outputs={"back": b}); c["file_u8"] = S.arr(np.frombuffer(open(p, "rb").read(), np.uint8), "|u1")

# ---- DSF / DFF write + read (small, 2 channels, not a multiple of the block)
nb = 40000
bits = np.where(rng.random((2, nb)) > 0.5, 1, -1).astype(np.int8)
for kind, wfn in (("dsf", dsf.write_dsf), ("dff", dsf.write_dff)):
    p = os.path.join(d, "t." + kind)
    wfn(p, bits, 2822400)
    raw = open(p, "rb").read()
    f = dsdstream.DsdFile(p)
    c = S.case("dsdfile", {"kind": kind, "rate": f.rate, "ch": f.channels, "samples": f.samples, "nb": nb, "sha256": hashlib.sha256(raw).hexdigest()},
               inputs={"bits": bits_pack(bits.ravel())}, outputs={})
    c["file_u8"] = S.arr(np.frombuffer(raw, np.uint8), "|u1")
    c["bits0"] = S.arr(bits_pack(f.bits(0, 0, f.samples)), "|u1")
    c["bits1_range"] = S.arr(bits_pack(f.bits(1, 77, 9000)), "|u1")
# convert dsf->dff and back is checked by hashes of the files
dsdstream.convert(os.path.join(d, "t.dsf"), os.path.join(d, "c.dff"), "dff")
dsdstream.convert(os.path.join(d, "t.dff"), os.path.join(d, "c.dsf"), "dsf")
S.cases.append({"fn": "convert", "args": {"dsf_to_dff": hashlib.sha256(open(os.path.join(d, "c.dff"), "rb").read()).hexdigest(),
                                          "dff_to_dsf": hashlib.sha256(open(os.path.join(d, "c.dsf"), "rb").read()).hexdigest()}, "in": {}, "out": {}, "scalars": {}, "note": None})

# ---- NTF design
for order, hinf, rate in ((5, 1.3, 2822400), (7, 1.4, 2822400), (8, 1.45, 2822400), (8, 1.3, 5644800), (7, 1.4, 11289600), (6, 1.3, 2822400)):
    b, a = encode.design_ntf(order, hinf, fs=rate)
    S.case("design_ntf", {"order": order, "hinf": hinf, "rate": rate}, outputs={"b": b, "a": a})

# ---- interpolation stages (_upsample = scipy FFT polyphase) and the direct chain
for ratio in (2, 8, 64):
    x = signals.sine(997.0, -10.0, 44100.0, 3000)
    y = encode.interpolate(x, ratio, method="direct") if ratio <= 8 else encode.interpolate(x[:600], ratio, method="direct")
    xi = x if ratio <= 8 else x[:600]
    S.case("interpolate_direct", {"ratio": ratio}, inputs={"x": xi}, outputs={"y": y})
    yf = encode.interpolate(xi, ratio, method="fft")
    S.case("interpolate_fft", {"ratio": ratio}, inputs={"x": xi}, outputs={"y": yf})
for L in (2, 3, 5, 7):
    h = encode._stage_filters([L], 160.0)[0][1]
    S.case("stage_filter", {"L": L, "ntaps": len(h)}, outputs={"h": h})

# ---- the modulator core with fixed inputs, chained in blocks (state carried)
for order, hinf in ((8, 1.45), (5, 1.3), (7, 1.4)):
    b, a = encode.design_ntf(order, hinf)
    u = (0.5 * np.sin(2 * np.pi * np.arange(100000) * 1000.0 / 2822400.0) + 0.05 * rng.standard_normal(100000))
    st = (np.zeros(order), np.zeros(order))
    v, over, wmax = encode._modulate(u[:60000], b, a, state=st, wmax0=0.0)
    v2 = np.empty(40000, np.int8)
    _, over2, wmax2 = encode._modulate(u[60000:], b, a, state=st, wmax0=wmax, v=v2)
    vall, overall, wmaxall = encode._modulate(u, b, a)
    assert np.array_equal(np.concatenate([v, v2]), vall)
    c = S.case("modulate", {"order": order, "hinf": hinf, "over_total": int(overall), "over_first": int(over), "wmax": float(wmaxall), "wmax_first": float(wmax), "limit": 2.0},
               inputs={"u": u, "b": b, "a": a}, outputs={})
    c["bits"] = S.arr(bits_pack(vall), "|u1")
# an overloading case (large input) to exercise the overload counter
b, a = encode.design_ntf(8, 1.45)
u = 0.95 * np.sin(2 * np.pi * np.arange(50000) * 3000.0 / 2822400.0)
v, over, wmax = encode._modulate(u, b, a)
c = S.case("modulate", {"order": 8, "hinf": 1.45, "over_total": int(over), "over_first": 0, "wmax": float(wmax), "wmax_first": 0.0, "limit": 2.0}, inputs={"u": u, "b": b, "a": a}, outputs={})
c["bits"] = S.arr(bits_pack(v), "|u1")

# ---- whole encode (small): bit agreement is measured against these, hashes of the stream recorded too
for f0, lvl, n, fsr in ((1000.0, -6.0206, 2048, 44100), (997.0, -20.0, 2048, 88200)):
    x = signals.sine(f0, lvl, float(fsr), n)
    bits_, info = encode.encode(x, fsr, 2822400)
    c = S.case("encode", {"fs": fsr, "dsd_rate": 2822400, "info": info, "sha256": hashlib.sha256(bits_pack(bits_).tobytes()).hexdigest()}, inputs={"x": x}, outputs={})
    c["bits"] = S.arr(bits_pack(bits_), "|u1")
S.save(sys.argv[1])
