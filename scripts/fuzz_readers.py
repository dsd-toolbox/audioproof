#!/usr/bin/env python3
"""Bounded mutation fuzz of the DSF, DSDIFF, WAV and AIFF readers (dsf.py, dsdstream.py, wavio.py, aiffio.py).

Valid files made by the tool's own writers are truncated, bit-flipped, given extreme values in
header fields and spliced; each result goes to the readers. A reader may raise ``ValueError`` (the
tool's own errors, ``errors.UserError`` included) and nothing else: any other exception, a run
longer than ``--case-seconds`` or an allocation past the address-space cap is a finding. The
first reproducer of each distinct finding is kept in ``--out``. Exit 0: no finding; 1: findings.

    python3 scripts/fuzz_readers.py --seconds 1200 --seed 1 --out gate-out/fuzz
"""

import argparse
import random
import resource
import signal
import struct
import sys
import tempfile
import time
import traceback
from pathlib import Path

import numpy as np

from dsd_measure.aiffio import read_aiff
from dsd_measure.dsdstream import DsdFile
from dsd_measure.dsf import read_dsf, write_dff, write_dsf
from dsd_measure.wavio import read_wav, write_wav

INTERESTING = [0, 1, 2, 3, 7, 8, 0x7F, 0x80, 0xFF, 0xFFFF, 0x7FFFFFFF, 0x80000000, 0xFFFFFFFF, 0xFFFFFFFFFFFFFFFF]


class Timeout(BaseException):
    pass


def _alarm(signum, frame):
    raise Timeout()


def seeds(tmp):
    """Small valid files of every kind the readers take: (kind, bytes)."""
    rng = np.random.default_rng(0)
    out = []
    for ch in (1, 2, 6):
        bits = np.where(rng.random((ch, 40000)) > 0.5, 1, -1).astype(np.int8)
        p = tmp / "s.dsf"
        write_dsf(p, bits, 2822400)
        out.append(("dsf", p.read_bytes()))
        p = tmp / "s.dff"
        write_dff(p, bits, 2822400)
        out.append(("dff", p.read_bytes()))
    for sub in ("pcm16", "pcm24", "pcm32", "float32", "float64"):
        for ch in (1, 2):
            p = tmp / "s.wav"
            write_wav(p, rng.standard_normal((ch, 500)) * 0.1, 48000, sub)
            out.append(("wav", p.read_bytes()))
    out.extend(("aif", _aiff_seed(ch, comp, bits, rng)) for ch in (1, 2) for comp, bits in ((None, 16), (None, 24), (b"sowt", 16), (b"fl32", 32)))
    return out


