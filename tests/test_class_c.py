"""Class C: a device with DSD in and DSD out (rate conversion)."""

from dsd_measure.adapters import RateConverter, make_adapter
from dsd_measure.plan import TESTS, applies, device_facts, tests_for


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
    assert "stability" not in tests_for("C")  # a class B only test
    assert "rate_null" in tests_for("C")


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
