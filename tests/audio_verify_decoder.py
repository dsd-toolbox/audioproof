"""Stand-in decoder for the audio-verify tests: `python audio_verify_decoder.py MODE in.flac out.wav`.

MODE: good (matches the reference), off-by-one (one sample is wrong), crash (aborts on damaged input),
lenient (writes what it can on damaged input instead of failing).
"""

import os
import struct
import sys

import numpy as np

from dsd_measure.audio_verify.harness import reference


def write_wav(path, pcm, rate, bits):
    ch, n = pcm.shape
    width = bits // 8
    v = pcm.T.astype(np.int64)
    if bits == 8:
        raw = (v + 128).astype(np.uint8).tobytes()
    else:
        raw = b"".join(int(x & ((1 << bits) - 1)).to_bytes(width, "little") for x in v.reshape(-1))
    fmt = struct.pack("<HHIIHH", 1, ch, rate, rate * ch * width, ch * width, bits)
    body = (
        b"WAVE"
        + b"fmt "
        + struct.pack("<I", 16)
        + fmt
        + b"data"
        + struct.pack("<I", len(raw))
        + raw
    )
    with open(path, "wb") as f:
        f.write(b"RIFF" + struct.pack("<I", len(body)) + body)


def main(mode, src, dst):
    buf = open(src, "rb").read()
    pcm = reference(buf, os.path.dirname(dst) or ".")
    if pcm is None:
        if mode == "crash":
            try:   # a crash here is on purpose: no core dump (it costs seconds on a busy disk)
                import resource
                resource.setrlimit(resource.RLIMIT_CORE, (0, 0))
            except (ImportError, ValueError, OSError):
                pass
            os.abort()
        sys.exit(1)
    bits = ((int.from_bytes(buf[18:26], "big") >> 36) & 0x1F) + 1
    rate = int.from_bytes(buf[18:26], "big") >> 44
    if mode == "off-by-one":
        pcm = pcm.copy()
        pcm[0, min(100, pcm.shape[1] - 1)] += 1
    write_wav(dst, pcm, rate, bits)


if __name__ == "__main__":
    main(*sys.argv[1:4])
