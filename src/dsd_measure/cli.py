"""Command line: ``dsd-measure check|compare|run|quick|null|ui|signals|init|modcheck|versions`` and more."""

import argparse
import json
import re
import sys
import tomllib
from pathlib import Path

from . import __version__
from .errors import UserError

#: Exit status: 0 everything ran; 1 the report was written but some tests raised an error
#: (see "Not run, and why"); 2 a fatal error (bad suite file, unknown adapter, missing tool,
#: unsafe cache) with no report; 130 interrupted with Ctrl-C.
EXIT_OK, EXIT_TESTS_FAILED, EXIT_FATAL, EXIT_INTERRUPTED = 0, 1, 2, 130


def main(argv=None):
    try:
        return _main(argv)
    except KeyboardInterrupt:
        print("dsd-measure: interrupted", file=sys.stderr)
        return EXIT_INTERRUPTED
    except UserError as e:
        print(f"dsd-measure: error: {e}", file=sys.stderr)
        return EXIT_FATAL
    except (OSError, ValueError, KeyError, RuntimeError, tomllib.TOMLDecodeError) as e:
        print(f"dsd-measure: error: {type(e).__name__}: {e}", file=sys.stderr)
        return EXIT_FATAL


GUIDE = """\
dsd-measure measures DSD to PCM converters and PCM to DSD modulators. What do you want to do?

  dsd-measure quick ffmpeg                  measure a decoder you have installed (ffmpeg, dsd2pcm, sox-dsd)
  dsd-measure null track.dsf ffmpeg         compare it with the reference decoder on your own DSF file
  dsd-measure run suite.toml                run a suite file of several devices side by side

Add --plan to quick, null or run to see what would happen first. More: dsd-measure --help
"""


def _speed_options(p):
    p.add_argument("-j", "--jobs", type=int, metavar="N",
                   help="worker processes (default: all cores up to 4, then half of them, at most 16, fewer when memory is short; "
                        "1 runs the tests one after the other). "
                        "The results do not depend on it")
    p.add_argument("--no-cache", action="store_true",
                   help="do not read or write the cache of encoded test signals (the results are the same, the run is slower)")


