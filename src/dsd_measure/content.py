"""Content analysis of one track: dynamic range, loudness, peaks and clipping.

This is separate from converter measurement: it measures the music in a file, not a device.
The DR figure follows the published description of the "DR meter" method (3 s blocks, the
loudest 20 % of the block RMS values against the second-highest peak, per channel, averaged);
it is written from that description. Loudness follows ITU-R BS.1770-4 / EBU R128
(K-weighting, 400 ms blocks, absolute gate -70 LUFS, relative gate -10 LU) and EBU Tech 3342
for the loudness range (3 s windows, relative gate -20 LU, 10th to 95th percentile).
"""

from __future__ import annotations

import math
from pathlib import Path

import numpy as np
from scipy import signal

from .errors import UserError

DR_BLOCK_S = 3.0
TRUE_PEAK_OVERSAMPLE = 4
CLIP_MIN_RUN = 3  # consecutive samples at full scale that count as one clipped run
FULL_SCALE = 0.99997  # a sample at or above this magnitude is full scale (1 LSB of 16 bit)
DSD_BAND_HZ = 20000.0
DSD_PCM_RATE = 44100


def _db(x):
    return -math.inf if x <= 0 else 20.0 * math.log10(x)


# ---------------------------------------------------------------- reading

def load(path):
    """Return (pcm[channels, samples] float64, rate, info dict). DSF and DFF are decoded to 44.1 kHz in 0..20 kHz."""
    p = Path(path)
    ext = p.suffix.lower()
    if not p.is_file():
        raise UserError(f"{path}: no such file")
    if ext == ".wav":
        from .wavio import read_wav
        try:
            data, fs = read_wav(p)
        except ValueError as e:
            raise UserError(f"{path}: {e}") from e
        return data, int(fs), {"format": "WAV", "level_reference": "0 dBFS = full-scale PCM"}
    if ext in (".aiff", ".aif", ".aifc"):
        from .aiffio import read_aiff
        try:
            data, fs = read_aiff(p)
        except ValueError as e:
            raise UserError(f"{path}: {e}") from e
        return data, int(fs), {"format": "AIFF", "level_reference": "0 dBFS = full-scale PCM"}
    if ext == ".flac":
        from .flacio import read_flac
        try:
            data, fs = read_flac(p)
        except ValueError as e:
            raise UserError(f"{path}: {e}") from e
        return data, int(fs), {"format": "FLAC", "level_reference": "0 dBFS = full-scale PCM"}
    if ext in (".dsf", ".dff"):
        from . import decode
        from .dsdstream import DsdFile
        try:
            f = DsdFile(p)
            rate = f.rate
            bits = [f.bits(c, 0, f.samples) for c in range(f.channels)]
        except ValueError as e:
            raise UserError(f"{path}: {e}") from e
        pcm = np.vstack([decode.decode(b, rate, DSD_PCM_RATE, DSD_BAND_HZ) for b in bits])
        info = {
            "format": f"{ext[1:].upper()} {rate} Hz",
            "decoder": "dsd-measure reference decoder",
            "decoder_filter": decode.total_taps_report(rate, DSD_PCM_RATE),
            "band": f"0-{DSD_BAND_HZ:g} Hz, output {DSD_PCM_RATE} Hz",
            "level_reference": "0 dB = full-scale DSD (all bits one), decoded value 1.0 = 0 dBFS",
        }
        return pcm, DSD_PCM_RATE, info
    if ext == ".iso":
        raise UserError(f"{path}: a disc image is not read here. Extract its tracks to DSF first, for example with pysacd, "
                        "then run dsd-measure dr on the folder")
    raise UserError(f"{path}: file type {ext or '(none)'} is not supported yet (WAV, AIFF, FLAC, DSF and DFF are)")


# ---------------------------------------------------------------- DR

