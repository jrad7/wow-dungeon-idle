"""Tests for issue_loop.py's status file, wake signal and log reader (issue #16).

Run with `just tools-test`. Importing issue_loop runs `git` against this checkout to find
the main repo and the GitHub slug; nothing here calls `gh`.
"""

from __future__ import annotations

import json
import sys
import tempfile
import threading
import time
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
import issue_loop  # noqa: E402


class WriteStatusTest(unittest.TestCase):
    # issue-16
    def test_write_status_merges_and_is_atomic(self) -> None:
        with tempfile.TemporaryDirectory() as d, mock.patch.object(issue_loop, "STATE_DIR", Path(d)):
            issue_loop.write_status(pid=42, phase="starting", interval=120)
            issue_loop.write_status(phase="running", run={"issue": 16, "claude_pid": 7})
            status = json.loads((Path(d) / "status.json").read_text())
            self.assertEqual(status["pid"], 42)  # kept from the first write
            self.assertEqual(status["interval"], 120)
            self.assertEqual(status["phase"], "running")
            self.assertEqual(status["run"], {"issue": 16, "claude_pid": 7})
            self.assertRegex(status["updated"], r"^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ$")
            issue_loop.write_status(run=None)
            self.assertIsNone(json.loads((Path(d) / "status.json").read_text())["run"])
            # Written through a temp file and a rename: no temp file is left behind.
            self.assertEqual(sorted(p.name for p in Path(d).iterdir()), ["status.json"])

    # issue-16
    def test_write_status_survives_a_corrupt_file(self) -> None:
        with tempfile.TemporaryDirectory() as d, mock.patch.object(issue_loop, "STATE_DIR", Path(d)):
            (Path(d) / "status.json").write_text("{not json")
            issue_loop.write_status(phase="polling")
            self.assertEqual(json.loads((Path(d) / "status.json").read_text())["phase"], "polling")


class WakeTest(unittest.TestCase):
    def setUp(self) -> None:
        issue_loop.WAKE.clear()

    # issue-16
    def test_sleep_ends_early_on_wake(self) -> None:
        timer = threading.Timer(0.3, issue_loop.WAKE.set)
        timer.start()
        t0 = time.monotonic()
        woke = issue_loop.sleep_or_wake(30, step=0.1)
        self.assertTrue(woke)
        self.assertLess(time.monotonic() - t0, 2)
        self.assertFalse(issue_loop.WAKE.is_set())  # cleared, so the next sleep is a full one
        timer.join()

    # issue-16
    def test_wake_during_a_run_ends_the_next_sleep_at_once(self) -> None:
        issue_loop.WAKE.set()  # arrived while a tick was running
        t0 = time.monotonic()
        self.assertTrue(issue_loop.sleep_or_wake(30))
        self.assertLess(time.monotonic() - t0, 0.5)

    # issue-16
    def test_sleep_runs_its_full_length_without_wake(self) -> None:
        t0 = time.monotonic()
        self.assertFalse(issue_loop.sleep_or_wake(0.3, step=0.1))
        self.assertGreaterEqual(time.monotonic() - t0, 0.3)


class DescribeEventTest(unittest.TestCase):
    # issue-16
    def test_describe_event_result_line(self) -> None:
        line = json.dumps({"type": "result", "subtype": "success", "num_turns": 12,
                           "total_cost_usd": 1.234, "result": "done"})
        self.assertEqual(issue_loop.describe_event(line),
                         ["end     success after 12 turns, $1.23", "result  done"])


