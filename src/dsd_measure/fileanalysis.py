"""Analysis of a DSD file itself (properties of the file, not of a converter).

``analyse_file(path)`` reads a DSF or DFF in chunks and returns a result dict with level, dynamic
range (the DR method of the Pleasurize Music Foundation, see ``dr_pmf``) and the spectrum of the DSD
bitstream with ultrasonic band levels. Definitions are in docs/design/webui.md.
"""

import hashlib
import math

import numpy as np
from scipy import fft, signal

from . import REFERENCE_CHAIN_VERSION, __version__
from . import decode as _decode
from .dsdstream import DsdFile
from .levels import REF_DBFS
from .webui import dsdinfo

PCM_RATE = 44100
DR_BLOCK_S = 3.0
DR_TOP = 0.2
#: decode in chunks of this many seconds, with a margin of MARGIN_OUT output samples each side
CHUNK_S = 20.0
#: no chunk, per channel, is longer than this many bits (2^26 = 6 s of DSD256), whatever the rate
MAX_CHUNK = 2**26
MAX_WINDOW = 2**25
MARGIN_OUT = 4096
PSD_NPERSEG = 2**16
PSD_WINDOW_S = 5.0
PSD_MAX_S = 30.0
#: power of a 0 dB SACD sine (amplitude 0.5) in the +-1 bitstream: the reference for band levels
REF_POWER = 0.5**2 / 2
BANDS = [("20 Hz to 20 kHz", 20, 20000), ("20 to 50 kHz", 20000, 50000), ("50 to 100 kHz", 50000, 100000),
         ("above 100 kHz", 100000, None)]


def half_up(v):
    """Round half up (10.5 becomes 11), not to the even number."""
    return int(math.floor(v + 0.5))


def db(x, floor=1e-300):
    return 20 * math.log10(max(float(x), floor))


# ------------------------------------------------------------------------------ dynamic range
def dr_pmf(x, fs, block_s=DR_BLOCK_S, top=DR_TOP):
    """DR by the Pleasurize Music Foundation method, as described in docs/design/webui.md.

    ``x`` is PCM (channels x samples, full scale 1.0). Per channel: blocks of ``block_s`` seconds
    (a shorter last block is dropped); block RMS = sqrt(2 mean(x^2)) and block peak; the RMS of
    the loudest ``top`` share of blocks (root of the mean of the squares, at least one block); the
    second-highest block peak; DR = 20 log10(second peak / loudest RMS). The file value is the mean over
    channels, and ``dr`` that value rounded to an integer.
    """
    x = np.atleast_2d(np.asarray(x, dtype=np.float64))
    n = int(round(block_s * fs))
    nblocks = x.shape[1] // n
    blocks = [block_stats(c[: nblocks * n].reshape(nblocks, n)) for c in x] if nblocks else []
    return dr_from_blocks(blocks, block_s, top)


def block_stats(b):
    """``(rms, peak)`` of each row (a block) of ``b``; rms is sqrt(2 mean(x^2)), the +3.01 dB convention."""
    return np.sqrt(2 * np.mean(b * b, axis=1)), np.max(np.abs(b), axis=1)


def dr_from_blocks(blocks, block_s=DR_BLOCK_S, top=DR_TOP):
    """DR from the per-channel block statistics ``[(rms, peak), ...]`` (see ``dr_pmf``)."""
    nblocks = len(blocks[0][0]) if blocks else 0
    if nblocks < 1:
        raise ValueError(f"the file is shorter than one {block_s:g} s block")
    per = []
    for rms, peak in blocks:
        k = max(1, math.ceil(top * nblocks))
        top_rms = math.sqrt(float(np.mean(np.sort(rms)[::-1][:k] ** 2)))
        p2 = float(np.sort(peak)[::-1][1 if nblocks > 1 else 0])
        per.append({"dr_db": db(p2) - db(top_rms), "rms_top_dbfs": db(top_rms), "peak2_dbfs": db(p2)})
    mean = float(np.mean([p["dr_db"] for p in per]))
    return {"method": "Pleasurize Music Foundation DR, dsd-measure implementation", "blocks": nblocks,
            "block_s": block_s, "top_share": top, "channels": per, "dr_db": round(mean, 2), "dr": half_up(mean)}


