"""The two guided commands, ``check`` and ``compare``, and the option schema they are built from.

One table (``OPTIONS``) describes every setting of the two commands. The command line is built from
it (``add_arguments``), a front end can build its forms from it (``schema``), and both hand the same
dict of settings to ``run``. The commands add no measurement of their own: ``check`` and ``compare``
decide from what they are given which existing engine runs (a suite of devices, the null test or the
content analysis of a file) and call it with the settings the older commands use.
"""

import json
import re
import shlex
import shutil
import tempfile
from pathlib import Path

from . import __version__
from .errors import UserError

#: Raised by one when an option is removed, renamed or changes meaning; adding an option keeps it.
SCHEMA_VERSION = 1

EXIT_OK, EXIT_TESTS_FAILED = 0, 1

DSD_SUFFIXES = (".dsf", ".dff")
FILE_SUFFIXES = DSD_SUFFIXES + (".wav",)

_PROFILE = {"name": "profile", "type": "choice", "flags": ["--profile"], "default": "quick",
            "choices": [{"value": "quick", "label": "Quick check (minutes)"},
                        {"value": "full", "label": "Full analysis (the footprint's durations, much longer)"}],
            "help": "quick: every test with short signals; full: the footprint's durations. Used when a converter is measured"}
_OUT = {"name": "out", "type": "string", "flags": ["-o", "--out"], "default": None,
        "help": "folder for the report (default: report for converters, null-report for a DSD file with decoders; "
                "for the figures of files, a folder is written only when this is given)"}
_COMMON = [
    {"name": "plan", "type": "boolean", "flags": ["--plan"], "default": False,
     "help": "print what would be done, then exit; nothing is measured"},
    {"name": "jobs", "type": "integer", "flags": ["-j", "--jobs"], "default": None, "advanced": True,
     "help": "worker processes when a converter is measured (default: chosen from the cores and memory); "
             "the results do not depend on it"},
    {"name": "no_cache", "type": "boolean", "flags": ["--no-cache"], "default": False, "advanced": True,
     "help": "do not read or write the cache of encoded test signals (same results, slower)"},
    {"name": "verbose", "type": "boolean", "flags": ["-v", "--verbose"], "default": False, "advanced": True,
     "help": "show device details while running"},
]

#: Every setting of the two commands, in the order a form shows them. ``positional`` settings are the
#: command line's arguments; the others are options named by ``flags``. ``advanced`` settings have a
#: default that suits most people.
OPTIONS = {
    "check": {
        "summary": "measure one converter you have installed, or read the figures of one audio file",
        "options": [
            {"name": "target", "type": "string", "positional": True, "required": True,
             "help": "what to check: 'reference', a converter preset (ffmpeg, dsd2pcm, sox-dsd), any name with --command, "
                     "or a WAV, AIFF, DSF or DFF file"},
            _PROFILE,
            _OUT,
            {"name": "command", "type": "string", "flags": ["--command"], "default": None, "advanced": True,
             "help": "command template with {input} and {output}, for a converter that is not a preset"},
            {"name": "args", "type": "string", "flags": ["--args"], "default": None, "advanced": True,
             "help": "extra arguments for a preset, put after the program name"},
            {"name": "device_class", "type": "choice", "flags": ["--class"], "default": "A", "advanced": True,
             "choices": [{"value": "A", "label": "DSD to PCM decoder"}, {"value": "B", "label": "PCM to DSD modulator"}],
             "help": "what kind of converter the target is"},
            *_COMMON,
        ],
    },
    "compare": {
        "summary": "measure two or more converters side by side, compare decoders on a DSD file of your own, "
                   "or put the figures of two or more audio files side by side",
        "options": [
            {"name": "items", "type": "list", "positional": True, "required": True, "min_items": 2,
             "help": "two or more converters (reference[@RATE], a preset, PRESET:ARGS or NAME=COMMAND with {input} and {output}); "
                     "or a DSF or DFF file followed by the decoders to compare on it; or two or more WAV, AIFF, DSF or DFF files"},
            _PROFILE,
            _OUT,
            *_COMMON,
        ],
    },
}


