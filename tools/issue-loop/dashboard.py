#!/usr/bin/env python3
"""A local web dashboard for the issue-loop poller (issue #16).

    python3 tools/issue-loop/dashboard.py [--port N]     # default WDI_DASH_PORT or 8770

Stdlib only. Serves on 127.0.0.1 a JSON API over the poller service, its status file
(STATE_DIR/status.json, written by issue_loop.write_status), the issue plans, the run logs
(with server-sent-event streams of a growing log), the Claude processes on this machine and
the service journal, plus the static page in dashboard/ beside this file.

Every request must carry a loopback Host header naming this port (403 otherwise), so a page
on another site cannot reach the API through DNS rebinding. Issue text, plan text and logs
are untrusted data: the API returns them as JSON strings or text/plain, never as HTML.
"""

from __future__ import annotations

import argparse
import json
import mimetypes
import os
import re
import select
import subprocess
import sys
import threading
import time
import urllib.parse
from http import HTTPStatus
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import issue_loop as il  # noqa: E402

STATIC_DIR = Path(__file__).resolve().parent / "dashboard"
SERVICE = "wdi-issue-loop"
RUN_NAME_RE = re.compile(r"^([0-9]{8})-([0-9]{6})-issue([0-9]+)-([a-z-]+)\.jsonl$")
TASK_RE = re.compile(r"^- \[([ x])\] \*\*(I\d+\.\d+)\s+([^*]*)\*\*")
ROUND_RE = re.compile(r"^###\s+Round\s+(\S+)")
PLAN_FIELDS = ("Status", "Revision", "Branch", "Type", "Size", "Posted")
MAX_CHUNK = 2 * 1024 * 1024  # input bytes per /api/runs/<name> response
TAIL_BYTES = 256 * 1024  # how far back a run's `result` event is looked for
KINDS = ("start", "say", "tool", "end", "result")


# --- small cache -----------------------------------------------------------------------------


class Cache:
    """Values computed at most once per `ttl` seconds, shared by every request thread."""

    def __init__(self) -> None:
        self._lock = threading.Lock()
        self._data: dict[str, tuple[float, object]] = {}

    def get(self, key: str, ttl: float, fn, refresh: bool = False) -> tuple[object, float]:
        """(value, age in seconds)."""
        with self._lock:
            hit = self._data.get(key)
        now = time.monotonic()
        if hit and not refresh and now - hit[0] < ttl:
            return hit[1], now - hit[0]
        value = fn()
        with self._lock:
            self._data[key] = (time.monotonic(), value)
        return value, 0.0


CACHE = Cache()


# --- poller and service ------------------------------------------------------------------------


def service_state() -> dict:
    """`systemctl show` of the poller unit as a dict; `error` when systemctl fails."""
    props = "ActiveState,SubState,MainPID,ActiveEnterTimestamp,NRestarts"
    try:
        r = subprocess.run(["systemctl", "show", SERVICE, "-p", props],
                           capture_output=True, text=True, timeout=10)
    except (OSError, subprocess.TimeoutExpired) as e:
        return {"error": str(e)}
    out: dict = {}
    for line in r.stdout.splitlines():
        key, _, value = line.partition("=")
        out[key] = int(value) if key in ("MainPID", "NRestarts") and value.isdigit() else value
    if r.returncode:
        out["error"] = r.stderr.strip() or f"systemctl exit {r.returncode}"
    return out


def read_status() -> dict | None:
    try:
        status = json.loads((il.STATE_DIR / "status.json").read_text())
    except (OSError, json.JSONDecodeError):
        return None
    return status if isinstance(status, dict) else None


def _parse_iso(s: object) -> float | None:
    if not isinstance(s, str):
        return None
    try:
        return time.mktime(time.strptime(s, "%Y-%m-%dT%H:%M:%SZ")) - time.timezone
    except ValueError:
        return None


