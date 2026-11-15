# Issue workflow

Work after v1 arrives as GitHub issues on `jrad7/wow-dungeon-idle`. Claude
triages each issue into a tasked plan, posts the plan's overview to the issue,
and waits. Only a plan the owner has approved is worked on. The owner can drive
all of it from GitHub, with comment commands that Quartermaster, the poller on
the dev machine, picks up (§6), or from a Claude Code session with the two skills.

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
| `/fix <correction>` | A small correction while you test (§2.1): planned as a round and worked as soon as the code lane is free; the `/fix` is its approval. |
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

## 6. Running it from GitHub: Quartermaster

Quartermaster is the poller: `just issues watch` polls the repo every two minutes
from this machine and hands each owner command to headless Claude Code
(`claude -p`), in one of two lanes (§6.0).
GitHub-hosted runners cannot do this job: `../planning/` is not in git, and
builds need this machine's toolchain, client data and GPU route.

It runs as the systemd service `wdi-issue-loop`, enabled at boot, from
`tools/issue-loop/wdi-issue-loop.service` (linked from the main checkout, so it
runs `main`'s copy; a merge that changes `issue_loop.py` is picked up between runs,
so a restart is needed only for the unit or the env file):

```bash
sudo systemctl enable --now ~/wow-dungeon-idle/repo/tools/issue-loop/wdi-issue-loop.service
journalctl -u wdi-issue-loop -f        # follow it
just issues tail -f [--lane plan]      # follow the current Claude run (name the lane when both run)
sudo systemctl restart wdi-issue-loop  # after editing ~/.config/wdi-issue-loop.env (kills a run)
sudo systemctl disable --now wdi-issue-loop
just issues once                       # one poll by hand, then exit
just issues status                     # what it would do next, without doing it
```

"Boot" is the WSL distro starting: WSL does not start with Windows on its own,
so to have the poller run after a reboot without opening a terminal, add a Windows
Task Scheduler task at logon that runs `wsl.exe --exec /bin/true`.

### 6.0 Lanes

Quartermaster runs up to two Claude sessions at once, one per lane:

- **code lane:** `/approve`, `/continue`, the work after a `/fix`, and resumes. One
  run, so one task, in progress at a time, as before.
- **plan lane:** `/plan`, `/revise`, the planning half of `/fix`, a plain answer on
  a `claude:needs-info` issue, and auto-plans. Triage goes on while a task is being
  coded, so a new issue gets its plan without waiting for a long run to end.

Rules that keep the two apart:

- an issue never has two runs at once: a plan-lane command on the issue being
  coded waits for that run, and the other way round;
- an issue's commands are taken in the order you wrote them: a command that has
  to wait holds back every later comment on that issue (so `/revise` then
  `/approve` never starts coding the old revision);
- `/status` and unknown commands are answered at once, even during a run;
  `/push` waits only for the code lane (it races its merges), `/cancel` for that
  issue's run;
- a `/fix` that triage posts as a `/fix` round labels the issue `claude:approved`,
  and the code lane picks it up as a resume when it is free;
- planning runs are told another session may be coding, so they leave the
  checkouts alone and re-read `../planning/issues/README.md` before editing it, and
  their builds get `CARGO_BUILD_JOBS=2` (`WDI_PLAN_CARGO_JOBS`).

`WDI_PARALLEL=0` goes back to one session at a time across both lanes.

Each poll, for each free lane, starts at most one run, choosing in order:

