"""Tests for dashboard.py's read-only API (issue #16).

Run with `just tools-test`. HTTP tests start the server on port 0 in a thread; systemctl,
gh and journalctl are mocked, and STATE_DIR / PLAN_DIR point at temp dirs.
"""

from __future__ import annotations

import http.client
import json
import os
import re
import signal
import subprocess
import sys
import tempfile
import threading
import time
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
import dashboard  # noqa: E402
import issue_loop  # noqa: E402

PLAN = """# Issue #9: Something

**Status:** in-progress 2026-11-11
**Revision:** 2
**Branch:** fix/thing
**Type:** bug

## Plan

- [x] **I9.1 First task** *(Done 2026-11-11, abc1234 on fix/thing)*
  - **Why:** because.
- [ ] **I9.2 Second task**

### Round 2

- [ ] **I9.3 Round two task**
"""


def result_line(**kw) -> str:
    ev = {"type": "result", "subtype": "success", "is_error": False, "num_turns": 7,
          "total_cost_usd": 0.5, "duration_ms": 1234, "result": "ok"}
    ev.update(kw)
    return json.dumps(ev) + "\n"


def say_line(text: str) -> str:
    return json.dumps({"type": "assistant", "message": {"content": [{"type": "text", "text": text}]}}) + "\n"


class Env(unittest.TestCase):
    """Temp STATE_DIR (with logs/) and PLAN_DIR; systemctl and gh mocked."""

    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory()
        root = Path(self.tmp.name)
        self.state = root / "state"
        self.plans = root / "plans"
        (self.state / "logs").mkdir(parents=True)
        (self.plans / "completed").mkdir(parents=True)
        for patch in (
            mock.patch.object(issue_loop, "STATE_DIR", self.state),
            mock.patch.object(issue_loop, "PLAN_DIR", self.plans),
            mock.patch.object(dashboard, "service_state",
                              return_value={"ActiveState": "active", "SubState": "running", "MainPID": 0}),
            mock.patch.object(issue_loop, "open_issues", return_value=[]),
            mock.patch.object(dashboard, "CACHE", dashboard.Cache()),
            mock.patch.object(dashboard, "_SUMMARY_CACHE", {}),
        ):
            patch.start()
            self.addCleanup(patch.stop)
        self.addCleanup(self.tmp.cleanup)

    def log(self, name: str, text: str) -> Path:
        p = self.state / "logs" / name
        p.write_text(text)
        return p


class HttpEnv(Env):
    def setUp(self) -> None:
        super().setUp()
        quiet = mock.patch.object(dashboard.Handler, "log_message", lambda *a: None)
        quiet.start()
        self.addCleanup(quiet.stop)
        self.server = dashboard.make_server(0)
        self.port = self.server.server_address[1]
        self.thread = threading.Thread(target=self.server.serve_forever, daemon=True)
        self.thread.start()
        self.addCleanup(self.server.server_close)
        self.addCleanup(self.server.shutdown)

    def get(self, path: str, host: str | None = None) -> tuple[int, dict, bytes]:
        conn = http.client.HTTPConnection("127.0.0.1", self.port, timeout=10)
        conn.putrequest("GET", path, skip_host=True)
        conn.putheader("Host", host or f"127.0.0.1:{self.port}")
        conn.endheaders()
        r = conn.getresponse()
        body = r.read()
        conn.close()
        return r.status, dict(r.getheaders()), body


    def post(self, path: str, headers: dict | None = None, body: bytes = b"{}") -> tuple[int, dict]:
        conn = http.client.HTTPConnection("127.0.0.1", self.port, timeout=30)
        conn.putrequest("POST", path, skip_host=True)
        hdrs = {"Host": f"127.0.0.1:{self.port}", "X-WDI-Dashboard": "1",
                "Content-Type": "application/json", "Content-Length": str(len(body))}
        hdrs.update(headers or {})
        for k, v in hdrs.items():
            if v is not None:
                conn.putheader(k, v)
        conn.endheaders()
        conn.send(body)
        r = conn.getresponse()
        data = json.loads(r.read() or b"null")
        conn.close()
        return r.status, data