class RunLogTest(unittest.TestCase):
    def _append(self, log: Path, *events: dict) -> None:
        with log.open("a") as fh:
            for ev in events:
                fh.write(json.dumps(ev) + "\n")

    # issue-31: the I31.4 run was killed mid-`just check` after it resumed from a gate wait
    def test_a_resumed_session_drops_its_old_result(self) -> None:
        with tempfile.TemporaryDirectory() as d:
            log = Path(d) / "run.jsonl"
            log.touch()
            run = issue_loop._RunLog(log)
            self._append(log, {"type": "system", "subtype": "background_tasks_changed", "tasks": [{"id": "b1"}]},
                         {"type": "result", "subtype": "success", "result": "Waiting for the notice."})
            self.assertTrue(run.scan())
            self.assertIsNotNone(run.result)
            self.assertEqual(run.pending, 1)
            # The task reports and the session starts a new turn.
            self._append(log, {"type": "system", "subtype": "background_tasks_changed", "tasks": []},
                         {"type": "system", "subtype": "init"},
                         {"type": "assistant", "message": {"content": []}})
            self.assertTrue(run.scan())
            self.assertIsNone(run.result)  # not finished: no grace clock runs
            self.assertEqual(run.pending, 0)
            # A long foreground tool adds only progress lines: still not finished.
            self._append(log, {"type": "tool_progress", "heartbeat": True})
            self.assertFalse(run.scan())
            self.assertIsNone(run.result)
            self._append(log, {"type": "result", "subtype": "success", "result": "done"})
            self.assertTrue(run.scan())
            self.assertEqual(run.result["result"], "done")

    # issue-31
    def test_tool_output_quoting_an_assistant_event_is_not_a_resume(self) -> None:
        with tempfile.TemporaryDirectory() as d:
            log = Path(d) / "run.jsonl"
            self._append(log, {"type": "result", "subtype": "success", "result": "x"},
                         {"type": "user", "message": {"content": '{"type":"assistant"}'}})
            run = issue_loop._RunLog(log)
            run.scan()
            self.assertIsNotNone(run.result)


def _comment(cid: int, n: int, body: str, who: str | None = None) -> dict:
    return {"id": cid, "issue_url": f"https://api.github.com/repos/x/y/issues/{n}",
            "user": {"login": who or issue_loop.OWNER}, "body": body,
            "created_at": f"2026-11-14T10:00:{cid:02d}Z"}


def _issue(n: int, *labels: str) -> dict:
    return {"number": n, "labels": [{"name": x} for x in labels], "user": {"login": issue_loop.OWNER}}


