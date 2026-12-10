"""Run manager: one measurement at a time, as a child process that can be cancelled."""

import json
import os
import re
import secrets
import shutil
import signal
import subprocess
import sys
import threading
import time
from pathlib import Path

from .. import __version__

ID_RE = re.compile(r"^[0-9a-f]{32}$")
STEP_RE = re.compile(r"^  .+: ([a-z0-9_]+) \(")
PROGRESS_RE = re.compile(r"^PROGRESS (\d+) (\d+)(?: (.*))?$")
#: tests a full device run goes through (docs/options.md); used only for the progress estimate
ALL_TESTS = 17
LOG_KEEP = 500
RUN_TIMEOUT = 12 * 3600   # seconds; a run that takes longer is stopped
KEEP_RUNS = 50            # finished runs kept on disk; the oldest are deleted
MIN_FREE = 1 << 30        # a run needs this much free disk
MEMORY_SHARE = 0.75       # a worker may map at most this share of the physical memory (address-space limit)


def valid_id(s):
    return bool(ID_RE.match(s or ""))


class Busy(Exception):
    pass


class NoSpace(Exception):
    pass


def default_memory_limit():
    """Bytes a worker may map: ``MEMORY_SHARE`` of the physical memory, or ``None`` where that is not known."""
    try:
        return max(2 << 30, int(os.sysconf("SC_PHYS_PAGES") * os.sysconf("SC_PAGE_SIZE") * MEMORY_SHARE))
    except (AttributeError, ValueError, OSError):
        return None


