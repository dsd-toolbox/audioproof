"""Sanitizer / valgrind run of csrc/dsm.c (candidate gate row 11i).

    python3 tests/csan/run.py asan        # driver + encode tests with the core built with ASan and UBSan
    python3 tests/csan/run.py valgrind    # driver under valgrind memcheck (--error-exitcode=1)

The driver is fed an NTF from ``design_ntf`` and a short test signal; its bits must equal the
bits of the normal build (``encode._modulate``). Any sanitizer or valgrind report fails the run.
"""
import os
import shutil
import struct
import subprocess
import sys
import tempfile
from pathlib import Path

import numpy as np

ROOT = Path(__file__).resolve().parents[2]
SRC = ROOT / "src" / "dsd_measure" / "csrc" / "dsm.c"
DRIVER = Path(__file__).with_name("dsm_driver.c")
SAN = ["-fsanitize=address,undefined", "-fno-sanitize-recover=all", "-fno-omit-frame-pointer"]


def asan_runtime():
    """Path of the real libasan runtime. `cc -print-file-name=libasan.so` can name a short linker-script stub, which LD_PRELOAD cannot load."""
    def ask(name):
        out = subprocess.run(["cc", f"-print-file-name={name}"], capture_output=True, text=True).stdout.strip()
        return out if os.path.isabs(out) and os.path.exists(out) else ""
    for name in ["libasan.so"] + [f"libasan.so.{n}" for n in range(12, 5, -1)]:
        p = ask(name)
        if p:
            real = os.path.realpath(p)
            with open(real, "rb") as f:
                if f.read(4) == b"\x7fELF":
                    return real
    return ""


def cxx_runtime():
    """Path of libstdc++, or "". ASan's interceptor for __cxa_throw is looked up when the runtime starts; when libstdc++ is not
    loaded yet (a C++ extension of a wheel loads it later) the first C++ exception dies with
    `CHECK failed: asan_interceptors.cpp: real___cxa_throw != 0`. Preloading it after libasan avoids that."""
    out = subprocess.run(["cc", "-print-file-name=libstdc++.so.6"], capture_output=True, text=True).stdout.strip()
    return os.path.realpath(out) if os.path.isabs(out) and os.path.exists(out) else ""


def fail(msg):
    print("FAIL:", msg)
    sys.exit(1)


def make_input(path, order=8, hinf=1.3, n=300_003, block=65_537):
    from dsd_measure import encode
    b, a = encode.design_ntf(order, hinf)
    t = np.arange(n)
    u = 0.5 * np.sin(2 * np.pi * 1000 / (44100 * 64) * t) + 0.1 * np.sin(2 * np.pi * 19000 / (44100 * 64) * t)
    with open(path, "wb") as f:
        f.write(struct.pack("<iqq", order, n, block))
        for arr in (b, a, u):
            f.write(np.ascontiguousarray(arr, dtype="<f8").tobytes())
    # the reference bits: the normal build, same blocks, state carried
    state = (np.zeros(order), np.zeros(order))
    bits, wmax = np.empty(n, dtype=np.int8), 0.0
    for s in range(0, n, block):
        _, _, wmax = encode._modulate(u[s:s + block], b, a, state=state, wmax0=wmax, v=bits[s:s + block])
    return bits


def need_sanitizer_libs(tmp):
    """Link a trivial program with the sanitizers; fail with a clear line when the image lacks libasan or libubsan."""
    probe = tmp / "probe.c"
    probe.write_text("int main(void) { return 0; }\n", encoding="utf-8")
    r = subprocess.run(["cc", *SAN, str(probe), "-o", str(tmp / "probe")], capture_output=True, text=True)
    if r.returncode:
        print(r.stderr)
        fail("cannot link with -fsanitize=address,undefined: use a build environment that provides libasan and libubsan")


def build_driver(out, flags):
    subprocess.run(["cc", "-O1", "-g", "-std=c99", "-Wall", "-Wextra", "-Werror", *flags,
                    str(DRIVER), str(SRC), "-o", str(out), "-lm"], check=True)


def check_bits(out, want):
    got = np.fromfile(out, dtype=np.int8)
    if got.shape != want.shape or not np.array_equal(got, want):
        fail("bits differ from the normal build")


