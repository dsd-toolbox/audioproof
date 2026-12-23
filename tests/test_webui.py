"""Server and API tests for ``dsd-measure ui``: security checks first, then the happy path."""

import http.client
import json
import os
import sys
import threading
import time

import numpy as np
import pytest

from dsd_measure.dsf import write_dff, write_dsf
from dsd_measure.webui import converters, dsdinfo
from dsd_measure.webui.server import UiServer, require_loopback
from dsd_measure.webui.worker import suite_text, toml_value


@pytest.fixture()
def srv(tmp_path):
    s = UiServer(tmp_path / "data", only=["polarity"])
    t = threading.Thread(target=s.serve_forever, daemon=True)
    t.start()
    yield s
    s.shutdown()
    s.close()


class Client:
    def __init__(self, srv, cookie=True, host=None):
        self.srv, self.host = srv, host
        self.cookie = f"dsdm_{srv.server_address[1]}={srv.derive('session')}" if cookie else None
        self.csrf = srv.derive("csrf")

    def req(self, method, path, body=None, csrf=True, headers=None):
        c = http.client.HTTPConnection("127.0.0.1", self.srv.server_address[1], timeout=20)
        h = {"Host": self.host or self.srv.netloc}
        if self.cookie:
            h["Cookie"] = self.cookie
        if csrf and method == "POST":
            h["X-DSD-CSRF"] = self.csrf
        h.update(headers or {})
        data = body if isinstance(body, (bytes, type(None))) else json.dumps(body).encode()
        if data is not None:
            h["Content-Length"] = str(len(data))
        c.request(method, path, data, h)
        r = c.getresponse()
        raw = r.read()
        c.close()
        return r.status, raw, r


def dsf(tmp_path, name="t.dsf", seconds=0.01):
    p = tmp_path / name
    n = int(2822400 * seconds)
    write_dsf(p, np.where(np.random.default_rng(0).random((2, n)) > 0.5, 1, -1).astype(np.int8), 2822400)
    return p


# ---- bind and token ---------------------------------------------------------------------
@pytest.mark.parametrize("host", ["0.0.0.0", "203.0.113.5", "::", "example.com", "localhost", ""])
def test_non_loopback_bind_refused(host, tmp_path):
    with pytest.raises(ValueError):
        require_loopback(host)
    with pytest.raises(ValueError):
        UiServer(tmp_path, host=host)


def test_loopback_accepted():
    for h in ("127.0.0.1", "127.0.0.5", "::1"):
        require_loopback(h)


def test_cli_refuses_non_local_bind(capsys):
    from dsd_measure.cli import main
    assert main(["ui", "--host", "0.0.0.0", "--no-browser"]) == 2
    assert "loopback" in capsys.readouterr().err


def test_no_cookie_is_refused(srv):
    for path in ("/", "/api/session", "/api/runs", "/api/converters", "/api/tools", "/app.js"):
        assert Client(srv, cookie=False).req("GET", path)[0] == 403


def test_wrong_token_refused_right_token_sets_strict_cookie(srv):
    c = Client(srv, cookie=False)
    assert c.req("GET", "/?t=nope")[0] == 403
    st, _, r = c.req("GET", f"/?t={srv.token}")
    assert st == 303
    cookie = r.getheader("Set-Cookie")
    assert "HttpOnly" in cookie and "SameSite=Strict" in cookie
    assert srv.token not in cookie  # the cookie is derived, not the launch token itself
    assert "Max-Age=" in cookie
    st2, _, _ = c.req("GET", f"/?t={srv.token}")  # the link works once
    assert st2 == 403


def test_wrong_cookie_refused(srv):
    c = Client(srv)
    c.cookie = f"dsdm_{srv.server_address[1]}=" + "0" * 64
    assert c.req("GET", "/api/session")[0] == 403


def test_wrong_host_refused_dns_rebinding(srv):
    for h in ("evil.example", f"localhost:{srv.server_address[1]}", "127.0.0.1"):
        assert Client(srv, host=h).req("GET", "/api/session")[0] == 403


def test_security_headers(srv):
    _, _, r = Client(srv).req("GET", "/")
    assert "script-src 'self'" in r.getheader("Content-Security-Policy")
    assert r.getheader("X-Content-Type-Options") == "nosniff"
    assert r.getheader("Cache-Control") == "no-store"


# ---- csrf -------------------------------------------------------------------------------
def test_post_needs_csrf_header(srv):
    body = {"profile": "quick", "converter": "reference-decoder"}
    assert Client(srv).req("POST", "/api/runs", body, csrf=False)[0] == 403
    c = Client(srv)
    c.csrf = "x" * 64
    assert c.req("POST", "/api/runs", body)[0] == 403


def test_post_cross_origin_refused(srv):
    body = {"profile": "quick", "converter": "reference-decoder"}
    c = Client(srv)
    assert c.req("POST", "/api/runs", body, headers={"Origin": "http://evil.example"})[0] == 403
    assert c.req("POST", "/api/runs", body, headers={"Origin": "null"})[0] == 403
    assert c.req("POST", "/api/runs", body, headers={"Sec-Fetch-Site": "cross-site"})[0] == 403
    assert srv.runs.list() == []


def test_other_methods_refused(srv):
    for m in ("PUT", "DELETE", "PATCH"):
        assert Client(srv).req(m, "/api/runs")[0] == 405


# ---- inputs -----------------------------------------------------------------------------
def test_unknown_converter_and_profile_rejected(srv):
    c = Client(srv)
    for body in ({"profile": "quick", "converter": "rm -rf /"}, {"profile": "fast", "converter": "reference-decoder"},
                 {"profile": "quick", "converter": "reference-decoder", "upload": "../../etc/passwd"},
                 {"converter": ["reference-decoder"], "profile": "quick"}):
        assert c.req("POST", "/api/runs", body)[0] == 400
    assert srv.runs.list() == []


def test_bad_json_rejected(srv):
    assert Client(srv).req("POST", "/api/runs", b"{not json")[0] == 400
    assert Client(srv).req("POST", "/api/runs", b"[1]")[0] == 400


@pytest.mark.parametrize("rid", ["..", "../..", "%2e%2e", "a" * 32, "0" * 31, "0" * 33, "..%2f..%2fetc"])
def test_run_id_traversal(srv, rid):
    c = Client(srv)
    assert c.req("GET", f"/api/runs/{rid}")[0] == 404
    assert c.req("GET", f"/report/{rid}/x/index.html")[0] == 404
    assert c.req("POST", f"/api/runs/{rid}/cancel")[0] in (404, 409)


