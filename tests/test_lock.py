"""The dependency lock: pyproject pins, the shipped lock data, the report records and the install-route check; the data files the Rust port copies."""

import json
import re
import sys
import tomllib
from pathlib import Path

import pytest

from dsd_measure import lockstate

ROOT = Path(__file__).resolve().parents[1]
LOCK = (ROOT / "requirements.lock").read_text(encoding="utf-8")


def lock_info():
    sys.path.insert(0, str(ROOT / "scripts"))
    try:
        import lockinfo
    finally:
        sys.path.pop(0)
    return lockinfo.parse(LOCK), lockinfo


def test_pyproject_pins_equal_the_lock():
    info, lockinfo = lock_info()
    deps = tomllib.loads((ROOT / "pyproject.toml").read_text(encoding="utf-8"))["project"]["dependencies"]
    assert sorted(deps) == sorted(lockinfo.pins(info))


def test_shipped_lock_data_equals_the_lock():
    info, _ = lock_info()
    shipped = json.loads((ROOT / "src/dsd_measure/data/locked.json").read_text(encoding="utf-8"))
    assert shipped == info, "run: python3 scripts/lockinfo.py --write src/dsd_measure/data/locked.json"


# Here and not in a file of its own: CI runs this file for a change of rust/ alone too ("Docs tests" in the lab's ci.yml).
@pytest.mark.skipif(not (ROOT / "rust").is_dir(), reason="the Rust port is not in this tree")
def test_data_files_of_the_rust_port_equal_the_python_ones():
    copies = sorted((ROOT / "rust" / "crates").glob("*/data/*.json"))
    assert {"chain_range.json", "multitone32.json"} <= {c.name for c in copies}
    for copy in copies:
        original = ROOT / "src/dsd_measure/data" / copy.name
        assert original.is_file(), f"{copy.relative_to(ROOT)} has no original in src/dsd_measure/data"
        same = copy.read_bytes() == original.read_bytes()
        assert same, f"run: cp {original.relative_to(ROOT)} {copy.relative_to(ROOT)}"


def test_every_wheel_of_the_numeric_packages_is_hashed():
    for pkg in ("numpy", "scipy", "matplotlib"):
        blocks = re.findall(rf"^{pkg}==[^\n]*(?:\n    [^\n]*)*", LOCK, re.M)
        assert blocks and all("--hash=sha256:" in b for b in blocks)


@pytest.mark.parametrize("py,want", [((3, 11), "2.4.6"), ((3, 12), "2.5.5"), ((3, 14), "2.5.5")])
def test_locked_version_picks_by_python(py, want):
    assert lockstate.locked_version(lockstate.load()["numpy"], py) == want


def test_numeric_stack_words():
    locked = lockstate.load()
    py = (3, 14)
    good = {"numpy": "2.5.5", "scipy": "1.18.1", "matplotlib": "3.11.2"}
    assert lockstate.numeric_stack(good, locked, py) == "locked"
    bad = dict(good, numpy="2.3.0")
    assert lockstate.numeric_stack(bad, locked, py) == "not the locked versions: numpy 2.3.0 (locked 2.5.5)"


def test_installed_stack_in_the_test_environment_is_reported():
    from dsd_measure.run import versions
    v = versions()
    assert v["numeric_stack"].startswith(("locked", "not the locked versions"))
    assert v["numpy"] and v["scipy"]


def test_lockinfo_refuses_a_marker_it_does_not_know():
    _, lockinfo = lock_info()
    with pytest.raises(SystemExit):
        lockinfo.parse("numpy==2.0.0 ; sys_platform == 'win32' \\\nscipy==1 \\\nmatplotlib==1 \\\n")


def test_install_route_check_is_wired_into_ci():
    script = (ROOT / "scripts/check-install-routes.sh").read_text(encoding="utf-8")
    assert "--require-hashes" in script and "--no-deps" in script and "stimuli --write" in script and "cmp -s" in script
    wf = (ROOT / ".github/workflows/gate-selftest.yml").read_text(encoding="utf-8")
    assert "scripts/check-install-routes.sh" in wf


def test_gate_action_still_installs_from_the_lock():
    a = (ROOT / ".github/actions/gate/action.yml").read_text(encoding="utf-8")
    assert "--require-hashes" in a and "requirements.lock" in a and "--no-deps" in a


def test_the_lock_records_how_it_was_made():
    head = "\n".join(LOCK.splitlines()[:3])
    assert "uv pip compile pyproject.toml --universal --generate-hashes" in head
    assert "--require-hashes" in head


def _tiny_wheel(dirpath):
    import base64
    import hashlib
    import zipfile
    name = "tinypkg-1.0-py3-none-any.whl"
    files = {"tinypkg/__init__.py": b"VALUE = 1\n",
             "tinypkg-1.0.dist-info/METADATA": b"Metadata-Version: 2.1\nName: tinypkg\nVersion: 1.0\n",
             "tinypkg-1.0.dist-info/WHEEL": b"Wheel-Version: 1.0\nGenerator: test\nRoot-Is-Purelib: true\nTag: py3-none-any\n"}
    rec = "".join(f"{n},sha256={base64.urlsafe_b64encode(hashlib.sha256(b).digest()).rstrip(b'=').decode()},{len(b)}\n"
                  for n, b in files.items()) + "tinypkg-1.0.dist-info/RECORD,,\n"
    with zipfile.ZipFile(dirpath / name, "w") as z:
        for n, b in files.items():
            z.writestr(n, b)
        z.writestr("tinypkg-1.0.dist-info/RECORD", rec)
    return dirpath / name, hashlib.sha256((dirpath / name).read_bytes()).hexdigest()


def _pip_install(tmp_path, digest):
    import subprocess
    req = tmp_path / "req.txt"
    req.write_text(f"tinypkg==1.0 \\\n    --hash=sha256:{digest}\n", encoding="utf-8")
    return subprocess.run([sys.executable, "-m", "pip", "install", "--no-index", "--find-links", str(tmp_path),
                           "--require-hashes", "--disable-pip-version-check", "--target", str(tmp_path / "site"),
                           "-r", str(req)], capture_output=True, text=True)


def test_install_with_a_tampered_hash_fails(tmp_path):
    """The way both install routes install (--require-hashes): the right hash installs, one changed digit does not."""
    _, digest = _tiny_wheel(tmp_path)
    ok = _pip_install(tmp_path, digest)
    assert ok.returncode == 0, ok.stderr
    assert (tmp_path / "site" / "tinypkg" / "__init__.py").exists()
    bad_digest = ("0" if digest[0] != "0" else "1") + digest[1:]
    bad = _pip_install(tmp_path, bad_digest)
    assert bad.returncode != 0
    assert "do not match the hashes" in (bad.stderr + bad.stdout).lower()


def test_every_route_installs_with_require_hashes():
    action = (ROOT / ".github/actions/gate/action.yml").read_text(encoding="utf-8")
    script = (ROOT / "scripts/check-install-routes.sh").read_text(encoding="utf-8")
    install = (ROOT / "docs/install.md").read_text(encoding="utf-8")
    for name, text in (("action", action), ("route check", script), ("install page", install)):
        assert "--require-hashes -r" in text and "requirements.lock" in text, name
