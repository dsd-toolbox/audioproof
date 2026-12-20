"""Fixtures for the browser tests: a real ``dsd-measure ui`` process and Playwright browsers."""

import os
import re
import subprocess
import sys
import threading
from http.server import BaseHTTPRequestHandler, HTTPServer

import numpy as np
import pytest

pytest.importorskip("playwright")
from playwright.sync_api import sync_playwright  # noqa: E402

from dsd_measure.dsf import write_dsf  # noqa: E402

FAST = ["tone_15k", "polarity"]  # a few seconds each; the figures are the real ones
# chromium, firefox, webkit or msedge, comma separated
BROWSERS = os.environ.get("DSD_E2E_BROWSERS", "chromium").split(",")


class Ui:
    """A running ``dsd-measure ui`` process."""

    def __init__(self, data_dir, only):
        self.proc = subprocess.Popen(
            [sys.executable, "-u", "-m", "dsd_measure.cli", "ui", "--no-browser", "--data-dir", str(data_dir),
             "--only", *only], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
        line = self.proc.stdout.readline()
        m = re.search(r"(http://127\.0\.0\.1:(\d+)/\?t=\S+)", line)
        assert m, f"no launch link: {line!r}"
        self.url, self.port = m.group(1), int(m.group(2))
        self.base = f"http://127.0.0.1:{self.port}"
        self.data_dir = data_dir

    def stop(self):
        self.proc.terminate()
        try:
            self.proc.wait(10)
        except subprocess.TimeoutExpired:
            self.proc.kill()


@pytest.fixture()
def ui_odd_dir(tmp_path):
    """A data folder whose name has spaces and a non-ASCII letter (a Windows user name often has both)."""
    u = Ui(tmp_path / "my data é" / "ui", FAST)
    yield u
    u.stop()


@pytest.fixture()
def ui(tmp_path):
    u = Ui(tmp_path / "ui", FAST)
    yield u
    u.stop()


@pytest.fixture()
def ui_plots(tmp_path):
    u = Ui(tmp_path / "ui", ["frequency_response", "polarity"])  # frequency_response makes a plot, so there is something to overlay
    yield u
    u.stop()


@pytest.fixture()
def page_plots(browser, ui_plots):
    ctx = browser.new_context()
    p = ctx.new_page()
    p.goto(ui_plots.url)
    p.wait_for_selector("#converters input")
    yield p
    ctx.close()


@pytest.fixture()
def slow_ui(tmp_path):
    u = Ui(tmp_path, ["levels"])  # about 30 s: long enough to cancel
    yield u
    u.stop()


@pytest.fixture(scope="session")
def pw():
    with sync_playwright() as p:
        yield p


def launch(pw, name):
    """``msedge`` is Chromium's branded channel (the Edge on a Windows runner); the others are Playwright's engines."""
    if name == "msedge":
        return pw.chromium.launch(channel="msedge")
    return getattr(pw, name).launch()


@pytest.fixture(params=BROWSERS)
def browser(pw, request):
    b = launch(pw, request.param)
    yield b
    b.close()


@pytest.fixture()
def page(browser, ui):
    ctx = browser.new_context()
    p = ctx.new_page()
    p.goto(ui.url)
    p.wait_for_selector("#converters input")
    yield p
    ctx.close()


@pytest.fixture()
def dsf_bytes(tmp_path):
    p = tmp_path / "in.dsf"
    n = 2822400 // 20
    write_dsf(p, np.where(np.random.default_rng(1).random((2, n)) > 0.5, 1, -1).astype(np.int8), 2822400)
    return p.read_bytes()


class Foreign:
    """A page on another local origin, as a hostile site would serve."""

    def __init__(self):
        outer = self

        class H(BaseHTTPRequestHandler):
            def do_GET(self):
                self.send_response(200)
                self.send_header("Content-Type", "text/html")
                self.end_headers()
                self.wfile.write(outer.html.encode())

            def log_message(self, *a):
                pass

        self.html = "<html></html>"
        self.srv = HTTPServer(("127.0.0.1", 0), H)
        self.url = f"http://127.0.0.1:{self.srv.server_address[1]}/"
        threading.Thread(target=self.srv.serve_forever, daemon=True).start()


@pytest.fixture()
def foreign():
    f = Foreign()
    yield f
    f.srv.shutdown()


@pytest.fixture(scope="session")
def tone_dsfs(tmp_path_factory):
    """Two 7 s DSD files: a sine at -20 dBFS and one at -26 dBFS (known levels)."""
    from dsd_measure import encode
    from dsd_measure import signals as sg
    d = tmp_path_factory.mktemp("tones")
    out = {}
    f = sg.coherent_freq(1000, 352800, 2**18)
    for name, level in (("loud", -20.0), ("quiet", -26.0)):
        x = sg.sine(f, level, 88200, 88200 * 7)
        ramp = np.minimum(1.0, np.arange(len(x)) / 8820)
        bits, _ = encode.encode(x * ramp * ramp[::-1], 88200, 2822400)
        write_dsf(d / f"{name}.dsf", bits, 2822400)
        out[name] = d / f"{name}.dsf"
    return out