def _options(verb):
    if verb not in OPTIONS:
        raise UserError(f"unknown command {verb!r}: the guided commands are {', '.join(OPTIONS)}")
    return OPTIONS[verb]["options"]


def converters():
    """The converters ``check`` and ``compare`` know by name, and whether each is installed here."""
    from .adapters import PRESETS
    out = [{"name": "reference", "label": "built-in reference decoder and modulator", "program": None, "installed": True}]
    for name in sorted(PRESETS):
        exe = shlex.split(PRESETS[name])[0]
        out.append({"name": name, "label": name, "program": exe, "installed": shutil.which(exe) is not None})
    return out


def schema(detect=False):
    """The settings of ``check`` and ``compare`` as plain data (what ``dsd-measure schema`` prints).

    ``detect=True`` adds ``converters``: the names a form can offer and whether each program is on
    PATH on this machine. Everything else is the same on every machine for one version.
    """
    verbs = {}
    for verb, spec in OPTIONS.items():
        opts = []
        for o in spec["options"]:
            e = {"name": o["name"], "type": o["type"], "required": bool(o.get("required")),
                 "positional": bool(o.get("positional")), "advanced": bool(o.get("advanced")),
                 "flags": list(o.get("flags", [])), "default": o.get("default"), "help": o["help"]}
            if "choices" in o:
                e["choices"] = [dict(c) for c in o["choices"]]
            if "min_items" in o:
                e["min_items"] = o["min_items"]
            opts.append(e)
        verbs[verb] = {"summary": spec["summary"], "options": opts}
    out = {"schema": SCHEMA_VERSION, "dsd_measure": __version__, "verbs": verbs}
    if detect:
        out["converters"] = converters()
    return out


def add_arguments(parser, verb):
    """Give an ``argparse`` parser the arguments of ``verb``, from the option table."""
    for o in _options(verb):
        if o.get("positional"):
            kw = {"help": o["help"], "metavar": o["name"].upper()}
            if o["type"] == "list":
                kw["nargs"] = "+"
            parser.add_argument(o["name"], **kw)
        elif o["type"] == "boolean":
            parser.add_argument(*o["flags"], dest=o["name"], action="store_true", help=o["help"])
        elif o["type"] == "choice":
            parser.add_argument(*o["flags"], dest=o["name"], choices=[c["value"] for c in o["choices"]],
                                default=o.get("default"), help=o["help"])
        elif o["type"] == "integer":
            parser.add_argument(*o["flags"], dest=o["name"], type=int, metavar="N", help=o["help"])
        else:
            parser.add_argument(*o["flags"], dest=o["name"], help=o["help"])


def from_namespace(verb, namespace):
    """The settings dict of ``verb`` from parsed command-line arguments."""
    return {o["name"]: getattr(namespace, o["name"]) for o in _options(verb) if getattr(namespace, o["name"], None) is not None}


def settings(verb, values):
    """Check ``values`` (a dict, from the command line or a form) against the schema and fill in the defaults.

    An unknown name, a missing required setting, a value of the wrong type or outside the choices is
    a ``UserError`` that names the setting.
    """
    opts = {o["name"]: o for o in _options(verb)}
    unknown = sorted(set(values) - set(opts))
    if unknown:
        raise UserError(f"{verb}: unknown setting(s) {', '.join(unknown)} (settings: {', '.join(opts)})")
    out = {}
    for name, o in opts.items():
        v = values.get(name)
        if v is None:
            if o.get("required"):
                raise UserError(f"{verb}: {name} is needed ({o['help']})")
            out[name] = o.get("default")
            continue
        t = o["type"]
        if t == "boolean":
            ok = isinstance(v, bool)
        elif t == "integer":
            ok = isinstance(v, int) and not isinstance(v, bool)
        elif t == "list":
            ok = isinstance(v, (list, tuple)) and all(isinstance(x, str) and x.strip() for x in v)
            v = list(v) if ok else v
        else:
            ok = isinstance(v, str)
        if not ok:
            raise UserError(f"{verb}: {name} must be {_TYPE_WORDS[t]}, not {v!r}")
        if t == "choice" and v not in [c["value"] for c in o["choices"]]:
            raise UserError(f"{verb}: {name} must be one of {', '.join(c['value'] for c in o['choices'])}, not {v!r}")
        if t == "list" and len(v) < o.get("min_items", 0):
            raise UserError(f"{verb}: {name} needs at least {o['min_items']} entries ({o['help']})")
        if t == "string" and o.get("required") and not v.strip():
            raise UserError(f"{verb}: {name} is needed ({o['help']})")
        out[name] = v
    if out.get("jobs") is not None and out["jobs"] < 1:
        raise UserError(f"{verb}: jobs must be 1 or more")
    return out