def test_static_traversal(srv):
    c = Client(srv)
    for p in ("/../../etc/passwd", "/static/../server.py", "/%2e%2e/%2e%2e/etc/passwd", "/server.py"):
        assert c.req("GET", p)[0] in (403, 404)


def test_upload_rejects_non_dsd(srv, tmp_path):
    c = Client(srv)
    assert c.req("POST", "/api/uploads", b"hello world" * 100)[0] == 415
    assert c.req("POST", "/api/uploads", b"")[0] == 411
    assert list((srv.uploads).iterdir()) == []  # nothing left behind


def test_upload_too_large(tmp_path):
    s = UiServer(tmp_path, max_upload=100)
    threading.Thread(target=s.serve_forever, daemon=True).start()
    try:
        assert Client(s).req("POST", "/api/uploads", b"x" * 101)[0] == 413
    finally:
        s.shutdown()
        s.close()


def test_upload_accepts_dsf_and_dff(srv, tmp_path):
    c = Client(srv)
    st, raw, _ = c.req("POST", "/api/uploads", dsf(tmp_path).read_bytes())
    info = json.loads(raw)
    assert st == 201 and info["format"] == "DSF" and info["rate"] == 2822400 and info["channels"] == 2
    p = tmp_path / "t.dff"
    write_dff(p, np.ones((1, 80000), np.int8), 5644800)
    st, raw, _ = c.req("POST", "/api/uploads", p.read_bytes())
    info = json.loads(raw)
    assert st == 201 and info["format"] == "DFF" and info["rate"] == 5644800 and info["channels"] == 1
    assert sorted(f.suffix for f in srv.uploads.iterdir()) == [".dff", ".dsf"]


def test_dsdinfo_rejects_garbage(tmp_path):
    for blob in (b"DSD " + b"\0" * 100, b"FRM8" + b"\0" * 100, b"RIFF" + b"\0" * 100, b""):
        p = tmp_path / "x"
        p.write_bytes(blob)
        with pytest.raises(dsdinfo.NotDsd):
            dsdinfo.inspect(p)


# ---- converters and suite text ----------------------------------------------------------
def test_converters_only_from_detected_list():
    from dsd_measure.adapters import PRESETS
    got = converters.detect(which=lambda exe: None, isfile=lambda p: False)
    assert [c["id"] for c in got] == ["reference-decoder", "reference-modulator"]
    got = converters.detect(which=lambda exe: f"/usr/bin/{exe}")
    assert [c["id"] for c in got][2:] == list(PRESETS)  # exactly the engine's presets, in its order
    assert "sacd_extract" not in {c["id"] for c in got}  # an ISO extractor is not a converter
    assert {"ffmpeg", "sox-dsd", "dsd2pcm"} <= {c["id"] for c in got}
    for c in got[2:]:
        spec = converters.device_spec(c)
        assert spec == {"name": c["label"], "adapter": c["id"], "class": "A"}  # a preset by name; no command from the UI


# ---- finding the user's converters (injected which, listings and runners; no system under test is touched) ----
def _fs(files, dirs=()):
    """Fake ``isfile`` and ``listdir`` over a set of file paths (and extra empty folders)."""
    files = set(files)

    def listdir(d):
        d = d.rstrip("/\\")
        names = set()
        for f in files | set(dirs):
            for sep in ("/", "\\"):
                if f.startswith(d + sep):
                    names.add(f[len(d) + 1:].replace("\\", "/").split("/")[0])
        if not names:
            raise OSError(d)
        return sorted(names)
    return (lambda p: p in files), listdir


def test_find_tool_path_first_then_macos_places():
    isfile, listdir = _fs(["/opt/homebrew/bin/ffmpeg", "/opt/local/bin/sox"])
    none = lambda exe: None  # noqa: E731
    assert converters.find_tool("ffmpeg", none, "Darwin", {}, listdir, isfile) == "/opt/homebrew/bin/ffmpeg"
    assert converters.find_tool("sox", none, "Darwin", {}, listdir, isfile) == "/opt/local/bin/sox"
    assert converters.find_tool("dsd2pcm", none, "Darwin", {}, listdir, isfile) is None
    assert converters.find_tool("ffmpeg", lambda e: "/usr/bin/ffmpeg", "Darwin", {}, listdir, isfile) == "/usr/bin/ffmpeg"


def test_find_tool_windows_places():
    env = {"LOCALAPPDATA": "C:\\U\\AppData\\Local", "USERPROFILE": "C:\\U", "ProgramFiles": "C:\\PF",
           "ChocolateyInstall": "C:\\choco"}
    files = ["C:\\U\\scoop\\shims\\sox.exe", "C:\\choco\\bin\\dsd2pcm.exe",
             "C:\\U\\AppData\\Local\\Microsoft\\WinGet\\Packages\\Gyan.FFmpeg_x\\ffmpeg-7\\bin\\ffmpeg.exe"]
    isfile, listdir = _fs(files)
    none = lambda exe: None  # noqa: E731
    assert converters.find_tool("sox", none, "Windows", env, listdir, isfile) == files[0]
    assert converters.find_tool("dsd2pcm", none, "Windows", env, listdir, isfile) == files[1]
    assert converters.find_tool("ffmpeg", none, "Windows", env, listdir, isfile) == files[2]
    isfile, listdir = _fs(["C:\\PF\\SoX-14\\sox.exe"])
    assert converters.find_tool("sox", none, "Windows", env, listdir, isfile) == "C:\\PF\\SoX-14\\sox.exe"
    assert converters.find_tool("sox", none, "Windows", {}, listdir, lambda p: False) is None


def test_inventory_states_help_version_and_probe():
    isfile, listdir = _fs(["/opt/homebrew/bin/ffmpeg"])
    got = converters.inventory("Darwin", {}, lambda e: None, listdir, isfile,
                               version=lambda cid, p: f"{cid} 1.2", probe=lambda cid, p: "cannot-read")
    by = {t["id"]: t for t in got}
    assert by["ffmpeg"]["state"] == "found" and by["ffmpeg"]["version"] == "ffmpeg 1.2"
    assert by["ffmpeg"]["dsf"] == "cannot-read" and by["ffmpeg"]["help"] is None
    assert by["dsd2pcm"]["state"] == "not-found" and by["dsd2pcm"]["path"] is None and "dsd2pcm" in by["dsd2pcm"]["help"]
    assert "brew" in by["sox-dsd"]["help"]
    win = converters.inventory("Windows", {}, lambda e: None, listdir, lambda p: False)
    assert "winget" in {t["id"]: t for t in win}["ffmpeg"]["help"]


