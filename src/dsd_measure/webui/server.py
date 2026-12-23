"""The local web server: standard library only, loopback only, token + CSRF protected.

Security model (docs/design/webui.md):
* binds to a loopback address, refuses anything else;
* every request must carry the right ``Host`` (blocks DNS rebinding);
* the launch URL holds a random token; it is exchanged for a ``SameSite=Strict`` HttpOnly cookie;
* every POST also needs the CSRF header and a same-origin ``Origin``;
* the browser never names a path or a command: it names ids (hex) and fixed choices.
"""

import hashlib
import hmac
import io
import ipaddress
import json
import mimetypes
import os
import secrets
import shutil
import socket
import threading
import time
import zipfile
from http import HTTPStatus
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import parse_qs, urlsplit

from .. import __version__
from . import converters, custom, dsdinfo, plain
from .runs import KEEP_CHOICES, Busy, NeedsRoom, NoSpace, Runs, valid_id

STATIC = Path(__file__).parent / "static"
STATIC_FILES = {"/": "index.html", "/app.js": "app.js", "/style.css": "style.css"}
PROFILES = ("quick", "full")
RUN_ACTIONS = ("name", "delete", "rerun", "open-folder")
MAX_JSON = 16 * 1024
MAX_UPLOADS = 16          # uploads kept at once; the oldest is deleted to make room
MIN_FREE = 1 << 30        # an upload needs its own size plus this much free disk
SESSION_SECONDS = 8 * 3600   # how long a login lasts (cookie Max-Age and server side)
SOCKET_TIMEOUT = 30       # seconds without a byte from the client, then the connection is dropped
DEFAULT_MAX_UPLOAD = 8 << 30
REPORT_TYPES = {".html": "text/html; charset=utf-8", ".svg": "image/svg+xml", ".csv": "text/csv; charset=utf-8",
                ".json": "application/json", ".md": "text/plain; charset=utf-8"}
APP_CSP = ("default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' data:; "
           "connect-src 'self'; frame-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'")
REPORT_CSP = ("sandbox allow-same-origin; default-src 'none'; style-src 'unsafe-inline'; "
              "img-src 'self' data:; frame-ancestors 'self'")


def require_loopback(host):
    """Refuse any bind address that is not a loopback IP address (names are not accepted)."""
    try:
        ok = ipaddress.ip_address(host).is_loopback
    except ValueError:
        ok = False
    if not ok:
        raise ValueError(f"refusing to bind to {host!r}: the dsd-measure UI listens on loopback only")


