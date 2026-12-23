"""The oracle harness for the numeric port (issue 268): same input twice agrees; a drifted vector fails."""
import importlib.util
import json
from pathlib import Path

import numpy as np

_spec = importlib.util.spec_from_file_location("oracle", Path(__file__).resolve().parents[1] / "scripts" / "oracle.py")
oracle = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(oracle)


def test_record_twice_compares_clean_and_drift_is_caught(tmp_path):
    a, b = tmp_path / "a", tmp_path / "b"
    oracle.record(a)
    oracle.record(b)
    assert oracle.compare(a, b)
    z = dict(np.load(b / "spectrum.npz"))
    z["power"] = z["power"] * (1 + 1e-9)          # beyond 1e-12: must fail
    np.savez(b / "spectrum.npz", **z)
    assert not oracle.compare(a, b)
    assert json.loads((a / "manifest.json").read_text(encoding="utf-8"))["stages"]["modulator"]["bits"]["class"] == "exact"


def test_exact_class_rejects_one_bit(tmp_path):
    ref = np.array([1, -1, 1], dtype=np.int8)
    assert oracle._check("exact", ref, ref.copy()) == ""
    assert oracle._check("exact", ref, np.array([1, -1, -1], dtype=np.int8))
    assert oracle._check("db_level", np.array([-100.0]), np.array([-100.0 + 2e-9]))
    assert oracle._check("db_level", np.array([-100.0]), np.array([-100.0 + 5e-10])) == ""
