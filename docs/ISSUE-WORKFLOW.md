# Issue workflow

Work after v1 arrives as GitHub issues on `jrad7/wow-dungeon-idle`. Claude
triages each issue into a tasked plan, posts the plan's overview to the issue,
and waits. Only a plan the owner has approved is worked on. The owner can drive
all of it from GitHub, with comment commands that a poller on the dev machine
picks up (§6), or from a Claude Code session with the two skills.

| Step | Skill | Writes |
|------|-------|--------|
| Triage and plan | `/triage-issue [N]` | `../planning/issues/issue-N.md`, plan comment, label |
| Implement an approved plan | `/continue-dev issue N` | branch, commits, merge to local `main`, progress comments |
| Push | owner only (`/push` comment, or by hand) | `origin/main`; `Closes #N` closes the issue |

Plans live in `../planning/issues/` (not in git), next to the phase backlog.
`../planning/issues/README.md` is their index.

## 1. Lifecycle

```
open issue ──/plan or auto──▶ claude:planning ──▶ claude:awaiting-approval ──/approve──▶ claude:approved
                                   │                   ▲   │                                   │
                                   ▼                   │   └──/revise <feedback>──▶ (new rev)   ▼
                            claude:needs-info ──owner reply──┘                         claude:in-progress
                                                                                       │        │
                                                              claude:blocked ◀─────────┘        ▼
                                                                  └──owner reply + /continue   claude:awaiting-push ──/push──▶ closed
                                                                                                     │
                                                       test it, then /fix (starts at once) or /revise (waits for /approve): a new round
```

- **Triage never changes code.** It reads the issue, the specs and the code,
  may run read-only commands (headless sim, existing tests), and writes only the
  plan file, a comment and a label.
- **Nothing starts on its own.** A plan is worked only after an owner `/approve`
  that is newer than the plan's latest revision (§4). Revising a plan voids
  earlier approvals.
- **Nothing is pushed by Claude.** Finished work is merged to local `main` and
  the issue waits on `claude:awaiting-push`. Each push is the owner's call.

## 2. Owner commands

Post these as an issue comment from the owner account. The command is the first
word of the comment's first line. Text after it, and later lines, are notes the
run reads.

| Command | Effect |
|---------|--------|
| `/plan` | Triage and plan this issue. Needed only for issues the poller does not auto-plan (opened by someone else, or labelled `claude:skip`). |
| `/revise <feedback>` | Rework the plan with this feedback. Posts a new revision and voids earlier approvals. On a plan with work already done, it adds a new round (§2.1) that waits for `/approve`. |
| `/fix <correction>` | A small correction while you test (§2.1): planned as a round and started straight away; the `/fix` is its approval. |
| `/approve [notes]` | Approve the latest plan revision; owner decisions go as recommended unless the notes say otherwise. Work starts. |
| `/continue [answer]` | Resume an approved plan, after answering a `claude:blocked` question or after a stop. |
| `/push` | Push local `main` to `origin` (refused if the main checkout is dirty, or `Cargo.toml` names a `file://` wenilla). A `Closes #N` commit closes the issue. |
| `/cancel` | Drop the plan: status `cancelled`, labels cleared. The issue stays open; close it yourself if you want. |
| `/status` | Reply with the plan's status, its tasks, and what `main` is ahead of `origin` by. |

A plain reply (no command) on a `claude:needs-info` issue counts as the answer
and re-runs triage. On a `claude:blocked` issue it is read by the next
`/continue`.

### 2.1 Iterating: rounds

Once a plan's work is merged (`claude:awaiting-push`), test it and comment
corrections on the same issue. Each correction becomes a **round**: new tasks
(`I2.6`, `I2.7`, ...) appended to the same plan, on a fresh branch from `main`,
merged when done, with a summary of what to test next. Earlier rounds' work stays.
Push whenever you are happy (`/push`); unpushed rounds just pile up on local `main`.

- `/fix <correction>` is the fast path: for a tweak (move the healer back a step,
  a colour, a number) the round is at most two tasks and starts at once, with no
  `/approve`. If the correction turns out bigger, or needs a decision from you, it
  is posted as an ordinary round instead and says why it waits for `/approve`.
- `/revise <feedback>` always posts the round for `/approve` first. Use it for
  changes of direction.

A `/fix` round's plan comment carries `fix=<comment id>` in its marker (§4).

## 3. Labels

Exactly one `claude:*` status label at a time, set with
`just issues label N <label>` (which creates missing labels):

| Label | Meaning |
|-------|---------|
| `claude:planning` | triage is running |
| `claude:needs-info` | triage posted questions or a recommendation to close; waiting on the owner |
| `claude:awaiting-approval` | plan posted; waiting on `/approve` or `/revise` |
| `claude:approved` | approval verified; work queued |
| `claude:in-progress` | tasks are being done, one per run; the poller starts the next run |
| `claude:blocked` | a task hit a question only the owner can answer |
| `claude:awaiting-push` | merged to local `main`; waiting on `/push` |
| `claude:cancelled` | owner cancelled the plan |
| `claude:skip` | owner-set: never auto-plan this issue |

## 4. Approval rule

Every comment Claude or the poller posts contains the marker `<!-- wdi-bot -->`
and never starts with `/`. A plan overview also carries
`<!-- wdi-plan issue=N rev=R -->`.

A plan revision R is **approved** when an issue comment exists that:

1. is by the owner (`WDI_OWNER`, default the repo owner `jrad7`),
2. does not contain `<!-- wdi-bot`,
3. has a first line starting with `/approve`, and
4. was created after the comment carrying `<!-- wdi-plan issue=N rev=R -->`
   for the plan file's current revision.

A `/fix` round is approved instead by the owner `/fix` comment that its
marker names: `<!-- wdi-plan issue=N rev=R fix=<comment id> -->` holds only if
that comment is the owner's (rules 1-2), starts with `/fix`, and is older than the
marker. Triage writes `fix=` only for a round small enough to need no decision.

`just issues approval N` checks this and exits 0 only when it holds. Both skills
and the poller use it; nothing else counts, not a label and not a plan file's
Status line on its own.

## 5. Plan files

`../planning/issues/issue-N.md`, moved to `../planning/issues/completed/` once
merged. The template is in `.claude/skills/triage-issue/SKILL.md`. Task ids are
`I<N>.<k>` (issue 12's tasks: `I12.1`, `I12.2`, ...), used in commit subjects and
in the `Task:` trailer like phase task ids (§7 of `DEVELOPMENT.md`). One branch per
plan; every task commits on it; it merges to `main` after the last task. The last
task's commit body ends its prose with `Closes #N`.

## 6. Running it from GitHub: the poller

`just issues watch` polls the repo every two minutes from this machine and runs
headless Claude Code (`claude -p`) for each owner command, one run at a time.
GitHub-hosted runners cannot do this job: `../planning/` is not in git, and
builds need this machine's toolchain, client data and GPU route.

It runs as the systemd service `wdi-issue-loop`, enabled at boot, from
`tools/issue-loop/wdi-issue-loop.service` (linked from the main checkout, so it
runs `main`'s copy; a merge that changes `issue_loop.py` is picked up between runs,
so a restart is needed only for the unit or the env file):

```bash
sudo systemctl enable --now ~/wow-dungeon-idle/repo/tools/issue-loop/wdi-issue-loop.service
journalctl -u wdi-issue-loop -f        # follow it
just issues tail -f                    # follow the current Claude run, step by step
sudo systemctl restart wdi-issue-loop  # after editing ~/.config/wdi-issue-loop.env (kills a run)
sudo systemctl disable --now wdi-issue-loop
just issues once                       # one poll by hand, then exit
just issues status                     # what it would do next, without doing it
```

"Boot" is the WSL distro starting: WSL does not start with Windows on its own,
so to have the poller run after a reboot without opening a terminal, add a Windows
Task Scheduler task at logon that runs `wsl.exe --exec /bin/true`.

Each tick, in order, does at most one Claude run:

1. the oldest unhandled owner command (§2);
2. resume a `claude:in-progress` issue for its next task (`/continue-dev` does one
   task per run, in a fresh session, to keep each run's context small). A run that
   ticks a task resets the count; `WDI_MAX_RESUMES` (3) runs in a row that tick
   nothing stop the resumes until the next owner command;
3. auto-plan the oldest open issue opened by the owner that has no `claude:*`
   label and no plan file (off with `WDI_AUTO_PLAN=0`).

Safety: only the owner's comments are commands; comments are marked seen in
`~/.local/state/wdi-issue-loop/state.json`, and the first run marks everything
already there as seen. A `flock` keeps to one run at a time across ticks.
Before any `/approve` or `/continue` run it checks C: has
`WDI_MIN_FREE_GB` (150) free, and replies instead of starting if not. Runs use
`--permission-mode bypassPermissions`, so the repo must stay private and the
owner list short. Logs: `~/.local/state/wdi-issue-loop/logs/`, one stream-json file
per run written as it goes (`just issues tail [-f] [file]` prints one readably).
A run that has written a `result` event, reports no pending background task, and has
not exited after `WDI_EXIT_GRACE` seconds (120) is ended along with every process under
it. It is stuck on something it left behind, which would otherwise stall the queue. A
`result` written while background tasks are pending (the stream's
`background_tasks_changed` event) is a "waiting for the gate" turn: the session goes on
when the task reports, so the poller waits, up to `WDI_BG_MAX` seconds (5400) after that
result. Every new `result` or task change restarts the clock.

Environment (for the service, in `~/.config/wdi-issue-loop.env`): `WDI_OWNER`, `WDI_INTERVAL` (seconds, 120), `WDI_AUTO_PLAN`,
`WDI_MAX_RESUMES`, `WDI_MIN_FREE_GB`, `WDI_EXIT_GRACE`, `WDI_BG_MAX`, `WDI_MODEL`, `WDI_MAX_BUDGET_USD`,
`WDI_CLAUDE` (path to the `claude` binary).

**Notifications.** GitHub never notifies you about your own activity. While `gh`
is logged in as the owner, Claude's plan comments arrive silently. To get
notified, log the poller's `gh` in as a second (machine) account with write
access, by `GH_TOKEN` in its environment; owner commands still come only from
`WDI_OWNER`.

## 7. Running it from Claude Code

- `/triage-issue` plans the oldest eligible open issue; `/triage-issue 12` plans
  issue 12; `/triage-issue 12 revise` reworks it from the latest `/revise`.
- `/continue-dev issue 12` works approved plan 12 to the end. Plain
  `/continue-dev` takes an approved issue plan before phase backlog work.
- An approval typed in the Claude Code conversation does not count. Post
  `/approve` on the issue, so the record lives with the issue.