def poller_state(service: dict) -> dict | None:
    """status.json, plus `stale` when the service is up but the file has not moved for over
    two poll intervals and a minute. A run in progress does not write, so it never counts."""
    status = read_status()
    if status is None:
        return None
    updated = _parse_iso(status.get("updated"))
    interval = status.get("interval") if isinstance(status.get("interval"), int) else 120
    status["stale"] = bool(
        service.get("ActiveState") == "active" and updated is not None and not status.get("run")
        and time.time() - updated > 2 * interval + 60)
    return status


# --- plans -----------------------------------------------------------------------------------


def parse_plan(text: str) -> dict:
    """The header fields and the task list of an issue plan file."""
    out: dict = {}
    for field in PLAN_FIELDS:
        m = re.search(rf"^\*\*{field}:\*\*\s*(.+)$", text, re.M)
        out[field.lower()] = m.group(1).strip() if m else None
    tasks, current_round = [], None
    for line in text.splitlines():
        m = ROUND_RE.match(line)
        if m:
            current_round = m.group(1)
            continue
        m = TASK_RE.match(line)
        if m:
            tasks.append({"id": m.group(2), "title": m.group(3).strip(), "done": m.group(1) == "x",
                          "round": current_round})
    out["tasks"] = tasks
    return out


def plan_files() -> dict[int, Path]:
    """Every plan file, active ones winning over completed ones of the same number."""
    out: dict[int, Path] = {}
    for d in (il.PLAN_DIR / "completed", il.PLAN_DIR):
        for p in d.glob("issue-*.md"):
            m = re.fullmatch(r"issue-(\d+)\.md", p.name)
            if m:
                out[int(m.group(1))] = p
    return out


def plan_summary(path: Path) -> dict:
    data = parse_plan(path.read_text())
    data["file"] = str(path)
    data["completed"] = path.parent.name == "completed"
    return data


def issues_payload(refresh: bool) -> dict:
    error = None
    try:
        issues, age = CACHE.get("issues", 60, il.open_issues, refresh)
    except (il.GhError, OSError) as e:
        issues, age, error = [], 0.0, str(e)
    plans = plan_files()
    out = []
    for i in issues:  # type: ignore[union-attr]
        n = i["number"]
        out.append({
            "number": n, "title": i.get("title"), "url": i.get("html_url"), "open": True,
            "author": (i.get("user") or {}).get("login"), "created": i.get("created_at"),
            "labels": [x for x in il.label_names(i) if x.startswith("claude:")],
            "plan": plan_summary(plans[n]) if n in plans else None,
        })
    open_numbers = {x["number"] for x in out}
    for n in sorted(set(plans) - open_numbers):
        out.append({"number": n, "title": None, "url": f"https://github.com/{il.SLUG}/issues/{n}",
                    "open": None if error else False, "author": None, "created": None, "labels": [],
                    "plan": plan_summary(plans[n])})
    out.sort(key=lambda x: x["number"])
    return {"issues": out, "cache_age": round(age, 1), "github_error": error}


# --- runs ------------------------------------------------------------------------------------


def valid_run_name(name: str) -> bool:
    return bool(RUN_NAME_RE.match(name))


def run_path(name: str) -> Path | None:
    if not valid_run_name(name):
        return None
    p = il.STATE_DIR / "logs" / name
    return p if p.is_file() else None


_SUMMARY_CACHE: dict[str, tuple[tuple[int, int], dict]] = {}
_SUMMARY_LOCK = threading.Lock()


def run_result(path: Path) -> dict | None:
    """The last `result` event in the final TAIL_BYTES of a run log."""
    size = path.stat().st_size
    with path.open("rb") as fh:
        fh.seek(max(0, size - TAIL_BYTES))
        tail = fh.read().decode("utf-8", "replace")
    for line in reversed(tail.splitlines()):
        if '"result"' not in line:
            continue
        try:
            ev = json.loads(line)
        except json.JSONDecodeError:
            continue
        if isinstance(ev, dict) and ev.get("type") == "result":
            return ev
    return None


