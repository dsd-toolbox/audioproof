"""Bit-exact check of a FLAC decoder against the reference decoder in the tree (dsd_measure.flacio).

The reference reads the file strictly (frame CRC-8 and CRC-16, STREAMINFO MD5). The command under test is
run on each file as `command {input} {output}` and must write a WAV file; the samples are compared as
integers. Three kinds of input: the built-in corpus (and any `.flac` files in a folder you name), a
corruption sweep (flipped bits and truncations at fixed positions) and seeded fuzzing.

Verdicts:
  valid file     the output must exist and match the reference sample for sample;
  damaged file   the command must not crash or hang (a signal, or the time limit); if the reference still
                 reads the damaged file (the damage fell somewhere harmless) the output must match it too.
                 A command that accepts a file the reference rejects is counted, not failed: decoders
                 may legitimately skip checks.
"""

import os
import random
import struct
import subprocess
import tempfile
from dataclasses import dataclass, field

import numpy as np

from dsd_measure import cmdline
from dsd_measure.flacio import read_flac

from . import flacgen

MAX_FAILURES = 100


class UsageError(Exception):
    """The run could not be set up (exit status 2)."""


def split_command(command):
    argv = cmdline.split(command)
    if not argv:
        raise UsageError("the command is empty")
    if not any("{input}" in a for a in argv) or not any("{output}" in a for a in argv):
        raise UsageError("the command must contain {input} and {output}")
    return argv


def _fill(argv, src, dst):
    return [a.replace("{input}", src).replace("{output}", dst) for a in argv]


def reference(buf, tmp):
    """Return int array [channels, samples], or None when the reference rejects the file."""
    path = os.path.join(tmp, "ref.flac")
    with open(path, "wb") as f:
        f.write(buf)
    try:
        data, _ = read_flac(path)
    except (ValueError, OverflowError, MemoryError):
        return None
    bits = ((int.from_bytes(buf[4 + 4 + 10 : 4 + 4 + 18], "big") >> 36) & 0x1F) + 1
    return np.round(data * float(1 << (bits - 1))).astype(np.int64)


def read_wav_ints(path):
    """Integer samples [channels, samples] from a PCM WAV (8, 16, 24 or 32 bit); ValueError if unusable."""
    with open(path, "rb") as f:
        buf = f.read()
    if buf[:4] != b"RIFF" or buf[8:12] != b"WAVE":
        raise ValueError("output is not a WAV file")
    pos, fmt, data = 12, None, None
    while pos + 8 <= len(buf):
        cid, size = buf[pos : pos + 4], struct.unpack("<I", buf[pos + 4 : pos + 8])[0]
        body = buf[pos + 8 : pos + 8 + size]
        if cid == b"fmt ":
            if len(body) < 16:
                raise ValueError("truncated WAV fmt chunk")
            fmt = struct.unpack("<HHIIHH", body[:16])
            if fmt[0] == 0xFFFE and len(body) >= 26:
                fmt = (struct.unpack("<H", body[24:26])[0],) + fmt[1:]
        elif cid == b"data":
            data = body
        pos += 8 + size + (size & 1)
    if fmt is None or data is None:
        raise ValueError("output WAV has no fmt or data chunk")
    tag, ch, _, _, _, bits = fmt
    if tag != 1 or ch < 1 or bits not in (8, 16, 24, 32):
        raise ValueError(
            f"output WAV is not integer PCM of 8 to 32 bits (format {tag}, {bits} bits, {ch} channels)"
        )
    width = bits // 8
    n = len(data) // (width * ch)
    raw = np.frombuffer(data[: n * width * ch], np.uint8).reshape(-1, width)
    if width == 1:
        v = raw[:, 0].astype(np.int64) - 128
    else:
        v = np.zeros(len(raw), np.int64)
        for i in range(width):
            v |= raw[:, i].astype(np.int64) << (8 * i)
        v = np.where(v >= 1 << (bits - 1), v - (1 << bits), v)
    return v.reshape(n, ch).T


def first_difference(ref, got):
    if ref.shape[0] != got.shape[0]:
        return f"channel count {got.shape[0]}, reference {ref.shape[0]}"
    if ref.shape[1] != got.shape[1]:
        return f"{got.shape[1]} samples per channel, reference {ref.shape[1]}"
    bad = np.argwhere(ref != got)
    if len(bad) == 0:
        return None
    ch, i = bad[0]
    return f"first difference at channel {ch}, sample {i}: got {got[ch, i]}, reference {ref[ch, i]} ({len(bad)} samples differ)"


@dataclass
class Report:
    codec: str = "flac"
    mode: str = "bit-exact"
    cases: int = 0
    passed: int = 0
    accepted_damaged: int = 0
    rejected_damaged: int = 0
    failures: list = field(default_factory=list)
    kept: list = field(default_factory=list)

    def fail(self, case, kind, detail, buf, out_dir):
        if len(self.failures) < MAX_FAILURES:
            self.failures.append({"case": case, "kind": kind, "detail": detail})
            d = os.path.join(out_dir, "failures")
            os.makedirs(d, exist_ok=True)
            name = (
                f"{len(self.failures):03d}-"
                + "".join(c if c.isalnum() or c in "-_" else "_" for c in case)[:60]
                + ".flac"
            )
            with open(os.path.join(d, name), "wb") as f:
                f.write(buf)
        else:
            self.failures.append(None)

    def as_dict(self):
        shown = [f for f in self.failures if f]
        return {
            "tool": "audio-verify",
            "codec": self.codec,
            "mode": self.mode,
            "result": "fail" if self.failures else "pass",
            "cases": self.cases,
            "passed": self.passed,
            "failed": len(self.failures),
            "damaged_accepted_by_command_only": self.accepted_damaged,
            "damaged_rejected_by_both": self.rejected_damaged,
            "failures": shown,
        }


