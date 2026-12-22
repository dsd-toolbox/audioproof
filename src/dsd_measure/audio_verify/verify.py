"""Run a decoder command over the corpus and compare it with the reference.

Bit-exact mode (lossless codecs): the decoder's WAV must equal the reference decode sample for sample.
Corruption sweep and fuzzing: each damaged file is given to the reference and to the decoder.
  - a crash (killed by a signal) or a hang of the decoder fails;
  - when the reference still decodes the file, the decoder must give the same samples;
  - when the reference refuses it and the decoder accepts it, that is counted as "lenient", not a failure.
Measured mode (lossy codecs, resamplers, converters): the output of each test signal must keep the
sample rate and length and stay above a signal-to-error limit.
"""

import random
import shlex
import shutil
import subprocess
import tempfile
from pathlib import Path

import numpy as np

from ..flacio import read_flac
from ..wavio import read_wav, write_wav
from . import corpus

TIMEOUT = 60
MAX_FAILURES = 50  # kept in the report; the count is exact


class CouldNotRun(Exception):
    """The check itself could not run (exit status 2): bad command, missing reference."""


def _ints(data, bps):
    return np.round(np.asarray(data) * float(1 << (bps - 1))).astype(np.int64)


def reference_decode(path, bps, kind):
    """Reference samples (channels x samples, int) or None when the reference refuses the file."""
    if kind == "flac":
        exe = shutil.which("flac")
        if exe is None:
            raise CouldNotRun("reference 'flac' is not installed")
        with tempfile.TemporaryDirectory() as d:
            out = Path(d) / "ref.wav"
            r = subprocess.run([exe, "-d", "-s", "-f", "-o", str(out), str(path)], capture_output=True, timeout=TIMEOUT, check=False)
            if r.returncode != 0 or not out.exists():
                return None
            data, _ = read_wav(out)
            return _ints(data, bps)
    try:
        data, _ = read_flac(path)
    except (ValueError, IndexError, OSError):
        return None
    return _ints(data, bps)


def run_command(command, src, out):
    """Run the user's command (no shell). Returns (status, text); status <0 is a signal, None a timeout."""
    argv = [a.replace("{input}", str(src)).replace("{output}", str(out)) for a in shlex.split(command)]
    if not argv:
        raise CouldNotRun("empty command")
    try:
        r = subprocess.run(argv, capture_output=True, timeout=TIMEOUT, check=False, stdin=subprocess.DEVNULL)
    except FileNotFoundError as e:
        raise CouldNotRun(f"cannot run the command: {e}") from e
    except PermissionError as e:
        raise CouldNotRun(f"cannot run the command: {e}") from e
    except subprocess.TimeoutExpired:
        return None, "timed out"
    return r.returncode, (r.stderr or b"")[-300:].decode("utf-8", "replace")


def _first_difference(got, want):
    if got.shape[0] != want.shape[0]:
        return f"{got.shape[0]} channels, reference has {want.shape[0]}"
    n = min(got.shape[1], want.shape[1])
    bad = np.nonzero(got[:, :n] != want[:, :n])
    if bad[0].size:
        i = int(np.argmin(bad[1]))
        c, s = int(bad[0][i]), int(bad[1][i])
        return f"first difference at channel {c}, sample {s}: got {int(got[c, s])}, reference {int(want[c, s])}"
    if got.shape[1] != want.shape[1]:
        return f"{got.shape[1]} samples, reference has {want.shape[1]}"
    return None


def _decode_with_command(command, src, work, bps):
    out = Path(work) / "out.wav"
    out.unlink(missing_ok=True)
    status, err = run_command(command, src, out)
    if status is None or status < 0:
        return "crash", err if status is None else f"killed by signal {-status}", None
    if status != 0 or not out.exists():
        return "refused", err or f"exit status {status}", None
    try:
        data, _ = read_wav(out)
    except (ValueError, OSError, IndexError) as e:
        return "badout", f"output is not a readable WAV: {e}", None
    return "ok", "", _ints(data, bps)