def run_summary(path: Path, live_log: str | None = None) -> dict:
    st = path.stat()
    key = (st.st_size, st.st_mtime_ns)
    with _SUMMARY_LOCK:
        hit = _SUMMARY_CACHE.get(path.name)
    if hit and hit[0] == key:
        data = dict(hit[1])
    else:
        m = RUN_NAME_RE.match(path.name)
        assert m
        d, t, n, kind = m.groups()
        data = {"name": path.name, "issue": int(n), "kind": kind,
                "started": f"{d[:4]}-{d[4:6]}-{d[6:]}T{t[:2]}:{t[2:4]}:{t[4:]}",
                "size": st.st_size, "mtime": int(st.st_mtime)}
        ev = run_result(path) or {}
        for k in ("subtype", "is_error", "num_turns", "total_cost_usd", "duration_ms"):
            data[k] = ev.get(k)
        with _SUMMARY_LOCK:
            _SUMMARY_CACHE[path.name] = (key, data)
        data = dict(data)
    data["live"] = live_log is not None and Path(live_log).name == path.name
    return data


def live_log() -> str | None:
    status = read_status() or {}
    run = status.get("run")
    return run.get("log") if isinstance(run, dict) else None


def list_runs(issue: int | None = None) -> list[dict]:
    logs = il.STATE_DIR / "logs"
    live = live_log()
    out = []
    for p in logs.glob("*.jsonl") if logs.is_dir() else []:
        m = RUN_NAME_RE.match(p.name)
        if not m or (issue is not None and int(m.group(3)) != issue):
            continue
        try:
            out.append(run_summary(p, live))
        except OSError:
            continue
    out.sort(key=lambda r: r["name"], reverse=True)
    return out


def tag_line(text: str, is_error: bool = False) -> dict:
    word = text.split(" ", 1)[0]
    kind = word if word in KINDS else "raw"
    return {"kind": kind, "text": text, "error": bool(is_error and kind in ("end", "result"))}


def readable(line: str) -> list[dict]:
    is_error = False
    if '"result"' in line:
        try:
            is_error = bool(json.loads(line).get("is_error"))
        except (json.JSONDecodeError, AttributeError):
            pass
    return [tag_line(t, is_error) for t in il.describe_event(line)]


def read_run_lines(path: Path, start: int, raw: bool) -> dict:
    """Complete lines from byte offset START, at most MAX_CHUNK bytes of input. `next` is the
    offset to ask for next time: a line still being written is left for the next read."""
    size = path.stat().st_size
    start = max(0, min(start, size))
    with path.open("rb") as fh:
        fh.seek(start)
        data = fh.read(MAX_CHUNK)
    end = data.rfind(b"\n") + 1
    if end == 0 and len(data) >= MAX_CHUNK:  # one line longer than the cap: pass it whole
        end = len(data)
    chunk = data[:end].decode("utf-8", "replace")
    lines: list = []
    for line in chunk.splitlines():
        if raw:
            lines.append(line)
        else:
            lines += readable(line)
    return {"lines": lines, "next": start + end, "size": size, "more": start + end < size}


def run_finished(path: Path) -> bool:
    live = live_log()
    return run_result(path) is not None and (live is None or Path(live).name != path.name)


# --- sessions --------------------------------------------------------------------------------


def _proc_table() -> dict[int, dict]:
    """pid -> {ppid, starttime ticks} for every process."""
    out = {}
    for stat in Path("/proc").glob("[0-9]*/stat"):
        try:
            text = stat.read_text()
        except OSError:
            continue
        fields = text[text.rfind(")") + 2:].split()
        out[int(stat.parent.name)] = {"ppid": int(fields[1]), "start": int(fields[19])}
    return out


def _children_map(table: dict[int, dict]) -> dict[int, list[int]]:
    children: dict[int, list[int]] = {}
    for pid, info in table.items():
        children.setdefault(info["ppid"], []).append(pid)
    return children


def _under(pid: int, children: dict[int, list[int]]) -> list[int]:
    out, todo = [], [pid]
    while todo:
        for c in children.get(todo.pop(), []):
            out.append(c)
            todo.append(c)
    return out


