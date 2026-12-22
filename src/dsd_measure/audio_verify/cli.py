"""``audio-verify run``: exit status 0 pass, 1 mismatch, 2 could not run."""

import argparse
import json
import sys
from pathlib import Path

from .verify import CouldNotRun, run


def _report(res, out):
    lines = [f"audio-verify: {res['result'].upper()} ({res['mode']})"]
    if res["mode"] == "bit-exact":
        lines.append(f"files: {res['files']}, damaged inputs tried: {res['mutations']}, accepted by the decoder but refused by the reference: {res['lenient']}")
    else:
        lines += [f"{s['signal']}: {s.get('snr_db', 'n/a')} dB" for s in res["signals"]]
    lines += [f"FAIL {f['file']}: {f['detail']}" for f in res["failures"]]
    if res["failure_count"] > len(res["failures"]):
        lines.append(f"... {res['failure_count'] - len(res['failures'])} more failures not listed")
    text = "\n".join(lines) + "\n"
    (out / "report.txt").write_text(text, encoding="utf-8")
    return text


def main(argv=None):
    p = argparse.ArgumentParser(prog="audio-verify", description="Check a codec against its reference.")
    sub = p.add_subparsers(dest="cmd", required=True)
    r = sub.add_parser("run", help="run the check")
    r.add_argument("--codec", default="flac")
    r.add_argument("--command", required=True, help="command for one file, with {input} and {output}; no shell")
    r.add_argument("--mode", choices=("bit-exact", "measured"), default="bit-exact")
    r.add_argument("-o", "--out", default="audio-verify", help="report folder")
    r.add_argument("--json", help="write the result as JSON to this file")
    r.add_argument("--corpus", help="folder of extra .flac files (for example the official conformance files)")
    r.add_argument("--reference", choices=("in-tree", "flac"), default="in-tree", help="reference decoder")
    r.add_argument("--sweep", type=int, default=24, help="corruption cases per file (0 to skip)")
    r.add_argument("--fuzz", type=int, default=24, help="fuzzed cases per file (0 to skip)")
    r.add_argument("--seed", default="1")
    r.add_argument("--min-snr-db", type=float, default=60.0, help="measured mode: signal-to-error limit")
    a = p.parse_args(argv)
    try:
        out = Path(a.out)
        out.mkdir(parents=True, exist_ok=True)
        res = run(a.codec, a.command, a.mode, a.corpus, a.reference, a.sweep, a.fuzz, a.seed, a.min_snr_db)
    except CouldNotRun as e:
        print(f"audio-verify: could not run: {e}", file=sys.stderr)
        return 2
    except OSError as e:
        print(f"audio-verify: could not run: {e}", file=sys.stderr)
        return 2
    sys.stdout.write(_report(res, out))
    if a.json:
        Path(a.json).write_text(json.dumps(res, indent=1) + "\n", encoding="utf-8")
    return 0 if res["result"] == "pass" else 1


if __name__ == "__main__":
    sys.exit(main())
