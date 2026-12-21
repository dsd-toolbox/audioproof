"""The commit-paging program of the published-text workflow (read from the base branch), run against a fake server."""

import importlib.util
from pathlib import Path

import pytest

SRC = next(iter(Path(__file__).resolve().parents[1].glob(".f*/pipeline/fetch_commits.py")), None)
if SRC is None:
    pytest.skip("the lab pipeline files are not in this tree", allow_module_level=True)
spec = importlib.util.spec_from_file_location("fetch_commits", SRC)
fc = importlib.util.module_from_spec(spec)
spec.loader.exec_module(fc)


def _server(total, per_page, ignore_page=False):
    def fetch(page):
        p = 1 if ignore_page else page
        return [{"sha": str(i)} for i in range((p - 1) * per_page, min(p * per_page, total))]
    return fetch


def test_multi_page():
    assert len(fc.collect(_server(120, 50))) == 120


def test_small_server_cap():
    assert len(fc.collect(_server(120, 20))) == 120


def test_exactly_5000_passes():
    assert len(fc.collect(_server(5000, 50))) == 5000


def test_over_5000_fails_closed(capsys):
    with pytest.raises(SystemExit) as e:
        fc.collect(_server(5001, 50))
    assert e.value.code == 1
    assert "failing closed" in capsys.readouterr().out


def test_server_ignoring_page_fails_closed(capsys):
    with pytest.raises(SystemExit) as e:
        fc.collect(_server(120, 50, ignore_page=True))
    assert e.value.code == 1
    assert "repeated a page" in capsys.readouterr().out


def test_workflow_has_no_inline_loop():
    wf = (SRC.parents[1] / "workflows" / "published-text.yml").read_text()
    assert "page=$((page+1))" not in wf and "fetch_commits.py?ref=$BASE" in wf