class StreamStats:
    """Level and dynamic-range statistics of PCM that arrives in pieces (memory does not grow with the file).

    ``update(chunk)`` takes channels x samples; ``dr()`` and the level methods give what ``dr_pmf``,
    ``level_stats`` and ``level_overall`` give for the whole signal.
    """

    def __init__(self, channels, fs, block_s=DR_BLOCK_S, top=DR_TOP):
        self.n, self.block_s, self.top = int(round(block_s * fs)), block_s, top
        self.channels = channels
        self.pending = np.zeros((channels, 0))
        self.rms = [[] for _ in range(channels)]
        self.peak = [[] for _ in range(channels)]
        self.maxabs = np.zeros(channels)
        self.sumsq = np.zeros(channels)
        self.count = 0

    def update(self, chunk):
        chunk = np.asarray(chunk, dtype=np.float64)
        if chunk.shape[1] == 0:
            return
        self.maxabs = np.maximum(self.maxabs, np.max(np.abs(chunk), axis=1))
        self.sumsq += np.sum(chunk * chunk, axis=1)
        self.count += chunk.shape[1]
        data = np.concatenate([self.pending, chunk], axis=1)
        full = data.shape[1] // self.n
        for i in range(self.channels):
            if full:
                r, p = block_stats(data[i, : full * self.n].reshape(full, self.n))
                self.rms[i].extend(r.tolist())
                self.peak[i].extend(p.tolist())
        self.pending = data[:, full * self.n:].copy()

    def dr(self):
        return dr_from_blocks([(np.array(r), np.array(p)) for r, p in zip(self.rms, self.peak, strict=True)], self.block_s, self.top)

    def levels(self):
        out = []
        for i in range(self.channels):
            peak, rms = db(self.maxabs[i]), db(math.sqrt(self.sumsq[i] / self.count))
            out.append({"peak_dbfs": round(peak, 2), "rms_dbfs": round(rms, 2), "peak_db_sacd": round(peak - REF_DBFS, 2),
                        "rms_db_sacd": round(rms - REF_DBFS, 2), "crest_db": round(peak - rms, 2)})
        return out

    def overall(self):
        peak = db(float(np.max(self.maxabs)))
        rms = db(math.sqrt(float(np.sum(self.sumsq)) / (self.count * self.channels)))
        return {"peak_dbfs": round(peak, 2), "rms_dbfs": round(rms, 2), "peak_db_sacd": round(peak - REF_DBFS, 2),
                "rms_db_sacd": round(rms - REF_DBFS, 2)}


def album_dr(track_drs):
    """Album DR: the mean of the rounded track values, rounded."""
    return half_up(float(np.mean([int(t) for t in track_drs])))


# ------------------------------------------------------------------------------ decoding
def read_bits(f, start, count):
    """Bits ``start:start+count`` of every channel of an engine ``DsdFile`` as int8 +1 / -1 (channels x count)."""
    return np.array([f.bits(c, start, start + count) for c in range(f.channels)])


