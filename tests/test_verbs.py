"""The guided commands ``check`` and ``compare`` and the option schema they are built from."""

import argparse
import json
import re
import tomllib

import numpy as np
import pytest

from dsd_measure import cli, verbs
from dsd_measure.errors import UserError
from dsd_measure.wavio import write_wav

FS = 48000


def tone(path, db, secs=8):
    t = np.arange(int(secs * FS)) / FS
    write_wav(path, (10 ** (db / 20) * np.sin(2 * np.pi * 997.0 * t))[None, :], FS)
    return str(path)


# ---------------------------------------------------------------- the schema

def test_schema_names_are_the_published_ones():
    # A front end builds its forms from these names: removing or renaming one needs a new SCHEMA_VERSION.
    s = verbs.schema()
    assert s["schema"] == verbs.SCHEMA_VERSION == 1
    assert list(s["verbs"]) == ["check", "compare"]
    names = {v: [o["name"] for o in s["verbs"][v]["options"]] for v in s["verbs"]}
    assert names == {
        "check": ["target", "profile", "out", "command", "args", "device_class", "plan", "jobs", "no_cache", "verbose"],
        "compare": ["items", "profile", "out", "plan", "jobs", "no_cache", "verbose"],
    }
    assert "converters" not in s
    json.dumps(s)  # plain data


def test_schema_entries_are_complete():
    for verb in verbs.schema()["verbs"].values():
        assert verb["summary"]
        for o in verb["options"]:
            assert set(o) >= {"name", "type", "required", "positional", "advanced", "flags", "default", "help"}
            assert o["type"] in ("string", "integer", "boolean", "choice", "list")
            assert o["help"]
            assert o["positional"] or o["flags"]
            if o["type"] == "choice":
                assert o["default"] in [c["value"] for c in o["choices"]] and all(c["label"] for c in o["choices"])


@pytest.mark.parametrize("verb", ["check", "compare"])
def test_command_line_is_built_from_the_schema(verb):
    # every option of the schema is an argument of the parser, with the same choices, and nothing else is
    ap = argparse.ArgumentParser()
    verbs.add_arguments(ap, verb)
    actions = {a.dest: a for a in ap._actions if a.dest != "help"}
    opts = {o["name"]: o for o in verbs.schema()["verbs"][verb]["options"]}
    assert set(actions) == set(opts)
    for name, o in opts.items():
        a = actions[name]
        assert list(a.option_strings) == o["flags"]
        if o["type"] == "choice":
            assert list(a.choices) == [c["value"] for c in o["choices"]]


def test_command_line_and_form_give_the_same_settings():
    ap = argparse.ArgumentParser()
    verbs.add_arguments(ap, "check")
    ns = ap.parse_args(["ffmpeg", "--profile", "full", "-o", "rep", "-j", "2", "--no-cache"])
    from_cli = verbs.settings("check", verbs.from_namespace("check", ns))
    from_form = verbs.settings("check", {"target": "ffmpeg", "profile": "full", "out": "rep", "jobs": 2, "no_cache": True})
    assert from_cli == from_form
    assert from_form["device_class"] == "A" and from_form["plan"] is False and from_form["command"] is None


def test_schema_command_prints_json_with_detected_converters(capsys, monkeypatch):
    monkeypatch.setenv("PATH", "")
    assert cli.main(["schema"]) == 0
    s = json.loads(capsys.readouterr().out)
    conv = {c["name"]: c for c in s["converters"]}
    assert set(conv) == {"reference", "ffmpeg", "dsd2pcm", "sox-dsd"}
    assert conv["reference"]["installed"] is True and conv["ffmpeg"]["installed"] is False
    assert conv["sox-dsd"]["program"] == "sox"
    assert cli.main(["schema", "--no-detect"]) == 0
    assert json.loads(capsys.readouterr().out) == verbs.schema()