1. the oldest unhandled owner command for that lane (§2);
2. code lane: resume a `claude:in-progress` (or `claude:approved`) issue for its
   next task (`/continue-dev` does one task per run, in a fresh session, to keep
   each run's context small). A run that ticks a task resets the count;
   `WDI_MAX_RESUMES` (3) runs in a row that tick nothing stop the resumes until the
   next owner command;

   The code lane finishes one issue before starting another. Its focus is the issue
   it is coding, else the `claude:in-progress` plan, else the oldest
   `claude:approved` one, as long as it has resumes left. While there is a focus,
   an `/approve` or `/continue` on any other issue waits, unseen, until the focus
   plan is done. It goes ahead early in two cases: when the focus runs out of
   resumes (stuck, so it needs the owner), and when the command is on a stuck
   `claude:in-progress` plan;
3. plan lane: auto-plan the oldest open issue opened by the owner that has no
   `claude:*` label and no plan file (off with `WDI_AUTO_PLAN=0`).

Polling goes on while runs are going, and a run that ends starts the next poll at
once.

Safety: only the owner's comments are commands; comments are marked seen in
`~/.local/state/wdi-issue-loop/state.json`, and the first run marks everything
already there as seen. The poller holds a `flock` on its state dir for its whole
life, so a second `watch` or a hand-run `once` refuses to start beside it.
Before any `/approve` or `/continue` run it checks C: has
`WDI_MIN_FREE_GB` (150) free, and replies instead of starting if not. Runs use
`--permission-mode bypassPermissions`, so the repo must stay private and the
owner list short. Logs: `~/.local/state/wdi-issue-loop/logs/`, one stream-json file
per run written as it goes (`just issues tail [-f] [--lane code|plan] [file]` prints one readably).
A run that has written a `result` event, reports no pending background task, and has
not exited after `WDI_EXIT_GRACE` seconds (120) is ended along with every process under
it. It is stuck on something it left behind, which would otherwise stall the queue. A
`result` written while background tasks are pending (the stream's
`background_tasks_changed` event) is a "waiting for the gate" turn: the session goes on
when the task reports, so the poller waits, up to `WDI_BG_MAX` seconds (5400) after that
result. Every new `result` or task change restarts the clock.

Environment (for the service, in `~/.config/wdi-issue-loop.env`): `WDI_OWNER`, `WDI_INTERVAL` (seconds, 120), `WDI_AUTO_PLAN`,
`WDI_PARALLEL` (1), `WDI_PLAN_CARGO_JOBS` (2), `WDI_MAX_RESUMES`, `WDI_MIN_FREE_GB`, `WDI_EXIT_GRACE`, `WDI_BG_MAX`, `WDI_MODEL`, `WDI_MAX_BUDGET_USD`,
`WDI_CLAUDE` (path to the `claude` binary).

**Notifications.** GitHub never notifies you about your own activity. While `gh`
is logged in as the owner, Claude's plan comments arrive silently. To get
notified, log the poller's `gh` in as a second (machine) account with write
access, by `GH_TOKEN` in its environment; owner commands still come only from
`WDI_OWNER`.

### 6.1 The dashboard

`tools/issue-loop/dashboard.py` is a local web page over Quartermaster: open
`http://127.0.0.1:8770/` (`WDI_DASH_PORT` or `just issues-ui <port>` to move it).
Stdlib Python and one plain HTML/CSS/JS page, no build step, nothing loaded from
the internet. It shows:

- **Overview:** the `wdi-issue-loop` service (state, uptime, restarts), what the
  poller is doing now (from `~/.local/state/wdi-issue-loop/status.json`, which the
  poller writes; a warning when it is stale), the Claude runs going in each lane,
  with the last lines of one live (Follow picks which), the countdown to the next poll, the last run's result (exit code,
  turns, cost), C: free space against `WDI_MIN_FREE_GB`, how far `main` is ahead of
  `origin`, and the `just web` card.
- **Issues:** open issues with their `claude:*` label and plan status, task
  progress by round, the plan's branch, its runs, and the raw plan file. Finished
  plans of closed issues can be shown too. Read-only: links open GitHub.
- **Runs:** every run log, filterable, readable or raw, followed live.
- **Sessions:** every `claude` process on the machine, grouped (the poller's run,
  headless, interactive, daemon, background, helper).
- **Service log:** the poller's journal, followed live.
- **Web build:** `just web` state and its build/serve log.

Start it by hand with `just issues-ui`, or at boot with its own unit:

```bash
sudo systemctl enable --now ~/wow-dungeon-idle/repo/tools/issue-loop/wdi-dashboard.service
journalctl -u wdi-dashboard -f   # every control action is logged here
```

Controls, each asking first when it ends something:

- **Start / Stop / Restart** the poller service (`sudo -n systemctl`, so it needs
  the NOPASSWD sudoers rule). Stop and restart also end a Claude run in progress.
- **Poll now** sends the poller `SIGUSR1`, which ends its sleep early. It refuses a
  poller too old to handle the signal (restart that one once).
- **Stop this run** (one per lane) ends that Claude run and every process under
  it. The poller sees the failed exit, posts its usual "the run exited with code N"
  comment on the issue, and moves on.
- **Start / Stop / Restart `just web`** (the browser build and its server on
  127.0.0.1:8765). It runs detached, with its pid and logs in
  `~/.local/state/wdi-issue-loop/web/`, so it outlives a dashboard restart (the
  unit uses `KillMode=process`); a `just web` started from a terminal is found and
  can be stopped too. Start refuses when C: has less than `WDI_MIN_FREE_GB` free,
  builds with `CARGO_BUILD_JOBS=4`, and the page warns when a poller run is going
  at the same time (two builds at once can exhaust memory).

Security: the poller runs Claude with `bypassPermissions`, so the dashboard is
treated as a target for any web page open in your browser. It binds 127.0.0.1
only; every request needs a `Host` of `127.0.0.1:<port>` or `localhost:<port>`
(against DNS rebinding); every POST also needs the header `X-WDI-Dashboard: 1`, a
same-host `Origin` when one is sent, and a JSON body type, which a cross-site page
cannot send without a CORS preflight that is never granted. Commands run from fixed
argument lists. It cannot post comments: an approval must stay a comment you wrote
on GitHub (§4), so `/approve`, `/push` and the rest are typed on the issue.

## 7. Running it from Claude Code

- `/triage-issue` plans the oldest eligible open issue; `/triage-issue 12` plans
  issue 12; `/triage-issue 12 revise` reworks it from the latest `/revise`.
- `/continue-dev issue 12` works approved plan 12 to the end. Plain
  `/continue-dev` takes an approved issue plan before phase backlog work.
- An approval typed in the Claude Code conversation does not count. Post
  `/approve` on the issue, so the record lives with the issue.