def classify_argv(argv: list[str]) -> str:
    """The kind of a `claude` process from its arguments (the poller's runs are found by pid)."""
    rest = argv[1:]
    if rest[:1] == ["daemon"]:
        return "daemon"
    if rest[:1] and rest[0] in ("bg-spare", "bg-pty-host"):
        return "background"
    if "--no-session-persistence" in rest or ("--input-format" in rest and "-p" not in rest):
        return "helper"  # SDK helpers: fed stream-json on stdin, not typed into
    if "-p" in rest or "--print" in rest:
        return "headless"
    return "interactive"


def clip_argv(argv: list[str]) -> list[str]:
    out, skip = [], False
    for a in argv:
        if skip:
            out.append("…")
            skip = False
            continue
        out.append(a if len(a) <= 200 else a[:199] + "…")
        if a == "--append-system-prompt":
            skip = True
    return out


def sessions() -> list[dict]:
    table = _proc_table()
    children = _children_map(table)
    status = read_status() or {}
    run = status.get("run") if isinstance(status.get("run"), dict) else None
    service = service_state()
    main_pid = service.get("MainPID") or 0
    poller_pids = set(_under(main_pid, children)) if main_pid else set()
    try:
        uptime = float(Path("/proc/uptime").read_text().split()[0])
    except OSError:
        uptime = 0.0
    hz = os.sysconf("SC_CLK_TCK")
    out = []
    for pid in sorted(table):
        try:
            argv = (Path(f"/proc/{pid}/cmdline").read_bytes().rstrip(b"\0").decode("utf-8", "replace")
                    .split("\0"))
        except OSError:
            continue
        if not argv or os.path.basename(argv[0]) != "claude":
            continue
        cls = classify_argv(argv)
        entry: dict = {"pid": pid, "class": cls, "argv": clip_argv(argv),
                       "age_s": int(uptime - table[pid]["start"] / hz) if uptime else None,
                       "children": len(_under(pid, children))}
        if (run and run.get("claude_pid") == pid) or pid in poller_pids:
            entry["class"] = "poller-run"
            if run and run.get("claude_pid") == pid:
                entry["issue"] = run.get("issue")
                entry["log"] = Path(str(run.get("log"))).name if run.get("log") else None
            else:  # no status file yet (an older poller): the issue is in the prompt
                prompt = argv[argv.index("-p") + 1] if "-p" in argv[:-1] else ""
                m = re.search(r"issue[ -](\d+)\b", prompt)
                entry["issue"] = int(m.group(1)) if m else None
        try:
            entry["cwd"] = os.readlink(f"/proc/{pid}/cwd")
        except OSError:
            entry["cwd"] = None
        try:
            m = re.search(r"^VmRSS:\s+(\d+) kB", Path(f"/proc/{pid}/status").read_text(), re.M)
            entry["rss_kb"] = int(m.group(1)) if m else None
        except OSError:
            entry["rss_kb"] = None
        out.append(entry)
    order = ["poller-run", "interactive", "headless", "background", "daemon", "helper"]
    out.sort(key=lambda e: (order.index(e["class"]), e["pid"]))
    return out


# --- journal ---------------------------------------------------------------------------------


def journal_argv(lines: int, follow: bool = False) -> list[str]:
    lines = max(1, min(int(lines), 2000))
    argv = ["journalctl", "-u", SERVICE, "-n", str(lines), "--no-pager", "-o", "short-iso"]
    return argv + ["-f"] if follow else argv


# --- overview --------------------------------------------------------------------------------


def overview() -> dict:
    def build() -> dict:
        service = service_state()
        runs = list_runs()
        return {
            "repo": il.SLUG, "owner": il.OWNER, "service": service, "poller": poller_state(service),
            "free_gb": il.free_gb(), "min_free_gb": il.env_int("WDI_MIN_FREE_GB", 150),
            "ahead_of_origin": il.ahead_of_origin(), "newest_run": runs[0] if runs else None,
            "now": il.now_iso(),
        }
    value, _ = CACHE.get("overview", 2, build)
    return value  # type: ignore[return-value]


# --- request guard and static files --------------------------------------------------------


