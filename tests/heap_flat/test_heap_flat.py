"""Memory gate of the web UI and the file analysis (the project's memory-testing standard).

Referee: ``tracemalloc`` in the process (exact; NumPy's buffers are traced, RSS is not used for any condition).
Heap-flat: after warm-up conversions, the traced bytes at a quiescent point (after ``gc.collect()``, the
server's handler threads finished) are compared conversion by conversion. The success path and the failure
paths (refused, truncated, damaged and hostile inputs) are measured. A positive control that leaks on purpose
must FAIL the same check.

The one named cause of growth: SciPy's array-API layer retains a few bytes per call of ``signal.firwin`` and
``signal.resample_poly`` (measured here 3 to 6 bytes per call, about 50 to 340 bytes per analysed file); it is third-party and not ours. So the condition is exact equality of the retention to
within ``SCIPY_NAMED_BYTES`` per conversion, a margin that is stated in bytes and fixed from calibration runs
(``MARGIN_SOURCE``). The smallest leak per conversion this condition can detect is therefore ``MAX_GROWTH``.

Sizes: N = HEAP_FLAT_N (default 12; the test machine runs 1, 10 and 100 with HEAP_FLAT_N=100). Long soaks run on a dedicated test machine.
"""

import array
import gc
import json
import os
import random
import struct
import threading
import time
import tracemalloc

import numpy as np
import pytest

from dsd_measure import encode
from dsd_measure import signals as sg
from dsd_measure.dsdstream import DsdFile
from dsd_measure.dsf import write_dff, write_dsf
from dsd_measure.fileanalysis import analyse_file
from dsd_measure.webui import dsdinfo
from dsd_measure.webui.server import MAX_UPLOADS, UiServer

#: Alone in one process: it counts every byte the process keeps, also what a thread or cache of another test adds later.
pytestmark = pytest.mark.serial

N = int(os.environ.get("HEAP_FLAT_N", "12"))
#: Margin of the file-analysis conditions, bytes per conversion. CALIBRATED on an idle test machine (Python 3.15.2,
#: NumPy 2.5.5, SciPy 1.18.1, tracemalloc), head a1add61, three runs of HEAP_FLAT_N=100: the largest normal slope was
#: 71.8 bytes, the spread between runs up to 53 bytes (an analysis stopped in the middle: 6.2, 9.4, 53.0); margin = 3 x the
#: spread = 159, fixed at 160 before any gate run. The planted leaks measured 3131 to 4200 bytes: far above it.
CALIBRATED_MARGIN = 160
#: With fewer conversions (the default N = 12 of a development machine) the slope is noisier (51 to 339 bytes seen
#: in 4 runs of 3 files): the quick check there uses 3 x the largest of those, 1000. It is not the gate.
PROVISIONAL_MARGIN = 1000
SCIPY_NAMED_BYTES = CALIBRATED_MARGIN if N >= 100 else PROVISIONAL_MARGIN
MARGIN_SOURCE = ("calibrated margin 160 bytes per conversion at N >= 100 (3 runs on the test machine, 3 x the spread of 53 bytes); "
                 "1000 at smaller N (development machine, noisier). Server condition: 45 bytes per request over the stdlib baseline at N >= 100 "
                 "(3 x the spread of 14.4), 120 at smaller N.")
MAX_GROWTH = SCIPY_NAMED_BYTES  # bytes per conversion; a leak smaller than this is not detectable by this gate


needs_calibrated_n = pytest.mark.skipif(N < 100, reason="the margins are calibrated at N >= 100; run with HEAP_FLAT_N=100")
needs_slope = pytest.mark.skipif(N < 3, reason="a single conversion gives no slope: N = 1 is a smoke run of the one-shot bound only")


#: Frames kept per allocation: enough to name the caller. They are not part of the traced size.
FRAMES = 4