def spawn(code: str, *extra: str) -> subprocess.Popen:
    """A python child with argv extras, so its /proc cmdline can look like something else."""
    return subprocess.Popen([sys.executable, "-c", code, *extra], stdout=subprocess.DEVNULL)


def reap(proc: subprocess.Popen) -> None:
    proc.kill()
    proc.wait()


class GuardTest(HttpEnv):
    # issue-16
    def test_host_guard_rejects_foreign_host(self) -> None:
        self.assertEqual(self.get("/api/overview", host=f"evil.example:{self.port}")[0], 403)
        self.assertEqual(self.get("/api/overview", host="127.0.0.1:1")[0], 403)
        status, headers, body = self.get("/api/overview")
        self.assertEqual(status, 200)
        self.assertEqual(headers["Cache-Control"], "no-store")
        self.assertEqual(headers["X-Content-Type-Options"], "nosniff")
        self.assertTrue(headers["Content-Type"].startswith("application/json"))
        data = json.loads(body)
        self.assertEqual(data["service"]["ActiveState"], "active")
        self.assertEqual(self.get("/api/overview", host=f"localhost:{self.port}")[0], 200)

    # issue-16
    def test_static_path_cannot_escape(self) -> None:
        with tempfile.TemporaryDirectory() as d:
            root = Path(d) / "dashboard"
            root.mkdir()
            (root / "index.html").write_text("hi")
            (Path(d) / "secret.txt").write_text("no")
            self.assertEqual(dashboard.static_path("/", root), (root / "index.html").resolve())
            for bad in ("/../secret.txt", "/%2e%2e/secret.txt", "/..%2fsecret.txt", "/a/../../secret.txt",
                        "/" + str(Path(d) / "secret.txt"), "/missing.js", "/x%00.html"):
                self.assertIsNone(dashboard.static_path(bad, root), bad)
        # Over HTTP: traversal never reaches a file outside dashboard/.
        self.assertEqual(self.get("/../dashboard.py")[0], 404)
        self.assertEqual(self.get("/%2e%2e/dashboard.py")[0], 404)