def test_tool_version_takes_a_dotted_line_only():
    ok = lambda argv, t: (0, "ffmpeg version 7.1 Copyright\nmore")  # noqa: E731
    assert converters.tool_version("/x/ffmpeg", ok) == "ffmpeg version 7.1 Copyright"
    usage = lambda argv, t: (1, "Usage: dsd2pcm in out\n")  # noqa: E731
    assert converters.tool_version("/x/dsd2pcm", usage) is None
    assert converters.tool_version("/x/none", lambda argv, t: None) is None
    seen = []
    converters.tool_version("/x/sox", lambda argv, t: seen.append((argv, t)) or None)
    assert seen == [(["/x/sox", "-version"], 3), (["/x/sox", "--version"], 3)]  # argument vectors, a short timeout


def test_probe_dsf_outcomes():
    def writes(argv, t):
        open(argv[-1], "wb").write(b"\0" * 100)
        return 0, ""
    assert converters.probe_dsf("dsd2pcm", "/x/dsd2pcm", writes) == "ok"
    assert converters.probe_dsf("dsd2pcm", "/x/dsd2pcm", lambda argv, t: (1, "bad")) == "cannot-read"
    assert converters.probe_dsf("dsd2pcm", "/x/dsd2pcm", lambda argv, t: None) == "unknown"
    calls = []

    def dff_only(argv, t):
        calls.append(argv)
        if argv[argv.index("-i") + 1].endswith(".dff"):  # ffmpeg: ... -i IN -c:a pcm_f32le OUT
            return writes(argv, t)
        return 1, ""
    assert converters.probe_dsf("ffmpeg", "/x/ffmpeg", dff_only) == "ok"  # the preset's DFF fallback, as a run does
    assert calls[0][0] == "/x/ffmpeg" and len(calls) == 2


def test_extra_path_only_for_a_tool_outside_path(tmp_path):
    exe = tmp_path / "bin" / ("ffmpeg.exe" if os.name == "nt" else "ffmpeg")
    exe.parent.mkdir()
    exe.write_text("#!/bin/sh\n", encoding="utf-8")
    exe.chmod(0o755)
    conv = {"id": "ffmpeg", "path": str(exe)}
    assert converters.extra_path(conv, {"PATH": "/nonexistent"}).split(os.pathsep)[0] == str(exe.parent)
    assert converters.extra_path(conv, {"PATH": str(exe.parent)}) is None
    assert converters.extra_path({"id": "reference-decoder", "path": None}, {}) is None


def test_suite_text_round_trips_through_toml():
    import tomllib
    spec = {"profile": "quick", "devices": [{"name": 'a "quoted" \\ name', "adapter": "cli", "class": "A",
                                             "command": "'C:\\Program Files\\sox.exe' {input} 'x y'"}]}
    cfg = tomllib.loads(suite_text(spec))
    assert cfg["device"][0]["command"] == spec["devices"][0]["command"]
    assert cfg["device"][0]["name"] == spec["devices"][0]["name"]
    assert toml_value(["a"]) == '["a"]'


def test_converter_command_has_no_shell_and_keeps_paths_whole(tmp_path):
    """The engine splits the string into words and runs them without a shell: ``;`` and spaces in a path stay inside one word."""
    from dsd_measure import cmdline
    from dsd_measure.adapters import Cli

    def join(words):  # the quoting of the running system, which the engine's split reads back
        return " ".join(cmdline.quote(w) for w in words)
    marker = tmp_path / "pwned"
    out = tmp_path / "o.wav"
    prog = "/opt/my tools/python3"
    cmd = join([prog, "-c", "import sys; open(sys.argv[1], 'w').write('x')", "{output}"])
    assert cmdline.split(cmd)[0] == prog  # a space in the program path is one word
    a = Cli("t", join([sys.executable, "-c", "import sys; open(sys.argv[1], 'w').write('x')", "{output}"]))
    a._run(tmp_path / f"in; touch {marker}", out)
    assert out.exists() and not marker.exists()


# ---- a real run through the API ---------------------------------------------------------
def wait(c, rid, want=("done", "failed", "cancelled"), timeout=120):
    t0 = time.time()
    while time.time() - t0 < timeout:
        r = json.loads(c.req("GET", f"/api/runs/{rid}")[1])
        if r["status"] in want:
            return r
        time.sleep(0.3)
    raise TimeoutError(r)


def test_run_report_export_compare(srv, tmp_path):
    c = Client(srv)
    st, raw, _ = c.req("POST", "/api/runs", {"profile": "quick", "converter": "reference-decoder"})
    assert st == 202
    rid = json.loads(raw)["id"]
    st2, _, _ = c.req("POST", "/api/runs", {"profile": "quick", "converter": "reference-modulator"})
    assert st2 in (202, 409)
    r = wait(c, rid)
    assert r["status"] == "done", (r["error"], r["log"][-6:])
    st, html, resp = c.req("GET", f"/report/{rid}/{r['device']}/index.html")
    assert st == 200 and b"measurement report" in html and "sandbox" in resp.getheader("Content-Security-Policy")
    assert c.req("GET", f"/report/{rid}/{r['device']}/../../spec.json")[0] == 404
    assert c.req("GET", f"/report/{rid}/{r['device']}/provenance.json")[0] == 200
    st, z, _ = c.req("GET", f"/api/runs/{rid}/export")
    assert st == 200 and z[:2] == b"PK"
    if st2 == 202:
        rid2 = json.loads(c.req("GET", "/api/runs")[1])[0]["id"]
        wait(c, rid2)
    else:
        rid2 = json.loads(c.req("POST", "/api/runs", {"profile": "quick", "converter": "reference-modulator"})[1])["id"]
        wait(c, rid2)
    st, raw, _ = c.req("GET", f"/api/compare?a={rid}&b={rid2}")
    cmp = json.loads(raw)
    assert st == 200 and len(cmp) == 2 and cmp[0]["rows"]
    assert c.req("GET", f"/api/compare?a={rid}&b=../..")[0] == 404


def test_truncated_headers_do_not_crash(tmp_path):
    good = dsf(tmp_path).read_bytes()
    for n in range(0, 76, 5):
        p = tmp_path / "cut"
        p.write_bytes(good[:n])
        with pytest.raises(dsdinfo.NotDsd):
            dsdinfo.inspect(p)
    for blob in (b"FRM8" + b"\0" * 8 + b"DSD " + b"PROP" + b"\xff" * 8, b"FRM8" + b"\0" * 12):
        p = tmp_path / "cut2"
        p.write_bytes(blob)
        with pytest.raises(dsdinfo.NotDsd):
            dsdinfo.inspect(p)


