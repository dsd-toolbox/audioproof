"""Converter programs the user adds without a terminal (guided front end, G2).

The browser never names a path or a command. The server asks the operating system for the program with a native
file chooser (``choose_program``); the page gets only a server-made id and a display name. The program is kept in an
owner-only settings file with its name, size and SHA-256, and a kind of tool picked from ``TEMPLATES``: a fixed
argument vector, never free text. Before every run the program is hashed again; a program that changed, or that was
never confirmed, is refused until the user confirms it again.
"""

import hashlib
import json
import os
import secrets
import subprocess
import sys
import threading
import time
from pathlib import Path

from .. import cmdline
from .runs import valid_id

SETTINGS = "converters.json"
MAX_CUSTOM = 20          # stored programs
MAX_PENDING = 8          # chosen but not yet named programs kept in memory
NAME_MAX = 60
CHOOSER_TIMEOUT = 300    # seconds the native dialog may stay open

#: kinds of tool the user can pick: ``{input}`` is a DSF file, ``{output}`` the WAV the tool writes (docs/options.md).
#: The words after the program are fixed here; nothing the page sends becomes part of a command.
TEMPLATES = {
    "plain": ("The program takes the DSD file, then the WAV file to write", ["{input}", "{output}"]),
    "ffmpeg": ("The program works like FFmpeg (-i input, 32-bit float WAV)",
               ["-v", "error", "-y", "-i", "{input}", "-c:a", "pcm_f32le", "{output}"]),
    "sox": ("The program works like SoX (32-bit float WAV, 352.8 kHz)",
            ["{input}", "-b", "32", "-e", "floating-point", "{output}", "rate", "-v", "352800"]),
}

WARNING = ("This program will be run on your computer, with your permissions, on test files that dsd-measure makes. "
           "Only add a program you trust.")


class Refused(Exception):
    """A request that cannot be served; ``code`` is the HTTP status, ``args[0]`` the plain text for the page."""

    def __init__(self, code, msg, **extra):
        super().__init__(msg)
        self.code, self.extra = code, extra


def refuse(code, msg):
    raise Refused(code, msg)


def file_identity(path):
    """``(size, sha256)`` of a file, read in blocks."""
    h, n = hashlib.sha256(), 0
    with open(path, "rb") as f:
        for block in iter(lambda: f.read(1 << 20), b""):
            h.update(block)
            n += len(block)
    return n, h.hexdigest()


def clean_name(text, limit=NAME_MAX):
    return "".join(ch for ch in str(text) if ch.isprintable()).strip()[:limit]


def check_program(path):
    """Resolve the chosen program and refuse what cannot be one. Returns the resolved path as text."""
    try:
        p = Path(path).resolve(strict=True)
    except (OSError, RuntimeError, ValueError):
        raise Refused(400, "that program cannot be found") from None
    if not p.is_file():
        raise Refused(400, "that is not a program file")
    if os.name != "nt" and not os.access(p, os.X_OK):
        raise Refused(400, "that file is not a program (it is not marked as runnable)")
    if "{input}" in str(p) or "{output}" in str(p):
        raise Refused(400, "that program's path is not usable")
    return str(p)


def command_for(program, kind):
    """The suite-file command for a program of ``kind``: argument vector joined with the engine's own quoting."""
    return " ".join([cmdline.quote(program)] + [cmdline.quote(w) for w in TEMPLATES[kind][1]])


