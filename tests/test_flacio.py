"""Direct tests of the FLAC reader. A small encoder in this file writes every subframe kind; files from
the `flac` encoder are checked too when it is installed."""

import hashlib
import shutil
import subprocess

import numpy as np
import pytest

from dsd_measure.flacio import _CRC8, _CRC16, read_flac


class _W:
    def __init__(self):
        self.v, self.n = 0, 0

    def put(self, val, n):
        self.v = (self.v << n) | (val & ((1 << n) - 1))
        self.n += n

    def sput(self, val, n):
        self.put(val, n)

    def unary(self, q):
        self.put(1, q + 1)

    def align(self):
        self.put(0, -self.n % 8)

    def bytes(self):
        self.align()
        return self.v.to_bytes(self.n // 8, "big")


def _crc8(b):
    c = 0
    for x in b:
        c = _CRC8[c ^ x]
    return c


def _crc16(b):
    c = 0
    for x in b:
        c = ((c << 8) & 0xFFFF) ^ _CRC16[(c >> 8) ^ x]
    return c


def _rice(w, res, k):
    k = min(14, max(k, int(np.mean(np.abs(res))).bit_length() - 1 if len(res) else 0))
    w.put(0, 2)
    w.put(0, 4)
    w.put(k, 4)
    for r in res:
        u = (r << 1) if r >= 0 else ((-r << 1) - 1)
        w.unary(u >> k)
        w.put(u, k)


FIXED = ((), (1,), (2, -1), (3, -3, 1), (4, -6, 4, -1))


def _subframe(w, x, bps, kind, wasted=0):
    x = [int(v) >> wasted for v in x]
    bps -= wasted
    w.put(0, 1)
    if kind == "const":
        w.put(0, 6)
        w.put(1 if wasted else 0, 1)
        if wasted:
            w.unary(wasted - 1)
        w.sput(x[0], bps)
        return
    if kind == "verbatim":
        w.put(1, 6)
        w.put(1 if wasted else 0, 1)
        if wasted:
            w.unary(wasted - 1)
        for v in x:
            w.sput(v, bps)
        return
    if kind[0] == "fixed":
        order = kind[1]
        w.put(8 + order, 6)
        w.put(1 if wasted else 0, 1)
        if wasted:
            w.unary(wasted - 1)
        for v in x[:order]:
            w.sput(v, bps)
        res = [x[i] - sum(c * x[i - 1 - j] for j, c in enumerate(FIXED[order])) for i in range(order, len(x))]
        _rice(w, res, 3)
        return
    order, coefs, shift = kind[1], kind[2], kind[3]
    w.put(31 + order, 6)
    w.put(1 if wasted else 0, 1)
    if wasted:
        w.unary(wasted - 1)
    for v in x[:order]:
        w.sput(v, bps)
    w.put(11, 4)  # precision 12
    w.sput(shift, 5)
    for c in coefs:
        w.sput(c, 12)
    res = [x[i] - (sum(c * x[i - 1 - j] for j, c in enumerate(coefs)) >> shift) for i in range(order, len(x))]
    _rice(w, res, 4)


def _frame(num, chans, bps, kinds, ch_code, bs_code=7, wasted=0, bad_crc=False):
    n = len(chans[0])
    hdr = bytes([0xFF, 0xF8, (bs_code << 4) | 0, (ch_code << 4) | ({8: 2, 16: 8, 24: 12}[bps])])
    assert num < 128
    hdr += bytes([num])
    hdr += (n - 1).to_bytes(2, "big") if bs_code == 7 else b""
    hdr += bytes([_crc8(hdr)])
    w = _W()
    for c, k in zip(chans, kinds, strict=True):
        _subframe(w, c, bps, k, wasted)
    body = hdr + w.bytes()
    crc = _crc16(body) ^ (1 if bad_crc else 0)
    return body + crc.to_bytes(2, "big")


def _flac(frames, rate, ch, bps, total, md5=b"\0" * 16):
    si = (4096).to_bytes(2, "big") * 2 + b"\0" * 6
    v = (rate << 44) | ((ch - 1) << 41) | ((bps - 1) << 36) | total
    si += v.to_bytes(8, "big") + md5
    return b"fLaC" + bytes([0x80, 0, 0, 34]) + si + b"".join(frames)


def _md5(pcm, bps):
    width = (bps + 7) // 8
    raw = pcm.T.astype("<i4").tobytes()
    return hashlib.md5(np.frombuffer(raw, np.uint8).reshape(-1, 4)[:, :width].tobytes()).digest()


def _signal(n, bps, seed=1):
    rng = np.random.default_rng(seed)
    t = np.arange(n)
    return np.round((0.5 * np.sin(t * 0.05) + 0.01 * rng.standard_normal(n)) * (2 ** (bps - 1) - 1)).astype(np.int64)


@pytest.mark.parametrize(
    "kind",
    [("fixed", 0), ("fixed", 1), ("fixed", 2), ("fixed", 3), ("fixed", 4), ("lpc", 2, [1800, -800], 10), "verbatim"],
)
@pytest.mark.parametrize("bps", [8, 16, 24])
def test_subframe_kinds_round_trip(tmp_path, kind, bps):
    x = _signal(300, bps)
    pcm = np.vstack([x, x[::-1]])
    fr = _frame(0, [x, x[::-1]], bps, [kind, kind], 1)
    p = tmp_path / "a.flac"
    p.write_bytes(_flac([fr], 44100, 2, bps, 300, _md5(pcm, bps)))
    data, fs = read_flac(p)
    assert fs == 44100
    assert np.array_equal(np.round(data * 2 ** (bps - 1)).astype(np.int64), pcm)


def test_constant_and_wasted_bits(tmp_path):
    x = np.full(64, 4096, np.int64)
    fr = _frame(0, [x], 16, ["const"], 0, wasted=3)
    p = tmp_path / "a.flac"
    p.write_bytes(_flac([fr], 48000, 1, 16, 64))
    data, _ = read_flac(p)
    assert np.all(data == 4096 / 32768)
    y = (_signal(100, 16) >> 4) << 4
    fr = _frame(0, [y], 16, ["verbatim"], 0, wasted=4)
    p.write_bytes(_flac([fr], 48000, 1, 16, 100))
    assert np.array_equal(np.round(read_flac(p)[0][0] * 32768).astype(np.int64), y)


def test_stereo_modes_and_two_frames(tmp_path):
    left, right = _signal(200, 16, 1), _signal(200, 16, 2)
    side = left - right
    mid = (left + right) >> 1
    p = tmp_path / "a.flac"
    pcm = np.vstack([left, right])
    for code, parts in ((8, [left, side]), (9, [side, right]), (10, [mid, side])):
        frames = []
        for num in (0, 1):
            frames.append(_stereo_frame(num, parts, code))
        p.write_bytes(_flac(frames, 44100, 2, 16, 400, _md5(np.hstack([pcm, pcm]), 16)))
        data, _ = read_flac(p)
        assert np.array_equal(np.round(data * 32768).astype(np.int64), np.hstack([pcm, pcm])), code


def _stereo_frame(num, parts, code):
    n = len(parts[0])
    hdr = bytes([0xFF, 0xF8, 0x70, (code << 4) | 8, num]) + (n - 1).to_bytes(2, "big")
    hdr += bytes([_crc8(hdr)])
    w = _W()
    for i, part in enumerate(parts):
        wide = (code == 8 and i == 1) or (code == 9 and i == 0) or (code == 10 and i == 1)
        _subframe(w, part, 17 if wide else 16, "verbatim")
    body = hdr + w.bytes()
    return body + _crc16(body).to_bytes(2, "big")


def test_crc_and_md5_failures(tmp_path):
    x = _signal(50, 16)
    p = tmp_path / "a.flac"
    p.write_bytes(_flac([_frame(0, [x], 16, ["verbatim"], 0, bad_crc=True)], 44100, 1, 16, 50))
    with pytest.raises(ValueError, match="CRC"):
        read_flac(p)
    p.write_bytes(_flac([_frame(0, [x], 16, ["verbatim"], 0)], 44100, 1, 16, 50, b"\1" * 16))
    with pytest.raises(ValueError, match="MD5"):
        read_flac(p)
    p.write_bytes(_flac([_frame(0, [x], 16, ["verbatim"], 0)], 44100, 1, 16, 60))
    with pytest.raises(ValueError, match="samples"):
        read_flac(p)


def test_bad_files(tmp_path):
    p = tmp_path / "a.flac"
    p.write_bytes(b"RIFF" + b"\0" * 60)
    with pytest.raises(ValueError, match="not a FLAC"):
        read_flac(p)
    p.write_bytes(b"fLaC")
    with pytest.raises(ValueError, match="truncated"):
        read_flac(p)
    x = _signal(50, 16)
    good = _flac([_frame(0, [x], 16, ["verbatim"], 0)], 44100, 1, 16, 50)
    p.write_bytes(good[:-20])
    with pytest.raises(ValueError):
        read_flac(p)


@pytest.mark.skipif(shutil.which("flac") is None, reason="flac encoder not installed")
@pytest.mark.parametrize("bps", [16, 24])
def test_files_from_the_flac_encoder(tmp_path, bps):
    import wave

    x = _signal(20000, bps)
    pcm = np.vstack([x, np.roll(x, 7)])
    raw = pcm.T.astype("<i4").tobytes()
    width = bps // 8
    body = np.frombuffer(raw, np.uint8).reshape(-1, 4)[:, :width].tobytes()
    wav = tmp_path / "a.wav"
    with wave.open(str(wav), "wb") as f:
        f.setnchannels(2)
        f.setsampwidth(width)
        f.setframerate(44100)
        f.writeframes(body)
    out = tmp_path / "a.flac"
    subprocess.run(["flac", "-s", "-8", "-o", str(out), str(wav)], check=True)
    data, fs = read_flac(out)
    assert fs == 44100
    assert np.array_equal(np.round(data * 2 ** (bps - 1)).astype(np.int64), pcm)