# ---- file analysis through the API ------------------------------------------------------------
def test_upload_name_is_sanitised(srv, tmp_path):
    c = Client(srv)
    st, raw, _ = c.req("POST", "/api/uploads?name=../../etc/pa%00ss%0Ad.dsf", dsf(tmp_path).read_bytes())
    assert st == 201
    name = json.loads(raw)["name"]
    assert name == "passd.dsf"  # directory part and control characters are gone


def test_analyses_validation(srv, tmp_path):
    c = Client(srv)
    up = json.loads(c.req("POST", "/api/uploads?name=a.dsf", dsf(tmp_path).read_bytes())[1])["id"]
    for body in ({}, {"uploads": []}, {"uploads": [up, up]}, {"uploads": [up, "0" * 32, up]}, {"uploads": ["../../x"]},
                 {"uploads": [{"a": 1}]}, {"uploads": "abc"}, {"uploads": [123]}):
        assert c.req("POST", "/api/analyses", body)[0] == 400, body
    assert c.req("POST", "/api/analyses", {"uploads": [up]}, csrf=False)[0] == 403
    assert srv.runs.list() == []


def test_analysis_of_one_short_file_via_api(srv, tmp_path):
    c = Client(srv)
    up = json.loads(c.req("POST", "/api/uploads?name=short.dsf", dsf(tmp_path, seconds=0.05).read_bytes())[1])["id"]
    st, raw, _ = c.req("POST", "/api/analyses", {"uploads": [up]})
    assert st == 202
    rid = json.loads(raw)["id"]
    r = wait(c, rid)
    assert r["status"] == "done" and r["kind"] == "files", r  # the run record names the cause if it failed
    a = json.loads(c.req("GET", f"/api/runs/{rid}/analysis")[1])
    assert a["files"][0]["name"] == "short.dsf" and a["files"][0]["dr"] is None
    assert any("not measured" in x["value"] for x in a["files"][0]["rows"])
    assert c.req("GET", f"/api/runs/{rid}/spectrum.svg")[0] == 200
    assert c.req("GET", f"/report/{rid}/x/index.html")[0] == 404  # not a converter report
    assert c.req("GET", "/api/runs/" + "0" * 32 + "/analysis")[0] == 404
    assert c.req("GET", "/api/runs/..%2f/analysis")[0] == 404


# ---- hardening after the self-review ----------------------------------------------------------
def test_non_ascii_credentials_are_refused_not_crashed(srv):
    c = Client(srv)
    c.cookie = f"dsdm_{srv.server_address[1]}=\xe9\xe9"
    assert c.req("GET", "/api/session")[0] == 403
    assert Client(srv, cookie=False).req("GET", "/?t=%C3%A9")[0] == 403
    assert Client(srv).req("POST", "/api/runs", {"profile": "quick", "converter": "reference-decoder"}, csrf=False,
                           headers={"X-DSD-CSRF": "\xe9"})[0] == 403


def test_odd_json_bodies_are_a_400(srv):
    c = Client(srv)
    for body in ({"profile": "quick", "converter": "reference-decoder", "upload": []},
                 {"profile": "quick", "converter": "reference-decoder", "upload": {"a": 1}},
                 b"[" * 5000 + b"]" * 5000, b"{" + b'"a":' * 3000 + b"1}", b"\xff\xfe", b""):
        assert c.req("POST", "/api/runs", body)[0] == 400, body[:20] if isinstance(body, bytes) else body
    assert srv.runs.list() == []


def test_a_body_on_a_route_that_ignores_it_does_not_desync_the_connection(srv):
    conn = http.client.HTTPConnection("127.0.0.1", srv.server_address[1], timeout=10)
    c = Client(srv)
    h = {"Host": srv.netloc, "Cookie": c.cookie, "X-DSD-CSRF": c.csrf, "Content-Length": "40"}
    body = b"GET /api/session HTTP/1.1\r\nHost: x\r\n\r\n"[:40].ljust(40)
    conn.request("POST", "/api/runs/" + "0" * 32 + "/cancel", body, h)
    r = conn.getresponse()
    r.read()
    assert r.status == 409  # nothing running; the smuggled bytes were consumed as the body
    conn.request("GET", "/api/session", headers={"Host": srv.netloc, "Cookie": c.cookie})
    r2 = conn.getresponse()
    assert r2.status == 200 and b"csrf" in r2.read()
    conn.close()


def test_the_cookie_is_named_by_port_and_data_is_private(srv):
    assert srv.cookie_name == f"dsdm_{srv.server_address[1]}"
    import stat
    for d in (srv.data_dir, srv.uploads, srv.runs.runs_dir):
        if sys.platform != "win32":  # Windows has no POSIX mode bits
            assert stat.S_IMODE(d.stat().st_mode) == 0o700


def test_stale_uploads_of_dead_servers_are_deleted_and_own_uploads_at_close(tmp_path):
    (tmp_path / ".dsd-measure-ui").write_text("x", encoding="utf-8")
    (tmp_path / "uploads-99999999-abc").mkdir()
    (tmp_path / "uploads-99999999-abc" / "left-over.dsf").write_bytes(b"x" * 10)
    s = UiServer(tmp_path)
    assert not (tmp_path / "uploads-99999999-abc").exists()
    mine = s.uploads
    other = UiServer(tmp_path)  # a second server on the same folder must not delete the first one's uploads
    assert mine.exists() and other.uploads.exists() and mine != other.uploads
    other.close()
    s.close()
    assert not mine.exists()


def test_upload_count_quota_deletes_the_oldest(srv, tmp_path, monkeypatch):
    from dsd_measure.webui import server as srvmod
    monkeypatch.setattr(srvmod, "MAX_UPLOADS", 2)
    c = Client(srv)
    ids = [json.loads(c.req("POST", f"/api/uploads?name=f{i}.dsf", dsf(tmp_path, f"q{i}.dsf").read_bytes())[1])["id"]
           for i in range(3)]
    assert len(srv.upload_info) == 2 and ids[0] not in srv.upload_info
    assert len(list(srv.uploads.iterdir())) == 2
    assert c.req("POST", "/api/analyses", {"uploads": [ids[0]]})[0] == 400  # the deleted one is gone for good


def test_upload_byte_quota_deletes_the_oldest(tmp_path):
    p = dsf(tmp_path, "b.dsf")
    size = p.stat().st_size
    s = UiServer(tmp_path / "d", max_upload=size + 10)  # total quota is twice the per-file cap
    threading.Thread(target=s.serve_forever, daemon=True).start()
    try:
        c = Client(s)
        ids = [json.loads(c.req("POST", "/api/uploads", p.read_bytes())[1])["id"] for _ in range(3)]
        assert sum(i["bytes"] for i in s.upload_info.values()) <= 2 * (size + 10)
        assert ids[0] not in s.upload_info and ids[2] in s.upload_info
    finally:
        s.shutdown()
        s.close()