def host_ok(host: str | None, port: int) -> bool:
    return host in (f"127.0.0.1:{port}", f"localhost:{port}")


def static_path(url_path: str, root: Path = STATIC_DIR) -> Path | None:
    """The file under ROOT that URL_PATH names, or None if it would leave ROOT or is missing."""
    rel = urllib.parse.unquote(url_path).lstrip("/") or "index.html"
    if "\0" in rel:
        return None
    root = root.resolve()
    p = (root / rel).resolve()
    if p != root and root not in p.parents:
        return None
    return p if p.is_file() else None


PLACEHOLDER = b"<!doctype html><title>WDI issue loop</title><p>The dashboard page lands in I16.4; the API is under /api/.\n"


# --- HTTP ------------------------------------------------------------------------------------


class Handler(BaseHTTPRequestHandler):
    server_version = "wdi-dashboard"
    protocol_version = "HTTP/1.1"

    def log_message(self, fmt: str, *args) -> None:  # quieter: errors only
        if len(args) > 1 and str(args[1]).startswith(("4", "5")):
            sys.stderr.write(f"[{il.now_iso()}] {self.address_string()} {fmt % args}\n")

    @property
    def port(self) -> int:
        return self.server.server_address[1]  # type: ignore[attr-defined]

    # responses

    def _headers(self, code: int, ctype: str, length: int | None) -> None:
        self.send_response(code)
        self.send_header("Content-Type", ctype)
        self.send_header("Cache-Control", "no-store")
        self.send_header("X-Content-Type-Options", "nosniff")
        if length is not None:
            self.send_header("Content-Length", str(length))
        self.end_headers()

    def send_bytes(self, code: int, body: bytes, ctype: str) -> None:
        self._headers(code, ctype, len(body))
        if self.command != "HEAD":
            self.wfile.write(body)

    def send_json(self, value: object, code: int = 200) -> None:
        self.send_bytes(code, json.dumps(value).encode(), "application/json")

    def send_error_json(self, code: int, message: str) -> None:
        self.send_json({"error": message}, code)

    # SSE

    def sse_start(self) -> None:
        self.close_connection = True
        self._headers(200, "text/event-stream", None)

    def sse(self, data: object, event: str | None = None, id_: object = None) -> None:
        msg = ""
        if event:
            msg += f"event: {event}\n"
        if id_ is not None:
            msg += f"id: {id_}\n"
        msg += f"data: {json.dumps(data)}\n\n"
        self.wfile.write(msg.encode())
        self.wfile.flush()

    def sse_ping(self) -> None:
        self.wfile.write(b": ping\n\n")
        self.wfile.flush()

    # routing

    def do_HEAD(self) -> None:
        self.do_GET()

    def do_GET(self) -> None:
        if not host_ok(self.headers.get("Host"), self.port):
            self.send_error_json(403, "forbidden host")
            return
        url = urllib.parse.urlsplit(self.path)
        q = urllib.parse.parse_qs(url.query)
        path = url.path
        try:
            if path.startswith("/api/"):
                self.route_api(path, q)
            else:
                self.route_static(path)
        except (BrokenPipeError, ConnectionResetError):
            pass

    def do_POST(self) -> None:
        if not host_ok(self.headers.get("Host"), self.port):
            self.send_error_json(403, "forbidden host")
            return
        self.send_error_json(404, "no such action")

    def route_static(self, path: str) -> None:
        p = static_path(path)
        if p is None:
            if path in ("/", "/index.html") and not (STATIC_DIR / "index.html").exists():
                self.send_bytes(200, PLACEHOLDER, "text/html; charset=utf-8")
                return
            self.send_error_json(404, "not found")
            return
        ctype = {".js": "text/javascript", ".css": "text/css", ".html": "text/html"}.get(
            p.suffix, mimetypes.guess_type(p.name)[0] or "application/octet-stream")
        if ctype.startswith("text/"):
            ctype += "; charset=utf-8"
        self.send_bytes(200, p.read_bytes(), ctype)

    def route_api(self, path: str, q: dict[str, list[str]]) -> None:
        def arg(name: str, default: str = "") -> str:
            return q.get(name, [default])[0]

        if path == "/api/overview":
            self.send_json(overview())
        elif path == "/api/issues":
            self.send_json(issues_payload(arg("refresh") == "1"))
        elif m := re.fullmatch(r"/api/plans/(\d+)", path):
            p = plan_files().get(int(m.group(1)))
            if p is None:
                self.send_error_json(404, "no plan file")
            else:
                self.send_bytes(200, p.read_bytes(), "text/plain; charset=utf-8")
        elif path == "/api/runs":
            issue = arg("issue")
            self.send_json({"runs": list_runs(int(issue) if issue.isdigit() else None)})
        elif m := re.fullmatch(r"/api/runs/([^/]+)/stream", path):
            self.stream_run(m.group(1), arg("from", "0"))
        elif m := re.fullmatch(r"/api/runs/([^/]+)", path):
            p = run_path(m.group(1))
            if p is None:
                self.send_error_json(404, "no such run")
                return
            start = arg("from", "0")
            self.send_json(read_run_lines(p, int(start) if start.isdigit() else 0, arg("raw") == "1"))
        elif path == "/api/sessions":
            self.send_json({"sessions": sessions()})
        elif path == "/api/journal":
            n = arg("lines", "200")
            self.journal(int(n) if n.isdigit() else 200)
        elif path == "/api/journal/stream":
            self.stream_journal()
        else:
            self.send_error_json(404, "no such endpoint")

    # endpoints with subprocesses or streams

    def journal(self, lines: int) -> None:
        try:
            r = subprocess.run(journal_argv(lines), capture_output=True, text=True, timeout=20)
        except (OSError, subprocess.TimeoutExpired) as e:
            self.send_json({"lines": [], "error": str(e)})
            return
        self.send_json({"lines": r.stdout.splitlines(),
                        "error": (r.stderr.strip() or None) if r.returncode else None})

    def stream_run(self, name: str, start: str) -> None:
        p = run_path(name)
        if p is None:
            self.send_error_json(404, "no such run")
            return
        pos = int(start) if start.isdigit() else 0
        self.sse_start()
        quiet = 0.0
        while True:
            chunk = read_run_lines(p, pos, raw=False)
            if chunk["next"] != pos or chunk["lines"]:
                pos = chunk["next"]
                if chunk["lines"]:
                    self.sse({"lines": chunk["lines"], "next": pos}, id_=pos)
                    quiet = 0.0
            if chunk["more"]:
                continue
            if run_finished(p):
                self.sse({"next": pos}, event="end")
                return
            time.sleep(1)
            quiet += 1
            if quiet >= 15:
                self.sse_ping()  # finds a closed client
                quiet = 0.0

    def stream_journal(self) -> None:
        try:
            proc = subprocess.Popen(journal_argv(50, follow=True), stdout=subprocess.PIPE,
                                    stderr=subprocess.DEVNULL, text=True)
        except OSError as e:
            self.send_error_json(500, str(e))
            return
        self.sse_start()
        try:
            assert proc.stdout is not None
            while True:
                ready, _, _ = select.select([proc.stdout], [], [], 15)
                if not ready:
                    self.sse_ping()
                    continue
                line = proc.stdout.readline()
                if not line:
                    self.sse({}, event="end")
                    return
                self.sse({"line": line.rstrip("\n")})
        finally:
            proc.kill()
            proc.wait()


def make_server(port: int) -> ThreadingHTTPServer:
    server = ThreadingHTTPServer(("127.0.0.1", port), Handler)
    server.daemon_threads = True
    return server


def main() -> None:
    ap = argparse.ArgumentParser(description="Local dashboard for the issue-loop poller.")
    ap.add_argument("--port", type=int, default=il.env_int("WDI_DASH_PORT", 8770))
    args = ap.parse_args()
    server = make_server(args.port)
    print(f"wdi-dashboard: http://127.0.0.1:{server.server_address[1]}/", flush=True)
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        pass


if __name__ == "__main__":
    main()