@pytest.mark.parametrize("verb, values, word", [
    ("check", {}, "target is needed"),
    ("check", {"target": "  "}, "target is needed"),
    ("check", {"target": "ffmpeg", "colour": "red"}, "unknown setting(s) colour"),
    ("check", {"target": "ffmpeg", "profile": "gate"}, "profile must be one of quick, full"),
    ("check", {"target": "ffmpeg", "jobs": "2"}, "jobs must be a whole number"),
    ("check", {"target": "ffmpeg", "jobs": True}, "jobs must be a whole number"),
    ("check", {"target": "ffmpeg", "jobs": 0}, "jobs must be 1 or more"),
    ("check", {"target": "ffmpeg", "plan": "yes"}, "plan must be true or false"),
    ("compare", {"items": ["ffmpeg"]}, "items needs at least 2"),
    ("compare", {"items": "ffmpeg reference"}, "items must be a list"),
    ("compare", {"items": ["ffmpeg", ""]}, "items must be a list"),
    ("run", {}, "unknown command 'run'"),
])
def test_settings_are_refused_with_the_name_of_the_setting(verb, values, word):
    with pytest.raises(UserError, match="(?s).*" + word.replace("(", r"\(").replace(")", r"\)")):
        verbs.settings(verb, values)


# ---------------------------------------------------------------- check

def test_check_converter_is_the_suite_quick_runs():
    job = verbs.resolve("check", {"target": "ffmpeg", "profile": "full", "out": "rep"})
    assert job["kind"] == "suite" and job["source"] == "dsd-measure check ffmpeg"
    cfg = tomllib.loads(job["suite"])
    assert cfg["suite"] == {"name": "check: ffmpeg", "profile": "full", "out": "rep"}
    assert cfg["device"] == [{"name": "ffmpeg", "adapter": "ffmpeg", "class": "A"}]
    # the same device tables as `quick` builds; only the suite's name says which command it was
    quick = tomllib.loads(verbs.one_device_suite("ffmpeg", profile="full", out="rep"))
    assert quick["device"] == cfg["device"] and quick["suite"]["name"] == "quick: ffmpeg"


def test_check_reference_is_both_halves_of_the_chain():
    cfg = tomllib.loads(verbs.resolve("check", {"target": "reference"})["suite"])
    assert [(d["name"], d["class"]) for d in cfg["device"]] == [("reference decoder", "A"), ("reference modulator", "B")]
    assert cfg["suite"]["out"] == "report" and cfg["suite"]["profile"] == "quick"


def test_check_command_args_and_class():
    cfg = tomllib.loads(verbs.resolve("check", {"target": "my tool", "command": 'C:\\tools\\my.exe "{input}" {output}',
                                                "device_class": "B"})["suite"])
    assert cfg["device"] == [{"name": "my tool", "adapter": "cli", "class": "B", "command": 'C:\\tools\\my.exe "{input}" {output}'}]
    cfg = tomllib.loads(verbs.resolve("check", {"target": "dsd2pcm", "args": "--filter pysacd"})["suite"])
    assert cfg["device"][0]["args"] == "--filter pysacd"
    with pytest.raises(UserError, match="--args goes with a preset"):
        verbs.resolve("check", {"target": "x", "command": "x {input} {output}", "args": "-q"})


@pytest.mark.parametrize("target, word", [("nosuchtool", "unknown converter 'nosuchtool'"), ("sacd_extract", "does not convert DSD to PCM")])
def test_check_refuses_what_quick_refuses(target, word, capsys):
    assert cli.main(["check", target]) == 2
    assert word in capsys.readouterr().err


def test_check_plan_runs_nothing(tmp_path, monkeypatch, capsys):
    monkeypatch.chdir(tmp_path)
    assert cli.main(["check", "reference", "--plan", "-o", "rep"]) == 0
    out = capsys.readouterr().out
    assert "Plan for dsd-measure check reference (nothing has been run)" in out
    assert "reference modulator" in out and "rep/comparison/index.html" in out
    assert not (tmp_path / "rep").exists()


def test_check_file_is_the_content_analysis(tmp_path, monkeypatch, capsys):
    monkeypatch.chdir(tmp_path)
    f = tone(tmp_path / "a.wav", -20)
    job = verbs.resolve("check", {"target": f})
    assert job["kind"] == "content" and job["files"] == [f]
    assert cli.main(["check", f, "--plan"]) == 0
    assert "nothing has been run" in capsys.readouterr().out
    assert cli.main(["check", f]) == 0
    out = capsys.readouterr().out
    assert "a.wav: WAV, 1 ch, 48000 Hz" in out and "integrated loudness -2" in out
    assert "Side by side" not in out and list(tmp_path.iterdir()) == [tmp_path / "a.wav"]
    assert cli.main(["dr", f]) == 0
    assert capsys.readouterr().out in out  # the figures `dr` prints
    assert cli.main(["check", f, "-o", "figs"]) == 0
    saved = json.loads((tmp_path / "figs" / "content.json").read_text(encoding="utf-8"))
    assert saved["files"][0]["file"] == "a.wav" and saved["files"][0]["integrated_lufs"] == pytest.approx(-23.01, abs=0.1)


