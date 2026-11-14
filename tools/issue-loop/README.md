# issue-loop

The GitHub side of the issue workflow (`docs/ISSUE-WORKFLOW.md`): helper
commands that `/triage-issue` and `/continue-dev` use to read issues, set the
`claude:*` status label, post bot-marked comments and check approval, and
**Quartermaster**, the poller that turns the owner's issue comments (`/plan`,
`/approve`, `/push` ...) into headless `claude -p` runs on this machine. It runs
two lanes side by side: the code lane works approved plans one task at a time,
and the plan lane triages and plans other issues meanwhile (`docs/ISSUE-WORKFLOW.md`
§6.0; `WDI_PARALLEL=0` for one run at a time).

Python 3 standard library only; it reaches GitHub through `gh api`, so `gh` must
be logged in with write access to the repo. Run it through `just issues <cmd>`;
`just issues --help` lists the commands.

`wdi-issue-loop.service` runs `watch` at boot as a systemd system service; its
header says how to install, follow and stop it.

The poller writes what it is doing to `status.json` in its state dir
(`write_status`: phase, next poll, the run in each lane and the last run), and `kill -USR1
<its pid>` ends its sleep between polls early.

`dashboard.py` is a local web page over all of this (`docs/ISSUE-WORKFLOW.md`
§6.1): `just issues-ui [port]`, default `http://127.0.0.1:8770/`
(`WDI_DASH_PORT`). The page itself is `dashboard/` (`index.html`, `app.css`,
`app.js`, no build step). `wdi-dashboard.service` runs it at boot, like the
poller's unit.

Tests: `tests/`, run by `just tools-test` (part of `just check`).

State and run logs live outside the repo in `~/.local/state/wdi-issue-loop/`
(`WDI_STATE_DIR` to move them). Not a crate: no Cargo.toml, not built by
`just check`.