def _mutations(data, kind, count, seed):
    rng = random.Random(seed)
    n = len(data)
    if kind == "corruption":
        step = max(1, n // count)
        for pos in range(0, n, step):
            b = bytearray(data)
            b[pos] ^= 0xFF
            yield f"flip byte {pos}", bytes(b)
        for cut in sorted({rng.randrange(4, n) for _ in range(max(1, count // 5))}):
            yield f"truncate at {cut}", data[:cut]
    else:
        for i in range(count):
            b = bytearray(data)
            for _ in range(rng.randint(1, 8)):
                b[rng.randrange(n)] = rng.randrange(256)
            yield f"fuzz {i}", bytes(b)


def check_bit_exact(command, items, reference, sweep=24, fuzz=24, seed=1):
    """Return a result dict. ``items`` is a list of (name, flac bytes, bps)."""
    res = {"mode": "bit-exact", "reference": reference, "files": 0, "mutations": 0, "lenient": 0, "failures": [], "failure_count": 0}

    def fail(name, what):
        res["failure_count"] += 1
        if len(res["failures"]) < MAX_FAILURES:
            res["failures"].append({"file": name, "detail": what})

    with tempfile.TemporaryDirectory(prefix="audio-verify-") as work:
        src = Path(work) / "in.flac"
        for name, data, bps in items:
            src.write_bytes(data)
            want = reference_decode(src, bps, reference)
            res["files"] += 1
            verdict, why, got = _decode_with_command(command, src, work, bps)
            if want is None:
                fail(name, "the reference cannot decode this file (corpus problem)")
            elif verdict != "ok":
                fail(name, f"decoder {verdict}: {why}")
            else:
                diff = _first_difference(got, want)
                if diff:
                    fail(name, diff)
            for kind, count in (("corruption", sweep), ("fuzz", fuzz)):
                if count <= 0:
                    continue
                for label, mutated in _mutations(data, kind, count, f"{seed}:{name}:{kind}"):
                    res["mutations"] += 1
                    src.write_bytes(mutated)
                    want = reference_decode(src, bps, reference)
                    verdict, why, got = _decode_with_command(command, src, work, bps)
                    where = f"{name} ({label})"
                    if verdict == "crash":
                        fail(where, f"decoder {why}")
                    elif want is not None and verdict != "ok":
                        fail(where, f"reference decodes this file, decoder {verdict}: {why}")
                    elif want is not None:
                        diff = _first_difference(got, want)
                        if diff:
                            fail(where, diff)
                    elif verdict == "ok":
                        res["lenient"] += 1
    res["result"] = "fail" if res["failure_count"] else "pass"
    return res


def _signals():
    fs = 48000
    t = np.arange(fs) / fs
    yield "sine-1k", 0.5 * np.sin(2 * np.pi * 1000 * t), fs
    yield "two-tone", 0.25 * np.sin(2 * np.pi * 440 * t) + 0.25 * np.sin(2 * np.pi * 5000 * t), fs
    rng = np.random.default_rng(7)
    yield "noise", 0.2 * rng.standard_normal(fs).clip(-3, 3) / 3, fs


def check_measured(command, min_snr_db=60.0):
    """Output must keep rate and length and stay within ``min_snr_db`` of the input."""
    res = {"mode": "measured", "min_snr_db": min_snr_db, "signals": [], "failures": [], "failure_count": 0}
    with tempfile.TemporaryDirectory(prefix="audio-verify-") as work:
        src, out = Path(work) / "in.wav", Path(work) / "out.wav"
        for name, x, fs in _signals():
            write_wav(src, x[None], fs, "float32")
            out.unlink(missing_ok=True)
            status, err = run_command(command, src, out)
            row = {"signal": name}
            if status != 0 or not out.exists():
                row["problem"] = f"command failed: {err or status}"
            else:
                try:
                    y, fs2 = read_wav(out)
                except (ValueError, OSError, IndexError) as e:
                    row["problem"] = f"output is not a readable WAV: {e}"
                else:
                    if fs2 != fs or y.shape != (1, len(x)):
                        row["problem"] = f"rate {fs2}, shape {y.shape}; expected rate {fs}, shape (1, {len(x)})"
                    else:
                        ref = np.float32(x).astype(np.float64)
                        err_p = float(np.mean((y[0] - ref) ** 2))
                        snr = 300.0 if err_p == 0 else 10 * np.log10(float(np.mean(ref**2)) / err_p)
                        row["snr_db"] = round(float(snr), 2)
                        if snr < min_snr_db:
                            row["problem"] = f"signal-to-error {snr:.1f} dB is below the limit {min_snr_db} dB"
            res["signals"].append(row)
            if "problem" in row:
                res["failure_count"] += 1
                res["failures"].append({"file": name, "detail": row["problem"]})
    res["result"] = "fail" if res["failure_count"] else "pass"
    return res


def run(codec, command, mode, corpus_dir=None, reference="in-tree", sweep=24, fuzz=24, seed=1, min_snr_db=60.0):
    if mode == "measured":
        return check_measured(command, min_snr_db)
    if codec != "flac":
        raise CouldNotRun(f"codec {codec!r} has no bit-exact corpus yet (flac only)")
    items = [(n, d, bps) for n, d, _, bps in corpus.builtin()]
    if corpus_dir:
        if not Path(corpus_dir).is_dir():
            raise CouldNotRun(f"corpus folder not found: {corpus_dir}")
        for name, data in corpus.user_files(corpus_dir):
            if data[:4] != b"fLaC" or len(data) < 26:
                raise CouldNotRun(f"not a FLAC file: {name}")
            bps = ((int.from_bytes(data[18:26], "big") >> 36) & 0x1F) + 1  # STREAMINFO bits per sample
            items.append((name, data, bps))
    return check_bit_exact(command, items, reference, sweep, fuzz, seed)

