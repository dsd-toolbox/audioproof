#!/usr/bin/env python3
"""Fuzz the DSF, DSDIFF and WAV readers with arbitrary bytes.

The first byte selects the reader (0 DSF, 1 DSDIFF, 2 WAV). ``ValueError`` is
a rejected file. Any other exception is a bug. ClusterFuzzLite builds this
file with Atheris; ``exercise`` is one input, and ``write_seeds`` writes a
few valid inputs so a run does not start from an empty corpus.
"""

import tempfile
from pathlib import Path

from dsd_measure.dsdstream import DsdFile
from dsd_measure.dsf import read_dsf, write_dff, write_dsf
from dsd_measure.wavio import read_wav, write_wav

_MAX = 262144


def exercise(data):
    """Feed one input to the reader the first byte selects."""
    if not isinstance(data, (bytes, bytearray)):
        data = bytes(data)
    if len(data) > _MAX:
        data = data[:_MAX]
    kind = data[0] % 3 if data else 0
    blob = bytes(data[1:]) if len(data) > 1 else b""
    with tempfile.TemporaryDirectory() as tmp:
        path = Path(tmp) / ("case.wav" if kind == 2 else "case.dsf")
        path.write_bytes(blob)
        try:
            if kind == 2:
                read_wav(path)
            else:
                if kind == 0:
                    read_dsf(path)
                opened = DsdFile(path)
                try:
                    n = max(0, min(int(opened.samples), 100_000))
                    for ch in {0, opened.channels - 1}:
                        opened.bits(ch, 0, n)
                finally:
                    opened.close()
        except ValueError:
            return


def write_seeds(dest):
    """Write three valid inputs (selector byte plus a file this package wrote).

    Named seeds are replaced. Any other file in ``dest`` is left in place, so a
    restored corpus is not wiped.
    """
    import numpy as np

    dest = Path(dest)
    dest.mkdir(parents=True, exist_ok=True)
    rng = np.random.default_rng(0)
    bits = np.where(rng.random((1, 4000)) > 0.5, 1, -1).astype(np.int8)
    tone = rng.standard_normal((1, 200)) * 0.1
    with tempfile.TemporaryDirectory() as tmp:
        tmp = Path(tmp)
        write_dsf(tmp / "s.dsf", bits, 2_822_400)
        write_dff(tmp / "s.dff", bits, 2_822_400)
        write_wav(tmp / "s.wav", tone, 48000, "pcm16")
        pairs = (
            ("seed-dsf", b"\x00" + (tmp / "s.dsf").read_bytes()),
            ("seed-dff", b"\x01" + (tmp / "s.dff").read_bytes()),
            ("seed-wav", b"\x02" + (tmp / "s.wav").read_bytes()),
        )
    for name, blob in pairs:
        (dest / name).write_bytes(blob)


def main():
    import sys

    import atheris

    atheris.Setup(sys.argv, exercise)
    atheris.Fuzz()


if __name__ == "__main__":
    main()
