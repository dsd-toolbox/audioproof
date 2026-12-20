"""Converters the UI offers: the built-in reference chain plus the tools the engine has presets for.

The list is the engine's own ``adapters.PRESETS`` (so the UI and the command line agree, and a tool that is
not a converter, such as ``sacd_extract``, is never offered). A request names an entry by id; no part of a
command ever comes from the browser, and the engine runs a preset without a shell.

A tool is looked for on ``PATH`` first, then in the places a desktop app does not see on ``PATH``: Homebrew and
MacPorts on macOS (an app started from the Dock has a minimal ``PATH``), Program Files, winget, Scoop and Chocolatey on
Windows. A tool found there runs because the worker's ``PATH`` gets its folder (``extra_path``); the engine's preset
is unchanged. The version and the DSF probe run the program with an argument vector, a short timeout, no shell.
"""

import ntpath
import os
import posixpath
import re
import shlex
import shutil
import subprocess
import sys
import tempfile

from .. import cmdline
from ..adapters import PRESET_OPTS, PRESETS, substitute

LABELS = {"ffmpeg": "FFmpeg", "dsd2pcm": "dsd2pcm", "sox-dsd": "SoX"}

#: Install-help text per platform and tool: the "Not found" state shows it.
INSTALL = {
    "Darwin": {"ffmpeg": "brew install ffmpeg (Homebrew), or sudo port install ffmpeg (MacPorts).",
               "sox-dsd": "brew install sox (Homebrew), or sudo port install sox (MacPorts). SoX needs DSD support.",
               "dsd2pcm": "No package: build dsd2pcm from source and put it in /usr/local/bin."},
    "Windows": {"ffmpeg": "winget install Gyan.FFmpeg, or scoop install ffmpeg, or choco install ffmpeg.",
                "sox-dsd": "scoop install sox, or choco install sox.portable. SoX needs DSD support.",
                "dsd2pcm": "No package: build dsd2pcm from source and put dsd2pcm.exe in a folder on PATH, "
                           "such as the Scoop shims folder."},
    "Linux": {"ffmpeg": "Install the ffmpeg package of your distribution.",
              "sox-dsd": "Install the sox package of your distribution. SoX needs DSD support.",
              "dsd2pcm": "No package in most distributions: build dsd2pcm from source and put it in /usr/local/bin."},
}


def system_name():
    """``Darwin``, ``Windows`` or ``Linux`` (anything else counts as Linux)."""
    return {"darwin": "Darwin", "win32": "Windows"}.get(sys.platform, "Linux")


def candidate_dirs(system=None, env=None, listdir=os.listdir, exe=None):
    """Folders to look in besides ``PATH``, most likely first. ``exe`` narrows the package-folder scan to one tool."""
    system = system or system_name()
    env = os.environ if env is None else env
    if system == "Darwin":
        return ["/opt/homebrew/bin", "/usr/local/bin", "/opt/local/bin"]
    if system != "Windows":
        return ["/usr/local/bin", "/opt/homebrew/bin"]
    j = ntpath.join
    out = []

    def add(d):
        if d and d not in out:
            out.append(d)

    def scan(base, depth):
        """Package folders under ``base`` whose name holds the tool's name, with ``bin`` and sub-folders to ``depth``."""
        try:
            names = sorted(listdir(base))
        except OSError:
            return
        for name in names:
            if exe is None or exe.lower() in name.lower():
                top = j(base, name)
                add(top)
                add(j(top, "bin"))
                if depth:
                    try:
                        subs = sorted(listdir(top))
                    except OSError:
                        subs = []
                    for sub in subs:
                        add(j(top, sub))
                        add(j(top, sub, "bin"))

    home = env.get("USERPROFILE", "")
    local = env.get("LOCALAPPDATA") or (j(home, "AppData", "Local") if home else "")
    if local:
        add(j(local, "Microsoft", "WinGet", "Links"))
        scan(j(local, "Microsoft", "WinGet", "Packages"), 2)
    scoop = env.get("SCOOP") or (j(home, "scoop") if home else "")
    if scoop:
        add(j(scoop, "shims"))
    if env.get("SCOOP_GLOBAL"):
        add(j(env["SCOOP_GLOBAL"], "shims"))
    data = env.get("ProgramData", "C:\\ProgramData")
    add(j(data, "scoop", "shims"))
    add(j(env.get("ChocolateyInstall") or j(data, "chocolatey"), "bin"))
    for var in ("ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"):
        if env.get(var):
            scan(env[var], 1)
    return out


def find_tool(exe, which=shutil.which, system=None, env=None, listdir=os.listdir, isfile=os.path.isfile):
    """Where program ``exe`` is: on ``PATH`` first, then in ``candidate_dirs``. None when it is nowhere."""
    found = which(exe)
    if found:
        return found
    system = system or system_name()
    join = ntpath.join if system == "Windows" else posixpath.join
    name = exe + ".exe" if system == "Windows" else exe
    for d in candidate_dirs(system, env, listdir, exe):
        p = join(d, name)
        if isfile(p):
            return p
    return None


def _run(argv, timeout):
    """Run ``argv`` with no shell and no terminal. Return ``(returncode, text)``, or None on a timeout or a start failure."""
    try:
        r = subprocess.run(argv, stdin=subprocess.DEVNULL, capture_output=True, timeout=timeout, text=True,
                           errors="replace", check=False)
    except (OSError, subprocess.SubprocessError, ValueError):
        return None
    return r.returncode, (r.stdout or "") + "\n" + (r.stderr or "")