@pytest.mark.serial
def test_stalled_upload_is_dropped_and_leaves_no_file(srv, monkeypatch):
    import socket
    import time

    from dsd_measure.webui import server as srvmod
    monkeypatch.setattr(srvmod.Handler, "timeout", 1)
    c = Client(srv)
    s = socket.create_connection(("127.0.0.1", srv.server_address[1]), timeout=10)
    s.sendall((f"POST /api/uploads HTTP/1.1\r\nHost: {srv.netloc}\r\nCookie: {c.cookie}\r\nX-DSD-CSRF: {c.csrf}\r\n"
               "Content-Length: 100000\r\n\r\n").encode() + b"x" * 10)
    t0 = time.time()
    assert s.recv(1) == b""  # the server closed the connection
    assert time.time() - t0 < 8
    s.close()
    time.sleep(0.2)
    assert list(srv.uploads.iterdir()) == []


def test_not_enough_disk_is_refused(srv, tmp_path, monkeypatch):
    from dsd_measure.webui import server as srvmod
    monkeypatch.setattr(srvmod.shutil, "disk_usage", lambda p: type("U", (), {"free": 1000})())
    assert Client(srv).req("POST", "/api/uploads", dsf(tmp_path).read_bytes())[0] == 507
    assert list(srv.uploads.iterdir()) == []


def test_only_dsd_rates_are_accepted(tmp_path):
    import struct
    def with_rate(rate):
        p = tmp_path / f"r{rate}.dsf"
        write_dsf(p, np.ones((1, 4096), np.int8), 2822400)
        raw = bytearray(p.read_bytes())
        raw[28 + 28:28 + 32] = struct.pack("<I", rate)
        p.write_bytes(bytes(raw))
        return p
    for ratio in (64, 128, 256, 512, 1024):
        assert dsdinfo.inspect(with_rate(44100 * ratio))["rate"] == 44100 * ratio
    for ratio in (1, 3, 63, 65, 1021, 2048):
        with pytest.raises(dsdinfo.NotDsd):
            dsdinfo.inspect(with_rate(44100 * ratio))


# ---- the verdict of review #380 ---------------------------------------------------------------
def test_session_expires_on_the_server_side(srv):
    c = Client(srv)
    assert c.req("GET", "/api/session")[0] == 200
    srv.session_until = 0  # as if the login lifetime were over
    assert c.req("GET", "/api/session")[0] == 403


def test_launch_page_holds_the_link_privately_and_goes_after_use(srv):
    import stat
    p = srv.launch_file
    if sys.platform != "win32":  # Windows has no POSIX mode bits
        assert stat.S_IMODE(p.stat().st_mode) == 0o600
    assert srv.launch_url in p.read_text(encoding="utf-8")
    assert Client(srv, cookie=False).req("GET", f"/?t={srv.token}")[0] == 303
    assert not p.exists()


def test_a_folder_with_other_files_is_not_taken_over(tmp_path):
    music = tmp_path / "Music"
    music.mkdir()
    (music / "song.dsf").write_bytes(b"x")
    mode = music.stat().st_mode
    with pytest.raises(ValueError, match="already holds files"):
        UiServer(music)
    assert music.stat().st_mode == mode and (music / "song.dsf").exists()  # untouched
    empty = tmp_path / "empty"
    empty.mkdir()
    s = UiServer(empty)  # an empty folder is fine, and is made private
    assert (empty / ".dsd-measure-ui").exists()
    if sys.platform != "win32":  # Windows has no POSIX mode bits
        assert oct(empty.stat().st_mode & 0o777) == "0o700"
    s.close()
    (tmp_path / "file").write_text("x", encoding="utf-8")
    with pytest.raises(ValueError, match="not a folder"):
        UiServer(tmp_path / "file")


def test_relative_data_folder_is_made_absolute(tmp_path, monkeypatch):
    monkeypatch.chdir(tmp_path)
    s = UiServer("rel/dir")
    assert s.data_dir.is_absolute() and s.runs.runs_dir.is_absolute()
    s.close()


def test_truncated_file_is_refused_at_upload(srv, tmp_path):
    p = dsf(tmp_path, "full.dsf", seconds=0.2)
    cut = p.read_bytes()[:-4000]
    st, raw, _ = Client(srv).req("POST", "/api/uploads", cut)
    assert st == 415 and "shorter" in json.loads(raw)["error"]
    assert list(srv.uploads.iterdir()) == []


def test_a_refused_upload_does_not_delete_earlier_ones(srv, tmp_path, monkeypatch):
    from dsd_measure.webui import server as srvmod
    monkeypatch.setattr(srvmod, "MAX_UPLOADS", 2)
    c = Client(srv)
    for i in range(2):
        assert c.req("POST", "/api/uploads", dsf(tmp_path, f"k{i}.dsf").read_bytes())[0] == 201
    assert c.req("POST", "/api/uploads", b"not a dsd file" * 50)[0] == 415
    assert len(srv.upload_info) == 2 and len(list(srv.uploads.iterdir())) == 2


def test_failed_analysis_shows_no_traceback_or_paths(srv, tmp_path):
    c = Client(srv)
    up = json.loads(c.req("POST", "/api/uploads?name=a.dsf", dsf(tmp_path, seconds=0.2).read_bytes())[1])["id"]
    f = next(srv.uploads.iterdir())
    f.write_bytes(f.read_bytes()[:200])  # the file is damaged after the upload check
    rid = json.loads(c.req("POST", "/api/analyses", {"uploads": [up]})[1])["id"]
    r = wait(c, rid)
    assert r["status"] == "failed"
    text = "\n".join(r["log"])
    assert "error: the file could not be analysed" in text
    assert "Traceback" not in text and "site-packages" not in text and str(tmp_path) not in text


def test_cli_port_is_range_checked(capsys):
    from dsd_measure.cli import main
    with pytest.raises(SystemExit) as e:
        main(["ui", "--port", "70000", "--no-browser"])
    assert e.value.code == 2


def test_tool_converter_runs_through_the_engine_preset_without_a_path(tmp_path):
    """The suite the worker writes names the preset only; the engine builds the adapter, and a report holds no program path."""
    import tomllib

    from dsd_measure.adapters import make_adapter
    conv = next(c for c in converters.detect(which=lambda exe: f"/usr/bin/{exe}") if c["id"] == "sox-dsd")
    spec = {"profile": "quick", "devices": [converters.device_spec(conv)]}
    cfg = tomllib.loads(suite_text(spec))
    dev = dict(cfg["device"][0])
    assert dev == {"name": conv["label"], "adapter": "sox-dsd", "class": "A"}
    a = make_adapter({**dev, "workdir": str(tmp_path / "work")}) if __import__("shutil").which("sox") else None
    if a:
        assert a.command.startswith("sox ") and "/" not in a.command.split()[0]


