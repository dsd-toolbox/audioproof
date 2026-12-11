"""Compiler flags and file name of the C core (``csrc/dsm.c``).

No imports beyond the standard library: ``setup.py`` loads this file to build the core into a platform wheel
with exactly the flags the first-use build would use, so both give the same bits.
"""
import hashlib

CFLAGS = ["-O2", "-shared", "-fPIC", "-ffp-contract=off"]


def tag(src, flags):
    """A hash of the source file and the flags; it names the compiled core."""
    return hashlib.sha256(src.read_bytes() + " ".join(flags).encode()).hexdigest()[:16]
