"""G2: converter programs added from the page. No path from the page, CSRF, traversal, hash check, fake chooser."""

import json
import os
import stat
import sys
import threading

import pytest

from dsd_measure.webui import converters, custom
from dsd_measure.webui.server import UiServer
from test_webui import Client  # noqa: F401  (fixture module)


@pytest.fixture()
def prog(tmp_path):
    p = tmp_path / "tools" / "mytool"
    p.parent.mkdir()
    p.write_text("#!/bin/sh\nexit 0\n", encoding="utf-8")
    p.chmod(0o755)
    return p


@pytest.fixture()
def csrv(tmp_path, prog):
    chosen = {"path": str(prog)}
    s = UiServer(tmp_path / "data", only=["polarity"], chooser=lambda: chosen["path"])
    s.fake = chosen
    t = threading.Thread(target=s.serve_forever, daemon=True)
    t.start()
    yield s
    s.shutdown()
    s.close()


def add(c, name="My tool", kind="plain"):
    st, raw, _ = c.req("POST", "/api/custom/choose", {})
    assert st == 200
    pick = json.loads(raw)
    st, raw, _ = c.req("POST", "/api/custom", {"pick": pick["id"], "name": name, "kind": kind})
    return st, json.loads(raw), pick


def test_choose_returns_only_id_and_name(csrv, prog):
    st, raw, _ = Client(csrv).req("POST", "/api/custom/choose", {})
    body = json.loads(raw)
    assert st == 200 and set(body) == {"id", "name"} and body["name"] == "mytool"
    assert str(prog.parent) not in raw.decode()


def test_cancelled_chooser_returns_nothing(csrv):
    csrv.fake["path"] = ""
    st, raw, _ = Client(csrv).req("POST", "/api/custom/choose", {})
    assert st == 200 and json.loads(raw) == {"cancelled": True}


def test_no_path_anywhere_in_the_api(csrv, prog):
    c = Client(csrv)
    st, body, _ = add(c)
    assert st == 201
    for path in ("/api/converters", "/api/custom/kinds", "/api/session"):
        raw = c.req("GET", path)[1].decode()
        assert str(prog) not in raw and str(prog.parent) not in raw
    conv = json.loads(c.req("GET", "/api/converters")[1])
    assert {"id": body["id"], "label": "My tool", "class": "A", "added": True} in conv


@pytest.mark.parametrize("path", ["/api/custom/choose", "/api/custom", "/api/custom/" + "a" * 32])
def test_csrf_and_cookie_required(csrv, path):
    assert Client(csrv).req("POST", path, {}, csrf=False)[0] == 403
    assert Client(csrv, cookie=False).req("POST", path, {})[0] == 403
    assert Client(csrv).req("POST", path, {}, headers={"Origin": "http://evil.example"})[0] == 403
    assert Client(csrv).req("POST", path, {}, headers={"Sec-Fetch-Site": "cross-site"})[0] == 403


def test_page_cannot_send_a_path_or_a_command(csrv, prog):
    c = Client(csrv)
    st, raw, _ = c.req("POST", "/api/custom", {"pick": str(prog), "name": "x", "kind": "plain"})
    assert st == 400
    st, raw, _ = c.req("POST", "/api/custom/choose", {})
    pick = json.loads(raw)["id"]
    for kind in ("rm -rf /", "{input}", "", None):
        assert c.req("POST", "/api/custom", {"pick": pick, "name": "x", "kind": kind})[0] == 400
    # a path or command in the run request is not a converter id
    for bad in (str(prog), "../../etc/passwd", {"a": 1}, 7):
        assert c.req("POST", "/api/runs", {"converter": bad, "profile": "quick"})[0] == 400


@pytest.mark.parametrize("cid", ["../x", "..%2f..", "a" * 31, "A" * 32, "x/y"])
def test_traversal_in_ids(csrv, cid):
    st = Client(csrv).req("POST", f"/api/custom/{cid}", {})[0]
    assert st in (404,)
    assert Client(csrv).req("POST", "/api/runs", {"converter": cid, "profile": "quick"})[0] == 400


def test_settings_file_is_owner_only_and_keeps_hash(csrv, prog):
    st, body, _ = add(Client(csrv))
    f = csrv.data_dir / custom.SETTINGS
    assert stat.S_IMODE(f.stat().st_mode) == 0o600 or os.name == "nt"
    it = json.loads(f.read_text(encoding="utf-8"))["converters"][0]
    assert it["size"] == prog.stat().st_size and len(it["sha256"]) == 64 and it["name"] == "My tool"