def dr_channel(x, fs):
    """DR of one channel in dB, or None when the track is shorter than two blocks."""
    n = round(DR_BLOCK_S * fs)
    nb = len(x) // n
    if nb < 2:
        return None
    blocks = x[: nb * n].reshape(nb, n)
    rms = np.sqrt(2.0 * np.mean(blocks**2, axis=1))  # +3 dB: a full-scale sine reads 0 dB
    peaks = np.max(np.abs(blocks), axis=1)
    k = max(1, int(math.ceil(0.2 * nb)))
    top = np.sort(rms)[-k:]
    rms20 = math.sqrt(float(np.mean(top**2)))
    pk = float(np.sort(peaks)[-2])  # second-highest block peak
    if rms20 <= 0 or pk <= 0:
        return None
    return _db(pk) - _db(rms20)


def dr_value(data, fs):
    """(DR rounded to a whole number or None, per-channel list)."""
    per = [dr_channel(c, fs) for c in data]
    if any(v is None for v in per):
        return None, per
    return int(round(sum(per) / len(per))), per


# ---------------------------------------------------------------- loudness

def _k_filters(fs):
    """Second-order sections of the BS.1770 K-weighting filter for any sample rate."""
    # stage 1: high shelf
    f0, g, q = 1681.974450955533, 3.999843853973347, 0.7071752369554196
    k = math.tan(math.pi * f0 / fs)
    vh = 10 ** (g / 20)
    vb = vh**0.4996667741545416
    a0 = 1 + k / q + k * k
    b1 = [(vh + vb * k / q + k * k) / a0, 2 * (k * k - vh) / a0, (vh - vb * k / q + k * k) / a0]
    a1 = [1.0, 2 * (k * k - 1) / a0, (1 - k / q + k * k) / a0]
    # stage 2: high pass
    f0, q = 38.13547087602444, 0.5003270373238773
    k = math.tan(math.pi * f0 / fs)
    a0 = 1 + k / q + k * k
    b2 = [1.0, -2.0, 1.0]
    a2 = [1.0, 2 * (k * k - 1) / a0, (1 - k / q + k * k) / a0]
    return [np.array(b1 + a1), np.array(b2 + a2)]


def _mean_square_blocks(data, fs, win_s, step_s):
    """Per-window sum over channels of the mean square of the K-weighted signal."""
    sos = np.array(_k_filters(fs))
    w = signal.sosfilt(sos, data, axis=1)
    n, step = int(round(win_s * fs)), int(round(step_s * fs))
    if w.shape[1] < n:
        return np.zeros(0)
    c = np.concatenate([np.zeros((w.shape[0], 1)), np.cumsum(w**2, axis=1)], axis=1)
    starts = np.arange(0, w.shape[1] - n + 1, step)
    return np.sum((c[:, starts + n] - c[:, starts]) / n, axis=0)


def _lufs(ms):
    return -0.691 + 10 * np.log10(np.maximum(ms, 1e-300))


def integrated_loudness(data, fs):
    """Gated integrated loudness in LUFS (BS.1770-4), or None when nothing passes the gate."""
    ms = _mean_square_blocks(data, fs, 0.4, 0.1)
    ms = ms[_lufs(ms) > -70.0]
    if len(ms) == 0:
        return None
    rel = _lufs(float(np.mean(ms))) - 10.0
    ms = ms[_lufs(ms) > rel]
    if len(ms) == 0:
        return None
    return float(_lufs(float(np.mean(ms))))


def loudness_range(data, fs):
    """Loudness range in LU (EBU Tech 3342), or None when the track is shorter than 3 s."""
    ms = _mean_square_blocks(data, fs, 3.0, 1.0)
    ms = ms[_lufs(ms) > -70.0]
    if len(ms) == 0:
        return None
    rel = _lufs(float(np.mean(ms))) - 20.0
    lv = _lufs(ms[_lufs(ms) > rel])
    if len(lv) == 0:
        return None
    return float(np.percentile(lv, 95) - np.percentile(lv, 10))


# ---------------------------------------------------------------- peaks and clipping

def true_peak(data, fs):
    """Largest magnitude after 4x oversampling (BS.1770 Annex 2), linear."""
    best = 0.0
    for c in data:
        up = signal.resample_poly(c, TRUE_PEAK_OVERSAMPLE, 1)
        best = max(best, float(np.max(np.abs(up))) if len(up) else 0.0)
    return best