class Store:
    """The user's added programs, in ``converters.json`` inside the UI data folder (owner-only)."""

    def __init__(self, data_dir, chooser=None):
        self.path = Path(data_dir) / SETTINGS
        self.lock = threading.Lock()
        self.pending = {}                  # id -> resolved path, not yet named
        self.chooser = chooser or choose_program
        self.choosing = threading.Lock()   # one dialog at a time

    # -- file ------------------------------------------------------------------------------
    def _load(self):
        try:
            data = json.loads(self.path.read_text(encoding="utf-8"))
            items = data["converters"]
        except (OSError, ValueError, KeyError, TypeError):
            return {}
        out = {}
        for it in items if isinstance(items, list) else []:
            if (isinstance(it, dict) and valid_id(it.get("id")) and it.get("kind") in TEMPLATES
                    and isinstance(it.get("program"), str) and isinstance(it.get("name"), str)
                    and isinstance(it.get("sha256"), str) and isinstance(it.get("size"), int)):
                out[it["id"]] = it
        return out

    def _save(self, items):
        tmp = self.path.with_suffix(".tmp")
        fd = os.open(tmp, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
        with os.fdopen(fd, "w", encoding="utf-8") as f:
            json.dump({"version": 1, "converters": list(items.values())}, f, indent=1)
        os.replace(tmp, self.path)

    # -- views -----------------------------------------------------------------------------
    def entries(self):
        with self.lock:
            return list(self._load().values())

    def get(self, cid):
        with self.lock:
            return self._load().get(cid) if valid_id(cid) else None

    # -- chooser ---------------------------------------------------------------------------
    def choose(self):
        """Open the native chooser. Returns ``{"id", "name"}`` for the page, or ``None`` when the user cancelled."""
        if not self.choosing.acquire(blocking=False):
            raise Refused(409, "a file chooser is already open")
        try:
            try:
                path = self.chooser()
            except OSError:
                raise Refused(501, "this computer has no file chooser that dsd-measure can open; "
                                   "use the command line with --command instead") from None
            if not path:
                return None
            resolved = check_program(path)
            with self.lock:
                while len(self.pending) >= MAX_PENDING:
                    self.pending.pop(next(iter(self.pending)))
                pid = secrets.token_hex(16)
                self.pending[pid] = resolved
            return {"id": pid, "name": clean_name(os.path.basename(resolved)) or "program"}
        finally:
            self.choosing.release()

    def add(self, pid, name, kind):
        """Name a chosen program and keep it. Its hash is taken now and must be confirmed before the first run."""
        name, kind = clean_name(name), kind
        if not name:
            raise Refused(400, "give the converter a name")
        if kind not in TEMPLATES:
            raise Refused(400, "unknown kind of program")
        with self.lock:
            program = self.pending.get(pid) if isinstance(pid, str) else None
        if program is None:
            raise Refused(400, "choose the program again")
        try:
            size, digest = file_identity(check_program(program))
        except OSError:
            raise Refused(400, "that program cannot be read") from None
        with self.lock:
            items = self._load()
            if len(items) >= MAX_CUSTOM:
                raise Refused(409, "too many added programs; remove one first")
            cid = secrets.token_hex(16)
            items[cid] = {"id": cid, "name": name, "kind": kind, "program": program, "size": size, "sha256": digest,
                          "confirmed": None, "added": time.time()}
            self._save(items)
            self.pending.pop(pid, None)
        return {"id": cid, "label": name}

    def remove(self, cid):
        with self.lock:
            items = self._load()
            if not valid_id(cid) or cid not in items:
                return False
            del items[cid]
            self._save(items)
        return True

    # -- before a run ----------------------------------------------------------------------
    def verify(self, cid, confirm=False):
        """The stored entry, once the program on disk is the one the user confirmed.

        Raises ``Refused(409, ..., confirm=<"first"|"changed">)`` when the user must confirm: the page shows the
        warning and asks again with ``confirm`` true. Nothing is run until then.
        """
        with self.lock:
            items = self._load()
            it = items.get(cid) if valid_id(cid) else None
            if it is None:
                raise Refused(400, "unknown profile or converter")
            try:
                program = check_program(it["program"])
                size, digest = file_identity(program)
            except (Refused, OSError):
                raise Refused(409, "that program is gone or cannot be read; remove it and add it again") from None
            same = (size, digest) == (it["size"], it["sha256"]) and program == it["program"]
            if same and it.get("confirmed") == digest:
                return it
            state = "changed" if not same else "first"
            if not confirm:
                text = ("This program has changed since you added it. " if state == "changed" else "") + WARNING
                raise Refused(409, text, confirm=state)
            it.update(program=program, size=size, sha256=digest, confirmed=digest)
            items[cid] = it
            self._save(items)
            return it


_CHOOSER_SCRIPT = (
    "import tkinter, tkinter.filedialog as d\n"
    "r = tkinter.Tk(); r.withdraw()\n"
    "r.attributes('-topmost', True)\n"
    "print(d.askopenfilename(title='Choose the converter program', parent=r) or '')\n")


def choose_program(run=subprocess.run):
    """Ask the operating system for one file. Returns its path, ``''`` when cancelled; ``OSError`` when no
    chooser is available. The dialog runs in its own process so a toolkit failure cannot take the server with it."""
    attempts = [[sys.executable, "-I", "-c", _CHOOSER_SCRIPT]]
    if sys.platform == "darwin":
        attempts.append(["osascript", "-e", 'POSIX path of (choose file with prompt "Choose the converter program")'])
    elif os.name != "nt":
        attempts += [["zenity", "--file-selection", "--title=Choose the converter program"],
                     ["kdialog", "--getopenfilename"]]
    for cmd in attempts:
        try:
            p = run(cmd, capture_output=True, text=True, timeout=CHOOSER_TIMEOUT, stdin=subprocess.DEVNULL)
        except (OSError, subprocess.TimeoutExpired):
            continue
        if p.returncode == 0:
            return (p.stdout or "").strip("\r\n")
        if cmd[0] in ("osascript", "zenity", "kdialog") and p.returncode == 1:
            return ""   # the user pressed Cancel
    raise OSError("no file chooser")