def iter_decoded(f, out_rate=PCM_RATE, chunk_s=CHUNK_S):
    """Yield ``(pcm_chunk, fraction_done)``: the file decoded to PCM piece by piece, never all at once.

    Each chunk is decoded with a margin of real samples on both sides that is thrown away, so the
    pieces joined equal decoding the whole file at once (a test checks this).
    """
    D = f.rate // out_rate
    if D * out_rate != f.rate:
        raise ValueError("out_rate must divide the DSD rate")
    chunk = max(D, min(int(chunk_s * f.rate), MAX_CHUNK) // D * D)
    margin = MARGIN_OUT * D
    for start in range(0, f.samples, chunk):
        count = min(chunk, f.samples - start)
        lm, rm = min(start, margin), min(f.samples - start - count, margin)
        bits = read_bits(f, start - lm, lm + count + rm)
        want = -(-count // D)
        out = np.array([_decode.decode(bits[c], f.rate, out_rate)[lm // D: lm // D + want] for c in range(f.channels)])
        yield out, min(1.0, (start + count) / f.samples)


def decode_chunked(f, out_rate=PCM_RATE, chunk_s=CHUNK_S, progress=None):
    """The whole file decoded to PCM (channels x samples). Holds all of it: for tests and short files only."""
    parts = []
    for chunk, frac in iter_decoded(f, out_rate, chunk_s):
        parts.append(chunk)
        if progress:
            progress(frac)
    return np.concatenate(parts, axis=1)


# ------------------------------------------------------------------------------ spectrum
def spectrum(f, max_s=PSD_MAX_S, window_s=PSD_WINDOW_S):
    """Mean power spectral density of the bitstream, per channel, from evenly spaced windows.

    Returns ``(freqs, psd)``; psd is power per Hz (bits are +-1), channels x bins.
    """
    nwin = max(1, int(max_s / window_s))
    wlen = min(f.samples, int(window_s * f.rate), MAX_WINDOW)
    wlen = max(wlen, min(f.samples, PSD_NPERSEG))
    starts = np.linspace(0, max(0, f.samples - wlen), nwin).astype(np.int64)
    starts = np.unique(starts // 8 * 8)
    acc, win = None, signal.get_window("hann", PSD_NPERSEG).astype(np.float32)
    scale = 1.0 / (f.rate * float(np.sum(win.astype(np.float64) ** 2)))
    for s in starts:
        bits = read_bits(f, int(s), wlen).astype(np.float32)
        k = bits.shape[1] // PSD_NPERSEG
        if k < 1:  # shorter than one segment: pad with zeros (a file this short has little to show)
            bits = np.pad(bits, ((0, 0), (0, PSD_NPERSEG - bits.shape[1])))
            k = 1
        seg = bits[:, : k * PSD_NPERSEG].reshape(f.channels, k, PSD_NPERSEG) * win
        p = np.zeros((f.channels, PSD_NPERSEG // 2 + 1))
        for i in range(0, k, 64):  # batches keep the memory small
            p += (np.abs(fft.rfft(seg[:, i:i + 64], axis=-1, workers=-1)) ** 2).sum(axis=1)
        p = p / k * scale
        p[:, 1:-1] *= 2  # one-sided
        acc = p if acc is None else acc + p
    return np.fft.rfftfreq(PSD_NPERSEG, 1.0 / f.rate), acc / len(starts)


def band_levels(freqs, psd):
    """Band power in dB relative to a 0 dB SACD sine, per channel, for ``BANDS``."""
    df = freqs[1] - freqs[0]
    out = []
    for name, lo, hi in BANDS:
        m = (freqs >= lo) & (freqs < (hi or np.inf))
        p = psd[:, m].sum(axis=1) * df
        out.append({"band": name, "lo_hz": lo, "hi_hz": hi,
                    "db": [round(10 * math.log10(max(float(v), 1e-300) / REF_POWER), 2) for v in p]})
    return out


def thin_spectrum(freqs, psd, per_octave=24, fmin=20.0):
    """Log-spaced points for the plot: dB per Hz relative to a 0 dB SACD sine's power."""
    edges = fmin * 2 ** (np.arange(0, math.log2(freqs[-1] / fmin) * per_octave) / per_octave)
    idx = np.unique(np.searchsorted(freqs, edges))
    idx = idx[(idx > 0) & (idx < len(freqs))]
    return {"f": freqs[idx].round(1).tolist(),
            "db": [(10 * np.log10(np.maximum(p[idx], 1e-300) / REF_POWER)).round(2).tolist() for p in psd]}


# ------------------------------------------------------------------------------ whole file
def sha256_file(path):
    h = hashlib.sha256()
    with open(path, "rb") as fh:
        for chunk in iter(lambda: fh.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def level_stats(pcm):
    """Peak and RMS per channel, in dBFS and dB SACD (0 dB SACD = -6.02 dBFS)."""
    ch = []
    for c in pcm:
        peak, rms = db(np.max(np.abs(c))), db(math.sqrt(float(np.mean(c * c))))
        ch.append({"peak_dbfs": round(peak, 2), "rms_dbfs": round(rms, 2), "peak_db_sacd": round(peak - REF_DBFS, 2),
                   "rms_db_sacd": round(rms - REF_DBFS, 2), "crest_db": round(peak - rms, 2)})
    return ch


def level_overall(pcm):
    peak, rms = db(np.max(np.abs(pcm))), db(math.sqrt(float(np.mean(pcm * pcm))))
    return {"peak_dbfs": round(peak, 2), "rms_dbfs": round(rms, 2), "peak_db_sacd": round(peak - REF_DBFS, 2),
            "rms_db_sacd": round(rms - REF_DBFS, 2)}


def _mean_db(vals):
    return 10 * math.log10(float(np.mean([10 ** (v / 10) for v in vals])))


def summary_rows(res):
    """Rows ``{section, label, value}`` for a result, worded as properties of the file."""
    f, lv, rows = res["file"], res["level_overall"], []
    add = lambda sec, label, value: rows.append({"section": sec, "label": label, "value": value})  # noqa: E731
    rate = f["rate"] // 44100
    add("The file", "Format", f"{f['format']}, DSD{rate}, {f['channels']} channel(s)")
    add("The file", "Length", f"{f['seconds']:.1f} s")
    add("Level, decoded to 44.1 kHz PCM", "Peak", f"{lv['peak_dbfs']:.2f} dBFS ({lv['peak_db_sacd']:+.2f} dB SACD)")
    add("Level, decoded to 44.1 kHz PCM", "RMS", f"{lv['rms_dbfs']:.2f} dBFS ({lv['rms_db_sacd']:+.2f} dB SACD)")
    if res.get("dr"):
        d = res["dr"]
        add("Dynamic range (Pleasurize Music Foundation method)", "DR", f"{d['dr']} ({d['dr_db']:.2f} dB)")
        for i, c in enumerate(d["channels"]):
            add("Dynamic range (Pleasurize Music Foundation method)", f"DR, channel {i + 1}", f"{c['dr_db']:.2f} dB")
    else:
        add("Dynamic range (Pleasurize Music Foundation method)", "DR", "not measured: " + res["not_run"].get("dr", ""))
    for b in res.get("bands", []):
        add("Spectrum of the DSD bitstream (dB re a 0 dB SACD sine's power)", b["band"], f"{_mean_db(b['db']):.1f} dB")
    return rows


def plot_spectra(results):
    """Overlay of the bitstream spectra (channel mean) of one or more analysed files, as SVG."""
    from .report import PALETTE, _logx, _svg, plt
    fig, ax = plt.subplots()
    for i, r in enumerate(results):
        sp = r["spectrum"]
        lin = np.mean([10 ** (np.array(d) / 10) for d in sp["db"]], axis=0)
        ax.plot(sp["f"], 10 * np.log10(lin), color=PALETTE[i % len(PALETTE)],
                label=(r.get("name") or f"file {i + 1}").replace("$", r"\$"))
    _logx(ax, 20, None)
    ax.set_ylabel("dB per Hz re a 0 dB SACD sine's power")
    ax.set_title("Spectrum of the DSD bitstream")
    ax.axvline(20000, color="#999", lw=0.8, ls=":")
    ax.legend()
    return _svg(fig)


def analyse_file(path, progress=None, with_spectrum=True, name=None):
    """Analyse one DSF or DFF. ``progress(fraction, text)`` is called as the work advances.

    The decoded signal is never held whole: level and DR statistics are gathered chunk by chunk.
    """
    say = progress or (lambda frac, text: None)
    info = dsdinfo.inspect(path)  # a header that is unusable, or a file shorter than its header says, stops here
    f = DsdFile(path)
    # The engine reader parses the whole file (a later chunk wins); only the checked header may be used.
    if (f.rate, f.channels, f._data0) != (info["rate"], info["channels"], info["data_offset"]) or f.samples > info["samples"]:
        raise dsdinfo.NotDsd("unsupported or corrupt DSD header")
    say(0.0, "Reading")
    st = StreamStats(f.channels, PCM_RATE)
    for chunk, frac in iter_decoded(f):
        st.update(chunk)
        say(0.05 + 0.7 * frac, "Decoding to 44.1 kHz PCM")
    say(0.78, "Dynamic range")
    res = {"kind": "file", "name": name, "sha256": sha256_file(path),
           "file": {"format": info["format"], "rate": f.rate, "channels": f.channels, "seconds": round(f.samples / f.rate, 2)},
           "levels": st.levels(), "level_overall": st.overall(), "pcm_rate": PCM_RATE,
           "not_run": {}, "versions": {"dsd_measure": __version__, "reference_chain": REFERENCE_CHAIN_VERSION}}
    try:
        res["dr"] = st.dr()
    except ValueError as e:
        res["dr"], res["not_run"]["dr"] = None, str(e)
    if with_spectrum:
        say(0.85, "Spectrum")
        fr, p = spectrum(f)
        res["bands"] = band_levels(fr, p)
        res["spectrum"] = thin_spectrum(fr, p)
    say(1.0, "Finished")
    return res