def clipped_runs(data):
    """Number of runs of at least CLIP_MIN_RUN consecutive full-scale samples, summed over channels."""
    total = 0
    for c in data:
        hit = np.abs(c) >= FULL_SCALE
        if not hit.any():
            continue
        d = np.diff(np.concatenate([[0], hit.astype(np.int8), [0]]))
        lens = np.flatnonzero(d == -1) - np.flatnonzero(d == 1)
        total += int(np.sum(lens >= CLIP_MIN_RUN))
    return total


# ---------------------------------------------------------------- one track

def analyse(path):
    data, fs, info = load(path)
    if data.shape[0] > 2:
        raise UserError(f"{path}: {data.shape[0]} channels; content analysis takes mono or stereo")
    if data.shape[1] == 0:
        raise UserError(f"{path}: no audio samples")
    sample_peak = float(np.max(np.abs(data)))
    tp = true_peak(data, fs)
    lufs = integrated_loudness(data, fs)
    rms = math.sqrt(float(np.mean(data**2)))
    dr, dr_ch = dr_value(data, fs)
    res = {
        "file": Path(path).name,
        "rate_hz": fs,
        "channels": int(data.shape[0]),
        "duration_s": round(data.shape[1] / fs, 3),
        **info,
        "dr": dr,
        "dr_channels_db": [None if v is None else round(v, 2) for v in dr_ch],
        "integrated_lufs": None if lufs is None else round(lufs, 2),
        "loudness_range_lu": _r(loudness_range(data, fs)),
        "sample_peak_dbfs": _r(_db(sample_peak)),
        "true_peak_dbtp": _r(_db(tp)),
        "plr_db": None if lufs is None else round(_db(tp) - lufs, 2),
        "crest_factor_db": _r(_db(sample_peak) - _db(rms)) if rms > 0 else None,
        "clipped_runs": clipped_runs(data),
    }
    return res


AUDIO_SUFFIXES = (".wav", ".aif", ".aiff", ".aifc", ".flac", ".dsf", ".dff")


def audio_files(folder):
    """The audio files directly in ``folder``, sorted by name."""
    files = sorted(p for p in Path(folder).iterdir() if p.is_file() and p.suffix.lower() in AUDIO_SUFFIXES)
    if not files:
        raise UserError(f"{folder}: no WAV, AIFF, FLAC, DSF or DFF files in this folder")
    return files


def analyse_album(folder):
    """Analyse every audio file directly in ``folder`` (sorted by name); add the album DR.

    Album DR is the mean of the rounded track DR values, rounded half up; tracks too short for a
    DR value are listed but left out of the mean.
    """
    d = Path(folder)
    tracks = [analyse(p) for p in audio_files(d)]
    drs = [t["dr"] for t in tracks if t["dr"] is not None]
    album = int(math.floor(sum(int(v) for v in drs) / len(drs) + 0.5)) if drs else None
    return {"album": d.name, "tracks": tracks, "album_dr": album, "tracks_with_dr": len(drs)}


def format_album_report(r):
    lines = [f"{r['album']}: {len(r['tracks'])} tracks", "  #  DR   LUFS    true peak  file"]
    for i, t in enumerate(r["tracks"], 1):
        lu = "n/a" if t["integrated_lufs"] is None else f"{t['integrated_lufs']:.1f}"
        tp = "n/a" if t["true_peak_dbtp"] is None else f"{t['true_peak_dbtp']:.1f}"
        lines.append(f" {i:>2}  {_fmt(t['dr']):>3} {lu:>6} {tp:>9}    {t['file']}")
    lines.append(f"  album DR {_fmt(r['album_dr'])} (mean of {r['tracks_with_dr']} rounded track values)")
    return "\n".join(lines)


# ---------------------------------------------------------------- two releases

MATCH_DURATION_S = 2.0   # tracks match by position only when their lengths differ by less than this
DIFF_MASTER_DR = 1       # a DR difference of this many points or more
DIFF_MASTER_LUFS = 1.0   # or a loudness difference of this many LU or more means a different master


def _title_key(name):
    import re
    stem = Path(name).stem.lower()
    stem = re.sub(r"^[\s\d._)\-]+", "", stem)  # leading track number
    return re.sub(r"[^0-9a-z]+", "", stem)


def _delta(a, b):
    return None if a is None or b is None else round(b - a, 2)


