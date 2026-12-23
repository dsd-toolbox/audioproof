"""audio-verify harness: a good stand-in decoder passes; a wrong one and a crashing one are caught."""

import json
import sys
from pathlib import Path

import numpy as np
import pytest

from dsd_measure.audio_verify import cli, flacgen, harness
from dsd_measure.flacio import read_flac

DECODER = str(Path(__file__).with_name("audio_verify_decoder.py"))


def _cmd(mode):
    return f"{sys.executable} {DECODER} {mode} {{input}} {{output}}"


def test_builtin_corpus_is_read_by_the_reference(tmp_path):
    corpus = flacgen.builtin_corpus()
    assert len(corpus) > 40
    for name, buf in corpus:
        p = tmp_path / "a.flac"
        p.write_bytes(buf)
        data, _ = read_flac(p)  # raises on a CRC or MD5 problem
        assert data.size, name


def test_wav_reader_round_trips_depths(tmp_path):
    from audio_verify_decoder import write_wav

    for bits in (8, 16, 24, 32):
        pcm = np.array(
            [[0, 1, -1, 2 ** (bits - 1) - 1, -(2 ** (bits - 1))], [5, -5, 7, -7, 0]], np.int64
        )
        write_wav(tmp_path / "a.wav", pcm, 44100, bits)
        assert np.array_equal(harness.read_wav_ints(tmp_path / "a.wav"), pcm)


@pytest.fixture
def small_corpus(monkeypatch):
    """Every case starts a decoder process (about 0.5 s each), so the runs here use a slice of the corpus
    (the first file and every 9th); test_builtin_corpus_is_read_by_the_reference covers the whole of it."""
    full = flacgen.builtin_corpus()
    small = full[::9]
    monkeypatch.setattr(flacgen, "builtin_corpus", lambda: list(small))


def _run(tmp_path, mode, **kw):
    assert len(flacgen.builtin_corpus()) < 12  # the small_corpus fixture is in use
    out = tmp_path / "out"
    code = cli.main(
        [
            "run",
            "--command",
            _cmd(mode),
            "-o",
            str(out),
            "--json",
            str(tmp_path / "r.json"),
            "--fuzz",
            "4",
            "--corrupt-per-file",
            "4",
        ]
        + kw.get("extra", [])
    )
    return code, json.loads((tmp_path / "r.json").read_text(encoding="utf-8"))


@pytest.fixture(scope="module")
def good_run(tmp_path_factory):
    """One run of the good decoder over the small corpus, shared by the two tests that read it (it is deterministic)."""
    full = flacgen.builtin_corpus()
    mp = pytest.MonkeyPatch()
    mp.setattr(flacgen, "builtin_corpus", lambda: list(full[::9]))
    mp.setenv("DSD_MEASURE_NO_CACHE", "1")   # what tests/conftest.py sets for a single test
    mp.setenv("DSD_MEASURE_JOBS", "1")
    try:
        yield _run(tmp_path_factory.mktemp("good"), "good")
    finally:
        mp.undo()


def test_good_decoder_passes(good_run):
    code, r = good_run
    assert code == 0 and r["result"] == "pass" and r["failed"] == 0 and r["cases"] > 30


def test_wrong_sample_is_found_with_position(tmp_path, small_corpus):
    code, r = _run(tmp_path, "off-by-one")
    assert code == 1 and r["result"] == "fail"
    f = r["failures"][0]
    assert f["kind"] == "mismatch" and "channel 0, sample 100" in f["detail"]
    assert list((tmp_path / "out" / "failures").glob("*.flac"))


def test_crash_on_damaged_input_is_found(tmp_path, small_corpus):
    code, r = _run(tmp_path, "crash")
    assert code == 1
    why = "Windows error status" if sys.platform == "win32" else "signal"
    assert any(f["kind"] == "crash" and why in f["detail"] for f in r["failures"])


def test_a_windows_error_status_is_a_crash_and_an_exit_status_is_not():
    assert "signal 11" in harness.crash_reason(-11)
    assert "0xC0000005" in harness.crash_reason(3221225477)  # access violation: Windows has no negative statuses
    assert "0xC0000409" in harness.crash_reason(3221226505)  # abort()
    assert harness.crash_reason(0) is None and harness.crash_reason(1) is None and harness.crash_reason(255) is None


def test_a_windows_path_in_the_command_keeps_its_backslashes(monkeypatch):
    from dsd_measure import cmdline
    monkeypatch.setattr(cmdline, "is_windows", lambda windows=None: True)
    assert harness.split_command(r"C:\Tools\d.exe {input} {output}")[0] == r"C:\Tools\d.exe"
    assert harness.split_command(r'"C:\Program Files\d.exe" {input} {output}') == [r"C:\Program Files\d.exe", "{input}", "{output}"]


def test_damaged_files_rejected_by_both_are_counted(good_run):
    code, r = good_run
    assert r["damaged_rejected_by_both"] > 0


def test_setup_errors_exit_2(tmp_path, capsys):
    assert cli.main(["run", "--command", "x {input}", "-o", str(tmp_path)]) == 2
    assert (
        cli.main(
            [
                "run",
                "--command",
                "/nonexistent/decoder {input} {output}",
                "-o",
                str(tmp_path),
                "--fuzz",
                "0",
            ]
        )
        == 2
    )
    assert (
        cli.main(["run", "--codec", "opus", "--command", "x {input} {output}", "-o", str(tmp_path)])
        == 2
    )
    assert (
        cli.main(
            ["run", "--mode", "measured", "--command", "x {input} {output}", "-o", str(tmp_path)]
        )
        == 2
    )
    assert "not supported" in capsys.readouterr().err


def test_extra_corpus_folder(tmp_path):
    folder = tmp_path / "c"
    folder.mkdir()
    (folder / "x.flac").write_bytes(flacgen.builtin_corpus()[0][1])
    assert len(harness.load_corpus(str(folder))) == len(flacgen.builtin_corpus()) + 1
    with pytest.raises(harness.UsageError):
        harness.load_corpus(str(tmp_path / "missing"))