# ---- runs: kill, limits, time, pruning --------------------------------------------------------
def _spawn_leader_with_stubborn_child(tmp_path):
    import subprocess
    import sys
    pidfile = tmp_path / "child.pid"
    child = ("import os,signal,time;signal.signal(signal.SIGTERM,signal.SIG_IGN);"
             f"open({str(pidfile)!r},'w').write(str(os.getpid()));time.sleep(60)")
    leader = f"import subprocess,sys,time;subprocess.Popen([sys.executable,'-c',{child!r}]);time.sleep(60)"
    proc = subprocess.Popen([sys.executable, "-c", leader], start_new_session=True)
    import time
    for _ in range(100):
        if pidfile.exists() and pidfile.read_text(encoding="utf-8"):
            break
        time.sleep(0.1)
    return proc, int(pidfile.read_text(encoding="utf-8"))


def _process_ended(pid):
    """True when the process is gone or is a zombie.

    The orphaned child is re-parented to process 1. In a container whose process 1 does not reap
    (a plain `tail -f`), a killed child stays in the process table as a zombie and still answers
    signal 0, so the state is read from /proc where there is one.
    """
    import os
    if os.name == "nt":  # os.kill(pid, 0) sends Ctrl-C there
        from dsd_measure.webui.worker import _windows_pid_gone
        return _windows_pid_gone(pid)
    try:
        os.kill(pid, 0)
    except ProcessLookupError:
        return True
    try:
        with open(f"/proc/{pid}/stat", encoding="utf-8") as f:
            return f.read().rsplit(")", 1)[1].split()[0] == "Z"
    except FileNotFoundError:  # no /proc (macOS), or the process ended in between
        return _pid_missing(pid)
    except (OSError, IndexError):
        return False


def _pid_missing(pid):
    import os
    try:
        os.kill(pid, 0)
    except ProcessLookupError:
        return True
    return False


def test_cancel_kills_a_converter_that_ignores_sigterm(tmp_path):
    import os
    import time

    from dsd_measure.webui.runs import _kill_tree
    proc, child = _spawn_leader_with_stubborn_child(tmp_path)
    _kill_tree(proc, grace=1)  # the leader dies at once on SIGTERM; the child ignores it
    for _ in range(50):
        if _process_ended(child):
            break
        time.sleep(0.1)
    else:
        os.kill(child, 9)
        raise AssertionError("the stubborn child survived the cancel")


def test_worker_ends_its_group_when_the_server_is_gone(monkeypatch):
    import time

    from dsd_measure.webui import worker
    from dsd_measure.webui.worker import watch_parent
    # Windows looks the first parent up by its id (os.getppid keeps the old one): 100 is the parent that stays, 101 the one that is gone
    monkeypatch.setattr(worker, "_windows_pid_gone", lambda pid: pid == 101)
    first = 101 if os.name == "nt" else 100
    parents = iter([first, 100, 100, 1, 1, 1])
    killed = []
    t = watch_parent(interval=0.05, getppid=lambda: next(parents), kill=lambda: killed.append(1))
    t.join(3)
    assert killed == [1]
    t2 = watch_parent(interval=0.05, getppid=lambda: 100, kill=lambda: killed.append(2))
    time.sleep(0.3)
    assert killed == [1] and t2.is_alive()  # a parent that stays does not trigger it


@pytest.mark.skipif(sys.platform in ("darwin", "win32"), reason="RLIMIT_AS is not enforced on macOS and absent on Windows")
def test_worker_applies_the_address_space_limit():
    import subprocess
    import sys
    code = ("import resource;from dsd_measure.webui.worker import apply_limits;"
            "apply_limits({'memory_limit': 3 * 2**30});print(resource.getrlimit(resource.RLIMIT_AS))")
    out = subprocess.run([sys.executable, "-c", code], capture_output=True, text=True).stdout
    assert out.strip() == f"({3 * 2**30}, {3 * 2**30})"


def test_default_memory_limit_is_a_share_of_the_physical_memory():
    import os

    if not hasattr(os, "sysconf"):  # Windows: the limit is not known there
        from dsd_measure.webui.runs import default_memory_limit
        assert default_memory_limit() is None
        return

    from dsd_measure.webui.runs import default_memory_limit
    got = default_memory_limit()
    phys = os.sysconf("SC_PHYS_PAGES") * os.sysconf("SC_PAGE_SIZE")
    assert got >= 2 << 30 and (got <= phys or got == 2 << 30)


def test_a_run_over_the_time_limit_is_stopped(tmp_path):
    from dsd_measure.webui.runs import Runs
    r = Runs(tmp_path, run_timeout=1.5)
    conv = next(c for c in converters.detect() if c["id"] == "reference-decoder")
    rid = r.start(conv, "quick", only=["levels"])  # about 30 s
    import time
    for _ in range(100):
        st = r.get(rid)
        if st["status"] not in ("running", "cancelling"):
            break
        time.sleep(0.3)
    assert st["status"] == "failed" and "time limit" in st["error"]


def test_old_runs_are_pruned(tmp_path):
    from dsd_measure.webui.runs import Runs
    r = Runs(tmp_path, keep_runs=3)
    ids = []
    for i in range(5):
        rid = f"{i:032x}"
        d = r.runs_dir / rid
        d.mkdir()
        (d / "status.json").write_text(json.dumps({"id": rid, "status": "done", "created": 1000 + i}), encoding="utf-8")
        ids.append(rid)
    with r.lock:
        r._prune()
    left = sorted(p.name for p in r.runs_dir.iterdir())
    assert left == ids[3:] or left == ids[2:] and len(left) <= 3 or len(left) == 2  # room for the run about to start
    assert ids[0] not in left and ids[1] not in left and ids[4] in left


def test_a_run_needs_free_disk(srv, monkeypatch):
    from dsd_measure.webui import runs as runsmod
    monkeypatch.setattr(runsmod.shutil, "disk_usage", lambda p: type("U", (), {"free": 1000})())
    st, raw, _ = Client(srv).req("POST", "/api/runs", {"profile": "quick", "converter": "reference-decoder"})
    assert st == 507 and srv.runs.list() == []


