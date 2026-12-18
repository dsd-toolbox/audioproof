#!/usr/bin/env python3
"""Oracle harness for the numeric port (issue 268, docs/design/rust-oracle.md).

The Python release in use is the oracle. ``record`` runs each stage on fixed inputs and stores
its inputs' hash and its outputs as vectors; ``compare`` checks a second vector set (made by the
port, which writes the same layout) against the oracle under the tolerance table below.

    python3 scripts/oracle.py record OUT_DIR [--stimuli DIR [--only NAME ...]]
    python3 scripts/oracle.py compare ORACLE_DIR CANDIDATE_DIR      # exit 0 all within tolerance
    python3 scripts/oracle.py table                                  # print the tolerance table

Layout of a vector set: ``manifest.json`` (versions, stage list, per-array class and hashes) and
one ``<stage>.npz`` per stage. Every array is named ``<stage>/<name>`` in the manifest.
"""

import argparse
import hashlib
import json
import platform
import sys
from pathlib import Path

import numpy as np

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "src"))

from dsd_measure import analyse as an  # noqa: E402
from dsd_measure import encode as enc  # noqa: E402
from dsd_measure import signals as sg  # noqa: E402
from dsd_measure.dsf import read_dsf, write_dsf  # noqa: E402
from dsd_measure.wavio import read_wav, write_wav  # noqa: E402

#: Tolerance classes. ``exact``: identical bytes. ``rel``: |a-b| <= rtol * max|oracle| over the
#: array (relative to the peak, so bins near zero do not fail on rounding). ``db``: |a-b| <= tol
#: dB on a reported level. Every printed digit of the final report must match: a metric that
#: reaches the report is compared as ``db`` at 1e-9 and the report writer is checked separately.
TOLERANCE = {
    "exact": {"kind": "exact", "applies": "modulator bits, overload count, file I/O samples and bits, window, FIR taps"},
    "rel_design": {"kind": "rel", "rtol": 1e-12, "applies": "NTF polynomial coefficients (root and bisection based design)"},
    "rel_spectrum": {"kind": "rel", "rtol": 1e-12, "applies": "FFT stages: power spectra, Welch averages"},
    "rel_scalar": {"kind": "rel", "rtol": 1e-12, "applies": "internal scalars: largest |w| of the modulator"},
    "db_level": {"kind": "db", "atol": 1e-9, "applies": "reported levels in dB (tone, harmonics, noise)"},
}

#: Which class each array of each stage takes: (stage, name) -> class.
ARRAYS = {
    ("window", "bh7_4096"): "exact",
    ("fir", "stage0_h"): "exact",
    ("fir", "stage1_h"): "exact",
    ("ntf", "b"): "rel_design",
    ("ntf", "a"): "rel_design",
    ("modulator", "bits"): "exact",
    ("modulator", "overload"): "exact",
    ("modulator", "wmax"): "rel_scalar",
    ("fileio", "dsf_bits"): "exact",
    ("fileio", "wav_samples"): "exact",
    ("spectrum", "power"): "rel_spectrum",
    ("spectrum", "welch"): "rel_spectrum",
    ("tone_metrics", "levels_db"): "db_level",
}
CORPUS_CLASSES = {"bits_sha": "exact", "wav_samples": "exact", "power": "rel_spectrum"}

FS = 352800
NFFT = 1 << 14


def _sha(b):
    return hashlib.sha256(b).hexdigest()


def _signal(n=NFFT * 3):
    rng = np.random.default_rng(268)
    t = np.arange(n) / FS
    return 0.5 * np.sin(2 * np.pi * sg.coherent_freq(1000.0, FS, NFFT) * t) + 1e-5 * rng.standard_normal(n)


def stage_window():
    return {"bh7_4096": np.array(an.bh7(4096))}


def stage_fir():
    f = enc._stage_filters([2, 3], 160.0)
    return {"stage0_h": np.asarray(f[0][1]), "stage1_h": np.asarray(f[1][1])}