class ChooseActionsTest(unittest.TestCase):
    """Quartermaster's two lanes: planning runs go alongside the one coding run."""

    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        plans = Path(self.tmp.name)
        for n in (4, 6, 7, 8):  # these issues have plans; others are open to auto-planning
            (plans / f"issue-{n}.md").write_text("**Revision:** 1\n")
        for patch in (mock.patch.object(issue_loop, "PLAN_DIR", plans),
                      mock.patch.dict(issue_loop.os.environ, {"WDI_AUTO_PLAN": "0", "WDI_PARALLEL": "1"})):
            patch.start()
            self.addCleanup(patch.stop)

    def choose(self, busy: dict, comments: list[dict], issues: list[dict], state: dict | None = None):
        state = state if state is not None else {"initialized": "x", "seen": []}
        actions = issue_loop.choose_actions(state, busy, comments, {i["number"]: i for i in issues})
        return [(kind, n) for kind, n, _, _ in actions], state

    def test_a_plan_command_runs_while_the_code_lane_is_busy(self) -> None:
        got, state = self.choose({"code": 4}, [_comment(1, 5, "/plan"), _comment(2, 6, "/approve")],
                                 [_issue(4, "claude:in-progress"), _issue(5), _issue(6, "claude:awaiting-approval")])
        self.assertEqual(got, [("plan", 5)])
        self.assertEqual(state["seen"], [1])  # the /approve waits, unseen, for the code lane

    def test_both_lanes_start_when_both_are_free(self) -> None:
        got, _ = self.choose({}, [_comment(1, 6, "/approve"), _comment(2, 5, "/plan"), _comment(3, 7, "/revise x")],
                             [_issue(5), _issue(6), _issue(7)])
        self.assertEqual(got, [("approve", 6), ("plan", 5)])  # /revise #7 waits for the plan lane

    def test_an_issues_commands_keep_their_order(self) -> None:
        # /revise then /approve on #7: the approval must not start coding the old revision first.
        got, state = self.choose({"plan": 5}, [_comment(1, 7, "/revise more"), _comment(2, 7, "/approve")],
                                 [_issue(5), _issue(7, "claude:awaiting-approval")])
        self.assertEqual(got, [])
        self.assertEqual(state["seen"], [])

    def test_an_issue_never_has_two_runs(self) -> None:
        got, _ = self.choose({"code": 7}, [_comment(1, 7, "/revise more")], [_issue(7, "claude:in-progress")])
        self.assertEqual(got, [])
        got, _ = self.choose({"plan": 7}, [], [_issue(7, "claude:approved")])
        self.assertEqual(got, [])  # no resume of an issue being planned

    def test_resume_goes_in_the_code_lane_beside_a_planning_run(self) -> None:
        got, _ = self.choose({"plan": 5}, [], [_issue(5, "claude:planning"), _issue(8, "claude:in-progress")])
        self.assertEqual(got, [("resume", 8)])

    def test_a_plan_being_worked_finishes_before_another_approve(self) -> None:
        # #8 is mid-plan and the code lane just freed up: resume #8, hold #6's /approve.
        issues = [_issue(6, "claude:awaiting-approval"), _issue(8, "claude:in-progress")]
        got, state = self.choose({}, [_comment(1, 6, "/approve")], issues)
        self.assertEqual((got, state["seen"]), ([("resume", 8)], []))
        got, state = self.choose({}, [_comment(1, 6, "/continue")], issues)
        self.assertEqual((got, state["seen"]), ([("resume", 8)], []))
        # #8 done: the held /approve starts.
        got, state = self.choose({}, [_comment(1, 6, "/approve")],
                                 [_issue(6, "claude:awaiting-approval"), _issue(8)])
        self.assertEqual((got, state["seen"]), ([("approve", 6)], [1]))

    def test_resume_prefers_the_in_progress_plan_then_the_oldest(self) -> None:
        got, _ = self.choose({}, [], [_issue(9, "claude:approved"), _issue(8, "claude:in-progress")])
        self.assertEqual(got, [("resume", 8)])
        got, _ = self.choose({}, [], [_issue(9, "claude:approved"), _issue(7, "claude:approved")])
        self.assertEqual(got, [("resume", 7)])

    def test_a_stuck_plan_stops_holding_the_code_lane(self) -> None:
        state = {"initialized": "x", "seen": [], "resumes": {"8": 3}}
        got, _ = self.choose({}, [_comment(1, 6, "/approve")],
                             [_issue(6, "claude:awaiting-approval"), _issue(8, "claude:in-progress")], state)
        self.assertEqual(got, [("approve", 6)])

    def test_continue_on_a_stuck_plan_beats_a_queued_one(self) -> None:
        state = {"initialized": "x", "seen": [], "resumes": {"8": 3}}
        got, _ = self.choose({}, [_comment(1, 8, "/continue")],
                             [_issue(7, "claude:approved"), _issue(8, "claude:in-progress")], state)
        self.assertEqual(got, [("continue", 8)])

    def test_a_fix_plans_in_the_plan_lane(self) -> None:
        got, _ = self.choose({"code": 4}, [_comment(1, 7, "/fix the colour")], [_issue(4), _issue(7)])
        self.assertEqual(got, [("fix", 7)])

    def test_owner_answer_to_needs_info_waits_for_the_plan_lane(self) -> None:
        issues = [_issue(5, "claude:needs-info"), _issue(9)]
        got, state = self.choose({"plan": 9}, [_comment(1, 5, "Blue, please.")], issues)
        self.assertEqual((got, state["seen"]), ([], []))
        got, state = self.choose({"code": 9}, [_comment(1, 5, "Blue, please.")], issues)
        self.assertEqual((got, state["seen"]), ([("plan", 5)], [1]))

    def test_status_is_answered_even_during_that_issues_run(self) -> None:
        got, _ = self.choose({"code": 4, "plan": 5}, [_comment(1, 4, "/status")], [_issue(4), _issue(5)])
        self.assertEqual(got, [("status", 4)])

    def test_push_waits_only_for_the_code_lane(self) -> None:
        got, _ = self.choose({"code": 4}, [_comment(1, 6, "/push")], [_issue(4), _issue(6)])
        self.assertEqual(got, [])
        got, _ = self.choose({"plan": 4}, [_comment(1, 6, "/push")], [_issue(4), _issue(6)])
        self.assertEqual(got, [("push", 6)])

    def test_auto_plan_uses_the_free_plan_lane(self) -> None:
        with mock.patch.dict(issue_loop.os.environ, {"WDI_AUTO_PLAN": "1"}):
            got, _ = self.choose({"code": 4}, [], [_issue(4, "claude:in-progress"), _issue(11)])
        self.assertEqual(got, [("auto-plan", 11)])

    def test_parallel_off_runs_one_session_at_a_time(self) -> None:
        with mock.patch.dict(issue_loop.os.environ, {"WDI_PARALLEL": "0"}):
            got, _ = self.choose({"code": 4}, [_comment(1, 5, "/plan")], [_issue(4), _issue(5)])
            self.assertEqual(got, [])
            got, _ = self.choose({}, [_comment(1, 6, "/approve"), _comment(2, 5, "/plan")], [_issue(5), _issue(6)])
            self.assertEqual(got, [("approve", 6)])

    def test_the_first_poll_only_marks_comments_seen(self) -> None:
        got, state = self.choose({}, [_comment(1, 5, "/plan")], [_issue(5)], state={})
        self.assertEqual((got, state["seen"]), ([], [1]))