def test_check_missing_file_says_so(tmp_path, monkeypatch, capsys):
    monkeypatch.chdir(tmp_path)
    assert cli.main(["check", "nothing.wav"]) == 2
    assert "nothing.wav: no such file" in capsys.readouterr().err


# ---------------------------------------------------------------- compare

def test_compare_converters_is_one_suite_of_class_a_devices():
    job = verbs.resolve("compare", {"items": ["ffmpeg", "reference", "dsd2pcm:--filter pysacd", "mine=my tool {input} {output}",
                                              "reference@176400"], "profile": "full"})
    assert job["kind"] == "suite"
    cfg = tomllib.loads(job["suite"])
    assert cfg["suite"]["profile"] == "full" and cfg["suite"]["out"] == "report"
    assert cfg["device"] == [
        {"name": "ffmpeg", "adapter": "ffmpeg", "class": "A"},
        {"name": "reference decoder", "adapter": "reference", "class": "A", "out_rate": 352800},
        {"name": "dsd2pcm --filter pysacd", "adapter": "dsd2pcm", "class": "A", "args": "--filter pysacd"},
        {"name": "mine", "adapter": "cli", "class": "A", "command": "my tool {input} {output}"},
        {"name": "reference decoder 176.4 kHz", "adapter": "reference", "class": "A", "out_rate": 176400},
    ]


def test_compare_plan_lists_both_devices_and_the_comparison(tmp_path, monkeypatch, capsys):
    monkeypatch.chdir(tmp_path)
    assert cli.main(["compare", "reference", "mine=mytool --in {input} --out {output}", "--plan", "-o", "rep"]) == 0
    out = capsys.readouterr().out
    assert "Device 1: reference decoder" in out and "Device 2: mine" in out
    assert "rep/comparison/index.html" in out and "nothing has been run" in out
    assert not (tmp_path / "rep").exists()


@pytest.mark.parametrize("items, word", [
    (["ffmpeg", "nosuchtool"], "unknown converter 'nosuchtool'"),
    (["ffmpeg", "sacd_extract"], "does not convert DSD to PCM"),
    (["ffmpeg", "=x {input} {output}"], "give the converter a name"),
    (["a.wav", "ffmpeg"], "'a.wav' is not a DSD file"),
    (["ffmpeg", "a.dsf"], "got a mix it cannot read"),
    (["a.dsf", "ffmpeg", "b.dsf"], "got a mix it cannot read"),
    (["a.dsf", "reference"], "needs a decoder that is not the reference"),
])
def test_compare_refuses_what_it_cannot_read(items, word):
    with pytest.raises(UserError, match="(?s).*" + word):
        verbs.resolve("compare", {"items": items})


def test_compare_dsd_file_and_decoders_is_the_null_test(tmp_path, monkeypatch, capsys):
    monkeypatch.chdir(tmp_path)
    job = verbs.resolve("compare", {"items": ["track.dsf", "ffmpeg"]})
    assert (job["kind"], job["file"], job["devices"]) == ("null", "track.dsf", ["reference", "ffmpeg"])
    job = verbs.resolve("compare", {"items": ["track.DFF", "reference@176400", "dsd2pcm"]})
    assert job["devices"] == ["reference@176400", "dsd2pcm"]
    calls = []

    def fake(source, devices, opts, out, suite_devices=None, keep_work=False, log=print):
        calls.append((source, devices, str(out), keep_work))
        return {"untrustworthy": len(calls) > 1}

    monkeypatch.setattr("dsd_measure.nulltest.run.run_null", fake)
    assert cli.main(["compare", "track.dsf", "ffmpeg", "--plan"]) == 0
    assert "Null test on track.dsf" in capsys.readouterr().out and not calls
    assert cli.main(["compare", "track.dsf", "ffmpeg"]) == 0
    assert calls == [("track.dsf", ["reference", "ffmpeg"], "null-report", False)]
    # as for `null`: a pair whose alignment cannot be trusted is exit status 1
    assert cli.main(["compare", "track.dsf", "ffmpeg", "-o", "n2"]) == 1
    assert calls[1][2] == "n2"