def compare_albums(a, b):
    """Match the tracks of two ``analyse_album`` results and compare them pair by pair.

    A track matches by title (the file name without its track number); when the titles do not
    match, by position if both releases have the same number of tracks and the lengths agree.
    A pair is flagged ``different_master`` when DR differs by 1 or more or loudness by 1 LU or more.
    """
    tb = list(b["tracks"])
    used = set()
    pairs = []
    same_count = len(a["tracks"]) == len(tb)
    for i, ta in enumerate(a["tracks"]):
        j = None
        key = _title_key(ta["file"])
        for k, t in enumerate(tb):
            if k not in used and key and _title_key(t["file"]) == key:
                j, how = k, "title"
                break
        if j is None and same_count and i not in used and abs(tb[i]["duration_s"] - ta["duration_s"]) < MATCH_DURATION_S:
            j, how = i, "position"
        if j is None:
            pairs.append({"a": ta["file"], "b": None})
            continue
        used.add(j)
        t = tb[j]
        d_dr, d_lu = _delta(ta["dr"], t["dr"]), _delta(ta["integrated_lufs"], t["integrated_lufs"])
        diff = (d_dr is not None and abs(d_dr) >= DIFF_MASTER_DR) or (d_lu is not None and abs(d_lu) >= DIFF_MASTER_LUFS)
        pairs.append({"a": ta["file"], "b": t["file"], "matched_by": how, "dr_a": ta["dr"], "dr_b": t["dr"],
                      "dr_change": d_dr, "lufs_change": d_lu,
                      "true_peak_change": _delta(ta["true_peak_dbtp"], t["true_peak_dbtp"]),
                      "duration_change_s": round(t["duration_s"] - ta["duration_s"], 3), "different_master": bool(diff)})
    only_b = [t["file"] for k, t in enumerate(tb) if k not in used]
    matched = [p for p in pairs if p["b"]]
    n_diff = sum(p["different_master"] for p in matched)
    if not matched:
        verdict = "no tracks could be matched between the two releases"
    elif n_diff == 0:
        verdict = f"all {len(matched)} matched tracks measure alike: DR and loudness within the limits of one master"
    else:
        verdict = f"{n_diff} of {len(matched)} matched tracks differ in DR or loudness: the releases are probably different masters"
    return {"a": a["album"], "b": b["album"], "album_dr_a": a["album_dr"], "album_dr_b": b["album_dr"],
            "pairs": pairs, "only_in_b": only_b, "result": verdict}


def format_album_comparison(r):
    lines = [f"{r['a']} -> {r['b']}", "  #  DR a  DR b  change  LU change  master   track"]
    for i, p in enumerate(r["pairs"], 1):
        if not p["b"]:
            lines.append(f" {i:>2}  (no match in the second release)  {p['a']}")
            continue
        ch = "n/a" if p["dr_change"] is None else f"{p['dr_change']:+.0f}"
        lu = "n/a" if p["lufs_change"] is None else f"{p['lufs_change']:+.1f}"
        lines.append(f" {i:>2}  {_fmt(p['dr_a']):>4}  {_fmt(p['dr_b']):>4}  {ch:>6}  {lu:>9}  "
                     f"{'differs' if p['different_master'] else 'same':<7}  {p['a']}")
    for f in r["only_in_b"]:
        lines.append(f"      (not in the first release)  {f}")
    lines.append(f"  album DR {_fmt(r['album_dr_a'])} -> {_fmt(r['album_dr_b'])}")
    lines.append(f"  {r['result']}")
    return "\n".join(lines)

NULL_MAX_LAG_S = 1.0     # the search for the offset between two files stops at this lag
NULL_SAME_DB = -60.0     # a residual this far below the track (after level and offset) reads as the same recording