class RunsTest(HttpEnv):
    # issue-16
    def test_run_name_rejects_paths(self) -> None:
        good = "20261111-235210-issue16-auto-plan.jsonl"
        self.assertTrue(dashboard.valid_run_name(good))
        for bad in ("../state.json", "x/" + good, good + "/x", "20261111-235210-issue16-auto plan.jsonl",
                    "20261111-235210-issue16-Auto.jsonl", "status.json", "..%2fstatus.json"):
            self.assertFalse(dashboard.valid_run_name(bad), bad)
        (self.state / "status.json").write_text("{}")
        self.assertEqual(self.get("/api/runs/..%2fstatus.json")[0], 404)
        self.assertEqual(self.get("/api/runs/status.json")[0], 404)

    # issue-16
    def test_run_summary_from_result_tail(self) -> None:
        filler = say_line("x" * 1000) * 400  # ~400 KB, more than the tail window
        self.log("20261111-100000-issue9-resume.jsonl", filler + result_line(num_turns=12, total_cost_usd=2.5))
        self.log("20261111-110000-issue10-plan.jsonl", say_line("still going"))
        (self.state / "status.json").write_text(json.dumps(
            {"run": {"log": str(self.state / "logs" / "20261111-110000-issue10-plan.jsonl")}}))
        status, _, body = self.get("/api/runs")
        self.assertEqual(status, 200)
        runs = json.loads(body)["runs"]
        self.assertEqual([r["name"] for r in runs],
                         ["20261111-110000-issue10-plan.jsonl", "20261111-100000-issue9-resume.jsonl"])
        live, done = runs
        self.assertTrue(live["live"])
        self.assertIsNone(live["subtype"])
        self.assertFalse(done["live"])
        self.assertEqual((done["issue"], done["kind"], done["num_turns"], done["total_cost_usd"],
                          done["subtype"], done["is_error"], done["duration_ms"]),
                         (9, "resume", 12, 2.5, "success", False, 1234))
        self.assertEqual(done["started"], "2026-11-11T10:00:00")
        only = json.loads(self.get("/api/runs?issue=9")[2])["runs"]
        self.assertEqual([r["issue"] for r in only], [9])

    # issue-16
    def test_run_lines_from_offset(self) -> None:
        p = self.log("20261111-100000-issue9-resume.jsonl", say_line("one") + say_line("two"))
        first = dashboard.read_run_lines(p, 0, raw=False)
        self.assertEqual([x["text"] for x in first["lines"]], ["say     one", "say     two"])
        self.assertEqual(first["next"], p.stat().st_size)
        # The file grows, with a partly written last line.
        partial = say_line("four")
        with p.open("a") as fh:
            fh.write(say_line("three") + partial[:10])
        second = dashboard.read_run_lines(p, first["next"], raw=False)
        self.assertEqual([x["text"] for x in second["lines"]], ["say     three"])
        with p.open("a") as fh:
            fh.write(partial[10:] + result_line(is_error=True, subtype="error_max_turns"))
        third = dashboard.read_run_lines(p, second["next"], raw=False)
        self.assertEqual([x["text"] for x in third["lines"]][0], "say     four")
        self.assertEqual([x["kind"] for x in third["lines"]], ["say", "end", "result"])
        self.assertTrue(third["lines"][1]["error"])
        self.assertEqual(third["next"], p.stat().st_size)
        # Raw mode over HTTP gives the JSON lines themselves.
        status, _, body = self.get(f"/api/runs/{p.name}?from=0&raw=1")
        self.assertEqual(status, 200)
        raw = json.loads(body)["lines"]
        self.assertEqual(len(raw), 5)
        self.assertEqual(json.loads(raw[0])["type"], "assistant")

    # issue-16
    def test_run_stream_ends_after_result(self) -> None:
        p = self.log("20261111-100000-issue9-resume.jsonl", say_line("hello") + result_line())
        status, headers, body = self.get(f"/api/runs/{p.name}/stream")
        self.assertEqual(status, 200)
        self.assertTrue(headers["Content-Type"].startswith("text/event-stream"))
        text = body.decode()
        self.assertIn("say     hello", text)
        self.assertIn("event: end", text)


