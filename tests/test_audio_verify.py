"""audio-verify: the corpus is valid, a correct decoder passes, wrong or crashing ones fail."""

import json
import subprocess
import sys

import pytest

from dsd_measure.audio_verify import corpus
from dsd_measure.audio_verify.cli import main
from dsd_measure.audio_verify.verify import (
    CouldNotRun,
    check_bit_exact,
    check_measured,
    run_command,
)
from dsd_measure.flacio import read_flac

GOOD = """
import sys
import numpy as np
from dsd_measure.flacio import read_flac
from dsd_measure.wavio import write_wav
try:
    data, fs = read_flac(sys.argv[1])
except ValueError:
    sys.exit(1)
write_wav(sys.argv[2], data, fs, "pcm%s")
"""


@pytest.fixture
def decoder(tmp_path):
    def make(body, bits=16):
        p = tmp_path / "dec.py"
        p.write_text(body % bits if "%s" in body else body)
        return f"{sys.executable} {p} {{input}} {{output}}"

    return make


def _items(*names):
    return [(n, d, b) for n, d, _, b in corpus.builtin(set(names))]


def test_builtin_corpus_is_valid(tmp_path):
    cases = list(corpus.builtin())
    assert len(cases) >= 20
    for name, data, _, _bps in cases:
        p = tmp_path / "a.flac"
        p.write_bytes(data)
        pcm, _ = read_flac(p)  # CRCs and the STREAMINFO MD5 are checked here
        assert pcm.size, name


def test_correct_decoder_passes(decoder):
    res = check_bit_exact(decoder(GOOD), _items("mono16-fixed2"), "in-tree", sweep=3, fuzz=3)
    assert res["result"] == "pass", res
    assert res["mutations"] >= 6


def test_wrong_sample_fails_with_position(decoder):
    body = GOOD.replace("write_wav(", "data[0, 100] += 1 / 32768\nwrite_wav(")
    res = check_bit_exact(decoder(body), _items("mono16-fixed2"), "in-tree", sweep=0, fuzz=0)
    assert res["result"] == "fail"
    assert "sample 100" in res["failures"][0]["detail"]


def test_crash_on_damaged_input_fails(decoder):
    body = GOOD.replace("except ValueError:\n    sys.exit(1)", "except ValueError:\n    import os, signal\n    os.kill(os.getpid(), signal.SIGSEGV)")
    res = check_bit_exact(decoder(body), _items("mono16-fixed2"), "in-tree", sweep=6, fuzz=0)
    assert res["result"] == "fail"
    assert any("signal" in f["detail"] for f in res["failures"])


def test_lenient_decoder_is_counted_not_failed(decoder):
    body = GOOD.replace("except ValueError:\n    sys.exit(1)", "except ValueError:\n    write_wav(sys.argv[2], np.zeros((1, 10)), 44100, 'pcm16')\n    sys.exit(0)")
    res = check_bit_exact(decoder(body), _items("mono16-fixed2"), "in-tree", sweep=6, fuzz=0)
    assert res["result"] == "pass"
    assert res["lenient"] > 0


def test_measured_mode(decoder):
    copy = "import sys, shutil\nshutil.copyfile(sys.argv[1], sys.argv[2])\n"
    assert check_measured(decoder(copy))["result"] == "pass"
    noisy = (
        "import sys\nimport numpy as np\nfrom dsd_measure.wavio import read_wav, write_wav\n"
        "x, fs = read_wav(sys.argv[1])\nwrite_wav(sys.argv[2], x + 0.01, fs)\n"
    )
    assert check_measured(decoder(noisy))["result"] == "fail"


def test_missing_command_is_could_not_run(tmp_path):
    with pytest.raises(CouldNotRun):
        run_command(str(tmp_path / "nothing-here") + " {input} {output}", "a", "b")


def test_cli_exit_status_and_json(decoder, tmp_path, capsys):
    out = tmp_path / "rep"
    js = tmp_path / "r.json"
    copy = decoder("import sys, shutil\nshutil.copyfile(sys.argv[1], sys.argv[2])\n")
    assert main(["run", "--mode", "measured", "--command", copy, "-o", str(out), "--json", str(js)]) == 0
    assert json.loads(js.read_text())["result"] == "pass"
    assert (out / "report.txt").exists()
    assert main(["run", "--command", "/nonexistent/x {input} {output}", "-o", str(out), "--sweep", "0", "--fuzz", "0"]) == 2
    assert "could not run" in capsys.readouterr().err


def test_entry_point_module_runs():
    r = subprocess.run([sys.executable, "-m", "dsd_measure.audio_verify.cli", "--help"], capture_output=True, check=False)
    assert r.returncode == 0