def heap_levels(fn, n, warmups=3):
    """Traced bytes at a quiescent point after each of ``n`` conversions (after ``warmups`` untraced ones: three, because SciPy's and NumPy's caches fill over the first conversions).

    The readings go into a preallocated buffer so the measurement itself does not allocate traced memory.
    """
    for _ in range(warmups):
        fn()
    buf = array.array("q", [0]) * (n + 1)
    gc.collect()
    tracemalloc.start(FRAMES)
    try:
        gc.collect()
        buf[0] = tracemalloc.get_traced_memory()[0]
        for i in range(n):
            fn()
            gc.collect()
            buf[i + 1] = tracemalloc.get_traced_memory()[0]
        if growth_per_conversion(list(buf)) > 4096:
            print(_largest_new(list(buf)))  # pytest shows it with the failure: it names what was kept, and where
    finally:
        tracemalloc.stop()
    return list(buf)


def _largest_new(levels, n=6):
    """The readings, and the largest allocations since the start of the readings with the place that made them."""
    top = tracemalloc.take_snapshot().statistics("traceback")[:n]
    lines = [f"HEAP_FLAT readings: {levels}"]
    for t in top:
        lines += [f"{t.size} bytes in {t.count} blocks:"] + [f"  {ln}" for ln in t.traceback.format()]
    return "\n".join(lines + [f"threads: {sorted(t.name for t in threading.enumerate())}"])


#: Fewer than three conversions give no slope. N = 1 is a smoke run: the one conversion after warm-up may keep this many
#: bytes (observed 600 to 1570 bytes of cache filling); it makes no claim about small leaks. The gate is N = 100.
ONE_SHOT_BYTES = 4096


def growth_per_conversion(levels):
    """Bytes kept per conversion: the slope over the second half of the conversions (cache filling is over by then).

    With fewer than three conversions there is no slope: the bytes the conversions kept in all are returned.
    """
    n = len(levels) - 1
    if n < 3:
        return float(levels[-1] - levels[0])
    mid = 1 + n // 2
    return (levels[-1] - levels[mid]) / (n - mid)


def assert_flat(levels, what):
    g = growth_per_conversion(levels)
    if os.environ.get("HEAP_FLAT_VERBOSE"):
        print(f"HEAP_FLAT {what}: {g:.1f} bytes per conversion over {len(levels) - 1} conversions")
    limit = MAX_GROWTH if len(levels) - 1 >= 3 else ONE_SHOT_BYTES
    assert g <= limit, f"{what}: the heap grows {g:.0f} bytes per conversion (limit {limit}); levels {levels[:6]} ..."
    assert max(b - a for a, b in zip(levels, levels[1:], strict=False)) <= 64 * 1024, f"{what}: a conversion kept more than 64 KiB"


# ------------------------------------------------------------------------------------ the inputs
@pytest.fixture(scope="module")
def files(tmp_path_factory):
    d = tmp_path_factory.mktemp("heap")
    x = 0.1 * np.sin(2 * np.pi * sg.coherent_freq(1000, 352800, 2**18) * np.arange(int(3.2 * 88200)) / 88200)
    bits, _ = encode.encode(x, 88200, 2822400)
    write_dsf(d / "good.dsf", bits, 2822400)
    write_dff(d / "good.dff", bits, 2822400)
    write_dsf(d / "short.dsf", bits[: 2822400], 2822400)  # one second: DR is "not measured"
    raw = (d / "good.dsf").read_bytes()
    (d / "cut.dsf").write_bytes(raw[:-100000])  # shorter than its header says
    (d / "junk.dsf").write_bytes(b"DSD " + b"\xff" * 200)
    hostile = bytearray(raw[:2000])
    hostile[28 + 28:28 + 32] = struct.pack("<I", 44100 * 1021)  # a prime ratio: refused before any work
    (d / "hostile-rate.dsf").write_bytes(bytes(hostile))
    big = bytearray(raw[:2000])
    big[28 + 36:28 + 44] = struct.pack("<Q", 2**62)  # a claimed length of 2^62 samples, a 2000-byte file
    (d / "hostile-length.dsf").write_bytes(bytes(big))
    return d


def _analyse(path, **kw):
    def run():
        try:
            analyse_file(path, **kw)
        except (dsdinfo.NotDsd, ValueError):
            pass  # a refused file is a normal outcome of this conversion
    return run


# ------------------------------------------------------------------------------ library: success paths
@pytest.mark.parametrize("name", ["good.dsf", "good.dff", "short.dsf"])
def test_file_analysis_heap_is_flat(files, name):
    assert_flat(heap_levels(_analyse(files / name), N), f"analyse_file({name})")


