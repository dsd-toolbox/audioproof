"""Stand-in class B device for the memory check: WAV in, DSD out, made by the built-in reference modulator.

Usage: python ref_modulate.py IN.wav OUT.dsf [DSD_RATE]   (default 11289600, DSD256)
It lets the memory check run the class B path (a command device that writes a DSF) without a third-party tool.
"""
import sys

import numpy as np

from dsd_measure import encode
from dsd_measure.dsf import write_dsf
from dsd_measure.wavio import read_wav


def main(argv):
    src, dst = argv[1], argv[2]
    rate = int(argv[3]) if len(argv) > 3 else 11289600
    x, fs = read_wav(src)
    lim = 0.7143 * 1.0005
    bits = np.array([encode.encode(np.clip(c, -lim, lim), fs, rate)[0] for c in x])
    write_dsf(dst, bits, rate)


if __name__ == "__main__":
    main(sys.argv)
