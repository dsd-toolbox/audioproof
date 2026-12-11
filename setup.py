"""Optional prebuilt C core.

A plain build (``pip install .``, an sdist, a pure wheel) is unchanged: the core is compiled on first use.
With ``DSD_MEASURE_PREBUILT=1`` the build compiles ``csrc/dsm.c`` with the same flags into
``dsd_measure/_prebuilt/`` and the wheel becomes a platform wheel (``py3-none-<platform>``: the core is a plain
shared object, not a Python extension, so one wheel serves every Python 3.11 and newer).
``DSD_MEASURE_PLAT`` sets the platform tag (for example ``manylinux_2_28_x86_64``); see scripts/build-wheel.sh.
"""
import importlib.util
import os
import subprocess
from pathlib import Path

from setuptools import setup
from setuptools.command.build_py import build_py

PREBUILT = os.environ.get("DSD_MEASURE_PREBUILT") == "1"
HERE = Path(__file__).resolve().parent


def _core():
    spec = importlib.util.spec_from_file_location("_dsd_core", HERE / "src" / "dsd_measure" / "_core.py")
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


class BuildPy(build_py):
    def run(self):
        super().run()
        if not PREBUILT:
            return
        core = _core()
        src = HERE / "src" / "dsd_measure" / "csrc" / "dsm.c"
        out = Path(self.build_lib) / "dsd_measure" / "_prebuilt"
        out.mkdir(parents=True, exist_ok=True)
        target = out / f"dsm_{core.tag(src, core.CFLAGS)}.so"
        subprocess.run([os.environ.get("CC", "cc"), *core.CFLAGS, str(src), "-o", str(target)], check=True)
        os.chmod(target, 0o755)


cmdclass = {"build_py": BuildPy}
extra = {}
if PREBUILT:
    from setuptools.dist import Distribution

    class PlatDist(Distribution):
        def has_ext_modules(self):
            return True

    extra["distclass"] = PlatDist
    try:
        from wheel.bdist_wheel import bdist_wheel
    except ImportError:  # setuptools 77 vendors it
        from setuptools.command.bdist_wheel import bdist_wheel

    class Wheel(bdist_wheel):
        def get_tag(self):
            plat = os.environ.get("DSD_MEASURE_PLAT")
            _, _, p = super().get_tag()
            return "py3", "none", (plat or p)

    cmdclass["bdist_wheel"] = Wheel

setup(cmdclass=cmdclass, **extra)
