"""Class C: a device with DSD in and DSD out (rate conversion)."""

from dsd_measure import plan
from dsd_measure.adapters import RateConverter, make_adapter
from dsd_measure.plan import TESTS, applies, device_facts


def test_class_c_adapter_from_suite_table():
    a = make_adapter({"class": "C", "name": "conv", "adapter": "reference", "target_rate": 11289600})
    assert isinstance(a, RateConverter)
    assert a.device_class == "C" and a.klass == "A"  # analysed like class A, reported as class C
    assert a.target_rate == 11289600


def test_class_c_runs_class_a_tests_and_its_own_null():
    assert applies("rate_null", "C")
    assert not applies("rate_null", "A") and not applies("rate_null", "B")
    for t in TESTS:
        if "A" in TESTS[t]["klass"]:
            assert applies(t, "C"), t
    assert "stability" not in plan.tests_for("C")  # a class B only test
    assert "rate_null" in plan.tests_for("C")


def test_class_c_facts():
    f = device_facts(make_adapter({"class": "C", "name": "conv"}))
    assert f["class"] == "C" and f["kind"] == "DSD to DSD rate converter"
    assert f["target_rate"] == 11289600


def test_class_c_command_needs_dsf_output(tmp_path):
    a = make_adapter({"class": "C", "name": "conv", "adapter": "cli", "command": "true {input} {output}", "workdir": str(tmp_path)})
    import numpy as np
    import pytest
    with pytest.raises(RuntimeError, match="wrote no file"):
        a.dsd_to_dsd(np.ones(64, dtype=np.int8), 2822400)


def test_class_c_cli_needs_a_command():
    import pytest

    from dsd_measure.errors import UserError
    with pytest.raises(UserError, match="needs a command"):
        make_adapter({"class": "C", "name": "conv", "adapter": "cli"})


def test_class_c_reference_refuses_a_command():
    import pytest

    from dsd_measure.errors import UserError
    with pytest.raises(UserError, match="adapter = \"cli\""):
        make_adapter({"class": "C", "name": "conv", "adapter": "reference", "command": "conv {input} {output}"})


def _floor_entry():
    return {"thdn_db": -100.0, "thd_db": -100.0, "sinad_db": 100.0, "dr_a_db": 120.0, "noise_a_dbfs": -120.0,
            "thdn_a_db": -100.0}


def test_class_c_conclusion_cites_the_chain_floor():
    from dsd_measure import conclusions as C
    from dsd_measure.floor import flags, limit_for
    floor = {"chain": _floor_entry(), "decoder_alone": {**_floor_entry(), "sinad_db": 50.0, "thdn_db": -50.0,
                                                          "thd_db": -50.0}, "margin_db": 6.0, "dsd_rate": 2822400}
    M = {"device_class": "C", "reference_floor": floor,
         "tone_0dbsacd": {"sinad_db": 99.0, "thdn_db": -99.0, "thd_db": -99.0, "thdn_a_db": -99.0}}
    assert limit_for("C", floor) is floor["chain"]
    assert "sinad" in flags("C", M)
    c = C._limits(M)
    paths = [e["metric"] for e in c["evidence"]]
    assert any(p.startswith("reference_floor.chain.") for p in paths)
    assert not any(p.startswith("reference_floor.decoder_alone.") for p in paths)


def test_class_c_tone_peak_uses_the_design_floor():
    from dsd_measure.floor import flags
    ch = _floor_entry()
    floor = {"chain": ch, "decoder_alone": {**ch, "peak": {"sinad_db": 10.0}}, "margin_db": 6.0}
    M = {"reference_floor": floor, "tone_peak": {"sinad_db": 95.0, "design_floor": {"sinad_db": 96.0}}}
    assert "peak_sinad" in flags("C", M)