class UiServer(ThreadingHTTPServer):
    daemon_threads = True

    def __init__(self, data_dir, host="127.0.0.1", port=0, only=None, max_upload=DEFAULT_MAX_UPLOAD, chooser=None):
        require_loopback(host)
        self.address_family = socket.AF_INET6 if ":" in host else socket.AF_INET
        super().__init__((host, port), Handler)
        self.token = secrets.token_urlsafe(32)
        self._key = self.token.encode()
        self.data_dir = Path(data_dir).expanduser().resolve()
        self.token_used = False
        self.session_until = time.monotonic() + SESSION_SECONDS
        prepare_data_dir(self.data_dir)
        self.uploads = self.data_dir / f"uploads-{os.getpid()}-{secrets.token_hex(3)}"
        self.uploads.mkdir(mode=0o700)
        self.runs = Runs(self.data_dir)
        self.custom = custom.Store(self.data_dir, chooser)
        self.only = list(only or [])
        self.opener = None  # tests put a fake here; None means the system's file manager
        self.max_upload = max_upload
        self.upload_info = {}
        self.plot_lock = threading.Lock()
        self.plot_cache = {}
        self.lock = threading.Lock()

    @property
    def netloc(self):
        h = self.server_address[0]
        return f"[{h}]:{self.server_address[1]}" if ":" in h else f"{h}:{self.server_address[1]}"

    @property
    def launch_file(self):
        """A private page that sends the browser to the launch link: the token is then not on a command line."""
        p = self.data_dir / "launch.html"
        fd = os.open(p, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
        with os.fdopen(fd, "w") as f:
            f.write(f'<!doctype html><meta charset=utf-8><meta http-equiv=refresh content="0;url={self.launch_url}">'
                    f'<title>dsd-measure</title><p>Opening dsd-measure ...</p>')
        return p

    @property
    def launch_url(self):
        return f"http://{self.netloc}/?t={self.token}"

    def derive(self, label):
        return hmac.new(self._key, label.encode(), hashlib.sha256).hexdigest()

    @property
    def cookie_name(self):
        return f"dsdm_{self.server_address[1]}"  # browsers share cookies between ports; this keeps ours apart

    def forget_upload(self, uid):
        info = self.upload_info.pop(uid, None)
        if info:
            (self.uploads / f"{uid}.{info['format'].lower()}").unlink(missing_ok=True)

    def make_room(self, size):
        """Delete the oldest uploads until one more of ``size`` bytes fits the count and total quotas."""
        with self.lock:
            while self.upload_info and (len(self.upload_info) >= MAX_UPLOADS
                                        or sum(i["bytes"] for i in self.upload_info.values()) + size > 2 * self.max_upload):
                self.forget_upload(next(iter(self.upload_info)))

    def close(self):
        self.runs.shutdown()
        for uid in list(self.upload_info):
            self.forget_upload(uid)
        shutil.rmtree(self.uploads, ignore_errors=True)
        (self.data_dir / "launch.html").unlink(missing_ok=True)
        self.server_close()


class Handler(BaseHTTPRequestHandler):
    server_version = "dsd-measure-ui"
    sys_version = ""
    protocol_version = "HTTP/1.1"
    timeout = SOCKET_TIMEOUT

    def log_message(self, *a):  # quiet: the terminal belongs to the user
        pass

    # -- plumbing --------------------------------------------------------------------------
    def _send(self, code, body=b"", ctype="text/plain; charset=utf-8", csp=APP_CSP, headers=()):
        self.send_response(code)
        self.send_header("Content-Type", ctype)
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Content-Security-Policy", csp)
        self.send_header("X-Content-Type-Options", "nosniff")
        self.send_header("Referrer-Policy", "no-referrer")
        self.send_header("Cache-Control", "no-store")
        self.send_header("Cross-Origin-Resource-Policy", "same-origin")
        for k, v in headers:
            self.send_header(k, v)
        if code >= 400:  # an unread request body would corrupt a kept-alive connection
            self.send_header("Connection", "close")
            self.close_connection = True
        self.end_headers()
        if self.command != "HEAD":
            self.wfile.write(body)

    def _json(self, code, obj):
        self._send(code, json.dumps(obj).encode(), "application/json")

    def _err(self, code, msg):
        self._json(code, {"error": msg})

    def _host_ok(self):
        return self.headers.get("Host") == self.server.netloc

    def _authed(self):
        cookie = self.headers.get("Cookie", "")
        for part in cookie.split(";"):
            k, _, v = part.strip().partition("=")
            if (k == self.server.cookie_name and _eq(v, self.server.derive("session"))
                    and time.monotonic() < self.server.session_until):
                return True
        return False

    def _csrf_ok(self):
        origin = self.headers.get("Origin")
        if origin is not None and origin != f"http://{self.server.netloc}":
            return False
        if self.headers.get("Sec-Fetch-Site", "same-origin") not in ("same-origin",):
            return False
        return _eq(self.headers.get("X-DSD-CSRF", ""), self.server.derive("csrf"))

    def _take_body(self):
        """Read the whole (small) request body now, so that no answer leaves bytes behind on a kept-alive connection."""
        n = self.headers.get("Content-Length", "0")
        if not n.isdigit() or int(n) > MAX_JSON:
            raise ValueError("bad body")
        self._body = self.rfile.read(int(n))

    def _read_json(self):
        if not self._body:
            raise ValueError("bad body")
        try:
            obj = json.loads(self._body)
        except RecursionError:
            raise ValueError("bad body") from None
        if not isinstance(obj, dict):
            raise ValueError("bad body")
        return obj

    def _gate(self, post):
        """Common checks. Returns True if the request may proceed."""
        if not self._host_ok():
            self._err(HTTPStatus.FORBIDDEN, "bad host")
            return False
        if not self._authed():
            self._err(HTTPStatus.FORBIDDEN, "open the link printed by 'dsd-measure ui'")
            return False
        if post and not self._csrf_ok():
            self._err(HTTPStatus.FORBIDDEN, "bad csrf token or origin")
            return False
        return True

    # -- GET ---------------------------------------------------------------------------------
    def _guarded(self, fn):
        """No request can crash the handler: a client that goes away or sends something odd gets a plain answer."""
        try:
            fn()
        except (ConnectionError, TimeoutError, socket.timeout):
            self.close_connection = True
        except Exception:  # noqa: BLE001 (a fixed answer; no detail leaves the server)
            self.close_connection = True
            try:
                self._err(500, "internal error")
            except OSError:
                pass

    def do_GET(self):
        self._guarded(self._get)

    def do_POST(self):
        self._guarded(self._post)

    def _get(self):
        u = urlsplit(self.path)
        q = parse_qs(u.query)
        if not self._host_ok():
            return self._err(HTTPStatus.FORBIDDEN, "bad host")
        if u.path == "/" and "t" in q:  # exchange the launch token for a session cookie
            with self.server.lock:
                ok = _eq(q["t"][0], self.server.token) and not self.server.token_used
                if ok:
                    self.server.token_used = True  # the link works once; start the UI again for another
            if ok:
                (self.server.data_dir / "launch.html").unlink(missing_ok=True)
                return self._send(HTTPStatus.SEE_OTHER, b"", headers=[
                    ("Location", "/"),
                    ("Set-Cookie", f"{self.server.cookie_name}={self.server.derive('session')}; HttpOnly; SameSite=Strict; "
                                   f"Path=/; Max-Age={SESSION_SECONDS}")])
            return self._err(HTTPStatus.FORBIDDEN, "wrong or used link: start dsd-measure ui again for a new one")
        if not self._gate(False):
            return
        if u.path in STATIC_FILES:
            name = STATIC_FILES[u.path]
            return self._send(200, (STATIC / name).read_bytes(), mimetypes.guess_type(name)[0] + "; charset=utf-8")
        if u.path == "/api/session":
            return self._json(200, {"csrf": self.server.derive("csrf"), "version": __version__,
                                    "only": self.server.only, "profiles": list(PROFILES),
                                    "time_words": plain.TIME_WORDS, "step_names": plain.STEP_NAMES,
                                    **self.server.runs.public_settings()})
        if u.path == "/api/settings":
            return self._json(200, self.server.runs.public_settings())
        if u.path == "/api/converters":
            return self._json(200, [{"id": c["id"], "label": c["label"], "class": c["class"], "added": c["kind"] == "custom"}
                                    for c in self._detect()])
        if u.path == "/api/custom/kinds":
            return self._json(200, {"kinds": [{"id": k, "text": v[0]} for k, v in custom.TEMPLATES.items()],
                                    "warning": custom.WARNING})
        if u.path == "/api/tools":
            return self._json(200, {"system": converters.system_name(), "tools": [
                {k: t[k] for k in ("id", "label", "state", "version", "dsf", "help")}
                for t in converters.inventory_cached()]})
        if u.path == "/api/runs":
            return self._json(200, self.server.runs.list())
        parts = u.path.strip("/").split("/")
        if parts[:2] == ["api", "runs"] and len(parts) == 3:
            r = self.server.runs.get(parts[2])
            if not r:
                return self._err(404, plain.API_ERRORS["no such run"])
            r["error_plain"] = plain.plain_error(r.get("error"))
            r["step_name"] = next((n for n in (plain.step_name(ln) for ln in reversed(r["log"][-5:])) if n),
                                  plain.step_name(r.get("message")))
            return self._json(200, r)
        if parts[:2] == ["api", "runs"] and len(parts) == 4 and parts[3] == "suite":
            text = self.server.runs.suite_file(parts[2]) if valid_id(parts[2]) else None
            if text is None:
                return self._err(404, "This result did not use a suite file.")
            return self._send(200, text.encode(), "text/plain; charset=utf-8")
        if parts[:2] == ["api", "runs"] and len(parts) == 4 and parts[3] == "export":
            return self._export(parts[2])
        if parts[:2] == ["api", "runs"] and len(parts) == 4 and parts[3] == "analysis":
            return self._analysis(parts[2])
        if parts[:2] == ["api", "runs"] and len(parts) == 4 and parts[3] == "spectrum.svg":
            return self._analysis(parts[2], svg=True)
        if u.path == "/api/compare":
            return self._compare(q)
        if u.path == "/api/compare/overlays":
            return self._overlays(q)
        if u.path == "/api/compare/overlay.svg":
            return self._overlays(q, svg=True)
        if parts[0] == "report" and len(parts) >= 3:
            return self._report(parts[1], parts[2:])
        return self._err(404, "not found")

    def _detect(self):
        return converters.detect(custom=self.server.custom.entries())

    def _analysis(self, rid, svg=False):
        r = self.server.runs.get(rid) if valid_id(rid) else None
        if not r or r["status"] != "done" or r.get("kind") != "files":
            return self._err(404, "no such analysis")
        rd = self.server.runs.path(rid)
        if svg:
            f = rd / "spectrum.svg"
            return self._send(200, f.read_bytes(), "image/svg+xml") if f.exists() else self._err(404, "no plot")
        from .. import fileanalysis
        files = []
        for i in range(len(json.loads((rd / "spec.json").read_text(encoding="utf-8"))["files"])):
            res = json.loads((rd / f"file{i}.json").read_text(encoding="utf-8"))
            files.append({"name": res["name"], "sha256": res["sha256"], "rows": fileanalysis.summary_rows(res),
                          "dr": res["dr"] and res["dr"]["dr"]})
        self._json(200, {"id": rid, "version": r["version"], "files": files,
                         "plot": f"/api/runs/{rid}/spectrum.svg" if (rd / "spectrum.svg").exists() else None})

    def _report_dir(self, rid):
        r = self.server.runs.get(rid) if valid_id(rid) else None
        if not r or r["status"] != "done" or not r.get("device"):
            return None, None
        return self.server.runs.path(rid) / "report", r

    def _report(self, rid, rest):
        base, r = self._report_dir(rid)
        if not base:
            return self._err(404, "no such report")
        rest = rest or ["index.html"]
        target = base.joinpath(*rest)
        if rest[-1] == "":
            target = target / "index.html"
        try:
            target = target.resolve(strict=True)
            target.relative_to(base.resolve())
        except (OSError, ValueError):
            return self._err(404, "not found")
        ctype = REPORT_TYPES.get(target.suffix)
        if ctype is None or not target.is_file():
            return self._err(404, "not found")
        self._send(200, target.read_bytes(), ctype, csp=REPORT_CSP)

    def _export(self, rid):
        base, r = self._report_dir(rid)
        if not base:
            return self._err(404, "no such report")
        buf = io.BytesIO()
        with zipfile.ZipFile(buf, "w", zipfile.ZIP_DEFLATED) as z:
            for f in sorted(base.rglob("*")):
                if f.is_file() and f.suffix in REPORT_TYPES:
                    z.write(f, f"dsd-measure-report-{r['converter_id']}/{f.relative_to(base).as_posix()}")
        self._send(200, buf.getvalue(), "application/zip", headers=[
            ("Content-Disposition", f'attachment; filename="dsd-measure-report-{r["converter_id"]}.zip"')])

    def _compare(self, q):
        from ..report import summary_rows
        out = []
        for key in ("a", "b"):
            rid = (q.get(key) or [""])[0]
            base, r = self._report_dir(rid)
            if not base:
                return self._err(404, "no such run")
            m = json.loads((base / r["device"] / "results.json").read_text(encoding="utf-8"))["metrics"]
            out.append({"id": rid, "converter": r["converter"], "profile": r["profile"], "version": r["version"],
                        "rows": [{k: x[k] for k in ("section", "label", "value", "num", "better", "flag")}
                                 for x in summary_rows(m)]})
        self._json(200, out)

    def _overlay_set(self, q):
        """The engine's own overlay plots of two finished runs (cached; matplotlib draws one figure at a time)."""
        ids = [(q.get(k) or [""])[0] for k in ("a", "b")]
        if ids[0] == ids[1]:
            return None
        with self.server.plot_lock:
            hit = self.server.plot_cache.get(tuple(ids))
            if hit is not None:
                return hit
            from ..report import device_plots, load_plot_data
            results = []
            for label, rid in zip("AB", ids, strict=True):
                base, r = self._report_dir(rid)
                if not base:
                    return None
                f = base / r["device"] / "plot-data.json"
                if not f.is_file():
                    return None
                results.append((f"{label}: {r['converter']} ({r['profile']})", load_plot_data(f)))
            plots = [{"kind": k, "key": key, "svg": svg_, "take": take, "detail": detail}
                     for k, key, svg_, take, detail in device_plots(results)]
            self.server.plot_cache[tuple(ids)] = plots
            while len(self.server.plot_cache) > 6:
                self.server.plot_cache.pop(next(iter(self.server.plot_cache)))
            return plots

    def _overlays(self, q, svg=False):
        plots = self._overlay_set(q)
        if plots is None:
            return self._err(404, "no overlays for these runs")
        if svg:
            key = (q.get("key") or [""])[0]
            hit = next((p for p in plots if p["key"] == key), None)
            if hit is None:
                return self._err(404, "no such plot")
            return self._send(200, hit["svg"].encode(), "image/svg+xml")
        self._json(200, [{k: p[k] for k in ("kind", "key", "take", "detail")} for p in plots])

    # -- POST --------------------------------------------------------------------------------
    do_PUT = do_DELETE = do_PATCH = lambda self: self._err(405, "method not allowed")

    def _post(self):
        if not self._gate(True):
            return
        u = urlsplit(self.path)
        parts = u.path.strip("/").split("/")
        self._body = b""
        try:
            if u.path != "/api/uploads":
                self._take_body()
            if u.path == "/api/uploads":
                return self._upload()
            if u.path == "/api/runs":
                return self._start(self._read_json())
            if u.path == "/api/custom/choose":
                return self._custom(lambda: self.server.custom.choose() or {"cancelled": True}, 200)
            if u.path == "/api/custom":
                b = self._read_json()
                return self._custom(lambda: self.server.custom.add(b.get("pick"), b.get("name"), b.get("kind")), 201)
            if parts[:2] == ["api", "custom"] and len(parts) == 3 and parts[2] != "choose":
                return self._custom(lambda: {"removed": True} if self.server.custom.remove(parts[2]) else
                                    custom.refuse(404, "no such converter"), 200)
            if u.path == "/api/analyses":
                return self._start_files(self._read_json())
            if u.path == "/api/settings":
                return self._settings(self._read_json())
            if parts[:2] == ["api", "runs"] and len(parts) == 4 and parts[3] in RUN_ACTIONS:
                return self._run_action(parts[2], parts[3])
            if parts[:2] == ["api", "runs"] and len(parts) == 4 and parts[3] == "cancel":
                ok = valid_id(parts[2]) and self.server.runs.cancel(parts[2])
                return self._json(200, {"cancelled": ok}) if ok else self._err(409, "not running")
        except (ValueError, json.JSONDecodeError):
            return self._err(400, "bad request")
        self._err(404, "not found")

    def _settings(self, body):
        keep, seen = body.get("keep_runs"), body.get("intro_seen")
        if keep is not None and (type(keep) is not int or keep not in KEEP_CHOICES):
            return self._err(400, "bad request")
        if seen is not None and not isinstance(seen, bool):
            return self._err(400, "bad request")
        self._json(200, self.server.runs.set_settings(keep, seen))

    def _run_action(self, rid, action):
        """Name, delete, run again, open the folder of one saved run. The page names the run by id only."""
        if not valid_id(rid) or self.server.runs.get(rid) is None:
            return self._err(404, plain.API_ERRORS["no such run"])
        if action == "name":
            name = self._read_json().get("name")
            if not isinstance(name, str):
                return self._err(400, "bad request")
            self.server.runs.rename(rid, name)
            return self._json(200, {"name": self.server.runs.get(rid)["name"]})
        if action == "delete":
            if not self.server.runs.delete(rid):
                return self._err(409, "A measurement that is still running cannot be deleted. Cancel it first.")
            return self._json(200, {"deleted": True})
        if action == "open-folder":
            try:
                folder = self.server.runs.open_folder(rid, self.server.opener)
            except OSError:
                return self._err(501, "This computer has no file manager that dsd-measure can open. "
                                      "Use Save report (zip) instead.")
            if folder is None:
                return self._err(404, "This result has no report folder.")
            return self._json(200, {"opened": True})
        # rerun
        st = self.server.runs.settings_of(rid)
        if st is None:
            return self._err(400, "Only a converter measurement can be run again. Choose the files again for a file analysis.")
        cid, profile, only = st
        conv = next((c for c in self._detect() if c["id"] == cid), None)
        if conv is not None and conv["kind"] == "custom":
            try:
                self.server.custom.verify(cid, confirm=self._read_json().get("confirm") is True if self._body else False)
            except custom.Refused as e:
                return self._json(e.code, {"error": str(e), **e.extra})
        if conv is None:
            return self._err(400, "That converter is no longer available on this computer, so it cannot be run again.")
        body = self._read_json() if self._body else {}
        return self._launch(lambda: self.server.runs.start(conv, profile, only, None, body.get("confirm_delete") is True))

    def _launch(self, go):
        try:
            rid = go()
        except Busy:
            return self._err(409, plain.API_ERRORS["a measurement is already running"])
        except NoSpace:
            return self._err(507, plain.API_ERRORS["not enough free disk space"])
        except NeedsRoom as e:
            return self._json(409, {"error": "Your saved results are full.", "needs_room": {
                "limit": e.limit, "delete": e.doomed}})
        self._json(202, {"id": rid})

    def _custom(self, fn, ok):
        try:
            self._json(ok, fn())
        except custom.Refused as e:
            self._json(e.code, {"error": str(e), **e.extra})

    def _start(self, body):
        profile, cid, up = body.get("profile"), body.get("converter"), body.get("upload")
        conv = next((c for c in self._detect() if c["id"] == cid), None) if isinstance(cid, str) else None
        if profile not in PROFILES or conv is None:
            return self._err(400, "unknown profile or converter")
        if conv["kind"] == "custom":  # hash check right before the run; a new or changed program needs a confirmation
            try:
                self.server.custom.verify(cid, confirm=body.get("confirm") is True)
            except custom.Refused as e:
                return self._json(e.code, {"error": str(e), **e.extra})
        if up is not None and (not isinstance(up, str) or up not in self.server.upload_info):
            return self._err(400, "unknown upload")
        self._launch(lambda: self.server.runs.start(conv, profile, self.server.only, self.server.upload_info.get(up),
                                                    body.get("confirm_delete") is True))

    def _start_files(self, body):
        ids = body.get("uploads")
        if not isinstance(ids, list) or not 1 <= len(ids) <= 2 or len(set(map(str, ids))) != len(ids):
            return self._err(400, "choose one or two files")
        items = []
        for uid in ids:
            info = self.server.upload_info.get(uid) if isinstance(uid, str) else None
            if not info:
                return self._err(400, "unknown upload")
            items.append({"path": str(self.server.uploads / f"{uid}.{info['format'].lower()}"), "name": info["name"]})
        self._launch(lambda: self.server.runs.start_files(items, body.get("confirm_delete") is True))

    def _upload(self):
        n = self.headers.get("Content-Length", "")
        if not n.isdigit() or int(n) == 0:
            return self._err(411, "Content-Length required")
        if int(n) > self.server.max_upload:
            return self._err(413, "file too large")
        if shutil.disk_usage(self.server.uploads).free < int(n) + MIN_FREE:
            return self._err(507, "not enough free disk space")
        uid = secrets.token_hex(16)
        tmp = self.server.uploads / f"{uid}.part"
        left = int(n)
        try:
            with open(tmp, "wb") as f:
                while left:
                    chunk = self.rfile.read(min(1 << 20, left))
                    if not chunk:
                        break
                    f.write(chunk)
                    left -= len(chunk)
        except OSError:  # the client stalled or went away, or the disk is full
            tmp.unlink(missing_ok=True)
            self.close_connection = True
            return
        if left:
            tmp.unlink(missing_ok=True)
            return self._err(400, "upload was cut short")
        try:
            info = dsdinfo.inspect(tmp)
        except (dsdinfo.NotDsd, OSError, ValueError) as e:
            tmp.unlink(missing_ok=True)
            return self._err(415, str(e))
        self.server.make_room(int(n))  # only now: a cut or refused upload costs the user none of the earlier ones
        os.replace(tmp, self.server.uploads / f"{uid}.{info['format'].lower()}")
        name = "".join(ch for ch in os.path.basename(parse_qs(urlsplit(self.path).query).get("name", [""])[0])
                       if ch.isprintable())[:80] or f"file {len(self.server.upload_info) + 1}"
        with self.server.lock:
            self.server.upload_info[uid] = {**info, "name": name, "bytes": int(n)}
        self._json(201, {"id": uid, "name": name, **{k: info[k] for k in ("format", "rate", "channels", "seconds")}})


MARKER = ".dsd-measure-ui"


def pid_alive(pid):
    """Is there a process with this id? When that cannot be told, say yes (nothing is deleted on a guess).

    POSIX: signal 0. Windows: ``os.kill`` must NOT be used (any signal there ends the process), so the process is
    opened and its exit code read.
    """
    if pid == os.getpid():
        return True
    if os.name == "nt":  # pragma: no cover - Windows
        try:
            import ctypes
            k32 = ctypes.windll.kernel32
            handle = k32.OpenProcess(0x1000, False, pid)  # PROCESS_QUERY_LIMITED_INFORMATION
            if not handle:
                return k32.GetLastError() != 87  # 87: invalid parameter, there is no such process
            try:
                code = ctypes.c_ulong()
                return bool(k32.GetExitCodeProcess(handle, ctypes.byref(code))) and code.value == 259  # STILL_ACTIVE
            finally:
                k32.CloseHandle(handle)
        except (AttributeError, OSError):
            return True
    try:
        os.kill(pid, 0)
    except ProcessLookupError:
        return False
    except PermissionError:
        return True
    return True


def prepare_data_dir(d):
    """Use ``d`` as the UI's folder: create it private, or accept one this program made earlier. Never take over
    (chmod, empty) a folder that holds something else, such as ``~/Music``. Uploads of dead servers are removed."""
    if d.exists():
        if not d.is_dir():
            raise ValueError(f"{d} is not a folder")
        if not (d / MARKER).exists() and any(d.iterdir()):
            raise ValueError(f"{d} already holds files that are not from dsd-measure ui; choose an empty or new folder")
    else:
        d.mkdir(mode=0o700, parents=True)
    if not (d / MARKER).exists():
        os.chmod(d, 0o700)  # only a folder created here or empty gets private permissions
        (d / MARKER).write_text("dsd-measure ui data folder\n", encoding="utf-8")
    for old in d.glob("uploads-*"):  # left by a server that is gone (killed), not by a live one
        try:
            pid = int(old.name.split("-")[1])
        except (ValueError, IndexError):
            pid = None
        if pid is not None and pid_alive(pid):
            continue
        shutil.rmtree(old, ignore_errors=True)


def _eq(a, b):
    """Constant-time equality of two strings; any text is accepted (no exception on non-ASCII)."""
    return hmac.compare_digest(str(a).encode("utf-8", "replace"), str(b).encode("utf-8", "replace"))


def serve(data_dir, host="127.0.0.1", port=0, only=None, open_browser=True, out=print):
    os.umask(0o077)  # everything the UI writes (uploads, reports, logs) is private to the user
    srv = UiServer(data_dir, host, port, only)
    out(f"dsd-measure UI: {srv.launch_url}")
    out("Keep this window open; press Ctrl+C to stop. The link works once, on this computer only. On a computer "
        "shared with other people, treat the link as a password.")
    if open_browser:
        import webbrowser
        # the browser is started with a private local page that redirects to the link, so the token is not on its command line
        threading.Thread(target=webbrowser.open, args=(srv.launch_file.as_uri(),), daemon=True).start()
    import signal

    def stop(*_):
        raise KeyboardInterrupt

    for sig in (getattr(signal, "SIGTERM", None), getattr(signal, "SIGHUP", None)):
        if sig is not None:
            try:
                signal.signal(sig, stop)  # closing the terminal or a plain kill ends the workers too
            except ValueError:
                pass
    try:
        srv.serve_forever()
    except KeyboardInterrupt:
        pass
    finally:
        srv.close()
    return 0


def default_data_dir():
    base = os.environ.get("XDG_DATA_HOME") or (Path.home() / ".local" / "share")
    if os.name == "nt":  # pragma: no cover
        base = os.environ.get("LOCALAPPDATA", str(Path.home()))
    elif os.uname().sysname == "Darwin":  # pragma: no cover
        base = Path.home() / "Library" / "Application Support"
    return Path(base) / "dsd-measure" / "ui"