def stage_ntf():
    b, a = enc.design_ntf(5, 1.3)
    return {"b": np.asarray(b), "a": np.asarray(a)}


def stage_modulator():
    b, a = enc.design_ntf(5, 1.3)
    t = np.arange(8192) / 2822400
    u = 0.5 * np.sin(2 * np.pi * 1000.0 * t)
    bits, over, wmax = enc._modulate(u, b, a, use_c=False)   # the pure-Python loop: the reference, no build needed
    return {"bits": bits, "overload": np.array(over, dtype=np.int64), "wmax": np.array(wmax)}


def stage_fileio(tmp):
    rng = np.random.default_rng(2682)
    bits = np.where(rng.random((2, 8 * 4096)) > 0.5, 1, -1).astype(np.int8)
    write_dsf(tmp / "o.dsf", bits, 2822400)
    back, _ = read_dsf(tmp / "o.dsf")
    x = (rng.standard_normal((2, 1000)) * 0.1).astype(np.float64)
    write_wav(tmp / "o.wav", x, 44100, subtype="float32")
    y, _ = read_wav(tmp / "o.wav")
    return {"dsf_bits": np.asarray(back), "wav_samples": np.asarray(y)}


def stage_spectrum():
    x = _signal()
    return {"power": an.power_spectrum(x, NFFT), "welch": an.welch(x, NFFT, nseg=3)}


def stage_tone_metrics():
    m = an.tone_metrics(_signal(), FS, sg.coherent_freq(1000.0, FS, NFFT), nfft=NFFT)
    keys = sorted(k for k, v in m.items() if isinstance(v, (int, float, np.floating)) and not isinstance(v, bool))
    return {"levels_db": np.array([float(m[k]) for k in keys]), "keys": np.array(keys)}


def corpus_file(path):
    """Vectors for one stimulus file: hash of the bits or the first window's spectrum."""
    p = Path(path)
    if p.suffix == ".dsf":
        bits, rate = read_dsf(p)
        return {"bits_sha": np.frombuffer(bytes.fromhex(_sha(np.ascontiguousarray(bits).tobytes())), dtype=np.uint8)}
    x, fs = read_wav(p)
    x = np.asarray(x)
    ch0 = x if x.ndim == 1 else x[0] if x.shape[0] < x.shape[-1] else x[:, 0]
    out = {"wav_samples": np.ascontiguousarray(ch0[: 1 << 16])}
    if len(ch0) >= 1 << 16:
        out["power"] = an.power_spectrum(ch0, 1 << 16)
    return out


def _verify_stimuli(stim, only):
    listed = {}
    for line in (ROOT / "stimuli.sha256").read_text().splitlines():
        if line and not line.startswith("#"):
            h, name = line.split(None, 1)
            listed[name.strip()] = h
    names = [n for n in sorted(listed) if (not only or Path(n).stem in only or n in only)]
    for n in names:
        got = _sha((Path(stim) / n).read_bytes())
        if got != listed[n]:
            raise SystemExit(f"stimulus {n}: sha256 {got} differs from stimuli.sha256 ({listed[n]}); wrong corpus, no vectors recorded")
    return names


