"""The conformance corpus: generated FLAC streams (each path of the format) plus the user's own files."""

from pathlib import Path

import numpy as np

from .flacwrite import write_flac


def _tone(n, bps, seed, scale=0.5):
    rng = np.random.default_rng(seed)
    t = np.arange(n)
    x = scale * np.sin(t * 0.05) + 0.01 * rng.standard_normal(n)
    return np.round(x * (2 ** (bps - 1) - 1)).astype(np.int64)


def _cases():
    n = 3000
    for bps in (16, 24):
        x, y = _tone(n, bps, 1), _tone(n, bps, 2, 0.3)
        both = np.vstack([x, y])
        for order in range(5):
            yield f"mono{bps}-fixed{order}", x[None], bps, {"kind": ("fixed", order)}
        yield f"mono{bps}-lpc", x[None], bps, {"kind": ("lpc", [1800, -800], 10)}
        yield f"mono{bps}-verbatim", x[None], bps, {}
        for mode in ("independent", "left-side", "side-right", "mid-side"):
            yield f"stereo{bps}-{mode}", both, bps, {"kind": ("fixed", 2), "stereo": mode}
    full = np.array([[-(1 << 15), (1 << 15) - 1] * 600], dtype=np.int64)
    yield "mono16-full-scale", full, 16, {}
    yield "mono16-constant", np.full((1, 2000), 4096, np.int64), 16, {"kind": "const", "wasted": 3}
    yield "mono16-wasted", (_tone(n, 16, 3) >> 4 << 4)[None], 16, {"wasted": 4}
    yield "mono16-short-last-block", _tone(1500, 16, 4)[None], 16, {"kind": ("fixed", 1), "block": 1000}
    yield "stereo16-silence", np.zeros((2, 2048), np.int64), 16, {"kind": "const"}


def builtin(names=None):
    """Yield (name, flac_bytes, rate, bps) for the generated corpus."""
    for name, pcm, bps, opts in _cases():
        if names is None or name in names:
            yield name, write_flac(pcm, 44100, bps, **opts), 44100, bps


def user_files(folder):
    """The ``*.flac`` files in ``folder`` (sorted), as (name, bytes)."""
    for p in sorted(Path(folder).glob("*.flac")):
        yield p.stem, p.read_bytes()