_TYPE_WORDS = {"boolean": "true or false", "integer": "a whole number", "list": "a list of non-empty texts",
               "string": "a text", "choice": "a text"}


# ---------------------------------------------------------------- from settings to a job

def is_file_name(item):
    """True for a name that ends like an audio file this tool reads (it need not exist: the reader says so)."""
    return Path(item).suffix.lower() in FILE_SUFFIXES


def one_device_suite(converter, command=None, args=None, klass="A", profile="quick", out="report", label="quick"):
    """The suite file text for one named converter (what ``quick`` and ``check`` run); ``label`` starts the suite's name."""
    from .adapters import NOT_A_CONVERTER, PRESETS, unknown_name_message
    if converter in NOT_A_CONVERTER and not command:
        raise UserError(unknown_name_message(converter))
    if klass == "C":
        if converter == "reference":
            if command or args:
                raise UserError("the built-in reference converter takes no --command or --args")
            adapter_lines = ['adapter = "reference"']
        elif command:
            if args:
                raise UserError("--args goes with a preset; with --command, put the arguments in the command itself")
            adapter_lines = ['adapter = "cli"', f"command = {json.dumps(command)}"]
        else:
            raise UserError("class C (DSD in, DSD out) needs --command \"tool {input} {output}\" (both DSF files), "
                            "or the name 'reference' for the built-in converter; the presets are DSD to PCM tools")
        return "\n".join(["[suite]", f'name = {json.dumps(f"{label}: {converter}")}', f'profile = "{profile}"',
                          f"out = {json.dumps(out)}", "", "[[device]]", f"name = {json.dumps(converter)}", *adapter_lines,
                          'class = "C"']) + "\n"
    if converter == "reference":  # both halves of the reference chain
        devs = [("reference decoder", "A", 'out_rate = 44100'), ("reference modulator", "B", "")]
        spec = ["[suite]", f'name = "{label}: reference chain"', f'profile = "{profile}"', f"out = {json.dumps(out)}"]
        for name, k, extra in devs:
            spec += ["", "[[device]]", f'name = "{name}"', 'adapter = "reference"', f'class = "{k}"']
            spec += [extra] if extra else []
    else:
        if not command and converter not in PRESETS:
            raise UserError(unknown_name_message(converter))
        spec = ["[suite]", f'name = {json.dumps(f"{label}: {converter}")}', f'profile = "{profile}"', f"out = {json.dumps(out)}", "",
                "[[device]]", f"name = {json.dumps(converter)}", f"adapter = {json.dumps('cli' if command else converter)}",
                f'class = "{klass}"']
        if command and args:
            raise UserError("--args goes with a preset; with --command, put the arguments in the command itself")
        if command:
            spec.append(f"command = {json.dumps(command)}")
        elif args:
            spec.append(f"args = {json.dumps(args)}")
    return "\n".join(spec) + "\n"


