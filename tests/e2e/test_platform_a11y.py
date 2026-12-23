"""Accessibility (axe-core, zoom, forced colours) and the system-specific parts of the UI (data folder,
process-tree kill, ``.exe`` programs). They run on every system the end-to-end workflow covers."""

import json
import os
import subprocess
import sys
import textwrap
import time
from pathlib import Path

import pytest
from playwright.sync_api import expect
from test_ui_e2e import drop_file, run_ui, wait_done

from dsd_measure.webui import converters
from dsd_measure.webui.runs import _kill_tree
from dsd_measure.webui.server import default_data_dir

# -- axe-core on every page and state -----------------------------------------------------------

def axe_failures(page):
    """Serious and critical axe-core violations of the page as it is now (a short text per rule and node)."""
    axe_mod = pytest.importorskip("axe_playwright_python.sync_playwright")
    res = axe_mod.Axe().run(page)
    return [f"{v['id']} ({v['impact']}): {n['target']}"
            for v in res.response["violations"] if v["impact"] in ("serious", "critical") for n in v["nodes"]]


@pytest.mark.parametrize("tab", ["Compare converters / encoders", "Compare two files", "Analyse one file"])
def test_axe_each_page(page, tab):
    page.get_by_role("tab", name=tab).click()
    assert axe_failures(page) == []


def test_axe_error_and_file_states(page, tone_dsfs):
    page.get_by_role("tab", name="Compare two files").click()
    drop_file(page, "fake.dsf", b"this is not a DSD file at all" * 10)
    page.wait_for_selector("#st-a:has-text('Not accepted')")
    assert axe_failures(page) == []  # the refusal state
    drop_file(page, "loud.dsf", tone_dsfs["loud"].read_bytes())
    page.wait_for_selector("#st-a:has-text('DSF, DSD64')")
    assert axe_failures(page) == []  # a file accepted


def test_axe_running_and_finished(page):
    run_ui(page, "Reference decoder (DSD to PCM)")
    page.wait_for_selector("#progress-text:has-text('Measuring')")
    assert axe_failures(page) == []  # while running
    wait_done(page)
    assert axe_failures(page) == []  # with the report shown


def test_axe_one_file_result(page, tone_dsfs):
    page.get_by_role("tab", name="Analyse one file").click()
    drop_file(page, "loud.dsf", tone_dsfs["loud"].read_bytes(), zone="drop-1")
    page.get_by_role("button", name="Analyse the file").click()
    wait_done(page, "#out-one table")
    assert axe_failures(page) == []


# -- zoom and forced colours ----------------------------------------------------------------------

def test_200_percent_zoom_keeps_everything_reachable(browser, ui):
    """200 % zoom is a viewport half as wide in CSS pixels: no sideways scroll, the controls stay usable."""
    ctx = browser.new_context(viewport={"width": 640, "height": 400})
    page = ctx.new_page()
    page.goto(ui.url)
    page.wait_for_selector("#converters input")
    assert page.evaluate("document.documentElement.scrollWidth <= window.innerWidth + 1")
    run = page.get_by_role("button", name="Run measurement")
    run.scroll_into_view_if_needed()
    expect(run).to_be_visible()
    for name in ("Compare two files", "Analyse one file"):
        page.get_by_role("tab", name=name).click()
        assert page.evaluate("document.documentElement.scrollWidth <= window.innerWidth + 1")
    ctx.close()


def test_forced_colors_keeps_focus_and_text_visible(browser, ui):
    ctx = browser.new_context(forced_colors="active")
    page = ctx.new_page()
    page.goto(ui.url)
    page.wait_for_selector("#converters input")
    assert page.evaluate("matchMedia('(forced-colors: active)').matches")
    page.keyboard.press("Tab")
    page.keyboard.press("Tab")  # the first tab: it must show a focus indicator
    outline = page.evaluate("(() => { const s = getComputedStyle(document.activeElement);"
                            " return [s.outlineStyle, s.outlineWidth, s.boxShadow]; })()")
    assert outline[0] != "none" and outline[1] != "0px" or outline[2] != "none"
    for sel in ("h1", "#converters label", "button"):
        e = page.locator(sel).first
        expect(e).to_be_visible()
        assert page.evaluate("e => getComputedStyle(e).color !== getComputedStyle(e).backgroundColor", e.element_handle())
    ctx.close()


# -- the system-specific parts -----------------------------------------------------------------

def test_data_folder_with_spaces_and_non_ascii(page, ui_odd_dir):
    assert "é" in str(ui_odd_dir.data_dir) and " " in str(ui_odd_dir.data_dir)
    page.goto(ui_odd_dir.url)
    page.wait_for_selector("#converters input")
    run_ui(page, "Reference decoder (DSD to PCM)")
    wait_done(page)
    (rd,) = list((ui_odd_dir.data_dir / "runs").iterdir())
    assert json.loads((rd / "status.json").read_text(encoding="utf-8"))["status"] == "done"
    assert list((rd / "report").glob("*/results.json"))