# ------------------------------------------------------------------------------ library: failure paths
@pytest.mark.parametrize("name", ["cut.dsf", "junk.dsf", "hostile-rate.dsf", "hostile-length.dsf"])
def test_failure_paths_heap_is_flat_and_cheap(files, name):
    fn = _analyse(files / name)
    assert_flat(heap_levels(fn, N * 5, warmups=2), f"refused {name}")
    tracemalloc.start()
    try:
        fn()
        peak = tracemalloc.get_traced_memory()[1]
    finally:
        tracemalloc.stop()
    assert peak < 4 * 1024 * 1024, f"{name}: a refused file allocated {peak} bytes at its peak"


def test_a_cancelled_analysis_leaves_nothing(files):
    class Stop(Exception):
        pass

    def run():
        def progress(frac, text):
            if frac > 0.3:
                raise Stop
        try:
            analyse_file(files / "good.dsf", progress=progress)
        except Stop:
            pass
    assert_flat(heap_levels(run, N), "an analysis stopped in the middle")


# ------------------------------------------------------------------------------------ peak bound
def test_peak_is_bounded_by_the_chunk_not_the_file(files):
    """Peak traced bytes of a file analysis <= 24 bytes per sample of the longest chunk plus a fixed 48 MiB."""
    from dsd_measure import fileanalysis as fa
    f = DsdFile(files / "good.dsf")
    chunk = min(int(fa.CHUNK_S * f.rate), fa.MAX_CHUNK, f.samples)  # samples per channel in the biggest chunk
    tracemalloc.start()
    try:
        analyse_file(files / "good.dsf")
        peak = tracemalloc.get_traced_memory()[1]
    finally:
        tracemalloc.stop()
    bound = 24 * chunk * f.channels + 48 * 2**20
    assert peak <= bound, f"peak {peak} > bound {bound}"
    assert peak > 8 * chunk  # the bound is not vacuous: the chunk really is in memory


# ----------------------------------------------------------------------------- hostile headers (fuzz)
def test_header_parsers_survive_mutated_headers(files):
    """Seeded mutation of real DSF and DFF headers; HEAP_FLAT_FUZZ raises the number of cases (the test machine runs more)."""
    cases = int(os.environ.get("HEAP_FLAT_FUZZ", "1500"))
    rng = random.Random(20261126)
    seeds = [(files / "good.dsf").read_bytes()[:4096], (files / "good.dff").read_bytes()[:4096]]
    tmp = files / "fuzz.bin"
    tracemalloc.start()
    peak = 0
    try:
        for _ in range(cases):
            b = bytearray(rng.choice(seeds))
            for _ in range(rng.randint(1, 6)):
                kind = rng.random()
                pos = rng.randrange(len(b))
                if kind < 0.5:
                    b[pos] = rng.randrange(256)
                elif kind < 0.8:
                    b[pos:pos + 8] = struct.pack("<Q", rng.choice([0, 1, 2**31, 2**32, 2**63, 2**64 - 1]))
                elif kind < 0.9:
                    del b[pos:pos + rng.randint(1, 64)]
                else:
                    b[pos:pos] = bytes(rng.randrange(256) for _ in range(rng.randint(1, 16)))
            tmp.write_bytes(bytes(b))
            tracemalloc.reset_peak()
            try:
                dsdinfo.inspect(tmp)
                DsdFile(tmp)
            except (dsdinfo.NotDsd, ValueError, OSError):
                pass  # a clean refusal; any other exception type fails the test
            peak = max(peak, tracemalloc.get_traced_memory()[1])
    finally:
        tracemalloc.stop()
    assert peak < 2 * 1024 * 1024, f"a mutated header made a parser allocate {peak} bytes"


# --------------------------------------------------------------------------------- server handlers
def _server(tmp_path):
    s = UiServer(tmp_path / "d")
    threading.Thread(target=s.serve_forever, daemon=True).start()
    return s


def _call(s, method, path, body=b"", csrf=True):
    import http.client
    c = http.client.HTTPConnection("127.0.0.1", s.server_address[1], timeout=20)
    h = {"Host": s.netloc, "Cookie": f"{s.cookie_name}={s.derive('session')}"}
    if method == "POST":
        h["X-DSD-CSRF"] = s.derive("csrf") if csrf else "x"
        h["Content-Length"] = str(len(body))
    c.request(method, path, body, h)
    r = c.getresponse()
    r.read()
    c.close()
    return r.status