def test_class_c_command_summary_says_dsd_out():
    from dsd_measure.plan import measured_summary
    m = {"device": {"name": "conv", "class": "C", "kind": "DSD to DSD rate converter", "adapter": "cli",
                    "command": "conv a b", "command_template": "conv {input} {output}", "dsd_rate": 2822400,
                    "target_rate": 11289600},
         "profile": "quick", "date": "2026-01-01", "generator": "test", "out_rate_hz": 352800, "in_rate_hz": 88200, "gain_db": 0, "floor": None}
    text = " ".join(t for _, t in measured_summary(m)[:1])
    assert "{output} the DSF the tool writes" in text
    assert "out: DSD at 11289600" in text and "decoded by the reference decoder" in text
    assert "WAV the tool writes" not in text


def test_class_c_import_adapter_from_suite_table(tmp_path):
    from dsd_measure.adapters import ImportRateConverter
    a = make_adapter({"class": "C", "name": "files", "adapter": "import", "directory": str(tmp_path), "target_rate": 5644800})
    assert isinstance(a, ImportRateConverter)
    assert a.device_class == "C" and a.target_rate == 5644800


def test_class_c_import_adapter_missing_file_is_named(tmp_path):
    import pytest

    from dsd_measure.adapters import ImportRateConverter
    a = ImportRateConverter("files", str(tmp_path))
    a.current = "rate_null"
    with pytest.raises(FileNotFoundError, match="rate_null.dsf"):
        a.dsd_to_dsd([0, 1], 2822400)


def test_quick_class_c_suites():
    import pytest

    from dsd_measure import verbs
    from dsd_measure.errors import UserError
    ref = verbs.one_device_suite("reference", klass="C")
    assert 'adapter = "reference"' in ref and 'class = "C"' in ref and "command" not in ref
    cmd = verbs.one_device_suite("mytool", command="mytool {input} {output}", klass="C")
    assert 'adapter = "cli"' in cmd and 'class = "C"' in cmd and "mytool {input} {output}" in cmd
    with pytest.raises(UserError, match="--command"):
        verbs.one_device_suite("ffmpeg", klass="C")
    with pytest.raises(UserError):
        verbs.one_device_suite("reference", command="x {input} {output}", klass="C")



def _write_bits(path, rate, n=4096):
    import numpy as np

    from dsd_measure.dsf import write_dsf
    bits = (np.arange(n) % 3 == 0).astype(np.uint8)
    write_dsf(path, bits, rate)
    return bits


def test_class_c_import_adapter_reads_the_file_and_logs_its_hash(tmp_path):
    from dsd_measure.adapters import ImportRateConverter
    _write_bits(tmp_path / "rate_null.dsf", 5644800)
    a = ImportRateConverter("files", str(tmp_path), target_rate=5644800)
    a.current = "rate_null"
    out, rate = a.dsd_to_dsd([0, 1], 2822400)
    assert rate == 5644800 and len(out) >= 4096
    assert len(a.log) == 1 and len(a.log[0]["output_sha256"]) == 64 and a.log[0]["rate"] == 5644800
    assert a.describe()["command"] == "produced elsewhere"
    assert a.tool_versions()["program"] == "produced elsewhere"


def test_class_c_import_adapter_refuses_a_file_at_another_rate(tmp_path):
    import pytest

    from dsd_measure.adapters import ImportRateConverter
    _write_bits(tmp_path / "rate_null.dsf", 2822400)
    a = ImportRateConverter("files", str(tmp_path), target_rate=5644800)
    a.current = "rate_null"
    with pytest.raises(RuntimeError, match="2822400 Hz, but target_rate is 5644800 Hz"):
        a.dsd_to_dsd([0, 1], 2822400)


def test_class_c_signal_set_manifest_says_class_c(tmp_path):
    from dsd_measure.adapters import write_signal_set
    m = write_signal_set(tmp_path, "C", "quick", only=["polarity"])
    assert m["class"] == "C" and m["files"]
    assert all(f["feeds"] == "DSD, to a class C device" for f in m["files"])
    assert 'class = "C"' in m["how"] and "<tag>.dsf" in m["how"]