def test_compare_files_puts_their_figures_side_by_side(tmp_path, monkeypatch, capsys):
    monkeypatch.chdir(tmp_path)
    a, b = tone(tmp_path / "a.wav", -20), tone(tmp_path / "b.wav", -26)
    assert cli.main(["compare", a, b, "-o", "figs"]) == 0
    out = capsys.readouterr().out
    assert "a.wav: WAV" in out and "b.wav: WAV" in out and "Side by side" in out
    row = next(line for line in out.splitlines() if line.strip().startswith("integrated loudness") and "(" in line)
    assert re.search(r"\((-5\.9|-6\.0)\d\)", row), row
    assert "not of a converter" in out
    saved = json.loads((tmp_path / "figs" / "content.json").read_text(encoding="utf-8"))
    assert [f["file"] for f in saved["files"]] == ["a.wav", "b.wav"]


def test_quick_is_unchanged_by_the_shared_builder(tmp_path, monkeypatch, capsys):
    monkeypatch.chdir(tmp_path)
    assert cli.main(["quick", "reference", "--plan", "-o", "rep"]) == 0
    out = capsys.readouterr().out
    assert "Plan for dsd-measure quick reference" in out and "Suite: quick: reference chain" in out


# ---------------------------------------------------------------- pure builders (no measurement)

def _suite(text):
    return tomllib.loads(text)


def test_content_table_shows_difference_from_first_file():
    a = {"dr": 10, "integrated_lufs": -14.0, "true_peak_dbtp": -1.0, "clipped_runs": 0}
    b = {"dr": 12, "integrated_lufs": -16.5, "true_peak_dbtp": None, "clipped_runs": 3}
    out = verbs.content_table([a, b])
    rows = {label: line for _, label, _ in verbs.CONTENT_ROWS for line in out.splitlines() if line.startswith(f"  {label} ")}
    assert "10   12 (+2)" in rows["DR"]
    assert "-14.0 LUFS   -16.5 LUFS (-2.50)" in rows["integrated loudness"]
    assert "-1.0 dBTP   n/a" in rows["true peak"]  # a missing figure gives no difference
    assert "0   3 (+3)" in rows["clipped runs"]
    assert "n/a   n/a" in rows["PLR"]
    assert out.splitlines()[-1].startswith("These are figures of the files")


def test_compare_device_lines_for_each_item_form():
    job = verbs.resolve("compare", {"items": ["reference@176400", "mytool=mytool {input} {output}", "ffmpeg:-af x"]})
    devs = _suite(job["suite"])["device"]
    assert devs[0] == {"name": "reference decoder 176.4 kHz", "adapter": "reference", "class": "A", "out_rate": 176400}
    assert devs[1]["name"] == "mytool" and devs[1]["adapter"] == "cli" and devs[1]["command"] == "mytool {input} {output}"
    assert devs[2]["adapter"] == "ffmpeg" and devs[2]["args"] == "-af x" and devs[2]["name"] == "ffmpeg -af x"


def test_compare_plain_reference_defaults_to_352800():
    devs = _suite(verbs.resolve("compare", {"items": ["reference", "ffmpeg"]})["suite"])["device"]
    assert devs[0]["name"] == "reference decoder" and devs[0]["out_rate"] == 352800
    assert "args" not in devs[1]


def test_compare_refuses_an_unknown_converter_and_lists_the_forms():
    with pytest.raises(UserError, match="unknown converter 'nosuchtool'.*NAME=COMMAND"):
        verbs.resolve("compare", {"items": ["reference", "nosuchtool"]})


def test_one_device_suite_with_command_and_with_args():
    text = verbs.one_device_suite("mytool", command="mytool {input} {output}", klass="B", profile="standard", out="o", label="check")
    s = _suite(text)
    assert s["suite"] == {"name": "check: mytool", "profile": "standard", "out": "o"}
    assert s["device"][0] == {"name": "mytool", "adapter": "cli", "class": "B", "command": "mytool {input} {output}"}
    s = _suite(verbs.one_device_suite("ffmpeg", args="-af x"))
    assert s["device"][0]["adapter"] == "ffmpeg" and s["device"][0]["args"] == "-af x"
    with pytest.raises(UserError, match="--args goes with a preset"):
        verbs.one_device_suite("mytool", command="mytool {input} {output}", args="-x")


def test_is_file_name_goes_by_the_suffix_only():
    assert verbs.is_file_name("missing/Song.DSF") and verbs.is_file_name("a.wav")
    assert not verbs.is_file_name("ffmpeg") and not verbs.is_file_name("a.txt")