def _main(argv=None):
    argv = sys.argv[1:] if argv is None else list(argv)
    if not argv:
        print(GUIDE, end="")
        return EXIT_OK
    if Path(argv[0]).suffix.lower() in (".dsf", ".dff") and not argv[0].startswith("-"):
        raise UserError(f"{argv[0]!r} is a DSD file, not a command. To compare decoders on this file: "
                        f"dsd-measure null {argv[0]} ffmpeg")
    ap = argparse.ArgumentParser(prog="dsd-measure", description="Deterministic measurements for DSD and PCM converters.")
    ap.add_argument("--version", action="version", version=__version__)
    sub = ap.add_subparsers(dest="cmd", required=True)

    r = sub.add_parser("run", help="run a suite file (TOML) and write a report")
    r.add_argument("suite")
    r.add_argument("-o", "--out")
    r.add_argument("--profile", choices=["gate", "quick", "full"],
                   help="gate: the few tests a release check needs; quick: every test, short signals; full: the footprint's durations")
    r.add_argument("--only", nargs="*", help="run only these tests (see docs/options.md)")
    r.add_argument("--plan", action="store_true", help="print what would be measured, against what and with which signals, then exit")
    r.add_argument("-v", "--verbose", action="store_true", help="show device details while running")

    _speed_options(r)

    q = sub.add_parser("quick", help="measure one converter with the quick profile")
    q.add_argument("converter", help="'reference', a tool preset (ffmpeg, dsd2pcm, sox-dsd) or any name with --command")
    q.add_argument("--command", help="command template with {input} and {output}")
    q.add_argument("--args", help="extra arguments for a preset, put after the program name (for example --args '--filter pysacd'; write --args=--dither when the value starts with a dash)")
    q.add_argument("--class", dest="klass", choices=["A", "B", "C"], default="A",
                   help="A: DSD to PCM, B: PCM to DSD, C: DSD to DSD (needs --command, or 'reference' for the built-in converter)")
    q.add_argument("-o", "--out", default="report")
    q.add_argument("--profile", choices=["gate", "quick", "full"], default="quick")
    q.add_argument("--plan", action="store_true", help="print what would be measured, then exit")
    q.add_argument("-v", "--verbose", action="store_true", help="show device details while running")

    _speed_options(q)

    c = sub.add_parser("cache", help="show or empty the cache of encoded test signals",
                       description="Encoded test signals are kept per user and reused by later runs; see the user guide, Speed.")
    c.add_argument("--clear", action="store_true", help="delete every cached test signal")
    c.add_argument("--key", action="store_true",
                   help="print the name a CI system should save and restore the cache folder under, then exit")

    g = sub.add_parser("gate", help="release gate: fail when a new result is worse than an old one beyond repeatability",
                       description="Compares two device report folders made with the same suite and profile (for example the "
                                   "previous release and the candidate). Judges the measured figures, not the bytes of the output. "
                                   "Exit status 0: no figure is worse; 1: at least one is worse or no longer measured.")
    g.add_argument("old", help="device report folder (or results.json) of the previous version")
    g.add_argument("new", help="device report folder (or results.json) of the new version")
    g.add_argument("--scale", type=float, default=1.0, help="multiply every repeatability by this (default 1)")
    g.add_argument("--json", dest="json_out", help="also write the comparison to this file")

    ck = sub.add_parser("limits", help="measured mode: fail when a figure of one result is outside absolute limits",
                        description="Judges one device report folder (or results.json) against a thresholds file (TOML: a preset "
                                    "and/or [limits] with min, max or abs_max per figure). For codecs, resamplers and DSD/PCM "
                                    "converters. Exit status 0: every limit holds; 1: a figure is outside its limit or not measured.")
    ck.add_argument("results", help="device report folder (or results.json)")
    ck.add_argument("--thresholds", required=True, help="thresholds file (TOML)")
    ck.add_argument("--json", dest="json_out", help="also write the verdict to this file")

    st = sub.add_parser("stimuli", help="write or check the table of SHA-256 hashes of every test signal",
                        description="--write FILE makes every test signal of the quick profile and records the SHA-256 of each file and the "
                                    "versions it was made with. --check FILE makes them again and compares: PCM signals must be identical, "
                                    "DSD signals (a chaotic modulator's bitstream) are reported and fail only with --strict-dsd. Takes about two minutes.")
    g2 = st.add_mutually_exclusive_group(required=True)
    g2.add_argument("--write", metavar="FILE")
    g2.add_argument("--check", metavar="FILE")
    st.add_argument("--strict-dsd", action="store_true", help="a difference in a DSD signal is a failure")

    n = sub.add_parser("null", help="real-music null test: how much does a decoder differ from the reference on your DSD file?",
                       description="Example: dsd-measure null track.dsf ffmpeg compares ffmpeg with the built-in reference decoder on track.dsf.")
    n.add_argument("items", nargs="*", metavar="FILE|DEVICE",
                   help="the DSF or DFF file, then the decoders to compare: a preset (ffmpeg, dsd2pcm, sox-dsd), reference[@RATE], "
                        "NAME=COMMAND or a [[device]] name from --suite. The built-in reference decoder is the baseline unless you name two or more")
    n.add_argument("--source", help="DSF or DFF file (or [null] source in --suite); the same as the first argument")
    n.add_argument("--device", action="append", default=[], help="a decoder, as above; give two or more to choose the baseline (the first)")
    n.add_argument("--suite", help="suite file with [[device]] tables and an optional [null] table")
    n.add_argument("-o", "--out", "--out-dir", dest="out")
    n.add_argument("--trim-start", type=float, help="seconds cut at the start (default 0.5)")
    n.add_argument("--trim-end", type=float, help="seconds cut at the end (default 0.5)")
    n.add_argument("--start", type=float, help="analyse from this time in the file, in seconds")
    n.add_argument("--duration", type=float, help="analyse this many seconds")
    n.add_argument("--rate", type=int, help="common rate in Hz (default: the lower of the two devices' rates)")
    n.add_argument("--max-delay", type=float, help="longest delay searched either way, in seconds (default 0.5)")
    n.add_argument("--polarity", choices=["auto", "keep"], help="auto: detect and undo an inverted device (default)")
    n.add_argument("--gain", choices=["match", "none"], help="match: least-squares level match (default)")
    n.add_argument("--channels", type=int, nargs="+", help="channels to compare (default all)")
    n.add_argument("--diff-wav", action="store_true", help="also write the difference as a WAV file")
    n.add_argument("--diff-gain-db", type=float, help="gain on the difference WAV only (default 0: true level)")
    n.add_argument("--keep-work", action="store_true", help="keep the decoders' output files")

    i = sub.add_parser("init", help="write an example suite file")
    i.add_argument("path", nargs="?", default="suite.toml")

    s = sub.add_parser("signals", help="write every test signal a run feeds a device (to feed a device by hand)")
    s.add_argument("outdir", nargs="?", help="folder for the files (not needed with --list)")
    s.add_argument("--rate", type=int, default=88200, help="PCM rate of the test signals (default 88200)")
    s.add_argument("--class", dest="klass", choices=["A", "B", "C"], default="A",
                   help="A: DSF files for a DSD to PCM converter (default), B: WAV files for a PCM to DSD modulator, "
                        "C: DSF files for a DSD to DSD converter")
    s.add_argument("--profile", choices=["quick", "full"], default="quick")
    s.add_argument("--only", nargs="+", metavar="TEST", help="write the signals of these tests only (names as for run --only)")
    s.add_argument("--rates", type=int, nargs="*", default=[], help="extra DSD rates for the rate table, for example 5644800 11289600")
    s.add_argument("--list", action="store_true", help="print the catalogue of test signals and what each is for, then exit")

    m = sub.add_parser("modcheck", help="judge a PCM-to-DSD or DSD-to-DSD modulator at DSD512 and DSD1024 against fixed limits",
                       description="Feeds short generated signals to a modulator at each DSD rate, reads the DSD it writes with the "
                                   "reference decoder and compares each figure with its limit (docs/high-rates.md). Rates from DSD512 "
                                   "up are judged; lower rates are listed beside them as reference rows. Exit status 0: every judged "
                                   "rate meets every limit; 1: a limit is missed, a signal failed or no judged rate was measured; "
                                   "2: the check could not run.")
    mg = m.add_mutually_exclusive_group(required=True)
    mg.add_argument("--command", help="the modulator: a command with {input} (a stereo WAV, or a DSD64 DSF with --source dsd64), "
                                      "{output} (the DSD file it must write) and {rate} (the DSD rate in Hz)")
    mg.add_argument("--reference", action="store_true",
                    help="measure the built-in reference modulator instead: the floor of this meter at each rate, with two known defects read back")
    mg.add_argument("--compare", nargs=2, metavar="JSON",
                    help="compare the output bits recorded in two result files (two machines or two runs); exit 0 when identical")
    m.add_argument("--rates", nargs="+", default=["512", "1024"], metavar="RATE",
                   help="DSD rates: 64, 128, 256, 512, 1024, 512x48 (48 kHz family) or a rate in Hz (default: 512 1024)")
    m.add_argument("--form", choices=["gate", "full"], default="gate",
                   help="gate: the short form for a CI gate; full: adds the multitone, the level ladder, tones at 100 Hz, 10 and 19.9 kHz and a 20 s hold")
    m.add_argument("--source", choices=["pcm", "dsd64"], default="pcm",
                   help="what the modulator is fed: PCM (32-bit WAV) or DSD64 (DSF made by the reference modulator)")
    m.add_argument("--in-rate", type=int, default=88200, help="PCM rate of the generated signals (default 88200)")
    m.add_argument("--output-ext", choices=["dsf", "dff"], default="dsf", help="the file type the command writes (default dsf)")
    m.add_argument("--timeout", type=int, default=3600, help="seconds one call of the command may take (default 3600)")
    m.add_argument("--stimuli", metavar="DIR", help="keep the input files here and reuse the ones already there "
                                                    "(give two machines the same folder to compare their output bits)")
    m.add_argument("--floor", metavar="JSON", help="a result of --reference: figures within 6 dB of the meter's own floor are marked")
    m.add_argument("--keep", action="store_true", help="keep the device's output files in OUT/work")
    m.add_argument("-o", "--out", default="modcheck", help="folder for modcheck.json and modcheck.md (default modcheck)")
    u = sub.add_parser("ui", help="open the measurement UI in your browser (local only)")
    u.add_argument("--port", type=int, default=0, choices=range(0, 65536), metavar="PORT", help="port (default: a free one)")
    u.add_argument("--host", default="127.0.0.1", help="loopback address only (default 127.0.0.1)")
    u.add_argument("--no-browser", action="store_true", help="print the link, do not open a browser")
    u.add_argument("--data-dir", help="where uploads and reports are kept")
    u.add_argument("--only", nargs="*", help="limit every run to these tests (see docs/options.md)")

    sub.add_parser("versions", help="print tool versions")
    from . import verbs
    examples = {"check": "dsd-measure check ffmpeg measures ffmpeg; dsd-measure check track.dsf reads the figures of a file.",
                "compare": "dsd-measure compare ffmpeg reference measures both side by side; dsd-measure compare track.dsf ffmpeg "
                           "compares ffmpeg with the reference decoder on track.dsf."}
    for verb, example in examples.items():
        vp = sub.add_parser(verb, help=verbs.OPTIONS[verb]["summary"],
                            description=f"Guided command: {verbs.OPTIONS[verb]['summary']}. Examples: {example}")
        verbs.add_arguments(vp, verb)
    sc = sub.add_parser("schema", help="print the settings of check and compare as JSON (for a front end)",
                        description="Prints every setting of the check and compare commands (name, type, choices, default, help) and "
                                    "the converters known by name, with whether each is installed on this machine.")
    sc.add_argument("--no-detect", action="store_true", help="leave out the list of converters (the rest is the same on every machine)")
    d = sub.add_parser("dr", help="dynamic range, loudness, peaks and clipping of one track (WAV, AIFF, DSF or DFF)",
                       description="Content analysis of the music in one file: DR value, integrated loudness (LUFS), loudness range, "
                                   "sample and true peak, PLR, crest factor and clipped runs. A DSF file is decoded to 44.1 kHz and "
                                   "measured in 0-20 kHz. A folder gives a list of its tracks and the album DR. Example: dsd-measure dr track.wav")
    d.add_argument("file", help="a WAV, AIFF, DSF or DFF file, or a folder of them (one album)")
    d.add_argument("--against", metavar="FOLDER", help="with a folder: compare it track by track with another release in FOLDER "
                                                      "(tracks matched by title, then by position)")
    d.add_argument("--null", action="store_true", help="with --against: also null each matched pair after fitting offset and level")
    d.add_argument("--json", dest="json_out", help="also write the figures to this file")
    d.add_argument("--plot", metavar="DIR", help="also write plots to DIR: loudness over time, and with --against the "
                                                 "third-octave spectra of both releases")

    a = ap.parse_args(argv)

    if a.cmd == "run":
        from .run import run_suite
        _, failed = run_suite(a.suite, a.out, a.profile, a.only, plan=a.plan, verbose=a.verbose, jobs=a.jobs,
                              cache=False if a.no_cache else None)
        return EXIT_TESTS_FAILED if failed else EXIT_OK
    elif a.cmd == "quick":
        from . import verbs
        spec = verbs.one_device_suite(a.converter, a.command, a.args, a.klass, a.profile, a.out)
        _, failed = verbs.run_suite_text(spec, a.out, a.profile, plan=a.plan, verbose=a.verbose,
                                         source=f"dsd-measure quick {a.converter}", jobs=a.jobs,
                                         cache=False if a.no_cache else None)
        return EXIT_TESTS_FAILED if failed else EXIT_OK
    elif a.cmd == "stimuli":
        from . import stimuli
        table = stimuli.collect(log=print)
        if a.write:
            Path(a.write).write_text(stimuli.render(table, stimuli.environment()), encoding="utf-8")
            print(f"wrote {len(table)} hashes to {a.write}")
            return EXIT_OK
        want, env = stimuli.parse(Path(a.check).read_text(encoding="utf-8"))
        print(f"table made with: {', '.join(f'{k} {v}' for k, v in env.items())}")
        print(f"this machine:    {', '.join(f'{k} {v}' for k, v in stimuli.environment().items())}")
        ok, lines = stimuli.verdict(stimuli.compare(want, table), a.strict_dsd)
        print("\n".join(lines))
        print("OK" if ok else "FAIL")
        return EXIT_OK if ok else EXIT_TESTS_FAILED
    elif a.cmd == "null":
        from .nulltest.run import load_suite, options_from, run_null
        sdev, ncfg = load_suite(a.suite) if a.suite else ([], {})
        cfg = dict(ncfg)
        for k in ("trim_start", "trim_end", "start", "duration", "rate", "max_delay", "polarity", "gain", "channels",
                  "diff_gain_db"):
            if getattr(a, k) is not None:
                cfg[k] = getattr(a, k)
        if a.diff_wav:
            cfg["diff_wav"] = True
        items = list(a.items)
        source = a.source
        if not source and items and (Path(items[0]).suffix.lower() in (".dsf", ".dff") or Path(items[0]).is_file()):
            source = items.pop(0)
        source = source or cfg.get("source")
        devs = a.device + items or cfg.get("devices", [])
        if len(devs) == 1 and not re.fullmatch(r"reference(@\d+)?", devs[0].strip()):
            devs = ["reference"] + devs  # one decoder named: compare it with the built-in reference
        if not source or len(devs) < 2:
            raise UserError("null needs a DSD file and a decoder to compare, for example: dsd-measure null track.dsf ffmpeg "
                            "(the built-in reference decoder is the baseline); see dsd-measure null --help")
        res = run_null(source, devs, options_from(cfg), a.out or cfg.get("out", "null-report"), sdev, a.keep_work)
        if res and res.get("untrustworthy"):
            return EXIT_TESTS_FAILED  # the report is written, but a pair could not be aligned
    elif a.cmd == "dr":
        from . import content
        if a.null and not a.against:
            raise UserError("--null needs --against")
        if a.against:
            if not (Path(a.file).is_dir() and Path(a.against).is_dir()):
                raise UserError("--against compares two album folders; give a folder first and a folder after --against")
            res = content.compare_albums(content.analyse_album(a.file), content.analyse_album(a.against))
            if a.null:
                content.null_pairs(res, a.file, a.against)
            print(content.format_album_comparison(res))
            if a.null:
                print(content.format_null_lines(res))
            if a.plot:
                from . import contentplot
                print("plots: " + ", ".join(str(p) for p in contentplot.plot_pair(res, a.file, a.against, a.plot)))
        elif Path(a.file).is_dir():
            res = content.analyse_album(a.file)
            print(content.format_album_report(res))
        else:
            res = content.analyse(a.file)
            print(content.format_report(res))
        if a.plot and not a.against:
            from . import contentplot
            print("plots: " + ", ".join(str(p) for p in contentplot.plot_one(a.file, a.plot)))
        if a.json_out:
            Path(a.json_out).write_text(json.dumps(res, indent=1) + "\n", encoding="utf-8")
    elif a.cmd == "init":
        from .run import EXAMPLE_SUITE
        Path(a.path).write_text(EXAMPLE_SUITE, encoding="utf-8")
        print(f"wrote {a.path}")
    elif a.cmd == "signals":
        from . import plan as pl
        if a.list:
            print(pl.list_signals())
            return 0
        if not a.outdir:
            ap.error("signals needs a folder to write to, or --list")
        out = Path(a.outdir)
        out.mkdir(parents=True, exist_ok=True)
        from .adapters import write_signal_set
        m = write_signal_set(out, a.klass, a.profile, a.rate, rates=a.rates, only=a.only)
        print(f"wrote {len(m['files'])} test signals (class {a.klass}, profile {a.profile}) and signals.json to {out}")
    elif a.cmd == "gate":
        from . import gate
        if a.scale <= 0:
            raise UserError("--scale must be above 0")
        return EXIT_OK if gate.run(a.old, a.new, a.scale, a.json_out) else EXIT_TESTS_FAILED
    elif a.cmd == "limits":
        from . import thresholds
        try:
            ok = thresholds.run(a.results, a.thresholds, a.json_out)
        except (FileNotFoundError, ValueError) as e:
            raise UserError(str(e)) from None
        return EXIT_OK if ok else EXIT_TESTS_FAILED
    elif a.cmd == "modcheck":
        from . import modcheck as mc
        if a.compare:
            same = mc.compare_hashes(*a.compare)
            return EXIT_FATAL if same is None else EXIT_OK if same else EXIT_TESTS_FAILED
        res = mc.run(None if a.reference else a.command, [mc.parse_rate(r) for r in a.rates], a.form, a.source, a.in_rate,
                     a.out, a.stimuli, a.output_ext, a.timeout, a.keep, mc.floor_from(a.floor) if a.floor else None)
        print(f"Result: {a.out}/modcheck.json")
        return EXIT_OK if res["pass"] else EXIT_TESTS_FAILED
    elif a.cmd == "cache":
        from . import stimcache
        if a.key:
            print(stimcache.gate_key())
            return EXIT_OK
        if a.clear:
            print(f"deleted {stimcache.clear() / 2**20:.1f} MiB of cached test signals")
        u = stimcache.usage()
        print(f"{u['directory']}: {u['entries']} test signals, {u['bytes'] / 2**20:.1f} MiB (limit {u['limit_bytes'] / 2**20:.0f} MiB)"
              + ("" if stimcache.enabled() else "; the cache is switched off (DSD_MEASURE_NO_CACHE)"))
    elif a.cmd == "ui":
        from .webui.server import default_data_dir, serve
        try:
            return serve(a.data_dir or default_data_dir(), a.host, a.port, a.only, not a.no_browser)
        except ValueError as e:
            print(f"dsd-measure: {e}", file=sys.stderr)
            return EXIT_FATAL
    elif a.cmd in ("check", "compare"):
        return verbs.run(a.cmd, verbs.from_namespace(a.cmd, a))
    elif a.cmd == "schema":
        print(json.dumps(verbs.schema(detect=not a.no_detect), indent=1))
    elif a.cmd == "versions":
        from .run import versions
        print(json.dumps(versions(), indent=1))
    return EXIT_OK


if __name__ == "__main__":
    sys.exit(main())
