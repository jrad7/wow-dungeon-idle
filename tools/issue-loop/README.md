# issue-loop

The GitHub side of the issue workflow (`docs/ISSUE-WORKFLOW.md`): helper
commands that `/triage-issue` and `/continue-dev` use to read issues, set the
`claude:*` status label, post bot-marked comments and check approval, and a
poller that turns the owner's issue comments (`/plan`, `/approve`, `/push` ...)
into headless `claude -p` runs on this machine.

Python 3 standard library only; it reaches GitHub through `gh api`, so `gh` must
be logged in with write access to the repo. Run it through `just issues <cmd>`;
`just issues --help` lists the commands.

`wdi-issue-loop.service` runs `watch` at boot as a systemd system service; its
header says how to install, follow and stop it.

State and run logs live outside the repo in `~/.local/state/wdi-issue-loop/`
(`WDI_STATE_DIR` to move them). Not a crate: no Cargo.toml, not built by
`just check`.