class ControlsTest(HttpEnv):
    def setUp(self) -> None:
        super().setUp()
        quiet = mock.patch.object(dashboard, "log_action", lambda *a: None)
        quiet.start()
        self.addCleanup(quiet.stop)

    # issue-16
    def test_post_requires_custom_header_and_json(self) -> None:
        with mock.patch.object(dashboard.subprocess, "run") as run:
            self.assertEqual(self.post("/api/service/start", {"X-WDI-Dashboard": None})[0], 403)
            self.assertEqual(self.post("/api/service/start", {"X-WDI-Dashboard": "0"})[0], 403)
            for ctype in (None, "text/plain", "application/x-www-form-urlencoded", "multipart/form-data"):
                self.assertEqual(self.post("/api/service/start", {"Content-Type": ctype})[0], 403, ctype)
            self.assertEqual(self.post("/api/service/start", {"Host": f"evil.example:{self.port}"})[0], 403)
            self.assertEqual(self.post("/api/service/start", body=b"not json")[0], 400)
            run.assert_not_called()
        conn = http.client.HTTPConnection("127.0.0.1", self.port, timeout=10)
        conn.request("OPTIONS", "/api/service/start", headers={"Host": f"127.0.0.1:{self.port}"})
        r = conn.getresponse()
        r.read()
        conn.close()
        self.assertEqual(r.status, 405)
        self.assertFalse(any(k.lower().startswith("access-control-") for k, _ in r.getheaders()))

    # issue-16
    def test_post_rejects_foreign_origin(self) -> None:
        with mock.patch.object(dashboard.subprocess, "run") as run:
            for origin in ("http://evil.example", f"http://evil.example:{self.port}", "null",
                           f"https://127.0.0.1:{self.port}", "http://127.0.0.1:1"):
                self.assertEqual(self.post("/api/service/start", {"Origin": origin})[0], 403, origin)
            run.assert_not_called()
            run.return_value = subprocess.CompletedProcess([], 0, "", "")
            self.assertEqual(self.post("/api/service/start", {"Origin": f"http://localhost:{self.port}"})[0], 200)

    # issue-16
    def test_service_action_argv_is_fixed(self) -> None:
        with mock.patch.object(dashboard.subprocess, "run",
                               return_value=subprocess.CompletedProcess([], 0, "", "")) as run:
            for verb in ("start", "stop", "restart"):
                status, data = self.post(f"/api/service/{verb}")
                self.assertEqual((status, data["ok"]), (200, True))
                self.assertEqual(run.call_args.args[0], ["sudo", "-n", "systemctl", verb, "wdi-issue-loop"])
            self.assertEqual(run.call_count, 3)
            self.assertEqual(self.post("/api/service/enable")[0], 404)
            self.assertEqual(self.post("/api/service/start;reboot")[0], 404)
            self.assertEqual(run.call_count, 3)
            run.return_value = subprocess.CompletedProcess([], 1, "", "sudo: a password is required\n")
            status, data = self.post("/api/service/stop")
            self.assertFalse(data["ok"])
            self.assertIn("sudoers", data["output"])

    # issue-16
    def test_poll_now_signals_only_a_watch_poller_that_catches_usr1(self) -> None:
        catcher = ("import signal, sys, time\n"
                   "signal.signal(signal.SIGUSR1, lambda *a: (print('woke', flush=True), sys.exit(7)))\n"
                   "time.sleep(30)")
        bare = spawn("import time; time.sleep(30)", "issue_loop.py", "watch")
        self.addCleanup(reap, bare)
        state = {"ActiveState": "active", "MainPID": bare.pid}
        with mock.patch.object(dashboard, "service_state", return_value=state):
            time.sleep(0.3)
            status, data = self.post("/api/poller/poll-now")
            self.assertEqual(status, 409)  # no SIGUSR1 handler: signalling would kill it
            self.assertIn("predates", data["error"])
            self.assertIsNone(bare.poll())
            good = spawn(catcher, "/x/issue_loop.py", "watch")
            self.addCleanup(reap, good)
            other = spawn(catcher, "/x/issue_loop.py", "once")
            self.addCleanup(reap, other)
            time.sleep(0.5)
            state["MainPID"] = other.pid
            self.assertEqual(self.post("/api/poller/poll-now")[0], 409)
            state["MainPID"] = good.pid
            status, data = self.post("/api/poller/poll-now")
            self.assertEqual((status, data["pid"]), (200, good.pid))
            self.assertEqual(good.wait(timeout=5), 7)
            state["ActiveState"] = "inactive"
            self.assertEqual(self.post("/api/poller/poll-now")[0], 409)

    # issue-16
    def test_stop_run_refuses_pid_mismatch(self) -> None:
        self.assertEqual(self.post("/api/poller/stop-run")[0], 409)  # no status.json
        log = self.state / "logs" / "20261111-100000-issue9-resume.jsonl"
        other = self.state / "logs" / "20261111-090000-issue9-plan.jsonl"
        fake_claude = self.state / "claude"
        fake_claude.symlink_to(sys.executable)
        with log.open("w") as fh, other.open("w") as fh2:
            run = subprocess.Popen([str(fake_claude), "-c", "import time; time.sleep(60)", "-p", "x"], stdout=fh)
            wrong = subprocess.Popen([str(fake_claude), "-c", "import time; time.sleep(60)", "-p", "x"], stdout=fh2)
            notp = subprocess.Popen([str(fake_claude), "-c", "import time; time.sleep(60)"], stdout=fh)
        for p in (run, wrong, notp):
            self.addCleanup(reap, p)

        def status(pid: int) -> None:
            (self.state / "status.json").write_text(json.dumps(
                {"run": {"claude_pid": pid, "log": str(log), "issue": 9}}))

        with mock.patch.dict(os.environ, {"WDI_CLAUDE": str(fake_claude)}):
            for pid in (wrong.pid, notp.pid, 999999999):
                status(pid)
                self.assertEqual(self.post("/api/poller/stop-run")[0], 409, pid)
            self.assertIsNone(wrong.poll())
            self.assertIsNone(notp.poll())
            status(run.pid)
            code, data = self.post("/api/poller/stop-run")
            self.assertEqual((code, data["pid"]), (200, run.pid))
            self.assertEqual(run.wait(timeout=15), -signal.SIGTERM)
            self.assertIsNone(wrong.poll())


    # Quartermaster's lanes: a planning run goes alongside the coding run.
    def test_two_lanes_both_live_and_stop_needs_a_lane(self) -> None:
        code = self.state / "logs" / "20261114-100000-issue9-resume.jsonl"
        plan = self.state / "logs" / "20261114-100500-issue12-plan.jsonl"
        self.log(code.name, say_line("coding"))
        self.log(plan.name, say_line("planning"))
        self.log("20261114-090000-issue9-resume.jsonl", say_line("x") + result_line())
        (self.state / "status.json").write_text(json.dumps({"runs": {
            "code": {"issue": 9, "lane": "code", "claude_pid": 999999998, "log": str(code)},
            "plan": {"issue": 12, "lane": "plan", "claude_pid": 999999999, "log": str(plan)}}}))
        runs = {r["name"]: r["live"] for r in json.loads(self.get("/api/runs")[2])["runs"]}
        self.assertEqual(runs, {code.name: True, plan.name: True, "20261114-090000-issue9-resume.jsonl": False})
        code_, data = self.post("/api/poller/stop-run")
        self.assertEqual(code_, 409)
        self.assertIn("name one", data["error"])
        self.assertEqual(self.post("/api/poller/stop-run", body=b'{"lane": "other"}')[0], 400)
        code_, data = self.post("/api/poller/stop-run", body=b'{"lane": "plan"}')
        self.assertEqual(code_, 409)  # that pid is not a live claude run
        self.assertIn("999999999", data["error"])

    def test_an_older_pollers_single_run_counts_as_the_code_lane(self) -> None:
        self.assertEqual(dashboard.active_runs({"run": {"issue": 3, "log": "/x/a.jsonl"}}),
                         {"code": {"issue": 3, "log": "/x/a.jsonl"}})
        self.assertEqual(dashboard.live_logs({"run": None, "runs": {}}), set())


