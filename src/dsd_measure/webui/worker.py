"""Child process that runs one measurement through the library API (``run_suite``).

``python -m dsd_measure.webui.worker RUNDIR``: reads ``RUNDIR/spec.json`` (written by the server
from validated fields), writes a suite file, runs it and prints progress lines. It is a separate
process so a run can be cancelled by ending the process.
"""

import json
import os
import signal
import subprocess
import sys
import threading
import time
from pathlib import Path

from ..run import run_suite


def toml_value(v):
    if isinstance(v, (list, tuple)):
        return "[" + ", ".join(toml_value(x) for x in v) + "]"
    if isinstance(v, str):
        return json.dumps(v)  # JSON string escapes are valid TOML basic-string escapes
    return str(int(v))


def suite_text(spec):
    lines = ["[suite]", f"profile = {toml_value(spec['profile'])}"]
    for d in spec["devices"]:
        lines += ["", "[[device]]"] + [f"{k} = {toml_value(v)}" for k, v in d.items()]
    return "\n".join(lines) + "\n"


def analyse_files(rundir, spec):
    from ..fileanalysis import analyse_file, plot_spectra
    items, results = spec["files"], []
    for i, it in enumerate(items):
        print(f"analysing {it['name']}", flush=True)

        def progress(frac, text, i=i):
            print(f"PROGRESS {int(100 * (i + frac) / len(items))} 100 {text}", flush=True)

        res = analyse_file(it["path"], progress=progress, name=it["name"])
        (rundir / f"file{i}.json").write_text(json.dumps(res), encoding="utf-8")
        results.append(res)
    if all("spectrum" in r for r in results):
        (rundir / "spectrum.svg").write_text(plot_spectra(results), encoding="utf-8")
    (rundir / "analysis.done").write_text("ok", encoding="utf-8")


def apply_limits(spec):
    """Address-space limit from the server (POSIX); a worker that needs more fails instead of taking the machine."""
    limit = spec.get("memory_limit")
    if not limit:
        return
    try:
        import resource
        resource.setrlimit(resource.RLIMIT_AS, (int(limit), int(limit)))
    except (ImportError, ValueError, OSError):
        pass


def _windows_pid_gone(pid):
    """True when no process with this id is running. ``os.getppid`` on Windows keeps returning the id of the
    parent that started us even after it has ended (there is no re-parenting), so it cannot show the loss."""
    import ctypes
    k32 = ctypes.windll.kernel32
    k32.OpenProcess.restype = ctypes.c_void_p
    k32.OpenProcess.argtypes = [ctypes.c_uint32, ctypes.c_int, ctypes.c_uint32]
    k32.WaitForSingleObject.argtypes = [ctypes.c_void_p, ctypes.c_uint32]
    k32.CloseHandle.argtypes = [ctypes.c_void_p]
    handle = k32.OpenProcess(0x00100000, 0, pid)  # SYNCHRONIZE
    if not handle:
        return True
    try:
        return k32.WaitForSingleObject(handle, 0) == 0  # WAIT_OBJECT_0: the process has ended
    finally:
        k32.CloseHandle(handle)


def _parent_gone(parent, getppid):
    if os.name == "nt":
        return _windows_pid_gone(parent)
    return getppid() != parent


def watch_parent(interval=2.0, getppid=os.getppid, kill=None, gone=None):
    """End this process group if the server that started it is gone (it was killed, or its terminal closed)."""
    parent = getppid()
    gone = gone or (lambda: _parent_gone(parent, getppid))

    def loop():
        while True:
            time.sleep(interval)
            if gone():
                (kill or _kill_own_group)()
                return

    t = threading.Thread(target=loop, daemon=True)
    t.start()
    return t


def _kill_own_group():
    if hasattr(os, "killpg"):
        os.killpg(os.getpgrp(), signal.SIGKILL)
    elif os.name == "nt":  # the worker's own children first (the server's taskkill /T is gone with it)
        subprocess.run(["taskkill", "/F", "/T", "/PID", str(os.getpid())], capture_output=True, check=False)
    os._exit(1)


def failure_line(exc, what="the measurement stopped"):
    """One line for the run log: no traceback (it would show install paths). The engine's own user messages
    (``UserError``: a tool that is missing or cannot read the test files, a bad name) and the parser's refusals
    say what to do and are shown; any other error shows only its type."""
    from ..errors import UserError
    from ..webui.dsdinfo import NotDsd
    if isinstance(exc, (NotDsd, UserError)):
        return f"error: {what}: " + " ".join(str(exc).split())[:400]
    return f"error: {what} ({type(exc).__name__})"


def main(argv):
    rundir = Path(argv[0])
    spec = json.loads((rundir / "spec.json").read_text(encoding="utf-8"))
    apply_limits(spec)
    watch_parent()
    try:
        return _run(rundir, spec)
    except Exception as e:  # noqa: BLE001
        if os.environ.get("DSD_MEASURE_UI_DEBUG"):  # for developers: the traceback (it shows install paths)
            import traceback
            traceback.print_exc()
        print(failure_line(e, "the file could not be analysed" if spec.get("kind") == "files" else "the measurement stopped"),
              flush=True)
        return 1


def _run(rundir, spec):
    if spec.get("kind") == "files":
        analyse_files(rundir, spec)
        return 0
    suite = rundir / "suite.toml"
    suite.write_text(suite_text(spec), encoding="utf-8")
    run_suite(suite, rundir / "report", spec["profile"], spec.get("only") or None,
              log=lambda m="", end="\n": print(m, end=end, flush=True))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
