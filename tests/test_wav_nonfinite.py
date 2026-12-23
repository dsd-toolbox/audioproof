"""A float WAV file with NaN or infinity is refused, naming the first bad sample."""
import numpy as np
import pytest

from dsd_measure.wavio import read_wav, write_wav


@pytest.mark.parametrize("bad", [np.nan, np.inf, -np.inf])
def test_nonfinite_float_wav_is_refused(tmp_path, bad):
    x = np.zeros((2, 8))
    x[1, 5] = bad
    p = tmp_path / "bad.wav"
    write_wav(p, x, 44100)
    with pytest.raises(ValueError, match="sample 5, channel 1"):
        read_wav(p)


def test_finite_float_wav_is_read(tmp_path):
    p = tmp_path / "ok.wav"
    write_wav(p, np.full((1, 4), 0.25), 44100)
    data, fs = read_wav(p)
    assert fs == 44100 and data.shape == (1, 4)