def _device_table(item):
    """The ``[[device]]`` lines for one item of ``compare`` (a class A device)."""
    from .adapters import PRESETS, reject_non_converter
    t = item.strip()
    m = re.fullmatch(r"reference(?:@(\d+))?", t)
    if m:
        rate = int(m.group(1) or 352800)
        name = "reference decoder" if not m.group(1) else f"reference decoder {rate / 1000:g} kHz"
        return ["[[device]]", f"name = {json.dumps(name)}", 'adapter = "reference"', 'class = "A"', f"out_rate = {rate}"]
    if "=" in t and "{input}" in t:
        name, cmd = t.split("=", 1)
        if not name.strip():
            raise UserError(f"{item!r}: give the converter a name before the = sign, for example mytool='mytool {{input}} {{output}}'")
        return ["[[device]]", f"name = {json.dumps(name.strip())}", 'adapter = "cli"', 'class = "A"',
                f"command = {json.dumps(cmd.strip())}"]
    name, _, args = t.partition(":")
    reject_non_converter(name)
    if name in PRESETS:
        args = args.strip()
        lines = ["[[device]]", f"name = {json.dumps(name if not args else f'{name} {args}')}", f"adapter = {json.dumps(name)}",
                 'class = "A"']
        return lines + ([f"args = {json.dumps(args)}"] if args else [])
    raise UserError(f"unknown converter {item!r}: use reference, reference@RATE, a preset ({', '.join(sorted(PRESETS))}), "
                    "PRESET:ARGS or NAME=COMMAND with {input} and {output}")


def resolve(verb, values):
    """Turn the settings of ``verb`` into a job: which engine runs, with what. Measures nothing.

    A job is a dict with ``kind``: ``"suite"`` (``suite`` is the suite file text, as for ``run``),
    ``"null"`` (``source`` and ``devices``, as for ``null``) or ``"content"`` (``files``, analysed as
    by ``dr``). It also carries the validated ``settings`` and ``source``, the command it stands for.
    """
    s = settings(verb, values)
    if verb == "check":
        target = s["target"].strip()
        if is_file_name(target) and not s["command"]:
            job = {"kind": "content", "files": [target]}
        else:
            job = {"kind": "suite", "suite": one_device_suite(target, s["command"], s["args"], s["device_class"],
                                                             s["profile"], s["out"] or "report", label="check")}
        job["source"] = f"dsd-measure check {target}"
    else:
        items = [i.strip() for i in s["items"]]
        files = [is_file_name(i) and not ("=" in i and "{input}" in i) for i in items]
        if all(files):
            job = {"kind": "content", "files": items}
        elif files[0] and not any(files[1:]):
            if Path(items[0]).suffix.lower() not in DSD_SUFFIXES:
                raise UserError(f"{items[0]!r} is not a DSD file: decoders are compared on a DSF or DFF file. "
                                "To measure converters with the built-in test signals, name the converters only")
            devs = items[1:]
            if len(devs) == 1 and not re.fullmatch(r"reference(@\d+)?", devs[0]):
                devs = ["reference"] + devs  # one decoder named: compare it with the built-in reference
            if len(devs) < 2:
                raise UserError("compare needs a decoder that is not the reference next to the DSD file, for example: "
                                f"dsd-measure compare {items[0]} ffmpeg")
            job = {"kind": "null", "file": items[0], "devices": devs}
        elif not any(files):
            spec = ["[suite]", f'name = {json.dumps("compare: " + ", ".join(items))}', f'profile = "{s["profile"]}"',
                    f"out = {json.dumps(s['out'] or 'report')}"]
            for item in items:
                spec += [""] + _device_table(item)
            job = {"kind": "suite", "suite": "\n".join(spec) + "\n"}
        else:
            raise UserError("compare takes converters only, or one DSD file followed by decoders, or audio files only; "
                            f"got a mix it cannot read: {', '.join(items)}")
        job["source"] = "dsd-measure compare " + " ".join(items)
    job["verb"], job["settings"] = verb, s
    return job


# ---------------------------------------------------------------- running a job

