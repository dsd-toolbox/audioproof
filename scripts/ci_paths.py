#!/usr/bin/env python3
"""Decide whether a pull request runs the code jobs.

A change is docs-only when every file is under ``docs/`` and is not
``docs/quality/`` or ``docs/high-rates.md``. Tests read both of those, so
they still run the code jobs. An empty list is not docs-only: the code jobs run.

    python3 scripts/ci_paths.py -
reads one path per line and prints ``true`` (run the code jobs) or ``false``.
"""

import re
import sys

#: ``rust/`` is the Rust port, a program of its own with its own jobs: the Python jobs have nothing to test in it.
_DOCS = re.compile(r"^(docs/(?!quality/|high-rates\.md$)|rust/)")


def docs_only(paths):
    """True when every path is a docs file that no test reads."""
    return bool(paths) and all(_DOCS.search(p) for p in paths)


def main(argv):
    if argv[1:] == ["-"]:
        paths = [line.strip() for line in sys.stdin if line.strip()]
    else:
        paths = argv[1:]
    print("false" if docs_only(paths) else "true")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