class WebManagerTest(Env):
    CMD = [sys.executable, "-c",
           "import time; print('http://127.0.0.1:0/', flush=True); time.sleep(60)"]

    def manager(self) -> dashboard.WebManager:
        # adopt=False: never find the owner's real `just web`; port 9 is never served.
        return dashboard.WebManager(state_dir=self.state, repo=self.state, cmd=self.CMD, port=9, adopt=False)

    # issue-16
    def test_web_manager_start_stop(self) -> None:
        web = self.manager()
        self.assertEqual(web.state()["state"], "stopped")
        with mock.patch.object(issue_loop, "free_gb", return_value=1000):
            started = web.start()
            with self.assertRaises(dashboard.ActionError):
                web.start()  # already running
        pid = started["pid"]
        st = web.state()
        self.assertIn(st["state"], ("building", "serving"))
        self.assertEqual(st["pid"], pid)
        self.assertEqual(os.getpgid(pid), pid)  # its own session: outlives the dashboard
        # A second manager (a restarted dashboard) finds it through web.pid.
        self.assertIn(self.manager().state()["state"], ("building", "serving"))
        deadline = time.monotonic() + 5
        while "http://127.0.0.1" not in Path(started["log"]).read_text() and time.monotonic() < deadline:
            time.sleep(0.1)
        self.assertEqual(web.stop()["pid"], pid)
        self.assertEqual(web.state()["state"], "stopped")
        self.assertFalse(Path(f"/proc/{pid}").exists())
        self.assertFalse((self.state / "web" / "web.pid").exists())
        with self.assertRaises(dashboard.ActionError):
            web.stop()

    # issue-16
    def test_web_failed_when_build_dies(self) -> None:
        web = dashboard.WebManager(state_dir=self.state, repo=self.state, port=9, adopt=False,
                                   cmd=[sys.executable, "-c", "print('error: could not compile')"])
        with mock.patch.object(issue_loop, "free_gb", return_value=1000):
            web.start()
        assert web.proc is not None
        web.proc.wait(timeout=10)
        self.assertEqual(web.state()["state"], "failed")

    # issue-16
    def test_web_start_refused_on_low_disk(self) -> None:
        web = self.manager()
        with mock.patch.object(issue_loop, "free_gb", return_value=10), \
                mock.patch.dict(os.environ, {"WDI_MIN_FREE_GB": "150"}):
            with self.assertRaises(dashboard.ActionError) as e:
                web.start()
        self.assertEqual(e.exception.code, 409)
        self.assertIn("150", str(e.exception))
        self.assertIsNone(web.proc)
        self.assertEqual(web.state()["state"], "stopped")


