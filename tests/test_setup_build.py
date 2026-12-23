"""setup.py: the optional prebuilt C core (DSD_MEASURE_PREBUILT=1) is built with the core's own flags into a file
named by the core's tag; a plain build adds nothing. A stand-in compiler records its arguments, so no C is compiled."""
import os
import stat
import subprocess
import sys
from pathlib import Path

import pytest

from dsd_measure import _core

pytest.importorskip("setuptools")
ROOT = Path(__file__).resolve().parent.parent
SRC = ROOT / "src" / "dsd_measure" / "csrc" / "dsm.c"
pytestmark = pytest.mark.skipif(not (ROOT / "setup.py").is_file() or not SRC.is_file(),
                                reason="needs a development checkout")


def _fake_cc(tmp_path):
    cc = tmp_path / "fakecc"
    cc.write_text('#!/bin/sh\nprintf "%s\\n" "$@" > "$FAKECC_LOG"\n'
                  'while [ $# -gt 0 ]; do [ "$1" = -o ] && out="$2"; shift; done\n'
                  'echo core > "$out"\n', encoding="utf-8")
    cc.chmod(cc.stat().st_mode | stat.S_IXUSR)
    return cc


def _build(tmp_path, prebuilt):
    lib = tmp_path / "lib"
    env = {k: v for k, v in os.environ.items() if not k.startswith("DSD_MEASURE_")}
    env.update(CC=str(_fake_cc(tmp_path)), FAKECC_LOG=str(tmp_path / "cc.log"))
    if prebuilt:
        env["DSD_MEASURE_PREBUILT"] = "1"
    subprocess.run([sys.executable, "setup.py", "-q", "build_py", "--build-lib", str(lib)],
                   cwd=ROOT, env=env, check=True, capture_output=True, timeout=300)
    return lib / "dsd_measure" / "_prebuilt"


def test_a_plain_build_compiles_nothing(tmp_path):
    assert not _build(tmp_path, prebuilt=False).exists()
    assert not (tmp_path / "cc.log").exists()


def test_a_prebuilt_build_names_the_core_by_its_tag_and_uses_the_core_flags(tmp_path):
    pre = _build(tmp_path, prebuilt=True)
    target = pre / f"dsm_{_core.tag(SRC, _core.CFLAGS)}.so"
    assert [p.name for p in pre.iterdir()] == [target.name]
    assert target.stat().st_mode & 0o777 == 0o755
    args = (tmp_path / "cc.log").read_text(encoding="utf-8").split()
    assert args[:len(_core.CFLAGS)] == _core.CFLAGS
    assert args[-3:] == [str(SRC), "-o", str(target)]
