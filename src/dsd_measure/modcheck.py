"""Modulator check: one command that judges a PCM-to-DSD or DSD-to-DSD modulator at high DSD rates.

``dsd-measure modcheck`` feeds short generated signals to a modulator at each DSD rate asked for
(DSD64 to DSD1024, and the 48 kHz family), reads the DSD it writes with the reference decoder and
compares each figure with a limit that is fixed here, in ``LIMITS``, and documented in
docs/high-rates.md. The result is a JSON file and an exit status, so a converter's CI can call it.

Rates of DSD512 and above are judged against the limits. Lower rates are measured with the same
signals and listed beside them as reference rows, so a figure that is worse at a high rate than at
a low one is visible; they are not judged.

``--reference`` measures the built-in reference modulator instead of a command: the same signals
and the same analysis, so its figures are the floor of this meter at that rate. In that mode two
known defects (a harmonic and a noise level) are added to a tone and must be read back.

The device's files are read in ranges (``DsdFile``) and only the stretch a figure needs is decoded,
so memory does not grow with the DSD rate beyond one decoded window.
"""

import hashlib
import json
import platform
import tempfile
import time
from pathlib import Path

import numpy as np
from scipy import ndimage, signal

try:
    import resource  # POSIX only; absent on Windows
except ImportError:
    resource = None

from . import REFERENCE_CHAIN_VERSION, __version__
from . import analyse as an
from . import decode as dec
from . import signals as sg
from .errors import UserError
from .levels import PEAK_DBFS, PEAK_PCT, REF_DBFS

NFFT = 2**18
#: Analysis rate per DSD family: the decoder needs a whole ratio.
FS_441, FS_48 = 352800, 384000
DSD64 = 2822400
#: A rate is judged from this multiple of DSD64 on (DSD512).
JUDGED_FROM = 8
#: Seconds before the analysis window of a steady signal (the device settles) and after it.
LEAD_S, TAIL_S = 0.6, 0.35
WIN_S = NFFT / FS_441
#: Largest device delay the short signals allow, either way, in seconds.
MAX_DELAY_S = 0.3
#: A figure this close to the meter's own floor (dB) cannot be told from the meter.
FLOOR_MARGIN_DB = 6.0
#: Allowance, in dB, on a limit that is combined with what the DSD source itself carries.
SOURCE_ALLOWANCE_DB = 0.5

#: The pass limits: (key, label, kind, limit, unit, form, source rule).
#: kind: "max" (at most), "min" (at least), "abs" (magnitude at most), "true" (must hold).
#: form: "gate" (both forms) or "full" (the long form only).
#: source rule, for a DSD source: "sum" adds the source's own figure to the limit as powers (the
#: device may add no more than the limit to what it was given); "rel" judges the difference from
#: the source's figure; None judges the figure as it is.
LIMITS = (
    ("noise_20k_dbfs", "Noise 20 Hz-20 kHz, zero input", "max", -140.0, "dBFS", "gate", "sum"),
    ("noise_50k_dbfs", "Noise 20 Hz-50 kHz, zero input", "max", -130.0, "dBFS", "gate", "sum"),
    ("noise_100k_dbfs", "Noise 20 Hz-100 kHz, zero input", "max", -120.0, "dBFS", "gate", "sum"),
    ("dr_20k_db", "Dynamic range 20 Hz-20 kHz (-60 dB method)", "min", 134.0, "dB", "gate", "sum"),
    ("dr_50k_db", "Dynamic range 20 Hz-50 kHz", "min", 124.0, "dB", "gate", "sum"),
    ("dr_100k_db", "Dynamic range 20 Hz-100 kHz", "min", 114.0, "dB", "gate", "sum"),
    ("thdn_0_db", "THD+N, 1 kHz at 0 dB SACD", "max", -130.0, "dB", "gate", "sum"),
    ("thd_0_db", "THD (harmonics 2-9), 1 kHz at 0 dB SACD", "max", -135.0, "dB", "gate", "sum"),
    ("thdn_m20_db", "THD+N, 1 kHz at -20 dB SACD", "max", -110.0, "dB", "gate", "sum"),
    ("thd_m20_db", "THD, 1 kHz at -20 dB SACD", "max", -110.0, "dB", "gate", "sum"),
    ("thdn_peak_db", "THD+N, 1 kHz at +3.1 dB SACD (peak)", "max", -125.0, "dB", "gate", "sum"),
    ("stable_peak", "Bitstream not saturated at the peak level", "true", None, "", "gate", None),
    ("imd_ccif_db", "IMD, 19 + 20 kHz (CCIF)", "max", -125.0, "dB", "gate", "sum"),
    ("imd_smpte_db", "IMD, 60 Hz + 7 kHz 4:1 (SMPTE)", "max", -125.0, "dB", "gate", "sum"),
    ("idle_line_20k_dbfs", "Largest idle tone 20 Hz-20 kHz, zero input", "max", -140.0, "dBFS", "gate", "sum"),
    ("idle_line_100k_dbfs", "Largest idle tone 20-100 kHz, zero input", "max", -130.0, "dBFS", "gate", "sum"),
    ("tiny_line_20k_dbfs", "Largest spurious tone 20 Hz-20 kHz, -100 dB SACD input with DC", "max", -140.0, "dBFS", "gate", "sum"),
    ("tiny_line_100k_dbfs", "Largest spurious tone 20-100 kHz, -100 dB SACD input with DC", "max", -130.0, "dBFS", "gate", "sum"),
    ("dc_zero_dbfs", "DC with zero input", "max", -120.0, "dBFS", "gate", "sum"),
    ("level_m60_error_db", "Level error at -60 dB SACD re 0 dB SACD", "abs", 0.5, "dB", "gate", "rel"),
    ("level_m100_error_db", "Level error at -100 dB SACD re 0 dB SACD", "abs", 0.5, "dB", "gate", "rel"),
    ("overload_dr_loss_db", "Dynamic range lost 0.5 s after a full-scale burst", "max", 3.0, "dB", "gate", None),
    ("overload_recovered", "Bitstream not saturated after the burst", "true", None, "", "gate", None),
    ("oob_100k_1m_dbfs", "Noise 100 kHz-1 MHz, zero input", "max", -25.0, "dBFS", "gate", "sum"),
    ("ripple_db", "Passband ripple 20 Hz-20 kHz, peak to peak", "max", 0.1, "dB", "gate", "rel"),
    ("group_delay_var_us", "Group delay variation 20 Hz-20 kHz", "max", 50.0, "us", "gate", "rel"),
    ("polarity_normal", "Polarity kept", "true", None, "", "gate", None),
    ("channel_gain_diff_db", "Channel gain difference at 1 kHz", "abs", 0.01, "dB", "gate", None),
    ("channel_phase_diff_deg", "Channel phase difference at 1 kHz", "abs", 0.1, "deg", "gate", None),
    ("deterministic", "Two runs give the same bits", "true", None, "", "gate", None),
    ("multitone_dfr_db", "Multitone distortion-free range to 20 kHz", "min", 120.0, "dB", "full", "sum"),
    ("level_ladder_error_db", "Largest level error, -20 to -100 dB SACD", "abs", 0.5, "dB", "full", "rel"),
    ("thdn_100_db", "THD+N, 100 Hz at 0 dB SACD", "max", -130.0, "dB", "full", "sum"),
    ("thdn_10k_db", "THD+N, 10 kHz at 0 dB SACD", "max", -130.0, "dB", "full", "sum"),
    ("thdn_20k_db", "THD+N, 19.9 kHz at 0 dB SACD", "max", -130.0, "dB", "full", "sum"),
    ("hold_stable", "Bitstream not saturated over a 20 s hold at the peak level", "true", None, "", "full", None),
    ("hold_thdn_drift_db", "THD+N drift over the hold", "abs", 1.0, "dB", "full", None),
)