class LanesTest(unittest.TestCase):
    def test_lanes_run_side_by_side_and_wake_the_poll_loop_when_done(self) -> None:
        issue_loop.WAKE.clear()
        lanes = issue_loop.Lanes()
        go = threading.Event()
        lanes.start("code", 4, go.wait)
        lanes.start("plan", 5, go.wait)
        self.assertEqual(lanes.busy(), {"code": 4, "plan": 5})
        self.assertFalse(issue_loop.WAKE.is_set())
        go.set()
        lanes.join()
        self.assertEqual(lanes.busy(), {})
        self.assertTrue(issue_loop.WAKE.is_set())
        issue_loop.WAKE.clear()

    def test_a_failing_run_frees_its_lane(self) -> None:
        with tempfile.TemporaryDirectory() as d, mock.patch.object(issue_loop, "STATE_DIR", Path(d)):
            lanes = issue_loop.Lanes()
            with mock.patch("sys.stderr"):
                lanes.start("plan", 5, lambda: 1 / 0)
                lanes.join()
            self.assertEqual(lanes.busy(), {})
            self.assertIn("plan lane, #5", json.loads((Path(d) / "status.json").read_text())["last_error"])
        issue_loop.WAKE.clear()


class LaneStatusTest(unittest.TestCase):
    def test_runs_per_lane_and_run_for_older_readers(self) -> None:
        with tempfile.TemporaryDirectory() as d, mock.patch.object(issue_loop, "STATE_DIR", Path(d)):
            read = lambda: json.loads((Path(d) / "status.json").read_text())  # noqa: E731
            issue_loop.set_lane_run("plan", {"issue": 5})
            self.assertEqual((read()["runs"], read()["run"]), ({"plan": {"issue": 5}}, {"issue": 5}))
            issue_loop.set_lane_run("code", {"issue": 4})
            self.assertEqual(read()["run"], {"issue": 4})  # the code lane's run comes first
            issue_loop.set_lane_run("code", None, last_run={"issue": 4, "rc": 0})
            self.assertEqual((read()["runs"], read()["run"], read()["last_run"]["issue"]),
                             ({"plan": {"issue": 5}}, {"issue": 5}, 4))
            issue_loop.set_lane_run("plan", None)
            self.assertEqual((read()["runs"], read()["run"]), ({}, None))


class PickLogTest(unittest.TestCase):
    """`tail` reads one lane's run, never whichever log wrote last while both lanes run."""

    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.state = Path(self.tmp.name)
        patch = mock.patch.object(issue_loop, "STATE_DIR", self.state)
        patch.start()
        self.addCleanup(patch.stop)
        self.logs = self.state / "logs"
        self.logs.mkdir()
        self.code = self.logs / "20261114-105926-issue32-resume.jsonl"
        self.plan = self.logs / "20261114-105926-issue33-auto-plan.jsonl"
        self.plan.write_text("")
        self.code.write_text("")  # the code log wrote last, as it does mid-`just check`

    def runs(self, **runs: Path) -> None:
        (self.state / "status.json").write_text(json.dumps(
            {"runs": {lane: {"issue": 1, "log": str(p)} for lane, p in runs.items()}}))

    def test_lane_of_log_reads_the_kind(self) -> None:
        self.assertEqual(issue_loop.lane_of_log(self.code), "code")
        self.assertEqual(issue_loop.lane_of_log(self.plan), "plan")
        self.assertEqual(issue_loop.lane_of_log(Path("x-issue4-fix.jsonl")), "plan")

    def test_both_lanes_going_needs_a_lane(self) -> None:
        self.runs(code=self.code, plan=self.plan)
        with self.assertRaises(SystemExit) as cm:
            issue_loop.pick_log(None)
        self.assertIn("--lane", str(cm.exception.code))
        self.assertEqual(issue_loop.pick_log("plan"), self.plan)
        self.assertEqual(issue_loop.pick_log("code"), self.code)

    def test_one_run_going_is_the_default(self) -> None:
        self.runs(plan=self.plan)
        self.assertEqual(issue_loop.pick_log(None), self.plan)

    def test_idle_lane_reads_its_own_newest_log(self) -> None:
        self.runs()
        self.assertEqual(issue_loop.pick_log("plan"), self.plan)
        self.assertEqual(issue_loop.pick_log(None), self.code)


if __name__ == "__main__":
    unittest.main()