class Runs:
    def __init__(self, data_dir, run_timeout=RUN_TIMEOUT, max_memory=-1, keep_runs=KEEP_RUNS):
        self.run_timeout = run_timeout
        self.max_memory = default_memory_limit() if max_memory == -1 else max_memory
        self.keep_runs = keep_runs
        self.root = Path(data_dir)
        self.runs_dir = self.root / "runs"
        self.root.mkdir(mode=0o700, parents=True, exist_ok=True)
        self.runs_dir.mkdir(mode=0o700, exist_ok=True)
        self.lock = threading.Lock()
        self.active = None  # (run id, Popen)
        self.state = {}     # run id -> live dict (status, log, steps)

    # -- helpers ---------------------------------------------------------------------------
    def path(self, rid):
        if not valid_id(rid):
            raise KeyError(rid)
        return self.runs_dir / rid

    def _write_status(self, rid, st):
        p = self.path(rid) / "status.json"
        tmp = p.with_suffix(".tmp")
        tmp.write_text(json.dumps({k: v for k, v in st.items() if k != "log" and not k.startswith("_")}))
        os.replace(tmp, p)

    def get(self, rid):
        """Run record as the API shows it, or ``None``."""
        with self.lock:
            st = self.state.get(rid)
            if st:
                return {**{k: v for k, v in st.items() if not k.startswith("_")}, "log": list(st["log"])}
        try:
            st = json.loads((self.path(rid) / "status.json").read_text())
        except (KeyError, OSError, ValueError):
            return None
        if st.get("status") in ("queued", "running"):  # left over from a killed server
            st["status"] = "failed"
            st["error"] = "interrupted"
        st["log"] = []
        return st

    def list(self):
        out = []
        for d in self.runs_dir.iterdir():
            if valid_id(d.name):
                r = self.get(d.name)
                if r:
                    out.append({k: v for k, v in r.items() if k != "log"})
        return sorted(out, key=lambda r: r.get("created", 0), reverse=True)

    # -- start / cancel --------------------------------------------------------------------
    def start(self, conv, profile, only=None, upload=None):
        from .converters import device_spec
        spec = {"kind": "converter", "profile": profile, "devices": [device_spec(conv)], "only": list(only or [])}
        return self._launch(spec, {"kind": "converter", "converter": conv["label"], "converter_id": conv["id"],
                                   "profile": profile, "total": len(only) if only else ALL_TESTS, "upload": upload})

    def start_files(self, items):
        """``items``: list of ``{"path", "name"}`` for the file analysis (one or two files)."""
        spec = {"kind": "files", "files": items}
        title = " and ".join(i["name"] for i in items)
        return self._launch(spec, {"kind": "files", "converter": title, "converter_id": "files", "profile": "",
                                   "total": 100, "upload": None, "title": title})

    def _launch(self, spec, extra):
        """Start the worker for ``spec``; a converter program's temporary files go into the run folder."""
        with self.lock:
            if self.active and self.active[1].poll() is None:
                raise Busy()
            if shutil.disk_usage(self.runs_dir).free < MIN_FREE:
                raise NoSpace()
            self._prune()
            spec["memory_limit"] = self.max_memory
            rid = secrets.token_hex(16)
            rd = self.runs_dir / rid
            rd.mkdir(mode=0o700)
            for d in spec.get("devices", []):
                if d.get("adapter") != "reference":  # a converter program: its temporary files go in the run folder
                    d["workdir"] = str(rd / "work")
            (rd / "spec.json").write_text(json.dumps(spec))
            st = {"id": rid, "status": "running", "version": __version__, "created": time.time(), "steps": 0,
                  "error": None, "device": None, "log": [], "message": "", **extra}
            kw = {"start_new_session": True} if os.name == "posix" else {
                "creationflags": getattr(subprocess, "CREATE_NEW_PROCESS_GROUP", 0)}
            proc = subprocess.Popen([sys.executable, "-I", "-m", "dsd_measure.webui.worker", str(rd)],
                                    stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True,
                                    errors="replace", cwd=str(rd), **kw)
            self.active = (rid, proc)
            self.state[rid] = st
            self._write_status(rid, st)
        threading.Thread(target=self._pump, args=(rid, proc), daemon=True).start()
        if self.run_timeout:
            timer = threading.Timer(self.run_timeout, self._time_limit, (rid, proc))
            timer.daemon = True
            timer.start()
            self.state[rid]["_timer"] = timer
        return rid

    def _prune(self):
        """Delete the oldest finished runs beyond ``keep_runs`` (the caller holds the lock)."""
        done = []
        for d in self.runs_dir.iterdir():
            if valid_id(d.name) and d.name not in self.state_active():
                try:
                    done.append((json.loads((d / "status.json").read_text()).get("created", 0), d))
                except (OSError, ValueError):
                    done.append((0, d))
        for _created, d in sorted(done)[: max(0, len(done) - self.keep_runs + 1)]:
            shutil.rmtree(d, ignore_errors=True)
            self.state.pop(d.name, None)

    def state_active(self):
        return {self.active[0]} if self.active and self.active[1].poll() is None else set()

    def _time_limit(self, rid, proc):
        with self.lock:
            st = self.state.get(rid)
            if not st or st["status"] != "running":
                return
            st["timed_out"] = True
        _kill_tree(proc)

    def _pump(self, rid, proc):
        try:
            self._pump_run(rid, proc)
        except Exception as e:  # noqa: BLE001 (a run must never stay "running" because the reader failed)
            with self.lock:
                st = self.state[rid]
                if st["status"] in ("running", "cancelling"):
                    st["status"], st["error"] = "failed", f"internal error ({type(e).__name__})"
                    self._write_status(rid, st)
        finally:
            shutil.rmtree(self.path(rid) / "work", ignore_errors=True)  # a converter program's temporary files

    def _pump_run(self, rid, proc):
        log_path = self.path(rid) / "log.txt"
        with open(log_path, "w", encoding="utf-8") as lf:
            for line in proc.stdout:
                line = line.rstrip("\n")
                lf.write(line + "\n")
                lf.flush()
                with self.lock:
                    st = self.state[rid]
                    st["log"] = (st["log"] + [line])[-LOG_KEEP:]
                    m = PROGRESS_RE.match(line)
                    if m:
                        st["steps"], st["total"], st["message"] = int(m.group(1)), int(m.group(2)), m.group(3) or ""
                    elif STEP_RE.match(line):
                        st["steps"] += 1
        code = proc.wait()
        with self.lock:
            st = self.state[rid]
            timer = st.pop("_timer", None)
            if timer:
                timer.cancel()
            if st.pop("timed_out", False):
                st["status"], st["error"] = "failed", f"stopped: it ran longer than the time limit ({self.run_timeout / 3600:g} h)"
            elif st["status"] == "cancelling":
                st["status"] = "cancelled"
            elif code == 0 and st["kind"] == "files":
                ok = (self.path(rid) / "analysis.done").exists()
                st["status"], st["error"] = ("done", None) if ok else ("failed", "no result was written")
            elif code == 0:
                st["status"] = "done"
                reps = [p for p in (self.path(rid) / "report").glob("*/results.json")]
                st["device"] = reps[0].parent.name if reps else None
                if not reps:
                    st["status"], st["error"] = "failed", "no report was written"
            else:
                last = next((ln[7:] for ln in reversed(st["log"]) if ln.startswith("error: ")), None)
                st["status"], st["error"] = "failed", last or f"measurement stopped (exit code {code})"
            st["steps"] = st["total"] if st["status"] == "done" else st["steps"]
            self._write_status(rid, st)

    def cancel(self, rid):
        with self.lock:
            st = self.state.get(rid)
            if not st or st["status"] != "running" or not self.active or self.active[0] != rid:
                return False
            st["status"] = "cancelling"
            proc = self.active[1]
        _kill_tree(proc)
        return True

    def shutdown(self):
        if self.active and self.active[1].poll() is None:
            _kill_tree(self.active[1])


def _kill_tree(proc, grace=5):
    """End the worker and everything it started: SIGTERM to the group, then, always, SIGKILL to the group.

    The worker may exit at once on SIGTERM while a converter program it started ignores it; the group
    is killed after the grace period whether or not the worker is still there.
    """
    if os.name != "posix":  # pragma: no cover - Windows
        subprocess.run(["taskkill", "/T", "/F", "/PID", str(proc.pid)], capture_output=True)
        proc.wait()
        return
    try:
        os.killpg(proc.pid, signal.SIGTERM)
    except ProcessLookupError:
        pass
    try:
        proc.wait(timeout=grace)
    except subprocess.TimeoutExpired:
        pass
    try:
        os.killpg(proc.pid, signal.SIGKILL)
    except ProcessLookupError:
        pass
    proc.wait()