# ---- overlay plots of two compared runs ----------------------------------------------------------
def test_plot_data_round_trip_draws_the_same_plots(tmp_path):
    """A run writes ``plot-data.json``; drawing from it gives the very SVG that drawing from the live result gives."""
    from dsd_measure.adapters import make_adapter
    from dsd_measure.measure import measure_device
    from dsd_measure.report import device_plots, load_plot_data, plot_data
    from dsd_measure.run import run_suite
    suite = tmp_path / "s.toml"
    suite.write_text('[suite]\nname = "t"\n[[device]]\nname = "d"\nadapter = "reference"\nclass = "A"\nout_rate = 44100\n', encoding="utf-8")
    run_suite(suite, tmp_path / "o", only=["frequency_response"], log=lambda *a, **k: None, jobs=1, cache=False)
    written = list((tmp_path / "o").glob("*/plot-data.json"))
    assert len(written) == 1  # the engine wrote it next to results.json
    ad = make_adapter({"name": "t", "adapter": "reference", "class": "A", "out_rate": 44100})
    res = measure_device(ad, "quick", 88200, log=lambda *a, **k: None, only=["frequency_response"])
    assert not res["not_run"], res["not_run"]  # a test that failed is swallowed by the engine: name why
    back = load_plot_data(written[0])
    assert back["plots"].keys() == plot_data(res)["plots"].keys()
    live = device_plots([("A", res), ("B", res)])
    again = device_plots([("A", back), ("B", back)])
    assert [p[1] for p in live] == [p[1] for p in again] and live
    assert all(a[2] == b[2] for a, b in zip(live, again, strict=True))


@pytest.fixture()
def srv_fr(tmp_path):
    s = UiServer(tmp_path / "data", only=["frequency_response", "tone_15k"])
    threading.Thread(target=s.serve_forever, daemon=True).start()
    yield s
    s.shutdown()
    s.close()


def test_two_runs_can_be_overlaid(srv_fr):
    c = Client(srv_fr)
    ids = []
    for conv in ("reference-decoder", "reference-modulator"):
        rid = json.loads(c.req("POST", "/api/runs", {"profile": "quick", "converter": conv})[1])["id"]
        assert wait(c, rid)["status"] == "done"
        ids.append(rid)
    a, b = ids
    st, raw, _ = c.req("GET", f"/api/compare/overlays?a={a}&b={b}")
    plots = json.loads(raw)
    assert st == 200 and plots and any(p["kind"] == "key" for p in plots)
    key = plots[0]["key"]
    st, svg, resp = c.req("GET", f"/api/compare/overlay.svg?a={a}&b={b}&key={key}")
    assert st == 200 and svg.startswith(b"<svg") and resp.getheader("Content-Type") == "image/svg+xml"
    assert b"A: Reference decoder" in svg and b"B: Reference modulator" in svg  # both runs are in the picture
    assert c.req("GET", f"/api/compare/overlay.svg?a={a}&b={b}&key=../../x")[0] == 404
    assert c.req("GET", f"/api/compare/overlays?a={a}&b={a}")[0] == 404  # a run with itself is no comparison
    assert c.req("GET", f"/api/compare/overlays?a={a}&b=../..")[0] == 404
    assert Client(srv_fr, cookie=False).req("GET", f"/api/compare/overlays?a={a}&b={b}")[0] == 403


def test_engine_user_messages_reach_the_run_log_but_no_traceback(tmp_path):
    """A tool that cannot read the test files gives the engine's own sentence (what to do), not a traceback or a bare type name."""
    from dsd_measure.errors import UserError
    from dsd_measure.webui.worker import failure_line
    line = failure_line(UserError("SoX: could not convert a 0.5 s test signal: no handler for file extension `dsf'"))
    assert line.startswith("error: the measurement stopped: SoX: could not convert") and "Traceback" not in line
    assert failure_line(RuntimeError("secret /tmp/x")) == "error: the measurement stopped (RuntimeError)"
    assert "\n" not in failure_line(UserError("a\nb\n" + "x" * 1000)) and len(failure_line(UserError("x" * 1000))) < 450


def test_pid_alive_never_signals_a_process_on_windows(monkeypatch):
    """On Windows ``os.kill`` ends the process whatever the signal, so the liveness check must not call it there."""
    import os

    from dsd_measure.webui import server as srvmod

    def boom(*a):
        raise AssertionError("os.kill was called")
    monkeypatch.setattr(os, "kill", boom)
    monkeypatch.setattr(os, "name", "nt")
    assert srvmod.pid_alive(os.getpid()) is True
    # no ctypes.windll on this system: the answer is "alive" (unknown), and nothing is signalled. (On a real
    # Windows the process is opened and an unknown id is not alive, so this half only holds off Windows.)
    if not hasattr(__import__("ctypes"), "windll"):
        assert srvmod.pid_alive(2**22 + 1) is True


def test_pid_alive_on_posix(monkeypatch):
    import os
    import subprocess
    import sys

    from dsd_measure.webui import server as srvmod
    p = subprocess.Popen([sys.executable, "-c", "import time; time.sleep(30)"])
    try:
        assert srvmod.pid_alive(p.pid) is True
    finally:
        p.kill()
        p.wait()
    assert srvmod.pid_alive(p.pid) is False  # reaped: no such process
    assert srvmod.pid_alive(os.getpid()) is True


# ---- G5: results you can keep -------------------------------------------------------------
def _fake_run(r, i, name="", status="done", converter="Reference decoder (DSD to PCM)"):
    rid = f"{i:032x}"
    d = r.runs_dir / rid
    d.mkdir()
    (d / "status.json").write_text(json.dumps({"id": rid, "status": status, "created": 1000 + i, "name": name,
                                               "converter": converter, "kind": "converter"}), encoding="utf-8")
    return rid


def test_clean_name():
    from dsd_measure.webui.runs import clean_name
    assert clean_name("  my\nrun\x00 ") == "myrun"
    assert len(clean_name("x" * 500)) == 80
    with pytest.raises(ValueError):
        clean_name(7)


def test_named_runs_are_never_chosen_for_deletion(tmp_path):
    from dsd_measure.webui.runs import Runs
    r = Runs(tmp_path, keep_runs=3)
    ids = [_fake_run(r, i, name="keeper" if i == 0 else "") for i in range(5)]
    doomed = [d.name for _c, d in r._doomed()]
    assert ids[0] not in doomed
    assert doomed == ids[1:3]          # four unnamed runs, room for one more: the two oldest go
    r._prune()
    assert sorted(p.name for p in r.runs_dir.iterdir()) == [ids[0], ids[3], ids[4]]