def asan(tmp):
    need_sanitizer_libs(tmp)
    inp, out = tmp / "in.bin", tmp / "out.bin"
    want = make_input(inp)
    exe = tmp / "dsm_asan"
    build_driver(exe, SAN)
    env = dict(os.environ, ASAN_OPTIONS="detect_leaks=1:halt_on_error=1:abort_on_error=0",
               UBSAN_OPTIONS="print_stacktrace=1:halt_on_error=1")
    r = subprocess.run([str(exe), str(inp), str(out)], env=env)
    if r.returncode:
        fail(f"driver under ASan/UBSan exited {r.returncode}")
    check_bits(out, want)
    print("driver: ASan/UBSan clean, bits equal the normal build")

    # the encode tests and a short encode, with the core the library loads built with the sanitizers
    lib = asan_runtime()
    if not lib:
        fail("libasan runtime not found: the image needs libasan and libubsan (gate.Containerfile)")
    # A private XDG_CACHE_HOME keeps the sanitized core out of the user's cache. DSD_MEASURE_CACHE_DIR must stay unset:
    # it overrides XDG_CACHE_HOME, and tests/test_hardening.py checks that XDG_CACHE_HOME is followed.
    env = {k: v for k, v in os.environ.items() if k != "DSD_MEASURE_CACHE_DIR"}
    env.update(LD_PRELOAD=":".join(p for p in (lib, cxx_runtime()) if p), ASAN_OPTIONS="detect_leaks=0:halt_on_error=1",
               UBSAN_OPTIONS="print_stacktrace=1:halt_on_error=1",
               XDG_CACHE_HOME=str(tmp / "cache"), DSD_MEASURE_NO_CACHE="1", DSM_SAN_FLAGS=" ".join(SAN))
    code = ("import os, sys\n"
            "from dsd_measure import encode\n"
            "from dsd_measure import _core\n"
            "san = os.environ['DSM_SAN_FLAGS'].split()\n"
            "encode.CFLAGS += san\n"
            "_core.CFLAGS += san  # tests/test_hardening.py checks that both lists are equal\n"
            "import numpy as np, pytest\n"
            "x = 0.5 * np.sin(2 * np.pi * 1000 * np.arange(4410) / 44100)\n"
            "bits, info = encode.encode(x, 44100)\n"
            "assert len(bits) == 4410 * 64 and info['overload_samples'] == 0, info\n"
            "print('short encode ok', info['ntf'])\n"
            "sys.exit(pytest.main(['-v', '-s', '-x', '-p', 'no:cacheprovider', 'tests/test_stream.py', 'tests/test_hardening.py']))\n")
    # pytest runs with -s: its own capture would swallow an ASan report written just before the process exits.
    # stdout and stderr go through one pipe and are printed here, so a failure that dies before pytest
    # prints anything still leaves its message (and the runtime in use) in the log.
    r = subprocess.run([sys.executable, "-u", "-X", "faulthandler", "-c", code], cwd=ROOT, env=env,
                       stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, errors="replace")
    print(r.stdout, end="" if r.stdout.endswith("\n") else "\n")
    if r.returncode:
        print(report_head(r.stdout))
        try:
            rnd = Path("/proc/sys/vm/mmap_rnd_bits").read_text(encoding="utf-8").strip()
        except OSError:
            rnd = "n/a"
        print(f"preloaded runtime: {lib}; python: {sys.executable}; exit status: {r.returncode}; vm.mmap_rnd_bits: {rnd}")
        fail(f"encode run or tests under ASan/UBSan exited {r.returncode}")
    print("encode run and tests: ASan/UBSan clean")


def report_head(text, frames=14):
    """The first sanitizer report in `text`: its header line and the first stack frames.
    A CI log shows only the last lines, and a Python process makes a stack of 150 frames, so the
    header and the frames of our own code would scroll out of the log; this block is printed last."""
    lines = text.splitlines()
    keys = ("ERROR: AddressSanitizer", "runtime error:", "SUMMARY:", "Sanitizer:")
    out = [ln for ln in lines if any(k in ln for k in keys)][:6]
    for i, ln in enumerate(lines):
        if any(k in ln for k in keys[:2]):
            out += lines[i:i + 2 + frames]
            break
    out += [ln for ln in lines if "dsm.c" in ln or "csrc" in ln][:8]
    return "--- first sanitizer report ---\n" + ("\n".join(out) if out else "(no sanitizer report line in the output)") + "\n--- end ---"


def valgrind(tmp):
    vg = shutil.which("valgrind")
    if not vg:
        fail("valgrind is not in this image (use ci-dsdmeasure:2); the memcheck run cannot be skipped")
    inp, out = tmp / "in.bin", tmp / "out.bin"
    want = make_input(inp, n=60_011, block=8_191)
    exe = tmp / "dsm_vg"
    build_driver(exe, [])
    r = subprocess.run([vg, "--tool=memcheck", "--error-exitcode=1", "--leak-check=full",
                        "--errors-for-leak-kinds=definite,possible", str(exe), str(inp), str(out)])
    if r.returncode:
        fail(f"valgrind exited {r.returncode}")
    check_bits(out, want)
    print("valgrind memcheck clean, bits equal the normal build")


if __name__ == "__main__":
    if len(sys.argv) != 2 or sys.argv[1] not in ("asan", "valgrind"):
        sys.exit(__doc__)
    with tempfile.TemporaryDirectory() as t:
        {"asan": asan, "valgrind": valgrind}[sys.argv[1]](Path(t))
