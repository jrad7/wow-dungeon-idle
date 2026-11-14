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


if __name__ == "__main__":
    unittest.main()