def test_full_saved_results_ask_before_deleting(srv):
    r = srv.runs
    srv.runs.set_settings(keep_runs=10)
    ids = [_fake_run(r, i) for i in range(10)]
    c = Client(srv)
    st, raw, _ = c.req("POST", "/api/runs", {"profile": "quick", "converter": "reference-decoder"})
    body = json.loads(raw)
    assert st == 409 and body["needs_room"]["limit"] == 10 and [d["id"] for d in body["needs_room"]["delete"]] == [ids[0]]
    assert all((r.runs_dir / i).exists() for i in ids)          # nothing was deleted by the refusal
    st, raw, _ = c.req("POST", "/api/runs", {"profile": "quick", "converter": "reference-decoder", "confirm_delete": True})
    assert st == 202
    assert not (r.runs_dir / ids[0]).exists() and (r.runs_dir / ids[1]).exists()
    wait(c, json.loads(raw)["id"])


def test_keep_limit_is_a_choice_and_is_remembered(srv, tmp_path):
    from dsd_measure.webui.runs import Runs
    c = Client(srv)
    st, raw, _ = c.req("POST", "/api/settings", {"keep_runs": 25})
    assert st == 200 and json.loads(raw)["keep_runs"] == 25
    assert c.req("POST", "/api/settings", {"keep_runs": 7})[0] == 400
    assert c.req("POST", "/api/settings", {"keep_runs": True})[0] == 400
    assert c.req("POST", "/api/settings", {"intro_seen": "yes"})[0] == 400
    assert json.loads(c.req("GET", "/api/session")[1])["keep_runs"] == 25
    assert Runs(srv.data_dir).keep_runs == 25                      # read back after a restart
    assert json.loads(c.req("POST", "/api/settings", {"intro_seen": True})[1])["intro_seen"] is True


def test_name_delete_suite_and_folder(srv):
    c = Client(srv)
    st, raw, _ = c.req("POST", "/api/runs", {"profile": "quick", "converter": "reference-decoder"})
    rid = json.loads(raw)["id"]
    assert c.req("POST", f"/api/runs/{rid}/delete")[0] == 409       # still running
    r = wait(c, rid)
    assert r["status"] == "done"
    st, raw, _ = c.req("POST", f"/api/runs/{rid}/name", {"name": "before the firmware update\n"})
    assert st == 200 and json.loads(raw)["name"] == "before the firmware update"
    assert [x["name"] for x in json.loads(c.req("GET", "/api/runs")[1])] == ["before the firmware update"]
    assert c.req("POST", f"/api/runs/{rid}/name", {"name": 5})[0] == 400
    # the suite file used, read only, without the run's own folder path
    st, text, resp = c.req("GET", f"/api/runs/{rid}/suite")
    text = text.decode()
    assert st == 200 and text.startswith("[suite]") and 'adapter = "reference"' in text
    assert "workdir" not in text and str(srv.data_dir) not in text and "limited run: only polarity" in text
    assert c.req("POST", f"/api/runs/{rid}/suite")[0] == 404        # no way to write it
    # open the folder: by id, through the opener, never a path from the page
    seen = []
    srv.opener = seen.append
    assert c.req("POST", f"/api/runs/{rid}/open-folder")[0] == 200
    assert seen == [srv.runs.path(rid) / "report"]
    srv.opener = lambda p: (_ for _ in ()).throw(OSError("none"))
    st, raw, _ = c.req("POST", f"/api/runs/{rid}/open-folder")
    assert st == 501 and "Save report" in json.loads(raw)["error"]
    assert c.req("POST", "/api/runs/..%2f..%2f/open-folder")[0] == 404
    assert c.req("POST", f"/api/runs/{'0' * 32}/delete")[0] == 404
    assert c.req("POST", f"/api/runs/{rid}/delete", csrf=False)[0] == 403
    assert c.req("POST", f"/api/runs/{rid}/delete")[0] == 200
    assert not srv.runs.path(rid).exists() and c.req("GET", f"/api/runs/{rid}")[0] == 404


def test_run_again_uses_the_same_settings(srv):
    c = Client(srv)
    rid = json.loads(c.req("POST", "/api/runs", {"profile": "quick", "converter": "reference-modulator"})[1])["id"]
    assert wait(c, rid)["status"] == "done"
    st, raw, _ = c.req("POST", f"/api/runs/{rid}/rerun")
    assert st == 202
    rid2 = json.loads(raw)["id"]
    assert rid2 != rid
    r2 = wait(c, rid2)
    assert (r2["converter_id"], r2["profile"], r2["status"]) == ("reference-modulator", "quick", "done")
    assert srv.runs.suite_file(rid) == srv.runs.suite_file(rid2)


def test_run_again_refuses_what_cannot_be_repeated(srv):
    r = srv.runs
    c = Client(srv)
    rid = _fake_run(r, 1, converter="gone")
    (r.runs_dir / rid / "spec.json").write_text(json.dumps({"kind": "converter", "profile": "quick", "devices": [], "only": []}), encoding="utf-8")
    st = json.loads((r.runs_dir / rid / "status.json").read_text(encoding="utf-8"))
    st["converter_id"] = "no-such-tool"
    (r.runs_dir / rid / "status.json").write_text(json.dumps(st), encoding="utf-8")
    st, raw, _ = c.req("POST", f"/api/runs/{rid}/rerun")
    assert st == 400 and "no longer available" in json.loads(raw)["error"]
    fid = _fake_run(r, 2)
    (r.runs_dir / fid / "spec.json").write_text(json.dumps({"kind": "files", "files": []}), encoding="utf-8")
    assert c.req("POST", f"/api/runs/{fid}/rerun")[0] == 400


def test_plain_language():
    from dsd_measure.webui import plain
    assert plain.step_name("  -> x: tone_15k (a, b) ...") == plain.STEP_NAMES["tone_15k"]
    assert plain.step_name("nothing here") == ""
    assert "cut short" in plain.plain_error("interrupted")
    assert "time limit" in plain.plain_error("stopped: it ran longer than the time limit (12 h)")
    assert "exit code" not in plain.plain_error("measurement stopped (exit code 3)")
    assert "not found" in plain.plain_error("ffmpeg: not found").lower()
    assert plain.plain_error(None) == ""
    for words in plain.STEP_NAMES.values():          # no engine ids or jargon abbreviations left in the step names
        assert "_" not in words and words[0].isupper()


def test_run_status_carries_plain_text(srv):
    c = Client(srv)
    rid = _fake_run(srv.runs, 3, status="running")
    st, raw, _ = c.req("GET", f"/api/runs/{rid}")
    r = json.loads(raw)
    assert r["status"] == "failed" and "cut short" in r["error_plain"]      # a run left over from a killed server
