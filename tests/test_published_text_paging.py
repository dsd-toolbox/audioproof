"""The commit-paging loop of the published-text workflow, run against a fake curl that serves pages."""

import json
import re
import subprocess
from pathlib import Path

WORKFLOW = Path(__file__).resolve().parents[1] / ".forgejo" / "workflows" / "published-text.yml"


def _loop():
    text = WORKFLOW.read_text()
    m = re.search(r"^( +)page=1; echo '\[\]'.*?^\1done\n", text, re.S | re.M)
    assert m, "paging loop not found"
    return m.group(0)


def _run(tmp_path, total, per_page, ignore_page=False):
    fake = tmp_path / "bin"
    fake.mkdir()
    curl = fake / "curl"
    curl.write_text(
        "#!/bin/sh\n"
        'out=""; url=""\n'
        'while [ $# -gt 0 ]; do case "$1" in -o) out="$2"; shift;; http*) url="$1";; esac; shift; done\n'
        'page=${url##*page=}\n'
        f'python3 -I -B -c \'import json,sys; p=1 if {ignore_page} else int(sys.argv[1]); t={total}; s={per_page}; '
        'json.dump([{"sha":str(i)} for i in range((p-1)*s, min(p*s, t))], open(sys.argv[2],"w"))\' "$page" "$out"\n')
    curl.chmod(0o755)
    script = _loop().replace("/tmp/", f"{tmp_path}/")
    env = {"PATH": f"{fake}:/usr/bin:/bin", "TOKEN": "x", "API": "http://x", "REPO": "o/r", "PR": "1"}
    r = subprocess.run(["sh", "-eu", "-c", script], env=env, capture_output=True, text=True)
    return r, tmp_path / "pr-commits.json"


def test_multi_page(tmp_path):
    r, out = _run(tmp_path, 120, 50)
    assert r.returncode == 0, r.stderr
    assert len(json.load(open(out))) == 120


def test_small_server_cap(tmp_path):
    r, out = _run(tmp_path, 120, 20)
    assert r.returncode == 0, r.stderr
    assert len(json.load(open(out))) == 120


def test_exactly_5000_passes(tmp_path):
    r, out = _run(tmp_path, 5000, 50)
    assert r.returncode == 0, r.stderr
    assert len(json.load(open(out))) == 5000


def test_over_5000_fails_closed(tmp_path):
    r, _ = _run(tmp_path, 5001, 50)
    assert r.returncode == 1
    assert "failing closed" in r.stdout


def test_server_ignoring_page_fails_closed(tmp_path):
    r, _ = _run(tmp_path, 120, 50, ignore_page=True)
    assert r.returncode == 1
    assert "repeated a page" in r.stdout