def test_first_run_needs_confirmation_then_changed_program_asks_again(csrv, prog):
    c = Client(csrv)
    _, body, _ = add(c)
    run = {"converter": body["id"], "profile": "quick"}
    st, raw, _ = c.req("POST", "/api/runs", run)
    out = json.loads(raw)
    assert st == 409 and out["confirm"] == "first" and "trust" in out["error"]
    # confirmed: the run is accepted (the store now trusts this hash)
    csrv.custom.verify(body["id"], confirm=True)
    assert csrv.custom.verify(body["id"])["confirmed"]
    prog.write_text("#!/bin/sh\necho changed\n", encoding="utf-8")
    st, raw, _ = c.req("POST", "/api/runs", run)
    out = json.loads(raw)
    assert st == 409 and out["confirm"] == "changed" and "changed" in out["error"]
    with pytest.raises(custom.Refused):
        csrv.custom.verify(body["id"])
    assert csrv.runs.active is None  # nothing was started


def test_confirmed_program_starts_a_run_with_a_fixed_command(csrv, prog, monkeypatch):
    c = Client(csrv)
    _, body, _ = add(c, kind="ffmpeg")
    seen = {}

    def fake_start(conv, profile, only=None, upload=None, confirm_delete=False):
        seen["spec"] = converters.device_spec(conv)
        return "0" * 32

    monkeypatch.setattr(csrv.runs, "start", fake_start)
    st, raw, _ = c.req("POST", "/api/runs", {"converter": body["id"], "profile": "quick", "confirm": True})
    assert st == 202
    spec = seen["spec"]
    assert spec["adapter"] == "cli" and spec["command"].startswith(custom.cmdline.quote(str(prog.resolve())))
    assert spec["command"].endswith("pcm_f32le {output}") or "pcm_f32le" in spec["command"]
    assert custom.cmdline.split(spec["command"])[1:] == custom.TEMPLATES["ffmpeg"][1]


def test_program_gone_is_refused(csrv, prog):
    c = Client(csrv)
    _, body, _ = add(c)
    prog.unlink()
    st, raw, _ = c.req("POST", "/api/runs", {"converter": body["id"], "profile": "quick", "confirm": True})
    assert st == 409


def test_not_a_program_is_refused(csrv, tmp_path):
    c = Client(csrv)
    for path in (tmp_path, tmp_path / "missing"):
        csrv.fake["path"] = str(path)
        assert c.req("POST", "/api/custom/choose", {})[0] == 400
    plain = tmp_path / "notes.txt"
    plain.write_text("x", encoding="utf-8")
    plain.chmod(0o644)
    csrv.fake["path"] = str(plain)
    if os.name != "nt":
        assert c.req("POST", "/api/custom/choose", {})[0] == 400


def test_name_is_cleaned_and_required(csrv):
    c = Client(csrv)
    assert add(c, name="  \n ")[0] == 400
    st, body, _ = add(c, name="a\x00b" + "z" * 100)
    assert st == 201 and len(body["label"]) <= custom.NAME_MAX and "\x00" not in body["label"]


def test_one_chooser_at_a_time(tmp_path, prog):
    gate, entered = threading.Event(), threading.Event()

    def slow():
        entered.set()
        gate.wait(5)
        return str(prog)

    store = custom.Store(tmp_path, slow)
    t = threading.Thread(target=store.choose)
    t.start()
    entered.wait(5)
    with pytest.raises(custom.Refused) as e:
        store.choose()
    assert e.value.code == 409
    gate.set()
    t.join()


def test_no_chooser_available(tmp_path):
    def none():
        raise OSError("no file chooser")
    with pytest.raises(custom.Refused) as e:
        custom.Store(tmp_path, none).choose()
    assert e.value.code == 501


def test_remove(csrv):
    c = Client(csrv)
    _, body, _ = add(c)
    assert c.req("POST", f"/api/custom/{body['id']}", {})[0] == 200
    assert c.req("POST", f"/api/custom/{body['id']}", {})[0] == 404
    assert not csrv.custom.entries()


def test_tampered_settings_file_is_ignored(csrv):
    (csrv.data_dir / custom.SETTINGS).write_text(json.dumps({"converters": [
        {"id": "../x", "kind": "plain", "program": "/bin/sh", "name": "n", "sha256": "0", "size": 1},
        {"id": "a" * 32, "kind": "shell", "program": "/bin/sh", "name": "n", "sha256": "0", "size": 1}, 7]}), encoding="utf-8")
    assert csrv.custom.entries() == []


def test_choose_program_uses_the_platform_chooser(monkeypatch):
    calls = []

    class P:
        def __init__(self, rc, out): self.returncode, self.stdout = rc, out

    def run(cmd, **kw):
        calls.append(cmd[0])
        return P(0, "/x/y\n") if cmd[0] == sys.executable else P(1, "")
    assert custom.choose_program(run) == "/x/y"
    assert calls == [sys.executable]

    def failing(cmd, **kw):
        raise FileNotFoundError(cmd[0])
    with pytest.raises(OSError):
        custom.choose_program(failing)


def test_command_for_round_trips_with_spaces():
    for win in (False, True):
        cmd = " ".join([custom.cmdline.quote("/a b/tool", win)] + [custom.cmdline.quote(w, win) for w in custom.TEMPLATES["sox"][1]])
        assert custom.cmdline.split(cmd, win)[0] == "/a b/tool"