class PlanTest(Env):
    # issue-16
    def test_parse_plan_tasks_and_rounds(self) -> None:
        data = dashboard.parse_plan(PLAN)
        self.assertEqual((data["status"], data["revision"], data["branch"], data["type"], data["size"]),
                         ("in-progress 2026-11-11", "2", "fix/thing", "bug", None))
        self.assertEqual(data["tasks"], [
            {"id": "I9.1", "title": "First task", "done": True, "round": None},
            {"id": "I9.2", "title": "Second task", "done": False, "round": None},
            {"id": "I9.3", "title": "Round two task", "done": False, "round": "2"},
        ])

    # issue-16
    def test_issues_include_closed_plans_and_survive_gh_errors(self) -> None:
        (self.plans / "issue-9.md").write_text(PLAN)
        (self.plans / "completed" / "issue-3.md").write_text(PLAN.replace("I9.", "I3."))
        issue = {"number": 9, "title": "Something", "html_url": "u", "user": {"login": "o"},
                 "created_at": "t", "labels": [{"name": "claude:in-progress"}, {"name": "bug"}]}
        with mock.patch.object(issue_loop, "open_issues", return_value=[issue]):
            data = dashboard.issues_payload(refresh=True)
        self.assertIsNone(data["github_error"])
        by_n = {i["number"]: i for i in data["issues"]}
        self.assertEqual(by_n[9]["labels"], ["claude:in-progress"])
        self.assertEqual(len(by_n[9]["plan"]["tasks"]), 3)
        self.assertFalse(by_n[3]["open"])
        self.assertTrue(by_n[3]["plan"]["completed"])
        with mock.patch.object(issue_loop, "open_issues", side_effect=issue_loop.GhError("offline")):
            data = dashboard.issues_payload(refresh=True)
        self.assertEqual(data["github_error"], "offline")
        self.assertEqual(sorted(i["number"] for i in data["issues"]), [3, 9])


class SessionsTest(unittest.TestCase):
    # issue-16
    def test_classify_claude_argv(self) -> None:
        cases = {
            ("claude", "rc"): "interactive",
            ("claude", "--dangerously-skip-permissions"): "interactive",
            ("/home/u/.local/bin/claude", "daemon", "run", "--origin", "transient"): "daemon",
            ("claude", "bg-spare", "--x"): "background",
            ("claude", "bg-pty-host"): "background",
            ("claude", "-p", "/continue-dev issue 16", "--output-format", "stream-json"): "headless",
            ("/home/u/.local/bin/claude", "--output-format", "stream-json", "--model=haiku",
             "--no-session-persistence"): "helper",
            ("/home/u/.local/bin/claude", "--output-format", "stream-json", "--input-format", "stream-json",
             "--model=haiku"): "helper",
        }
        for argv, want in cases.items():
            self.assertEqual(dashboard.classify_argv(list(argv)), want, argv)

    # issue-16
    def test_clip_argv_drops_system_prompt(self) -> None:
        argv = ["claude", "-p", "x", "--append-system-prompt", "long secret-ish text", "--verbose"]
        self.assertEqual(dashboard.clip_argv(argv), ["claude", "-p", "x", "--append-system-prompt", "…", "--verbose"])

    # issue-16
    def test_journal_argv_is_fixed_and_capped(self) -> None:
        self.assertEqual(dashboard.journal_argv(5000),
                         ["journalctl", "-u", "wdi-issue-loop", "-n", "2000", "--no-pager", "-o", "short-iso"])
        self.assertEqual(dashboard.journal_argv(0, follow=True)[-1], "-f")