def tool_version(path, run=_run, timeout=3):
    """First line of the version text of the program at ``path`` (``-version``, then ``--version``), or None.

    A first line without a dotted number is not a version (a tool that does not know the flag prints its usage).
    """
    for flag in ("-version", "--version"):
        res = run([path, flag], timeout)
        for line in (res[1] if res else "").splitlines():
            line = line.strip()
            if line:
                if re.search(r"\d+\.\d+", line):
                    return line[:120]
                break
    return None


def probe_dsf(cid, path, run=_run, timeout=1.0):
    """Can the tool read a DSF file? ``"ok"``, ``"cannot-read"`` or ``"unknown"`` (timeout, or it did not start).

    A tiny generated file goes to the engine's preset command with the program at ``path``. A preset that reads DSD
    only from DFF in some builds (``input_ext_fallback``) gets that type tried when DSF fails, as a run does.
    """
    import numpy as np

    from ..dsf import write_dff, write_dsf
    opts = PRESET_OPTS.get(cid, {})
    bits = np.where(np.arange(4096 * 8) % 2 == 0, 1, -1)
    outcome = "unknown"
    with tempfile.TemporaryDirectory(prefix="dsd-probe-") as d:
        for ext in [e for e in ("dsf", opts.get("input_ext_fallback")) if e]:
            i, o = os.path.join(d, f"probe.{ext}"), os.path.join(d, f"probe-{ext}.wav")
            (write_dff if ext == "dff" else write_dsf)(i, bits, 2822400)
            words = [substitute(w, input=i, output=o) for w in cmdline.split(PRESETS[cid])]
            words[0] = path
            res = run(words, timeout)
            if res is None:
                continue
            if res[0] == 0 and os.path.isfile(o) and os.path.getsize(o) > 44:
                return "ok"
            outcome = "cannot-read"
    return outcome


def inventory(system=None, env=None, which=shutil.which, listdir=os.listdir, isfile=os.path.isfile,
              version=None, probe=None):
    """Every preset tool with its state, for the guided front end.

    ``state`` is ``found`` or ``not-found``. A found tool has ``path``, and ``version`` and ``dsf`` (``ok``,
    ``cannot-read``, ``unknown``) filled by the ``version`` and ``probe`` callables (id, path) when given. A tool
    that is not found has ``help``, the short install text of this platform.
    """
    system = system or system_name()
    out = []
    for cid, command in PRESETS.items():
        found = find_tool(shlex.split(command)[0], which, system, env, listdir, isfile)
        item = {"id": cid, "label": f"{LABELS.get(cid, cid)} (DSD to PCM)", "kind": "tool", "class": "A",
                "state": "found" if found else "not-found", "path": found, "version": None, "dsf": None,
                "help": None if found else INSTALL.get(system, INSTALL["Linux"]).get(cid)}
        if found and version:
            item["version"] = version(cid, found)
        if found and probe:
            item["dsf"] = probe(cid, found)
        out.append(item)
    return out


_cache = {}


def inventory_cached(**kw):
    """``inventory`` with the real version and probe, remembered per program file (path, size, modified time)."""
    def keyed(fn, name):
        def call(cid, path):
            try:
                st = os.stat(path)
                key = (name, cid, path, st.st_size, st.st_mtime_ns)
            except OSError:
                return fn(cid, path)
            if key not in _cache:
                _cache[key] = fn(cid, path)
            return _cache[key]
        return call
    return inventory(version=keyed(lambda cid, p: tool_version(p), "v"), probe=keyed(probe_dsf, "p"), **kw)


def detect(which=shutil.which, custom=(), system=None, env=None, listdir=os.listdir, isfile=os.path.isfile):
    """List of ``{"id", "label", "kind", "class", "path"}`` for what can be measured now.

    ``custom``: the programs the user added (``custom.Store.entries()``), listed after the presets."""
    out = [{"id": "reference-decoder", "label": "Reference decoder (DSD to PCM)", "kind": "reference",
            "class": "A", "path": None},
           {"id": "reference-modulator", "label": "Reference modulator (PCM to DSD)", "kind": "reference",
            "class": "B", "path": None}]
    for t in inventory(system, env, which, listdir, isfile):
        if t["state"] == "found":
            out.append({k: t[k] for k in ("id", "label", "kind", "class")} | {"path": os.path.abspath(t["path"])})
    for c in custom:
        out.append({"id": c["id"], "label": c["name"], "kind": "custom", "class": "A", "path": c["program"],
                    "template": c["kind"]})
    return out


def extra_path(conv, environ=None):
    """The ``PATH`` a worker needs to start a detected tool that is not on ``PATH``, or None when it already is."""
    path = conv.get("path")
    if not path or conv.get("id") not in PRESETS:
        return None
    environ = os.environ if environ is None else environ
    exe = shlex.split(PRESETS[conv["id"]])[0]
    on_path = shutil.which(exe, path=environ.get("PATH", ""))
    if on_path and os.path.normcase(os.path.abspath(on_path)) == os.path.normcase(os.path.abspath(path)):
        return None
    return os.path.dirname(path) + os.pathsep + environ.get("PATH", "")


def device_spec(conv):
    """The suite-file ``[[device]]`` table for a detected converter (see ``detect``)."""
    if conv["kind"] == "reference":
        spec = {"name": conv["label"], "adapter": "reference", "class": conv["class"]}
        if conv["class"] == "A":
            spec["out_rate"] = 44100
        return spec
    if conv["kind"] == "custom":  # a program the user added: a fixed argument vector for its kind of tool, no shell
        from .custom import command_for
        return {"name": conv["label"], "adapter": "cli", "class": "A", "command": command_for(conv["path"], conv["template"])}
    return {"name": conv["label"], "adapter": conv["id"], "class": "A"}  # the engine's preset: command, options, gain
