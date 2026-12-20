"""Converters the UI offers: the built-in reference chain plus the tools the engine has presets for, found on PATH.

The list is the engine's own ``adapters.PRESETS`` (so the UI and the command line agree, and a tool that is
not a converter, such as ``sacd_extract``, is never offered). A request names an entry by id; no part of a
command ever comes from the browser, and the engine runs a preset without a shell.
"""

import os
import shlex
import shutil

from ..adapters import PRESETS

LABELS = {"ffmpeg": "FFmpeg", "dsd2pcm": "dsd2pcm", "sox-dsd": "SoX"}


def detect(which=shutil.which, custom=()):
    """List of ``{"id", "label", "kind", "class", "path"}`` for what can be measured now.

    ``custom``: the programs the user added (``custom.Store.entries()``), listed after the presets."""
    out = [{"id": "reference-decoder", "label": "Reference decoder (DSD to PCM)", "kind": "reference",
            "class": "A", "path": None},
           {"id": "reference-modulator", "label": "Reference modulator (PCM to DSD)", "kind": "reference",
            "class": "B", "path": None}]
    for cid, command in PRESETS.items():
        found = which(shlex.split(command)[0])
        if found:
            out.append({"id": cid, "label": f"{LABELS.get(cid, cid)} (DSD to PCM)", "kind": "tool", "class": "A",
                        "path": os.path.abspath(found)})
    for c in custom:
        out.append({"id": c["id"], "label": c["name"], "kind": "custom", "class": "A", "path": c["program"],
                    "template": c["kind"]})
    return out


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
