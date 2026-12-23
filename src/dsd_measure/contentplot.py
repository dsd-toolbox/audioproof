"""Plots of the content analysis (``dsd-measure dr ... --plot DIR``): loudness over time, and the spectra of two releases."""

from pathlib import Path

import numpy as np
from scipy import signal

from . import content
from .analyse import SINE_REF_DB
from .report import PALETTE, _svg, plt

SHORT_TERM_S = 3.0  # the short-term window of EBU R128
STEP_S = 1.0
SILENCE_LUFS = -70.0  # the absolute gate of BS.1770: below it there is no music to show
BANDS_HZ = 1000.0 * 2.0 ** (np.arange(-17, 14) / 3)  # third-octave centres, 19.7 Hz to 20.2 kHz
DF_HZ = 0.5  # finer than the lowest band is wide (4.6 Hz)


def short_term_loudness(data, fs):
    """``(seconds at the end of each window, LUFS)`` for 3 s windows, one every second; nothing for a shorter track."""
    v = content._lufs(content._mean_square_blocks(data, fs, SHORT_TERM_S, STEP_S))
    return SHORT_TERM_S + STEP_S * np.arange(len(v)), v


def band_power(data, fs):
    """Mean power per third-octave band, averaged over the channels; NaN for a band that reaches above half the rate."""
    n = min(data.shape[1], 1 << int(np.ceil(np.log2(fs / DF_HZ))))
    f, p = signal.welch(data, fs, window="hann", nperseg=n, detrend=False, scaling="density", axis=1)
    # the power below a frequency, so that a band edge between two bins takes its share of the bin
    total = np.concatenate([[0.0], np.cumsum(p.mean(axis=0))]) * (f[1] - f[0])
    edges = np.concatenate([[0.0], f + (f[1] - f[0]) / 2])
    lo, hi = BANDS_HZ * 2 ** (-1 / 6), BANDS_HZ * 2 ** (1 / 6)
    out = np.interp(hi, edges, total) - np.interp(lo, edges, total)
    return np.where(hi <= fs / 2, out, np.nan)


def _release(files):
    """The loudness curve of the tracks one after the other, their starts, and the summed band energy and length."""
    t0, curve, starts, energy, seconds = 0.0, [], [], np.zeros(len(BANDS_HZ)), 0.0
    for p in files:
        data, fs, _ = content.load(p)
        t, v = short_term_loudness(data, fs)
        curve.append((t0 + t, np.where(v > SILENCE_LUFS, v, np.nan)))
        starts.append(t0)
        length = data.shape[1] / fs
        energy = energy + band_power(data, fs) * length
        seconds += length
        t0 += length
    return {"curve": curve, "starts": starts, "power": energy / seconds, "seconds": seconds}


def _loudness_svg(name, rel):
    fig, ax = plt.subplots()
    for t, v in rel["curve"]:
        ax.plot(t / 60, v, color=PALETTE[0])
    for s in rel["starts"][1:]:
        ax.axvline(s / 60, color=PALETTE[6], lw=0.6, ls=":")
    ax.set_xlim(0, max(rel["seconds"] / 60, 0.05))
    ax.set_xlabel("Time (minutes; dotted lines: track starts)" if len(rel["starts"]) > 1 else "Time (minutes)")
    ax.set_ylabel("Short-term loudness (LUFS, 3 s)")
    ax.set_title(f"Loudness over time: {_plain(name)}")
    return _svg(fig)


def _spectrum_svg(name_a, name_b, a, b, pairs):
    fig, (top, low) = plt.subplots(2, 1, sharex=True, figsize=(7.5, 5.2), height_ratios=[2, 1])
    level = [10 * np.log10(np.maximum(r["power"], 1e-30)) + SINE_REF_DB for r in (a, b)]
    for v, name, c in zip(level, (name_a, name_b), PALETTE[:2], strict=True):
        top.semilogx(BANDS_HZ, v, color=c, label=_plain(name), marker=".", ms=4)
    low.axhline(0, color=PALETTE[6], lw=0.8)
    low.semilogx(BANDS_HZ, level[1] - level[0], color=PALETTE[3], marker=".", ms=4)
    top.set_ylabel("Level per third octave (dBFS)")
    top.set_title(f"Spectrum of the matched tracks ({pairs})")
    top.legend(fontsize=8)
    low.set_ylabel("Second minus first (dB)")
    low.set_xlabel("Frequency (Hz)")
    low.set_xlim(20, 20000)
    return _svg(fig)


def _plain(name):
    """A folder or file name as plot text: Matplotlib reads $ as the start of a formula."""
    return str(name).replace("$", r"\$")


def _write(out, name, svg):
    p = Path(out) / name
    p.write_text(svg, encoding="utf-8")
    return p


def plot_one(target, out):
    """The loudness plot of a file or of an album folder. Returns the files written."""
    target = Path(target)
    files = content.audio_files(target) if target.is_dir() else [target]
    Path(out).mkdir(parents=True, exist_ok=True)
    return [_write(out, "loudness.svg", _loudness_svg(target.resolve().name, _release(files)))]


def plot_pair(comparison, folder_a, folder_b, out):
    """The loudness plot of both releases, and their spectra over the tracks matched in ``compare_albums``."""
    folders = [Path(folder_a), Path(folder_b)]
    names = [f.resolve().name for f in folders]
    if names[0] == names[1]:
        names = [f"{n} ({w})" for n, w in zip(names, ("first", "second"), strict=True)]
    Path(out).mkdir(parents=True, exist_ok=True)
    done = []
    for f, name, key in zip(folders, names, ("a", "b"), strict=True):
        done.append(_write(out, f"loudness-{key}.svg", _loudness_svg(name, _release(content.audio_files(f)))))
    pairs = [p for p in comparison["pairs"] if p["b"]]
    if pairs:
        a, b = (_release([f / p[k] for p in pairs]) for f, k in zip(folders, ("a", "b"), strict=True))
        done.append(_write(out, "spectrum.svg", _spectrum_svg(*names, a, b, len(pairs))))
    return done