def test_default_data_dir_follows_the_system(tmp_path, monkeypatch):
    monkeypatch.setenv("HOME", str(tmp_path))
    monkeypatch.setenv("USERPROFILE", str(tmp_path))
    monkeypatch.setenv("LOCALAPPDATA", str(tmp_path / "Local"))
    monkeypatch.delenv("XDG_DATA_HOME", raising=False)
    got = default_data_dir()
    assert got.parts[-2:] == ("dsd-measure", "ui")
    if os.name == "nt":
        assert got == tmp_path / "Local" / "dsd-measure" / "ui"
    elif sys.platform == "darwin":
        assert got == tmp_path / "Library" / "Application Support" / "dsd-measure" / "ui"
    else:
        assert got == tmp_path / ".local" / "share" / "dsd-measure" / "ui"


GRANDPARENT = textwrap.dedent("""
    import subprocess, sys, time
    child = subprocess.Popen([sys.executable, "-c", "import sys, time, pathlib\\n"
        "p = pathlib.Path(sys.argv[1])\\n"
        "while True:\\n    p.write_text(str(time.time())); time.sleep(0.1)", sys.argv[1]])
    print(child.pid, flush=True)
    time.sleep(600)
""")


def test_kill_tree_ends_the_grandchild(tmp_path):
    """What Cancel relies on: the worker's own child dies with it (a process group, or ``taskkill /T`` on Windows)."""
    beat = tmp_path / "beat"
    kw = {"start_new_session": True} if os.name == "posix" else {
        "creationflags": getattr(subprocess, "CREATE_NEW_PROCESS_GROUP", 0)}
    proc = subprocess.Popen([sys.executable, "-c", GRANDPARENT, str(beat)], stdout=subprocess.PIPE, text=True, **kw)
    proc.stdout.readline()
    for _ in range(100):
        if beat.exists():
            break
        time.sleep(0.1)
    assert beat.exists(), "the grandchild did not start"
    t0 = time.time()
    _kill_tree(proc, grace=2)
    assert time.time() - t0 < 20 and proc.poll() is not None
    time.sleep(0.5)  # a late write already in flight
    last = beat.read_text(encoding="utf-8")
    time.sleep(1.0)
    assert beat.read_text(encoding="utf-8") == last, "the grandchild is still writing after the kill"


def test_converter_found_through_the_system_lookup(tmp_path, monkeypatch):
    """A program is found as the system runs it: ``dsd2pcm.exe`` on Windows (PATHEXT), a plain file elsewhere."""
    name = "dsd2pcm.exe" if os.name == "nt" else "dsd2pcm"
    prog = tmp_path / name
    prog.write_bytes(b"MZ" if os.name == "nt" else b"#!/bin/sh\n")
    prog.chmod(0o755)
    monkeypatch.setenv("PATH", str(tmp_path))
    found = [c for c in converters.detect() if c["id"] == "dsd2pcm"]
    assert len(found) == 1
    assert Path(found[0]["path"]).name.lower() == name and Path(found[0]["path"]).is_absolute()


# The worker gets its own process group, as the server starts it (runs.py): the watchdog kills the whole group, which
# without this is the group of pytest itself.
PARENT = textwrap.dedent("""
    import subprocess, sys
    from dsd_measure.cmdline import popen_flags
    child = subprocess.Popen([sys.executable, "-c", "import sys, time\\n"
        "from dsd_measure.webui.worker import watch_parent\\n"
        "import pathlib\\n"
        "watch_parent(interval=0.2)\\n"
        "p = pathlib.Path(sys.argv[1])\\n"
        "while True:\\n    p.write_text(str(time.time())); time.sleep(0.1)", sys.argv[1]], **popen_flags())
    print(child.pid, flush=True)
    sys.stdout.close()
    import time; time.sleep(600)
""")


def test_parent_watchdog_ends_the_worker_when_its_server_is_gone(tmp_path):
    """A worker whose server was killed ends itself (the parent watchdog); on Windows ``os.getppid`` alone cannot show it."""
    beat = tmp_path / "beat"
    parent = subprocess.Popen([sys.executable, "-c", PARENT, str(beat)], stdout=subprocess.PIPE, text=True)
    pid = int(parent.stdout.readline())
    for _ in range(100):
        if beat.exists():
            break
        time.sleep(0.1)
    assert beat.exists(), "the worker did not start"
    parent.kill()
    parent.wait(10)
    for _ in range(100):  # the watchdog looks every 0.2 s here
        time.sleep(0.2)
        last = beat.read_text(encoding="utf-8")
        time.sleep(0.5)
        if beat.read_text(encoding="utf-8") == last:
            return
    pytest.fail(f"the worker (pid {pid}) still runs after its parent ended")