#: Limits of the meter's own self-check (``--reference``): the two known defects are read back.
SELF_LIMITS = (
    ("known_thd_error_db", "Self-check: a -110 dB third harmonic read back", "abs", 0.5, "dB", "gate", None),
    ("known_noise_error_db", "Self-check: 18-bit dither noise read back", "abs", 0.5, "dB", "gate", None),
)

#: Rows that a ``--reference`` run does not have. The reference modulator has no overload protection: an input above
#: its range leaves its loop saturated for the rest of the signal (measured at DSD64 and DSD512), so it is not given
#: the burst. tests/test_modcheck.py reads both rows from a stream that recovers and from one that does not.
REFERENCE_SKIPS = ("overload_dr_loss_db", "overload_recovered")


class DeviceError(RuntimeError):
    """The device's output cannot be measured (wrong rate, too short, delay out of range)."""


def parse_rate(tok):
    """A DSD rate from ``512``, ``DSD512``, ``512x48`` (48 kHz family) or a rate in Hz."""
    s = str(tok).strip().lower().removeprefix("dsd")
    fam = 44100
    if s.endswith("x48"):
        s, fam = s[:-3], 48000
    if not s.isdigit():
        raise UserError(f"{tok!r} is not a DSD rate: write 512, 1024, 512x48 (48 kHz family) or the rate in Hz")
    v = int(s)
    r = v * fam if v < 100000 else v
    if family(r) is None or r // family(r) not in (64, 128, 256, 512, 1024):
        raise UserError(f"{tok!r} is not a DSD rate this command knows (DSD64 to DSD1024 of 44.1 or 48 kHz)")
    return r


def family(rate):
    return 44100 if rate % 44100 == 0 else 48000 if rate % 48000 == 0 else None


def rate_label(rate):
    fam = family(rate)
    return f"DSD{rate // fam}" + (" (48 kHz family)" if fam == 48000 else "")


def analysis_rate(rate):
    return FS_441 if family(rate) == 44100 else FS_48


def mib_per_minute(rate, channels=2):
    """Size of plain DSD at ``rate``: one bit per sample and channel."""
    return rate / 8 * channels * 60 / 2**20


# ----------------------------------------------------------------------------------- signals

F1K = sg.coherent_freq(1000, FS_441, NFFT)


def _tone(level_dbfs, in_rate, f=F1K, secs=LEAD_S + WIN_S + TAIL_S):
    return sg.sine(f, level_dbfs, in_rate, int(secs * in_rate))


def _two(fa, fb, wa, wb, in_rate):
    n = int((LEAD_S + WIN_S + TAIL_S) * in_rate)
    t = np.arange(n) / in_rate
    x = wa * np.sin(2 * np.pi * fa * t) + wb * np.sin(2 * np.pi * fb * t)
    return x / (wa + wb) * 10 ** (REF_DBFS / 20)


CCIF = tuple(sg.coherent_freq(f, FS_441, NFFT) for f in (19000, 20000))
SMPTE = tuple(sg.coherent_freq(f, FS_441, NFFT) for f in (60, 7000))
IMPULSE_AT_S = 0.6
#: Half length, in seconds, of the stretch around the impulse that the response curves are taken from. The noise of the
#: stream in that stretch is the floor of the group delay figure and grows with its length (0.25 s read 7.8 us at DSD64).
RESPONSE_HALF_S = 0.05
SILENCE_S = 0.5 + 2.5 * WIN_S + TAIL_S
QUIET_DBFS = REF_DBFS - 60
BURST_AT_S, BURST_S, AFTER_S = 0.6, 0.05, 0.5
TINY_DC = 1e-4
HOLD_S = 20.0
LADDER_DB = (-20, -40, -60, -80, -100)
FREQS_FULL = {"100": sg.coherent_freq(100, FS_441, NFFT), "10k": sg.coherent_freq(10000, FS_441, NFFT),
              "20k": sg.coherent_freq(19900, FS_441, NFFT)}
KNOWN_H3_DB, KNOWN_LSB = -110.0, 2.0**-17