#: The figures of the content analysis that are put side by side for two or more files: key, label, unit.
CONTENT_ROWS = [("dr", "DR", ""), ("integrated_lufs", "integrated loudness", " LUFS"), ("loudness_range_lu", "loudness range", " LU"),
                ("sample_peak_dbfs", "sample peak", " dBFS"), ("true_peak_dbtp", "true peak", " dBTP"), ("plr_db", "PLR", " dB"),
                ("crest_factor_db", "crest factor", " dB"), ("clipped_runs", "clipped runs", "")]


def content_table(results):
    """The figures of two or more analysed files side by side, with the difference from the first."""
    lines = ["Side by side (difference from the first file in brackets):"]
    for key, label, unit in CONTENT_ROWS:
        cells = []
        for r in results:
            v = r.get(key)
            cell = "n/a" if v is None else f"{v}{unit}"
            first = results[0].get(key)
            if r is not results[0] and v is not None and first is not None:
                cell += f" ({v - first:+.2f})" if isinstance(v, float) or isinstance(first, float) else f" ({v - first:+d})"
            cells.append(cell)
        lines.append(f"  {label:<20}" + "   ".join(cells))
    lines.append("These are figures of the files (the music as mastered), not of a converter.")
    return "\n".join(lines)


def run_suite_text(text, out, profile, plan=False, verbose=False, source=None, jobs=None, cache=None, log=None):
    """Run suite file text as ``dsd-measure run`` runs a suite file; returns ``run_suite``'s result."""
    from .run import run_suite
    with tempfile.TemporaryDirectory() as d:
        p = Path(d) / "suite.toml"
        p.write_text(text, encoding="utf-8")
        return run_suite(p, out, profile, log=log, plan=plan, verbose=verbose, source=source, jobs=jobs, cache=cache)


def execute(job, log=print):
    """Run a job from ``resolve``; returns the exit status (0 done, 1 a test failed or a pair could not be aligned)."""
    s = job["settings"]
    if job["kind"] == "suite":
        _, failed = run_suite_text(job["suite"], s["out"] or "report", s["profile"], plan=s["plan"], verbose=s["verbose"],
                                   source=job["source"], jobs=s["jobs"], cache=False if s["no_cache"] else None,
                                   log=log if log is not print else None)
        return EXIT_TESTS_FAILED if failed else EXIT_OK
    if job["kind"] == "null":
        out = s["out"] or "null-report"
        if s["plan"]:
            log(f"Plan for {job['source']} (nothing has been run)\n\n"
                f"Null test on {job['file']}: decode it with {', '.join(job['devices'])}; align each of the others with the first "
                f"in time and level and report the difference.\nReport: {out}/index.html\n"
                "Run it for real by taking --plan off the same command.")
            return EXIT_OK
        from .nulltest.run import options_from, run_null
        res = run_null(job["file"], job["devices"], options_from({}), out, [], False, log=log)
        return EXIT_TESTS_FAILED if res and res.get("untrustworthy") else EXIT_OK
    files = job["files"]
    if s["plan"]:
        log(f"Plan for {job['source']} (nothing has been run)\n\n"
            f"Content analysis of {', '.join(files)}: dynamic range, loudness, peaks and clipping of the music in "
            f"{'the file' if len(files) == 1 else 'each file, side by side'}. No converter is measured.\n"
            + (f"Figures: {s['out']}/content.json\n" if s["out"] else "")
            + "Run it for real by taking --plan off the same command.")
        return EXIT_OK
    from . import content
    results = [content.analyse(f) for f in files]
    for r in results:
        log(content.format_report(r))
    if len(results) > 1:
        log("")
        log(content_table(results))
    if s["out"]:
        outdir = Path(s["out"])
        outdir.mkdir(parents=True, exist_ok=True)
        (outdir / "content.json").write_text(json.dumps({"dsd_measure": __version__, "files": results}, indent=1) + "\n", encoding="utf-8")
        log(f"figures written to {outdir / 'content.json'}")
    return EXIT_OK


def run(verb, values, log=print):
    """``check`` or ``compare`` from a dict of settings: validate, decide the job, run it. Returns the exit status."""
    return execute(resolve(verb, values), log=log)
