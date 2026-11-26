"""Converters the UI offers: the built-in reference chain plus tools found on PATH.

Only entries of this fixed table can be run, always as argument vectors. A request names an
entry by id; no part of a command ever comes from the browser.
"""

import os
import shlex
import shutil

#: id -> (label, class, adapter spec). ``exe`` is replaced by the resolved path.
_TOOLS = {
    "dsd2pcm": ("dsd2pcm", "dsd2pcm", ["{exe}", "{input}", "-o", "{output}"]),
    "sox-dsd": ("SoX", "sox", ["{exe}", "{input}", "-b", "32", "-e", "floating-point", "{output}", "rate", "-v", "352800"]),
    "sacd_extract": ("sacd_extract", "sacd_extract", ["{exe}", "-i", "{input}", "-p", "-o", "{output}"]),
}


def detect(which=shutil.which):
    """List of ``{"id", "label", "kind", "class", "path"}`` for what can be measured now."""
    out = [{"id": "reference-decoder", "label": "Reference decoder (DSD to PCM)", "kind": "reference",
            "class": "A", "path": None},
           {"id": "reference-modulator", "label": "Reference modulator (PCM to DSD)", "kind": "reference",
            "class": "B", "path": None}]
    for cid, (label, exe, _argv) in _TOOLS.items():
        p = which(exe)
        if p:
            p = os.path.abspath(p)  # the worker runs in the run folder: a relative PATH entry must not follow it
            out.append({"id": cid, "label": f"{label} (DSD to PCM)", "kind": "tool", "class": "A", "path": p})
    return out


def device_spec(conv):
    """The suite-file ``[[device]]`` table for a detected converter (see ``detect``)."""
    if conv["kind"] == "reference":
        spec = {"name": conv["label"], "adapter": "reference", "class": conv["class"]}
        if conv["class"] == "A":
            spec["out_rate"] = 44100
        return spec
    # the program is named, not located: reports then hold no path of the user's machine (the worker has the same PATH)
    exe = os.path.basename(conv["path"])
    prog = exe if os.path.abspath(shutil.which(exe) or "") == conv["path"] else conv["path"]
    argv = [a.replace("{exe}", prog) for a in _TOOLS[conv["id"]][2]]
    # one command string, split into words by the engine without a shell; each word is quoted, so a path with a space is one word
    return {"name": conv["label"], "adapter": "cli", "class": "A", "command": shlex.join(argv)}
