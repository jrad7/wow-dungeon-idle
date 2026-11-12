"""Tests for dashboard.py's read-only API (issue #16).

Run with `just tools-test`. HTTP tests start the server on port 0 in a thread; systemctl,
gh and journalctl are mocked, and STATE_DIR / PLAN_DIR point at temp dirs.
"""

from __future__ import annotations

import http.client
import json
import sys
import tempfile
import threading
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


if __name__ == "__main__":
    unittest.main()