def record(out, stimuli=None, only=()):
    import tempfile
    out = Path(out)
    out.mkdir(parents=True, exist_ok=True)
    man = {"oracle": "dsd-measure", "numpy": np.__version__, "python": platform.python_version(),
           "machine": platform.machine(), "stages": {}, "corpus": {}}
    try:
        import scipy
        man["scipy"] = scipy.__version__
        from dsd_measure import __version__
        man["dsd_measure"] = __version__
    except Exception:
        pass
    with tempfile.TemporaryDirectory() as td:
        stages = {"window": stage_window(), "fir": stage_fir(), "ntf": stage_ntf(), "modulator": stage_modulator(),
                  "fileio": stage_fileio(Path(td)), "spectrum": stage_spectrum(), "tone_metrics": stage_tone_metrics()}
    for st, arrs in stages.items():
        np.savez(out / f"{st}.npz", **arrs)
        man["stages"][st] = {n: {"class": ARRAYS.get((st, n), "exact"), "dtype": str(a.dtype), "shape": list(a.shape),
                                 "sha256": _sha(np.ascontiguousarray(a).tobytes())} for n, a in arrs.items()}
    if stimuli:
        for n in _verify_stimuli(stimuli, set(only)):
            arrs = corpus_file(Path(stimuli) / n)
            fn = "corpus_" + n.replace("/", "_").replace(".", "_")
            np.savez(out / f"{fn}.npz", **arrs)
            man["corpus"][n] = {"file": f"{fn}.npz", "sha256_listed": True,
                                "arrays": {k: CORPUS_CLASSES[k] for k in arrs}}
    (out / "manifest.json").write_text(json.dumps(man, indent=1, sort_keys=True) + "\n")
    return man


def _check(cls, ref, cand):
    """Return '' when ``cand`` is within the class tolerance of ``ref``, else the reason."""
    if ref.shape != cand.shape or ref.dtype != cand.dtype:
        return f"shape/dtype {cand.shape} {cand.dtype} vs {ref.shape} {ref.dtype}"
    if ref.dtype.kind in "US" or cls == "exact":
        if ref.tobytes() != cand.tobytes():
            n = int(np.count_nonzero(ref != cand)) if ref.dtype.kind not in "US" else 0
            return f"not identical ({n} elements differ)"
        return ""
    t = TOLERANCE[cls]
    err = float(np.max(np.abs(ref - cand))) if ref.size else 0.0
    lim = t["atol"] if t["kind"] == "db" else t["rtol"] * float(np.max(np.abs(ref)) or 1.0)
    return "" if err <= lim else f"max error {err:.3e} over limit {lim:.3e} ({cls})"


def compare(oracle, cand):
    oracle, cand = Path(oracle), Path(cand)
    mo = json.loads((oracle / "manifest.json").read_text())
    mc = json.loads((cand / "manifest.json").read_text())
    bad = []
    jobs = [(f"{st}.npz", f"{st}/{n}", v["class"]) for st, d in mo["stages"].items() for n, v in d.items()]
    for name, d in mo["corpus"].items():
        if name not in mc["corpus"]:
            bad.append(f"corpus/{name}: missing in candidate")
            continue
        jobs += [(d["file"], f"corpus/{name}/{k}", c) for k, c in d["arrays"].items()]
    for fn, label, cls in jobs:
        key = label.split("/")[-1]
        try:
            ref = np.load(oracle / fn)[key]
            got = np.load(cand / fn)[key]
        except (OSError, KeyError) as e:
            bad.append(f"{label}: missing in candidate ({e})")
            continue
        why = _check(cls, ref, got)
        print(f"{'ok  ' if not why else 'FAIL'} {label} [{cls}] {why}")
        if why:
            bad.append(f"{label}: {why}")
    print(f"{len(jobs) - len(bad)}/{len(jobs)} arrays within tolerance")
    return not bad


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    sub = ap.add_subparsers(dest="cmd", required=True)
    r = sub.add_parser("record")
    r.add_argument("out")
    r.add_argument("--stimuli")
    r.add_argument("--only", nargs="*", default=[])
    c = sub.add_parser("compare")
    c.add_argument("oracle")
    c.add_argument("candidate")
    sub.add_parser("table")
    a = ap.parse_args(argv)
    if a.cmd == "record":
        man = record(a.out, a.stimuli, a.only)
        print(f"recorded {len(man['stages'])} stages and {len(man['corpus'])} corpus files in {a.out}")
        return 0
    if a.cmd == "compare":
        return 0 if compare(a.oracle, a.candidate) else 1
    for k, v in TOLERANCE.items():
        print(f"{k:13} {v['kind']:6} {v.get('rtol', v.get('atol', 0)):<8} {v['applies']}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