def _quiet():
    time.sleep(0.15)  # the handler threads of the last request have finished


REQUESTS_PER_CYCLE = 8
#: bytes per request that our handlers may keep beyond what a bare stdlib ThreadingHTTPServer keeps (named cause of the
#: baseline itself: CPython's per-request thread and http.server bookkeeping, measured in this process).
#: CALIBRATED on the idle test machine (head 267938f, three runs of HEAP_FLAT_N=100): the honest excess was -0.4, 2.6 and
#: 14.0 bytes per request (spread 14.4); margin = 3 x 14.4 = 43.2, fixed at 45 before any gate run. The planted handler
#: leak of 1 KiB per request showed as 1140 to 1154 bytes of excess in all three runs.
SERVER_CALIBRATED = 45
SERVER_PROVISIONAL = 120  # fewer cycles (the default N = 12 of a development machine) are noisier: 22 to 120 bytes seen
SERVER_OVER_STDLIB = SERVER_CALIBRATED if N >= 100 else SERVER_PROVISIONAL


def _stdlib_baseline_cycle():
    """A bare stdlib server (no dsd-measure code) answering the same number of requests: the control of the gate."""
    import http.client
    from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

    class H(BaseHTTPRequestHandler):
        protocol_version = "HTTP/1.1"

        def log_message(self, *a):
            pass

        def do_GET(self):
            self.send_response(200)
            self.send_header("Content-Length", "2")
            self.end_headers()
            self.wfile.write(b"ok")

        def do_POST(self):
            self.rfile.read(int(self.headers.get("Content-Length", "0")))
            self.do_GET()

    class S(ThreadingHTTPServer):
        daemon_threads = True

    srv = S(("127.0.0.1", 0), H)
    threading.Thread(target=srv.serve_forever, daemon=True).start()

    def cycle():
        for i in range(REQUESTS_PER_CYCLE):
            c = http.client.HTTPConnection("127.0.0.1", srv.server_address[1], timeout=20)
            c.request("POST" if i % 2 else "GET", "/", b"x" * 100 if i % 2 else None,
                      {"Content-Length": "100"} if i % 2 else {})
            c.getresponse().read()
            c.close()
        _quiet()
    return cycle, srv


def _server_cycle(s, files):
    good, junk = (files / "good.dsf").read_bytes(), b"not a dsd file" * 100
    cut, hostile = (files / "cut.dsf").read_bytes(), (files / "hostile-rate.dsf").read_bytes()

    def cycle():
        assert _call(s, "POST", "/api/uploads?name=a.dsf", good) == 201
        assert _call(s, "POST", "/api/uploads", junk) == 415
        assert _call(s, "POST", "/api/uploads", cut) == 415
        assert _call(s, "POST", "/api/uploads", hostile) == 415
        assert _call(s, "POST", "/api/runs", b"{broken", csrf=True) == 400
        assert _call(s, "POST", "/api/runs", b"{}", csrf=False) == 403
        assert _call(s, "GET", "/api/session") == 200
        assert _call(s, "GET", "/api/runs/" + "0" * 32) == 404
        _quiet()
    return cycle


def _server_excess(files, tmp_path, leak=None):
    """Bytes per request that our server keeps beyond the stdlib baseline, over the same request pattern."""
    base_cycle, base_srv = _stdlib_baseline_cycle()
    base = growth_per_conversion(heap_levels(base_cycle, N, warmups=MAX_UPLOADS + 2)) / REQUESTS_PER_CYCLE
    base_srv.shutdown()
    s = _server(tmp_path)
    try:
        # the upload table fills to its cap of MAX_UPLOADS first; that is the warm-up, not a leak
        ours = growth_per_conversion(heap_levels(_server_cycle(s, files), N, warmups=MAX_UPLOADS + 2)) / REQUESTS_PER_CYCLE
    finally:
        s.shutdown()
        s.close()
    assert len(s.upload_info) <= MAX_UPLOADS
    if os.environ.get("HEAP_FLAT_VERBOSE"):
        print(f"HEAP_FLAT server: {ours:.1f} bytes per request ours, {base:.1f} stdlib baseline, excess {ours - base:.1f}, "
              f"over {N} cycles of {REQUESTS_PER_CYCLE} requests")
    return ours - base, base, ours