def aligned_null(path_a, path_b):
    """Null two files of the same track: find the offset and gain that fit B to A, report what is left.

    Channel 0..n of both are summed to a mono mix; the offset comes from the peak of the FFT cross-correlation
    (within 1 s), the gain from a least-squares fit over the overlap. Returns a dict with the offset in samples,
    the gain in dB and the residual level in dB relative to A (more negative = closer to identical), or
    ``{"null": None, "why": ...}`` when the two cannot be compared (different rates).
    """
    xa, fa, _ = load(path_a)
    xb, fb, _ = load(path_b)
    if fa != fb:
        return {"null": None, "why": f"sample rates differ ({fa} Hz and {fb} Hz)"}
    a, b = xa.mean(axis=0), xb.mean(axis=0)
    if not np.any(a) or not np.any(b):
        return {"null": None, "why": "a file is silent"}
    lag_max = min(int(NULL_MAX_LAG_S * fa), len(a) - 1, len(b) - 1)
    n = 1 << (len(a) + len(b)).bit_length()
    cc = np.fft.irfft(np.fft.rfft(a, n) * np.conj(np.fft.rfft(b, n)), n)
    cand = np.concatenate([cc[: lag_max + 1], cc[n - lag_max:]])
    lags = np.concatenate([np.arange(lag_max + 1), np.arange(-lag_max, 0)])
    lag = int(lags[int(np.argmax(cand))])  # b[i] lines up with a[i + lag]
    if lag >= 0:
        sa, sb = a[lag:], b
    else:
        sa, sb = a, b[-lag:]
    m = min(len(sa), len(sb))
    sa, sb = sa[:m], sb[:m]
    den = float(np.dot(sb, sb))
    if m == 0 or den <= 0:
        return {"null": None, "why": "no overlap"}
    g = float(np.dot(sa, sb)) / den
    ref = math.sqrt(float(np.mean(sa**2)))
    res = math.sqrt(float(np.mean((sa - g * sb) ** 2)))
    resid = _db(res / ref) if ref > 0 else None
    return {"null": _r(resid), "offset_samples": lag, "gain_db": _r(_db(abs(g))),
            "same_recording": bool(resid is not None and resid <= NULL_SAME_DB)}


def null_pairs(cmp, folder_a, folder_b):
    """Add an aligned null to every matched pair of a ``compare_albums`` result (in place)."""
    for p in cmp["pairs"]:
        if p["b"]:
            p["aligned_null"] = aligned_null(Path(folder_a) / p["a"], Path(folder_b) / p["b"])
    return cmp


def format_null_lines(r):
    lines = ["  aligned null (B fitted to A in offset and level; residual relative to A):"]
    for p in r["pairs"]:
        n = p.get("aligned_null")
        if not n:
            continue
        if n["null"] is None:
            lines.append(f"    {p['a']}: not compared, {n['why']}")
        else:
            word = "same recording, differs by level or offset only" if n["same_recording"] else "differs beyond level and offset"
            lines.append(f"    {p['a']}: residual {n['null']:.1f} dB, offset {n['offset_samples']} samples, "
                         f"gain {n['gain_db']:+.2f} dB: {word}")
    return "\n".join(lines)


def _r(v):
    return None if v is None or math.isinf(v) else round(v, 2)


def _fmt(v, unit=""):
    return "n/a" if v is None else f"{v}{unit}"


def format_report(r):
    short = " (track shorter than two 3 s blocks)" if r["dr"] is None else ""
    lines = [
        f"{r['file']}: {r['format']}, {r['channels']} ch, {r['rate_hz']} Hz, {r['duration_s']} s",
        f"  level reference     {r['level_reference']}",
    ]
    if "decoder" in r:
        lines += [f"  decoder             {r['decoder']}; band {r['band']}",
                  f"  decoder filter      {r['decoder_filter']}"]
    lines += [
        f"  DR                  {_fmt(r['dr'])}{short}",
        f"  integrated loudness {_fmt(r['integrated_lufs'], ' LUFS')}",
        f"  loudness range      {_fmt(r['loudness_range_lu'], ' LU')}",
        f"  sample peak         {_fmt(r['sample_peak_dbfs'], ' dBFS')}",
        f"  true peak           {_fmt(r['true_peak_dbtp'], ' dBTP')}",
        f"  PLR                 {_fmt(r['plr_db'], ' dB')}",
        f"  crest factor        {_fmt(r['crest_factor_db'], ' dB')}",
        f"  clipped runs        {r['clipped_runs']} (runs of {CLIP_MIN_RUN} or more full-scale samples)",
    ]
    return "\n".join(lines)