def _aiff_seed(ch, comp, bits, rng):
    """A small valid AIFF (comp None) or AIFF-C file."""
    def chunk(cid, body):
        return cid + struct.pack(">I", len(body)) + body + (b"\0" if len(body) & 1 else b"")

    comm = struct.pack(">HIH", ch, 200, bits) + struct.pack(">HQ", 16383 + 15, 48000 << 48)
    if comp:
        comm += comp + b"\x00\x00"
    raw = bytes(rng.integers(0, 256, 200 * ch * ((bits + 7) // 8), dtype=np.uint8))
    body = (b"AIFC" if comp else b"AIFF") + chunk(b"COMM", comm) + chunk(b"SSND", struct.pack(">II", 0, 0) + raw)
    return b"FORM" + struct.pack(">I", len(body)) + body


def mutate(rng, data):
    b = bytearray(data)
    for _ in range(rng.choice((1, 1, 2, 3, 6))):
        op = rng.randrange(7)
        if op == 0:  # truncate
            del b[rng.randrange(len(b) + 1):]
        elif op == 1:  # flip bits
            for _ in range(rng.randint(1, 8)):
                if b:
                    b[rng.randrange(len(b))] ^= 1 << rng.randrange(8)
        elif op == 2 and b:  # an extreme value in a header field, either byte order
            width = rng.choice((1, 2, 4, 8))
            pos = rng.randrange(min(len(b), 160))
            v = rng.choice(INTERESTING) & ((1 << (8 * width)) - 1)
            b[pos:pos + width] = v.to_bytes(width, rng.choice(("little", "big")))[: len(b[pos:pos + width])] or b[pos:pos + width]
        elif op == 3 and b:  # random bytes
            pos = rng.randrange(len(b))
            b[pos:pos + 16] = bytes(rng.randrange(256) for _ in range(rng.randint(1, 16)))
        elif op == 4 and b:  # delete a span
            pos = rng.randrange(len(b))
            del b[pos:pos + rng.randint(1, 64)]
        elif op == 5 and b:  # duplicate a span (repeats a chunk)
            pos = rng.randrange(len(b))
            b[pos:pos] = b[pos:pos + rng.randint(1, 96)]
        elif op == 6:  # append junk
            b += bytes(rng.randrange(256) for _ in range(rng.randint(1, 64)))
    return bytes(b)


def run_case(kind, path):
    """Hand the file to every reader that takes it."""
    if kind == "wav":
        read_wav(path)
    elif kind == "aif":
        read_aiff(path)
    else:
        if kind == "dsf":
            read_dsf(path)
        f = DsdFile(path)
        n = max(0, min(int(f.samples), 100000))
        for ch in {0, f.channels - 1}:
            f.bits(ch, 0, n)
            f.bits(ch, max(0, int(f.samples) - 5000), int(f.samples) + 5000)


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--seconds", type=float, default=60, help="time box for the whole run")
    ap.add_argument("--seed", type=int, default=1)
    ap.add_argument("--case-seconds", type=int, default=10, help="a case that runs longer is a hang")
    ap.add_argument("--mem-gib", type=float, default=4, help="address-space cap per process")
    ap.add_argument("--out", default="fuzz-findings")
    a = ap.parse_args()
    cap = int(a.mem_gib * 2**30)
    resource.setrlimit(resource.RLIMIT_AS, (cap, cap))
    signal.signal(signal.SIGALRM, _alarm)
    rng = random.Random(a.seed)
    out = Path(a.out)
    findings = {}
    ncases = 0
    deadline = time.monotonic() + a.seconds
    with tempfile.TemporaryDirectory() as td:
        tmp = Path(td)
        corpus = seeds(tmp)
        # the unmutated seeds must pass: a broken harness is not a clean run
        for kind, data in corpus:
            p = tmp / f"ok.{kind}"
            p.write_bytes(data)
            run_case(kind, p)
        while time.monotonic() < deadline:
            kind, data = rng.choice(corpus)
            blob = mutate(rng, data)
            p = tmp / f"case.{kind}"
            p.write_bytes(blob)
            ncases += 1
            signal.alarm(a.case_seconds)
            try:
                run_case(kind, p)
                problem = None
            except ValueError:
                problem = None
            except Timeout:
                problem = ("hang", f"no result within {a.case_seconds} s")
            except MemoryError:
                problem = ("memory", f"allocation past {a.mem_gib} GiB")
            except Exception as e:  # noqa: BLE001 - anything else is the finding
                tb = traceback.extract_tb(e.__traceback__)[-1]
                problem = (type(e).__name__, f"{e} at {Path(tb.filename).name}:{tb.lineno}")
            finally:
                signal.alarm(0)
            if problem:
                key = (kind, problem[0], problem[1] if problem[0] in ("hang", "memory") else problem[1].rsplit(" at ", 1)[-1])
                if key not in findings:
                    findings[key] = problem[1]
                    out.mkdir(parents=True, exist_ok=True)
                    name = f"{len(findings):02d}-{kind}-{problem[0]}.{kind}"
                    (out / name).write_bytes(blob)
                    print(f"FINDING {name}: {problem[0]}: {problem[1]}", flush=True)
    print(f"{ncases} cases in {a.seconds:.0f} s, seed {a.seed}, {len(findings)} distinct findings")
    return 1 if findings else 0


if __name__ == "__main__":
    sys.exit(main())