PAGE_FILES = {"index.html": "text/html", "app.css": "text/css", "app.js": "text/javascript"}


class PageTest(HttpEnv):
    # issue-16
    def test_index_and_assets_served(self) -> None:
        status, headers, body = self.get("/")
        self.assertEqual(status, 200)
        self.assertTrue(headers["Content-Type"].startswith("text/html"))
        self.assertEqual(body.count(b'src="app.js"'), 1)
        for name, ctype in PAGE_FILES.items():
            status, headers, body = self.get(f"/{name}")
            self.assertEqual(status, 200, name)
            self.assertTrue(headers["Content-Type"].startswith(ctype), (name, headers["Content-Type"]))
            self.assertEqual(headers["X-Content-Type-Options"], "nosniff")
            self.assertGreater(len(body), 500, name)

    # issue-16
    def test_page_has_no_external_urls(self) -> None:
        # No CDN, font or script from elsewhere: the only absolute URLs the page shows are
        # built at runtime from API data (GitHub issue links, the 127.0.0.1 `just web` URL).
        allowed = re.compile(r"https?://(127\.0\.0\.1|github\.com)\b")
        for name in PAGE_FILES:
            text = (dashboard.STATIC_DIR / name).read_text()
            for m in re.finditer(r"https?://[^\s\"'`)]*", text):
                self.assertRegex(m.group(0), allowed, f"{name}: {m.group(0)}")
            self.assertNotIn("@import", text, name)
        html = (dashboard.STATIC_DIR / "index.html").read_text()
        self.assertIn("Content-Security-Policy", html)
        self.assertIn("default-src 'self'", html)

    # issue-16
    def test_page_posts_send_header(self) -> None:
        js = (dashboard.STATIC_DIR / "app.js").read_text()
        # One POST helper, and it sends the guard header and a JSON body type.
        self.assertEqual(js.count('method: "POST"'), 1)
        helper = js[js.index("async function post("):]
        helper = helper[:helper.index("\n}\n")]
        self.assertIn('"X-WDI-Dashboard": "1"', helper)
        self.assertIn('"Content-Type": "application/json"', helper)
        # Untrusted text never goes in as HTML.
        self.assertNotIn("innerHTML", js)
        self.assertNotIn("insertAdjacentHTML", js)
        self.assertNotIn("document.write", js)

    # issue-16 (rev 2): the Overview re-inserts the current-run log on every refresh,
    # which resets its scrollTop; the pane must re-pin itself afterwards.
    def test_overview_run_log_repins_after_render(self) -> None:
        js = (dashboard.STATIC_DIR / "app.js").read_text()
        pane = js[js.index("class LogPane {"):]
        pane = pane[:pane.index("\n}\n")]
        self.assertIn("pin() {", pane)
        self.assertIn("this.stick = true", pane)
        self.assertIn("if (this.stick)", pane)
        self.assertNotIn("const stick = this.atBottom()", pane)
        render = js[js.index("  render(ov) {"):]
        render = render[:render.index("\n  },\n")]
        reinsert = render.index("this.cards.run.replaceChildren(...rows)")
        self.assertGreater(render.find(".pane.pin();", reinsert), reinsert)

    # Two lanes can run at once: each lane's run gets its own log pane and stream in the
    # Current runs card, so the code run's output never lands under the plan run.
    def test_overview_keeps_one_log_per_lane(self) -> None:
        js = (dashboard.STATIC_DIR / "app.js").read_text()
        render = js[js.index("  render(ov) {"):]
        render = render[:render.index("\n  },\n")]
        self.assertIn("this.followRun(lane, name)", render)
        self.assertIn("log.pane.node", render)
        self.assertNotIn("this.runLog", js)
        self.assertNotIn("followLane", js)
        follow = js[js.index("  async followRun(lane, name) {"):]
        follow = follow[:follow.index("\n  },\n")]
        self.assertIn("const log = this.laneLog(lane);", follow)
        self.assertIn("log.pane.add(lines)", follow)


if __name__ == "__main__":
    unittest.main()
