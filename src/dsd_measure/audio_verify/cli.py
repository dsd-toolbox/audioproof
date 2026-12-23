"""audio-verify command line.

    audio-verify run --codec flac --command "my-decoder {input} {output}" -o DIR [--json FILE]

Exit status: 0 pass, 1 mismatch or crash found, 2 the run could not be set up or completed.
"""

import argparse
import json
import os
import sys

from . import harness


def _parser():
    p = argparse.ArgumentParser(
        prog="audio-verify", description="Check a codec against its reference implementation."
    )
    sub = p.add_subparsers(dest="verb", required=True)
    r = sub.add_parser("run", help="run the check")
    r.add_argument("--codec", default="flac", help="codec to verify (flac)")
    r.add_argument("--mode", default="bit-exact", choices=["bit-exact", "measured"])
    r.add_argument(
        "--command",
        required=True,
        help="decoder command with {input} and {output}; run without a shell",
    )
    r.add_argument("-o", "--out", default="audio-verify", help="report folder")
    r.add_argument("--json", help="write the result as JSON to this file")
    r.add_argument(
        "--corpus", help="folder of extra .flac files (for example conformance files you may use)"
    )
    r.add_argument(
        "--fuzz", type=int, default=200, help="number of fuzzed inputs (default 200; 0 to skip)"
    )
    r.add_argument("--seed", type=int, default=1, help="fuzz seed")
    r.add_argument("--corrupt-per-file", type=int, default=24, help="bit flips per corpus file")
    r.add_argument("--timeout", type=float, default=30.0, help="seconds allowed per file")
    return p


def main(argv=None):
    args = _parser().parse_args(argv)
    try:
        if args.codec != "flac":
            raise harness.UsageError(f"codec {args.codec!r} is not supported yet (flac only)")
        if args.mode != "bit-exact":
            raise harness.UsageError("mode 'measured' is not available yet; use bit-exact")
        report = harness.run(
            args.command,
            args.out,
            args.corpus,
            args.corrupt_per_file,
            args.fuzz,
            args.seed,
            args.timeout,
            log=lambda s: print(s, flush=True),
        )
    except harness.UsageError as e:
        print(f"audio-verify: {e}", file=sys.stderr)
        return 2
    result = report.as_dict()
    os.makedirs(args.out, exist_ok=True)
    text = json.dumps(result, indent=2)
    with open(os.path.join(args.out, "report.json"), "w", encoding="utf-8") as f:
        f.write(text + "\n")
    if args.json:
        with open(args.json, "w", encoding="utf-8") as f:
            f.write(text + "\n")
    for f in result["failures"][:20]:
        print(f"FAIL {f['kind']}: {f['case']}: {f['detail']}")
    extra = len(report.failures) - min(20, len(result["failures"]))
    if extra > 0:
        print(f"... and {extra} more (see report.json)")
    print(
        f"audio-verify: {result['result']}: {report.passed} of {report.cases} cases passed; "
        f"{report.accepted_damaged} damaged files were accepted by the command but not by the reference"
    )
    return 1 if report.failures else 0


if __name__ == "__main__":
    sys.exit(main())