def _overload(in_rate):
    n1, nb = int(BURST_AT_S * in_rate), int(BURST_S * in_rate)
    n2 = int((AFTER_S + WIN_S + TAIL_S) * in_rate)
    t = np.arange(n1 + nb + n2) / in_rate
    x = 10 ** (QUIET_DBFS / 20) * np.sin(2 * np.pi * F1K * t)
    b = np.sin(2 * np.pi * F1K * t[n1 : n1 + nb])
    b[nb // 2 :] = np.sign(b[nb // 2 :])  # second half: a full-scale square, the most a PCM file can carry
    x[n1 : n1 + nb] = b
    return x


def _impulse(in_rate):
    x = np.zeros(int(2 * IMPULSE_AT_S * in_rate))
    x[int(round(IMPULSE_AT_S * in_rate))] = 10 ** (REF_DBFS / 20)
    return x


def _known(in_rate):
    x = _tone(REF_DBFS, in_rate) + _tone(REF_DBFS + KNOWN_H3_DB, in_rate, f=3 * F1K)
    rng = np.random.default_rng(49)
    return x + (rng.random(len(x)) - rng.random(len(x))) * KNOWN_LSB


def signal_set(form, in_rate, self_check=False):
    """``{tag: mono signal at in_rate}`` in run order. Both channels of a device get the same signal."""
    s = {"impulse": _impulse(in_rate),
         "tone_0": _tone(REF_DBFS, in_rate),
         "tone_m20": _tone(REF_DBFS - 20, in_rate),
         "tone_m60": _tone(QUIET_DBFS, in_rate),
         "tone_peak": _tone(PEAK_DBFS, in_rate),
         "silence": np.zeros(int(SILENCE_S * in_rate)),
         "tiny": sg.sine(F1K, REF_DBFS - 100, in_rate, int(SILENCE_S * in_rate)) + TINY_DC,
         "ccif": _two(*CCIF, 1, 1, in_rate),
         "smpte": _two(*SMPTE, 4, 1, in_rate),
         "overload": _overload(in_rate)}
    if self_check:
        del s["overload"]  # REFERENCE_SKIPS: the reference modulator is not given the burst
        s["known"] = _known(in_rate)
    if form == "full":
        for name, f in FREQS_FULL.items():
            s[f"tone_{name}"] = _tone(REF_DBFS, in_rate, f=f)
        for lv in LADDER_DB:
            if lv in (-40, -80):  # the gate form already has -20, -60 and -100
                s[f"level_m{-lv}"] = _tone(REF_DBFS + lv, in_rate)
        s["hold"] = _tone(PEAK_DBFS, in_rate, secs=HOLD_S)
        if in_rate % 44100 == 0:
            x1, _, _ = sg.multitone_standard(REF_DBFS, fs=in_rate)
            s["multitone"] = np.concatenate([np.zeros(in_rate), np.tile(x1, 5)])
    return s


# ----------------------------------------------------------------------------------- streams

class ArrayStream:
    """DSD bits held in memory with the reading interface of ``DsdFile``."""

    def __init__(self, chans, rate):
        self._c = list(chans)
        self.rate, self.channels, self.samples = int(rate), len(self._c), len(self._c[0])

    def bits(self, ch, start, stop):
        out = np.zeros(max(0, stop - start), dtype=np.int8)
        lo, hi = max(start, 0), min(stop, self.samples)
        if hi > lo:
            out[lo - start : hi - start] = self._c[ch][lo:hi]
        return out


def bits_sha256(stream):
    """SHA-256 of every channel's bits in turn (packed, most significant bit first): the audio, not the file."""
    h = hashlib.sha256()
    step = 1 << 24
    for c in range(stream.channels):
        for a in range(0, stream.samples, step):
            h.update(np.packbits(stream.bits(c, a, min(a + step, stream.samples)) > 0).tobytes())
    return h.hexdigest()


def pcm(stream, ch, t0, dur, fs=None, pad=0.05, passband=20000.0):
    """``dur`` seconds of channel ``ch`` from time ``t0``, decoded by the reference decoder to ``fs``."""
    fs = fs or analysis_rate(stream.rate)
    q = stream.rate // fs
    k, n = int(round(pad * fs)), int(round(dur * fs))
    a = (int(round(t0 * fs)) - k) * q
    y = dec.decode(stream.bits(ch, a, a + (n + 2 * k) * q), stream.rate, fs, passband=passband)
    return y[k : k + n]


# ----------------------------------------------------------------------------------- analysis

def strongest_line(p, fs, nfft, f_lo, f_hi, skip=()):
    """The strongest spectral line between ``f_lo`` and ``f_hi``, or None.

    A line is a bin at least ``an.LINE_OVER_MEDIAN_DB`` above the median of the 200 bins around it
    (the largest of the noise bins stays below that). Its level is the power of its lobe in dBFS
    re a full-scale sine. ``skip`` lists bins whose lobes are not looked at (a wanted tone).
    """
    f = an.freqs(nfft, fs)
    med = np.maximum(ndimage.median_filter(p, size=2 * an.LINE_NEIGHBOURHOOD + 1, mode="nearest"), 1e-32)
    ok = (f >= f_lo) & (f <= f_hi) & (p >= med * 10 ** (an.LINE_OVER_MEDIAN_DB / 10)) & (p > 1e-22)
    for k in skip:
        ok[max(0, k - 2 * an.LOBE) : k + 2 * an.LOBE + 1] = False
    if not ok.any():
        return None
    i = int(np.argmax(np.where(ok, p, 0.0)))
    return {"hz": float(f[i]), "dbfs": float(an.db(an.lobe_power(p, i)) + an.SINE_REF_DB),
            "over_median_db": float(an.db(p[i] / med[i]))}


def limit_cycle_period(bits, longest=4096):
    """The shortest period (in bits, up to ``longest``) with which ``bits`` repeats exactly, or None."""
    b = np.asarray(bits)
    head = b[: 4 * longest]
    for p in range(1, longest + 1):
        if np.array_equal(head[p:], head[:-p]) and np.array_equal(b[p:], b[:-p]):
            return p
    return None


#: Band edges, in Hz, of the out-of-band table; the last band ends at half the DSD rate.
OOB_EDGES = (20e3, 50e3, 100e3, 200e3, 500e3, 1e6, 2e6, 5e6, 10e6)


def bitstream_spectrum(stream, ch=0, t0=0.5, nfft=2**16, nseg=31):
    """Noise of the bitstream itself up to half the DSD rate (no decoder): the power in each band.

    A Welch estimate of the bits as +-1 samples. Levels are dBFS re a full-scale sine, so the whole
    stream, whose power is 1, reads +3.01 dBFS in total.
    """
    r = stream.rate
    a = int(t0 * r)
    x = stream.bits(ch, a, a + nfft * (nseg + 1) // 2).astype(np.float64)
    p = an.welch(x, nfft, nseg)
    f = an.freqs(nfft, r)
    edges = [e for e in OOB_EDGES if e < r / 2] + [r / 2]
    bands = {}
    for lo, hi in zip(edges[:-1], edges[1:], strict=True):
        m = (f >= lo) & (f < hi)
        bands[f"{lo / 1e3:g}-{hi / 1e3:g} kHz"] = float(an.db(np.sum(p[m])) + an.SINE_REF_DB)
    m = (f >= 100e3) & (f < 1e6)
    third = 2 ** (1 / 6)
    best, bd, c = None, -1e9, 20e3 * third
    while c * third < r / 2:
        mm = (f >= c / third) & (f < c * third)
        d = float(an.db(np.mean(p[mm]) / (r / nfft)) + an.SINE_REF_DB)
        if d > bd:
            best, bd = c, d
        c *= 2 ** (1 / 3)
    return {"bands_dbfs": bands, "bin_hz": r / nfft, "total_dbfs": float(an.db(np.sum(p)) + an.SINE_REF_DB),
            "peak_density_hz": best, "peak_density_dbfs_hz": bd,
            "oob_100k_1m_dbfs": float(an.db(np.sum(p[m])) + an.SINE_REF_DB)}


def _win(stream, lat, ch=0, t0=LEAD_S):
    fs = analysis_rate(stream.rate)
    return pcm(stream, ch, t0 + lat, NFFT / fs, fs), fs


def _tone_fig(stream, lat, f0=F1K):
    y, fs = _win(stream, lat)
    return an.tone_metrics(y, fs, f0, NFFT), y, fs


def _impulse_curves(stream, in_rate):
    """Delay, polarity and the magnitude and group-delay curves of the impulse record."""
    fs = analysis_rate(stream.rate)
    y = pcm(stream, 0, 0.0, 2 * IMPULSE_AT_S, fs, pad=0.0)
    peak = int(np.argmax(np.abs(y)))
    w = int(0.25 * fs)
    if peak < w or peak + w > len(y):
        raise DeviceError(f"the impulse comes out {peak / fs - IMPULSE_AT_S:+.3f} s from where it went in: "
                          f"more than the {MAX_DELAY_S} s these short signals allow")
    k = int(RESPONSE_HALF_S * fs)
    h = y[peak - k : peak + k] * signal.windows.tukey(2 * k, 0.2)
    f, mag, _ = an.response_from_impulse(h, fs, NFFT)
    _, gd = an.group_delay_us(h, fs, NFFT)
    return {"delay_s": peak / fs - IMPULSE_AT_S, "positive": bool(y[peak] > 0), "f": f, "mag": mag, "gd": gd,
            "f_hi": min(20000.0, 0.45 * in_rate)}


def _response(cur, src=None):
    f, mag, gd = cur["f"], cur["mag"], cur["gd"]
    if src is not None:  # a DSD source: the device is judged against what it was given
        mag = mag - np.interp(f, src["f"], src["mag"])
        gd = gd - np.interp(f, src["f"], src["gd"])
    m = (f >= 20.0) & (f <= cur["f_hi"])
    return {"ripple_db": float(mag[m].max() - mag[m].min()), "group_delay_var_us": float(gd[m].max() - gd[m].min()),
            "response_band_hz": [20.0, cur["f_hi"]]}


def _stable(stream, t0, t1):
    scan = an.StabilityScan()
    a, b = int(t0 * stream.rate), min(int(t1 * stream.rate), stream.samples)
    for i in range(a, b, 1 << 24):
        scan.feed(stream.bits(0, i, min(i + (1 << 24), b)))
    return scan.report()


def _need(stream, secs, tag):
    if stream.samples / stream.rate < secs - 0.05:
        raise DeviceError(f"the output for {tag} is {stream.samples / stream.rate:.2f} s long, the input was {secs:.2f} s")


def analyse(tag, stream, lat, in_rate, F, extra):
    """Add the figures of signal ``tag`` to ``F``; ``extra`` takes the tables that are not judged."""
    if tag == "tone_0":
        m, y, fs = _tone_fig(stream, lat)
        F["thdn_0_db"], F["thd_0_db"] = m["thdn_db"], m["thd_db"]
        F["gain_db"] = m["fundamental_dbfs"] - REF_DBFS
        extra["largest_harmonic"] = m["largest_harmonic"]
        if stream.channels > 1:
            cm = an.channel_match(y, _win(stream, lat, ch=1)[0], fs, F1K, NFFT)
            F["channel_gain_diff_db"], F["channel_phase_diff_deg"] = cm["gain_diff_db"], cm["phase_diff_deg"]
        extra["out_of_band_tone"] = bitstream_spectrum(stream)["bands_dbfs"]
    elif tag == "tone_m20":
        m, _, _ = _tone_fig(stream, lat)
        F["thdn_m20_db"], F["thd_m20_db"] = m["thdn_db"], m["thd_db"]
        F["_level_m20"] = m["fundamental_dbfs"]
    elif tag == "tone_m60":
        y, fs = _win(stream, lat)
        for name, hi in (("20k", 20000.0), ("50k", 50000.0), ("100k", 100000.0)):
            F[f"dr_{name}_db"] = an.dynamic_range(y, fs, F1K, NFFT, band=(20.0, hi))["dr_db"]
        F["dr_a_db"] = an.dynamic_range(y, fs, F1K, NFFT)["dr_a_db"]
        F["_level_m60"] = an.tone_level_db(y, fs, F1K, NFFT)
    elif tag == "tone_peak":
        m, _, _ = _tone_fig(stream, lat)
        F["thdn_peak_db"] = m["thdn_db"]
        s = _stable(stream, 0.3, LEAD_S + WIN_S)
        F["stable_peak"] = not s["saturated"]
        extra["peak_modulation_pct"] = [s["min_modulation_pct"], s["max_modulation_pct"]]
    elif tag in ("silence", "tiny"):
        fs = analysis_rate(stream.rate)
        y = pcm(stream, 0, 0.5 + lat, 2.5 * NFFT / fs, fs)
        out, _, p = an.noise_floor(y, fs, nfft=NFFT, nseg=4, bands=((20, 20000), (20, 50000), (20, 100000)))
        k1 = an.tone_bin(F1K, NFFT, fs)
        if tag == "silence":
            F["noise_20k_dbfs"], F["noise_50k_dbfs"], F["noise_100k_dbfs"] = (out["bands"][k] for k in ("20-20000", "20-50000", "20-100000"))
            F["noise_a_dbfs"] = out["a_weighted_dbfs"]
            F["dc_zero_dbfs"] = max(an.dc_offset(y)["dc_dbfs"], -400.0)
            sp = bitstream_spectrum(stream)
            F["oob_100k_1m_dbfs"] = sp.pop("oob_100k_1m_dbfs")
            extra["out_of_band"] = sp
            r = stream.rate
            extra["limit_cycle_period_bits"] = limit_cycle_period(stream.bits(0, int(1.0 * r), int(1.0 * r) + 2**18))
        else:
            F["_level_m100"] = float(an.db(an.lobe_power(p, k1)) + an.SINE_REF_DB)
            extra["tiny_dc_out"] = float(np.mean(y))
        pre = "idle" if tag == "silence" else "tiny"
        for name, lo, hi in (("20k", 20.0, 20000.0), ("100k", 20000.0, 100000.0)):
            ln = strongest_line(p, fs, NFFT, lo, hi, skip=() if tag == "silence" else (k1,))
            F[f"{pre}_line_{name}_dbfs"] = None if ln is None else ln["dbfs"]
            extra[f"{pre}_line_{name}"] = ln
    elif tag == "ccif":
        y, fs = _win(stream, lat)
        F["imd_ccif_db"] = an.imd_ccif(y, fs, NFFT, *CCIF)["imd_db"]
    elif tag == "smpte":
        y, fs = _win(stream, lat)
        F["imd_smpte_db"] = an.imd_smpte(y, fs, NFFT, *SMPTE)["imd_db"]
    elif tag == "overload":
        t1 = BURST_AT_S + BURST_S + lat
        y, fs = _win(stream, lat, t0=BURST_AT_S + BURST_S + AFTER_S)
        F["_dr_after_burst"] = an.dynamic_range(y, fs, F1K, NFFT)["dr_db"]
        F["overload_recovered"] = not _stable(stream, t1 + 0.1, t1 + AFTER_S + WIN_S)["saturated"]
        extra["burst_saturated"] = _stable(stream, t1 - BURST_S, t1)["saturated"]
    elif tag == "known":
        m, _, _ = _tone_fig(stream, lat)
        F["known_thd_error_db"] = m["thd_db"] - KNOWN_H3_DB
        want = float(an.db(KNOWN_LSB**2 / 6 * (20000.0 - 20.0) / (in_rate / 2)) + an.SINE_REF_DB)
        F["known_noise_error_db"] = m["noise_dbfs"] - want
        extra["known"] = {"thd_db": m["thd_db"], "noise_dbfs": m["noise_dbfs"], "noise_expected_dbfs": want}
    elif tag.startswith("tone_"):
        m, _, _ = _tone_fig(stream, lat, FREQS_FULL[tag[5:]])
        F[f"thdn_{tag[5:]}_db"] = m["thdn_db"]
    elif tag.startswith("level_m"):
        y, fs = _win(stream, lat)
        F[f"_level_m{tag[7:]}"] = an.tone_level_db(y, fs, F1K, NFFT)
    elif tag == "hold":
        fs = analysis_rate(stream.rate)
        s = _stable(stream, 0.5, HOLD_S - 0.1)
        F["hold_stable"] = not s["saturated"]
        a = an.tone_metrics(pcm(stream, 0, LEAD_S + lat, NFFT / fs, fs), fs, F1K, NFFT)["thdn_db"]
        b = an.tone_metrics(pcm(stream, 0, HOLD_S - TAIL_S - NFFT / fs + lat, NFFT / fs, fs), fs, F1K, NFFT)["thdn_db"]
        F["hold_thdn_drift_db"] = b - a
        extra["hold"] = {"seconds": HOLD_S, "thdn_start_db": a, "thdn_end_db": b, "longest_run": s["longest_run"]}
    elif tag == "multitone":
        if family(stream.rate) != 44100:
            extra["multitone"] = "not measured: the multitone period is a whole number of samples only on the 44.1 kHz grid"
            return
        n = 2**17
        _, _, bins = sg.multitone_standard(REF_DBFS, fs=in_rate)
        y = pcm(stream, 0, 1.0 + n / 44100 + lat, 3 * n / 44100, 44100, pad=0.2, passband=21500.0)
        F["multitone_dfr_db"] = an.multitone_metrics(y, 44100, n, bins, nseg=3)["averaged"]["distortion_free_range_db"]


def derive(F):
    """The figures that need two signals; the helper values (keys starting with ``_``) are removed."""
    lv0 = REF_DBFS + F["gain_db"] if "gain_db" in F else None
    errs = []
    for k in [k for k in F if k.startswith("_level_m")]:
        step = int(k[8:])
        if lv0 is not None:
            e = F[k] - (lv0 - step)
            if step in (60, 100):
                F[f"level_m{step}_error_db"] = e
            errs.append(e)
    if len(errs) >= len(LADDER_DB):
        F["level_ladder_error_db"] = max(errs, key=abs)
    if "_dr_after_burst" in F and "dr_20k_db" in F:
        F["overload_dr_loss_db"] = F["dr_20k_db"] - F["_dr_after_burst"]
    for k in [k for k in F if k.startswith("_")]:
        del F[k]
    return F


# ----------------------------------------------------------------------------------- verdict

def _psum(a, b):
    return float(10 * np.log10(10 ** (a / 10) + 10 ** (b / 10)))


def effective_limit(kind, limit, rule, src):
    """The limit a figure is held to when the DSD source itself reads ``src`` for it."""
    if rule != "sum" or src is None or limit is None:
        return limit
    if kind == "max":
        return _psum(limit, src) + SOURCE_ALLOWANCE_DB
    if kind == "min":
        return -_psum(-limit, -src) - SOURCE_ALLOWANCE_DB
    return limit


def judge(F, form, source_figures=None, floor=None, limits=LIMITS):
    """One row per limit of ``form``: the value, the limit it is held to and whether it passes."""
    rows = []
    src = source_figures or {}
    for key, label, kind, limit, unit, lform, rule in limits:
        if lform == "full" and form != "full":
            continue
        v = F.get(key)
        s = src.get(key)
        if rule == "rel" and isinstance(v, (int, float)) and isinstance(s, (int, float)) and key.startswith("level_"):
            v = v - s
        lim = effective_limit(kind, limit, rule, s if isinstance(s, (int, float)) else None)
        row = {"key": key, "label": label, "value": v, "limit": lim, "kind": kind, "unit": unit}
        if key not in F:
            row["pass"], row["note"] = False, "not measured"
        elif kind == "true":
            row["pass"] = v is True
        elif v is None:  # no spectral line was found
            row["pass"], row["note"] = True, "none found"
        elif not np.isfinite(v):
            row["pass"] = kind == "max" and v < 0  # minus infinity: nothing there at all
        else:
            row["pass"] = bool({"max": v <= lim, "min": v >= lim, "abs": abs(v) <= lim}[kind])
        fl = (floor or {}).get(key)
        if isinstance(fl, (int, float)) and isinstance(v, (int, float)) and kind in ("max", "min") and unit in ("dB", "dBFS"):
            row["meter_floor"] = fl
            row["at_meter_floor"] = bool(v <= fl + FLOOR_MARGIN_DB if kind == "max" else v >= fl - FLOOR_MARGIN_DB)
        rows.append(row)
    return rows


# ----------------------------------------------------------------------------------- devices

class Command:
    """A modulator run as a command: ``{input}`` a WAV (or a DSD64 DSF), ``{output}`` the DSD file, ``{rate}`` the DSD rate in Hz."""

    def __init__(self, template, output_ext="dsf", timeout=3600):
        from .adapters import substitute
        self._sub, self.template, self.ext, self.timeout = substitute, template, output_ext, timeout
        if "{input}" not in template or "{output}" not in template:
            raise UserError("the command needs {input} and {output} (and {rate} where the tool takes the DSD rate)")

    def run(self, inp, out, rate):
        from . import cmdline
        from .adapters import run_checked
        from .dsdstream import DsdFile
        cmd = [self._sub(w.replace("{rate}", str(rate)), input=str(inp), output=str(out)) for w in cmdline.split(self.template)]
        try:
            run_checked(cmd, timeout=self.timeout)
        except FileNotFoundError as e:
            raise UserError(f"the command could not be started: {e}") from None
        if not Path(out).is_file():
            raise DeviceError("the command wrote no output file")
        f = DsdFile(out)
        if f.rate != rate:
            raise DeviceError(f"the output is {f.rate} Hz, {rate} Hz was asked for")
        return f


class ReferenceModulator:
    """The built-in reference modulator: its figures are the floor of this meter."""

    template = "built-in reference modulator"

    def encode(self, x, in_rate, rate):
        from . import encode as enc
        if rate % in_rate:
            raise UserError(f"the reference modulator needs a DSD rate that is a whole multiple of the input rate: "
                            f"use --in-rate {96000 if family(rate) == 48000 else 88200} for {rate_label(rate)}")
        lim = PEAK_PCT / 100 * 1.0005  # as a real encoder does, it clips above its peak level
        bits, info = enc.encode(np.clip(x, -lim, lim), in_rate, rate)
        return ArrayStream([bits, bits], rate), info["ntf"]


def _input_path(stim, tag, source):
    """The input file of a signal. The DSD64 burst has a name of its own: a kept ``--stimuli`` folder of 0.1.4 or older
    holds an ``overload.dsf`` that stays saturated after the burst, and it must not be used again."""
    return stim / (f"{tag}.wav" if source == "pcm" else "overload_restart.dsf" if tag == "overload" else f"{tag}.dsf")


def _dsd64_bits(tag, x, in_rate):
    """A signal as DSD64 from the reference modulator.

    That modulator has no overload protection: the burst would leave its loop saturated to the end of the file, and the
    rows after the burst would read the source and not the device. So the parts before, in and after the burst are
    encoded apart, each from a loop at rest: the file still saturates in the burst and is clean after it.
    """
    from . import encode as enc
    n1 = int(BURST_AT_S * in_rate)
    parts = np.split(x, [n1, n1 + int(BURST_S * in_rate)]) if tag == "overload" else [x]
    return np.concatenate([enc.encode(p, in_rate, DSD64)[0] for p in parts])


def _write_input(path, tag, x, in_rate, source):
    """The file a device is fed: a stereo 32-bit WAV, or a stereo DSD64 DSF made by the reference modulator."""
    from .dsf import write_dsf
    from .wavio import write_wav
    if path.is_file():
        return
    tmp = path.with_name(path.name + ".part")
    if source == "pcm":
        write_wav(tmp, np.array([x, x]), in_rate, "pcm32")
    else:
        bits = _dsd64_bits(tag, x, in_rate)
        write_dsf(tmp, np.array([bits, bits]), DSD64)
    tmp.replace(path)


def _sha(path):
    from .dsdstream import sha256_path
    return sha256_path(path)


def measure_rate(device, rate, sigs, form, source, in_rate, stim, work, log, keep=False):
    """Every signal through ``device`` at ``rate``. Returns the figures, the tables and the bookkeeping."""
    F, extra, hashes, errors, timing = {}, {}, {}, [], {"device": 0.0, "analysis": 0.0}
    out_bytes, lat, cur = 0, 0.0, None
    for tag, x in sigs.items():
        try:
            t0 = time.time()
            inp = _input_path(stim, tag, source)
            if isinstance(device, ReferenceModulator):
                stream, extra["reference_design"] = device.encode(x, in_rate, rate)
                hashes[tag] = {"output": bits_sha256(stream)}
            else:
                _write_input(inp, tag, x, in_rate, source)
                out = work / f"{tag}_{rate}.{device.ext}"
                stream = device.run(inp, out, rate)
                out_bytes += out.stat().st_size
                hashes[tag] = {"input": _sha(inp), "output": bits_sha256(stream)}
                if tag == "tone_0":  # the same input again: the bits must be the same
                    again = device.run(inp, work / f"{tag}_{rate}_again.{device.ext}", rate)
                    F["deterministic"] = bits_sha256(again) == hashes[tag]["output"]
                    del again
                    (work / f"{tag}_{rate}_again.{device.ext}").unlink(missing_ok=True)
            t1 = time.time()
            _need(stream, len(x) / in_rate, tag)
            if tag == "impulse":
                cur = _impulse_curves(stream, in_rate)
                lat = cur["delay_s"]
                if abs(lat) > MAX_DELAY_S:
                    raise DeviceError(f"the device delay is {lat:+.3f} s: more than the {MAX_DELAY_S} s these short signals allow")
                F["delay_s"], F["polarity_normal"] = lat, cur["positive"]
            else:
                analyse(tag, stream, lat, in_rate, F, extra)
            if tag == "tone_0" and stream.channels > 1:
                extra["channels_bit_identical"] = bool(np.array_equal(stream.bits(0, 0, 2**20), stream.bits(1, 0, 2**20)))
            del stream
            if not isinstance(device, ReferenceModulator) and not keep:
                out.unlink(missing_ok=True)
            timing["device"] += t1 - t0
            timing["analysis"] += time.time() - t1
            log(f"  {rate_label(rate)}: {tag} done ({t1 - t0:.1f} s device, {time.time() - t1:.1f} s analysis)")
        except (DeviceError, RuntimeError, TimeoutError, ValueError, OSError) as e:
            if isinstance(e, UserError):
                raise
            errors.append(f"{tag}: {e}")
            log(f"  {rate_label(rate)}: {tag} FAILED: {e}")
    if isinstance(device, ReferenceModulator):
        F["deterministic"] = True  # the encoder has no state between calls; its bits are compared across machines by hash
        extra["deterministic_note"] = "built-in: not run twice"
    return {"figures": F, "extra": extra, "hashes": hashes, "errors": errors, "curves": cur,
            "timing_s": {k: round(v, 1) for k, v in timing.items()}, "output_mib": round(out_bytes / 2**20, 1)}


def source_figures(sigs, in_rate, stim, form):
    """What the DSD64 source files themselves read, through the same analysis (a DSD source only)."""
    from .dsdstream import DsdFile
    F, extra, cur = {}, {}, None
    for tag in sigs:
        stream = DsdFile(_input_path(stim, tag, "dsd64"))
        if tag == "impulse":
            cur = _impulse_curves(stream, in_rate)
        else:
            analyse(tag, stream, cur["delay_s"] if cur else 0.0, in_rate, F, extra)
    return derive(F), cur


def run(command=None, rates=(22579200, 45158400), form="gate", source="pcm", in_rate=88200, out=None, stimuli=None,
        output_ext="dsf", timeout=3600, keep=False, floor=None, log=print):
    """Measure and judge. Returns the result (a dict that is also written as ``modcheck.json``)."""
    if form not in ("gate", "full"):
        raise UserError("--form is gate or full")
    if source not in ("pcm", "dsd64"):
        raise UserError("--source is pcm or dsd64")
    self_check = command is None
    device = ReferenceModulator() if self_check else Command(command, output_ext, timeout)
    if self_check and source != "pcm":
        raise UserError("--reference is the PCM-to-DSD reference modulator: it takes --source pcm")
    rates = sorted({int(r) for r in rates})
    t_start = time.time()
    sigs = signal_set(form, in_rate, self_check)
    secs = sum(len(x) for x in sigs.values()) / in_rate
    log(f"dsd-measure {__version__} modcheck: {device.template}; form {form}, source {source} at {in_rate} Hz, "
        f"{len(sigs)} signals ({secs:.0f} s) per rate; rates: {', '.join(rate_label(r) for r in rates)}")
    outdir = Path(out) if out else None
    if outdir:
        outdir.mkdir(parents=True, exist_ok=True)
    res = {"tool": "dsd-measure modcheck", "version": __version__, "reference_chain": REFERENCE_CHAIN_VERSION,
           "device": device.template, "self_check": self_check, "form": form, "source": source, "in_rate": in_rate,
           "signals": {k: round(len(v) / in_rate, 3) for k, v in sigs.items()}, "rates": []}
    if self_check:
        res["rows_not_measured"] = list(REFERENCE_SKIPS)
    with tempfile.TemporaryDirectory(prefix="dsd-measure-modcheck-") as tmp:
        stim = Path(stimuli) if stimuli else Path(tmp) / "stimuli"
        stim.mkdir(parents=True, exist_ok=True)
        work = (outdir / "work") if keep and outdir else Path(tmp) / "work"
        work.mkdir(parents=True, exist_ok=True)
        srcF, src_cur = {}, None
        if source == "dsd64":
            for tag, x in sigs.items():
                _write_input(_input_path(stim, tag, source), tag, x, in_rate, source)
            srcF, src_cur = source_figures(sigs, in_rate, stim, form)
            res["source_figures"] = srcF
        limits = tuple(x for x in LIMITS if x[0] not in REFERENCE_SKIPS) + SELF_LIMITS if self_check else LIMITS
        for rate in rates:
            m = measure_rate(device, rate, sigs, form, source, in_rate, stim, work, log, keep)
            F = m["figures"]
            if m["curves"] is not None:
                F.update(_response(m["curves"], src_cur))
            derive(F)
            judged = rate // family(rate) >= 64 * JUDGED_FROM
            rows = judge(F, form, srcF, (floor or {}).get(str(rate)), limits)
            ok = all(r["pass"] for r in rows) and not m["errors"]
            res["rates"].append({"rate": rate, "name": rate_label(rate), "judged": judged, "pass": ok if judged else None,
                                 "limits_met": ok, "figures": F, "verdict": rows, "tables": m["extra"], "hashes": m["hashes"],
                                 "errors": m["errors"], "timing_s": m["timing_s"], "output_mib": m["output_mib"],
                                 "mib_per_minute_stereo": round(mib_per_minute(rate), 1)})
    judged = [r for r in res["rates"] if r["judged"]]
    res["pass"] = bool(judged) and all(r["pass"] for r in judged)
    res["seconds"] = round(time.time() - t_start, 1)
    if resource is not None:
        rss = resource.getrusage(resource.RUSAGE_SELF).ru_maxrss  # kilobytes on Linux, bytes on macOS
        res["peak_rss_mib"] = round(rss / (2**20 if platform.system() == "Darwin" else 1024), 0)
    else:
        res["peak_rss_mib"] = None
    res["platform"] = {"machine": platform.machine(), "system": platform.system(), "python": platform.python_version(),
                       "numpy": np.__version__}
    txt = table(res)
    log("")
    log(txt)
    if outdir:
        (outdir / "modcheck.json").write_text(json.dumps(_clean(res), indent=1, allow_nan=False) + "\n", encoding="utf-8")
        (outdir / "modcheck.md").write_text(txt + "\n", encoding="utf-8")
    return _clean(res)


def _clean(o):
    """The result as plain JSON values: NumPy scalars become numbers, a value that is not finite becomes null."""
    if isinstance(o, dict):
        return {str(k): _clean(v) for k, v in o.items()}
    if isinstance(o, (list, tuple)):
        return [_clean(v) for v in o]
    if isinstance(o, (bool, np.bool_)):
        return bool(o)
    if isinstance(o, (np.integer, int)):
        return int(o)
    if isinstance(o, (np.floating, float)):
        return float(o) if np.isfinite(o) else None
    return o


def _cell(v, unit=""):
    if v is None:
        return "none"
    if isinstance(v, (bool, np.bool_)):
        return "yes" if v else "NO"
    if not np.isfinite(v) or v < -250:
        return "below -250" if v < 0 else "inf"
    return f"{v:.3f}" if unit in ("deg",) or abs(v) < 1 else f"{v:.1f}"


def table(res):
    """The result as one Markdown table: a row per limit, a column per rate, the limit beside them."""
    rates = res["rates"]
    head = ["Figure", "Limit"] + [r["name"] + ("" if r["judged"] else " (reference row)") for r in rates]
    lines = ["| " + " | ".join(head) + " |", "|---|---:|" + "---:|" * len(rates)]
    for i, row in enumerate(rates[0]["verdict"] if rates else []):
        kind, unit = row["kind"], row["unit"]
        base = next((lim for k, _, _, lim, *_ in LIMITS + SELF_LIMITS if k == row["key"]), None)
        lim = "must hold" if kind == "true" else f"{'at most' if kind == 'max' else 'at least' if kind == 'min' else 'within +-'} {base:g} {unit}"
        cells = []
        for r in rates:
            v = r["verdict"][i]
            c = "not measured" if v.get("note") == "not measured" else _cell(v["value"], unit)
            if r["judged"] and not v["pass"]:
                c += " FAIL"
            if v.get("at_meter_floor"):
                c += " (meter floor)"
            cells.append(c)
        lines.append(f"| {row['label']} | {lim} | " + " | ".join(cells) + " |")
    lines.append("")
    for r in rates:
        t = r["timing_s"]
        lines.append(f"{r['name']}: {'PASS' if r['pass'] else 'not judged (reference row)' if not r['judged'] else 'FAIL'}"
                     + (f"; errors: {'; '.join(r['errors'])}" if r["errors"] else "")
                     + f". Device {t['device']:g} s, analysis {t['analysis']:g} s, device output {r['output_mib']:g} MiB "
                       f"(plain stereo DSD at this rate is {r['mib_per_minute_stereo']:g} MiB per minute).")
    if res.get("source") == "dsd64":
        lines.append("DSD64 source: each noise and distortion limit is the stated limit plus what the source file itself reads, "
                     f"added as powers, plus {SOURCE_ALLOWANCE_DB} dB.")
    if res.get("rows_not_measured"):
        lines.append("Not measured on the reference modulator, which has no overload protection: the two rows after a full-scale burst.")
    if "seconds" in res:
        mem = f", peak memory {res['peak_rss_mib']:g} MiB" if res.get("peak_rss_mib") is not None else ""
        lines.append(f"Whole run: {res['seconds']:g} s{mem}.")
    lines.append(("PASS" if res.get("pass") else "FAIL") + f": form {res['form']}, "
                 + (", ".join(f"{r['name']} {'pass' if r['pass'] else 'fail'}" for r in rates if r["judged"]) or "no judged rate (DSD512 or above) was measured"))
    return "\n".join(lines)


def floor_from(path):
    """``{rate: figures}`` of a self-check result file, to mark a device's figures that sit at the meter's floor."""
    d = json.loads(Path(path).read_text(encoding="utf-8"))
    if not d.get("self_check"):
        raise UserError(f"{path} is not a self-check result (made with --reference)")
    return {str(r["rate"]): r["figures"] for r in d["rates"]}


def compare_hashes(a_path, b_path, log=print):
    """Do two results (two machines, two runs) hold the same output bits for the same inputs? True, False or None.

    None: nothing could be compared, because the inputs differ or no signal is in both.
    """
    a, b = (json.loads(Path(p).read_text(encoding="utf-8")) for p in (a_path, b_path))
    ra, rb = ({r["rate"]: r for r in d["rates"]} for d in (a, b))
    same = diff = skipped = 0
    for rate in sorted(set(ra) & set(rb)):
        for tag in sorted(set(ra[rate]["hashes"]) & set(rb[rate]["hashes"])):
            ha, hb = ra[rate]["hashes"][tag], rb[rate]["hashes"][tag]
            if ha.get("input") != hb.get("input"):
                skipped += 1
                log(f"{rate_label(rate)} {tag}: the inputs differ, not compared (use the same --stimuli folder on both machines)")
            elif ha["output"] == hb["output"]:
                same += 1
            else:
                diff += 1
                log(f"{rate_label(rate)} {tag}: DIFFERENT bits for the same input")
    pa, pb = (d.get("platform", {}).get("machine", "?") for d in (a, b))
    log(f"{pa} against {pb}: {same} outputs identical, {diff} different, {skipped} not compared")
    return None if same + diff == 0 else diff == 0