@needs_slope
def test_server_handlers_keep_nothing_beyond_the_stdlib_baseline(files, tmp_path):
    excess, base, ours = _server_excess(files, tmp_path)
    assert excess <= SERVER_OVER_STDLIB, (f"our handlers keep {excess:.0f} bytes per request more than a bare stdlib server "
                                          f"({ours:.0f} against {base:.0f}); limit {SERVER_OVER_STDLIB}")


# ---------------------------------------------------------------------------- positive controls
@needs_slope
def test_positive_control_a_leak_per_conversion_fails_the_gate():
    """A deliberate leak of a few KiB per conversion must make ``assert_flat`` fail (and a flat function must pass)."""
    kept = []
    levels = heap_levels(lambda: kept.append(bytearray(4096)), N)
    with pytest.raises(AssertionError, match="the heap grows"):
        assert_flat(levels, "positive control")
    assert_flat(heap_levels(lambda: bytearray(4096), N), "negative control (no leak)")


@needs_slope
def test_positive_control_through_the_real_function(files, monkeypatch):
    """The same leak planted inside ``analyse_file``'s own path (a few KiB per file, one block left at the end)."""
    from dsd_measure import fileanalysis as fa
    kept = []
    real = fa.sha256_file
    monkeypatch.setattr(fa, "sha256_file", lambda p: (kept.append(bytearray(3000)), real(p))[1])
    with pytest.raises(AssertionError, match="the heap grows"):
        assert_flat(heap_levels(_analyse(files / "good.dsf"), N), "analyse_file with a planted leak")


@needs_slope
def test_positive_control_a_leaking_handler_fails_the_server_gate(files, tmp_path, monkeypatch):
    """A handler that keeps 1 KiB per request (planted in the JSON answer) must fail the server gate."""
    from dsd_measure.webui import server as srvmod
    kept = []
    real = srvmod.Handler._json
    monkeypatch.setattr(srvmod.Handler, "_json", lambda self, code, obj: (kept.append(bytearray(1024)), real(self, code, obj))[1])
    excess, _, _ = _server_excess(files, tmp_path)
    assert excess > SERVER_OVER_STDLIB, f"the planted leak was not seen (excess {excess:.0f} bytes per request)"


@needs_calibrated_n
def test_control_near_the_file_threshold(files, monkeypatch):
    """A leak of about 400 bytes per analysis (2.5 x the margin of 160) must fail the gate, not only a leak of KiB."""
    from dsd_measure import fileanalysis as fa
    kept = []
    real = fa.sha256_file
    monkeypatch.setattr(fa, "sha256_file", lambda p: (kept.append(bytearray(344)), real(p))[1])  # 344 + 56 header = 400 bytes
    levels = heap_levels(_analyse(files / "good.dsf"), N)
    assert growth_per_conversion(levels) > MAX_GROWTH
    with pytest.raises(AssertionError, match="the heap grows"):
        assert_flat(levels, "analyse_file with a leak of about 400 bytes")


@needs_calibrated_n
def test_control_near_the_server_threshold(files, tmp_path, monkeypatch):
    """A handler leak of about 120 bytes per request (2.7 x the margin of 45) must fail the server gate."""
    from dsd_measure.webui import server as srvmod
    kept = []
    real = srvmod.Handler._json
    monkeypatch.setattr(srvmod.Handler, "_json", lambda self, code, obj: (kept.append(bytearray(64)), real(self, code, obj))[1])  # 64 + 56 = 120
    excess, _, _ = _server_excess(files, tmp_path)
    assert excess > SERVER_OVER_STDLIB, f"a leak of about 120 bytes per request was not seen (excess {excess:.0f})"


def test_gate_is_written_with_its_margin_source():
    assert MAX_GROWTH == SCIPY_NAMED_BYTES and MARGIN_SOURCE
    json.dumps({"max_growth_bytes": MAX_GROWTH, "source": MARGIN_SOURCE})