def crash_reason(returncode):
    """Why an exit status means a crash, or None: a signal (POSIX), or a Windows error status such as 0xC0000005."""
    if returncode < 0:
        return f"killed by signal {-returncode}"
    if returncode >= 0xC0000000:  # an NTSTATUS error; no program returns this by itself, and POSIX statuses end at 255
        return f"ended by Windows error status 0x{returncode:08X}"
    return None


def _run(argv, buf, tmp, timeout):
    """Run the command on buf. Return (status, detail, ints): status ok / error / crash."""
    src, dst = os.path.join(tmp, "in.flac"), os.path.join(tmp, "out.wav")
    with open(src, "wb") as f:
        f.write(buf)
    if os.path.exists(dst):
        os.unlink(dst)
    try:
        p = subprocess.run(
            _fill(argv, src, dst),
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            timeout=timeout,
            cwd=None,
        )
    except subprocess.TimeoutExpired:
        return "crash", f"no result within {timeout} s", None
    except OSError as e:
        raise UsageError(f"cannot run the command: {e}") from e
    crash = crash_reason(p.returncode)
    if crash:
        return "crash", crash, None
    if p.returncode == 127 or p.returncode == 126:
        tail = p.stdout[-200:].decode("utf-8", "replace").strip()
        raise UsageError(f"the command could not be started (exit status {p.returncode}): {tail}")
    if p.returncode != 0:
        return "error", f"exit status {p.returncode}", None
    try:
        return "ok", "", read_wav_ints(dst)
    except (ValueError, OSError) as e:
        return "error", str(e), None


def check_case(report, name, buf, argv, tmp, out_dir, timeout, damaged):
    report.cases += 1
    ref = reference(buf, tmp)
    status, detail, got = _run(argv, buf, tmp, timeout)
    if status == "crash":
        return report.fail(name, "crash", detail, buf, out_dir)
    if ref is None:
        if not damaged:
            return report.fail(
                name,
                "reference-error",
                "the reference cannot read a file that should be valid",
                buf,
                out_dir,
            )
        if status == "ok":
            report.accepted_damaged += 1
        else:
            report.rejected_damaged += 1
        report.passed += 1
        return None
    if status != "ok":
        return report.fail(
            name,
            "rejected-valid",
            f"the command did not produce output for a file the reference reads ({detail})",
            buf,
            out_dir,
        )
    diff = first_difference(ref, got)
    if diff:
        return report.fail(name, "mismatch", diff, buf, out_dir)
    report.passed += 1
    return None


def corruptions(buf, per_file):
    """Deterministic damage: single bit flips spread over the file and a few truncations."""
    n = len(buf)
    step = max(1, (n * 8) // per_file)
    for bit in range(0, n * 8, step):
        b = bytearray(buf)
        b[bit >> 3] ^= 1 << (bit & 7)
        yield f"bitflip@{bit}", bytes(b)
    for frac in (0.25, 0.5, 0.75, 0.99):
        yield f"truncate@{int(n * frac)}", buf[: int(n * frac)]
    yield "truncate@8", buf[:8]
    yield "empty", b""


def fuzz_inputs(corpus, count, seed):
    rng = random.Random(seed)
    for i in range(count):
        name, buf = corpus[rng.randrange(len(corpus))]
        b = bytearray(buf)
        kind = rng.randrange(3)
        if kind == 0 and b:
            for _ in range(rng.randint(1, 8)):
                b[rng.randrange(len(b))] = rng.randrange(256)
        elif kind == 1 and b:
            pos = rng.randrange(len(b))
            del b[pos : pos + rng.randint(1, 64)]
        elif b:
            pos = rng.randrange(len(b))
            b[pos:pos] = bytes(rng.randrange(256) for _ in range(rng.randint(1, 64)))
        yield f"fuzz#{i}(seed {seed}, from {name})", bytes(b)


def load_corpus(folder):
    corpus = flacgen.builtin_corpus()
    if folder:
        if not os.path.isdir(folder):
            raise UsageError(f"corpus folder not found: {folder}")
        for fn in sorted(os.listdir(folder)):
            if fn.lower().endswith(".flac"):
                with open(os.path.join(folder, fn), "rb") as f:
                    corpus.append((fn, f.read()))
    return corpus


def run(
    command, out_dir, corpus_dir=None, corrupt_per_file=24, fuzz=200, seed=1, timeout=30, log=print
):
    argv = split_command(command)
    os.makedirs(out_dir, exist_ok=True)
    corpus = load_corpus(corpus_dir)
    report = Report()
    with tempfile.TemporaryDirectory(prefix="audio-verify-") as tmp:
        log(f"audio-verify: flac, bit-exact: {len(corpus)} valid files")
        for name, buf in corpus:
            check_case(report, name, buf, argv, tmp, out_dir, timeout, damaged=False)
        # A command that fails on every valid file is not a codec finding but a wrong command line.
        if report.cases and not report.passed:
            log("audio-verify: the command failed on every valid file; check the command line")
        small = [c for c in corpus if len(c[1]) < 20000]
        log(f"audio-verify: corruption sweep over {len(small)} files")
        for name, buf in small:
            for dname, dbuf in corruptions(buf, corrupt_per_file):
                check_case(
                    report, f"{name}:{dname}", dbuf, argv, tmp, out_dir, timeout, damaged=True
                )
        log(f"audio-verify: fuzzing, {fuzz} inputs, seed {seed}")
        for name, buf in fuzz_inputs(small or corpus, fuzz, seed):
            check_case(report, name, buf, argv, tmp, out_dir, timeout, damaged=True)
    return report
