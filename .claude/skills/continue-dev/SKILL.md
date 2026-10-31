---
name: continue-dev
description: Resume wow-dungeon-idle development exactly where the last session stopped — find interrupted or blocked work, otherwise pick the next unchecked backlog task from ../planning/backlog/, implement it per its spec, commit with task trailers, merge to main, and tick the backlog. Use when asked to "continue", "keep building", "pick up where we left off", "next task", or /continue-dev.
argument-hint: "[task-id | N tasks | all]"
---

# Continue development

You are resuming a multi-session build of wow-dungeon-idle from its spec.
Progress lives in two places and you keep them in sync:

1. **Git history on `main`** in `~/wow-dungeon-idle/repo`: every commit
   carries task trailers (format below). This is the source of truth.
2. **The backlog** in `~/wow-dungeon-idle/planning/backlog/phase-N.md`
   (not in git): `- [x]` checkboxes with date and commit hash.

Paths: `REPO=~/wow-dungeon-idle/repo`, `PLAN=~/wow-dungeon-idle/planning`.

## Arguments

- none: complete **one** task (or finish the interrupted one), then report.
- a task id like `1.2.3`: do that task. Check its prerequisites first.
- a number `N`: complete up to N tasks in sequence.
- `all`: keep going until the phase ends, you are blocked, or the context
  gets tight. Stop between tasks, never in the middle of one.

## Commit message format (every commit, every session)

```
<area>: <imperative summary> [<task-id>]

Task <task-id> <task title> (planning/backlog/phase-N.md).

- what changed, with requirement tags [SIM-010], [COMBAT-012] ...
- goldens regenerated and why (if any)
- Next: <the concrete next step>   <- required when Task-Status is partial/blocked

Task: <task-id>
Task-Status: done | partial | blocked
Last-Completed-Task: <id of the most recent task that is fully done on main>
Co-Authored-By: <the attribution line from the system reminder>
```

- The trailers must be the **last paragraph**, contiguous, with no blank
  lines between them, or `git interpret-trailers` will not see them.
- `Last-Completed-Task` on a `done` commit is that commit's own task. On a
  `partial` or `blocked` commit it is the previous done task.
- A commit that belongs to no backlog task (tooling, docs) uses
  `Task: none` and still carries `Last-Completed-Task`.
- Area prefixes follow `docs/DEVELOPMENT.md` §7 (`sim:`, `content:`, `build:`, ...).

Read state back with:

```bash
git -C "$REPO" log main -1 --format='%(trailers:key=Last-Completed-Task,valueonly)'
git -C "$REPO" log main --format='%h %(trailers:key=Task,valueonly,separator=) %(trailers:key=Task-Status,valueonly,separator=) %s' -15
```

## Step 1: Orient (every time, do not skip)

1. Read `$REPO/CLAUDE.md`, then `$PLAN/README.md`. If `$PLAN` is missing,
   stop: `needs input: ../planning/ is missing`.
2. Read `$PLAN/backlog/README.md` and the phase files that exist.
3. Read the project memory you were given (merge-when-done,
   game-design-decisions). Those decisions are settled. Do not reopen them.

## Step 2: Find where the last session stopped

Run these and reason about them together:

```bash
git -C "$REPO" status --short                  # main checkout must be clean
git -C "$REPO" worktree list
git -C "$REPO" branch --no-merged main
git -C "$REPO" log main --format='%h %(trailers:key=Task,valueonly,separator=) %(trailers:key=Task-Status,valueonly,separator=) %s' -15
```

Commits with a `Review-Of` trailer are review fixes from
`/review-last-task`. They never mean a new task was completed.

Decide in this order. The first match wins:

1. **Unmerged task branch or leftover worktree.** A previous session died or
   stopped mid-task.
   - Look at its last commit's `Task-Status`, its `Next:` line, and
     `git -C <worktree> status` for uncommitted work. Never discard
     uncommitted work. Commit it as `partial` first if it is coherent.
   - `blocked`: find the question it raised (an ADR or question in
     `$PLAN/adr/`, or the commit body). If the owner has answered it (the
     ADR is Accepted, a spec was updated, or the answer is in the
     conversation), resume. If not, report the open question again and
     stop with `needs input:`. Do not start other work around it unless the
     owner said to.
   - `partial`: resume that branch and finish the task.
   - The work looks complete but is not merged: verify it (Step 4) and
     merge it (Step 5).
2. **Main is ahead of the backlog.** A commit on main has
   `Task-Status: done` for a task that is still `- [ ]`. Tick it now with
   the date and hash. Git wins over the backlog.
3. **Backlog is ahead of main.** A task is ticked but no commit on main
   claims it, and its "Done" check fails. Untick it, add a note, and treat
   it as the next task. (Pre-convention commits such as `eb429c4` for
   1.0.1 have no trailers. Trust the hash recorded in the backlog for those.)
4. Otherwise, pick the **next task**: the first `- [ ]` in the
   lowest-numbered phase file whose prerequisites are all ticked. Tasks are
   ordered and dependencies are explicit; respect stated prerequisites over
   file order. If an argument named a task, use it, but check its
   prerequisites first.

Say in one line what you found and what you will do, e.g. "Last completed
1.0.2 (a1b2c3d); no open branches; starting 1.1.1 Content types + ids."

### Phase boundaries

- If every task in the current phase is ticked, check that phase's **Exit
  criteria**. Unmet criteria that an agent can fix become tasks: add them
  at the end of the phase file and do them. Criteria that need the owner
  (for example "owner has played RFC…") go in the report.
- If the next phase file does not exist, draft it from
  `$PLAN/PROJECT_PLAN.md` §9 and the specs, in the same style as
  `phase-1.md`: sized tasks, owning spec + tags, a "Done:" check. Then
  stop and ask the owner to review it. Do not start implementing an
  unreviewed phase.
- `backlog/README.md` says phase 2 and 3 should be written when Phase 1 is
  about half done. If that point has passed and they are missing, say so
  in the report. It does not block you.

## Step 3: Do the task

1. **Isolate.** Branch per `docs/DEVELOPMENT.md` §7 (`feat/<area>-<short>`,
   `content/…`, `fix/…`). Create the worktree inside the repo and enter it:
   ```bash
   git -C "$REPO" worktree add .claude/worktrees/<branch-with-dashes> -b <branch> main
   ```
   then call `EnterWorktree` with that `path`. To resume an existing
   branch, enter its existing worktree, or create one without `-b`.
2. **Locate.** Read the owning spec sections named in the task, plus
   specs 01, 02, and 03 §11 (module map) if you have not read them this
   session. List the requirement tags you will satisfy before writing code.
3. **Implement** following the `CLAUDE.md` working loop and
   `docs/DEVELOPMENT.md` §3–§6 (sim purity, framework-first, tags in tests).
   When a `justfile` recipe currently calls `_pending <this task>`, replace
   its body as part of the task.
4. **Checkpoint.** For a large task, commit at each coherent point with
   `Task-Status: partial` and a precise `Next:` line, so a session that dies
   loses nothing. Each checkpoint must compile. It may skip unfinished tests.
5. **Blocked.** If the spec is silent, contradicts itself, or the task
   needs something from the "requires an ADR or the owner" list in
   `CLAUDE.md`: write the question or a proposed ADR in `$PLAN/adr/`, commit
   the work so far with `Task-Status: blocked` and the question in the body,
   leave the branch unmerged, and end with `needs input:` plus the question,
   the options, and your recommendation. Never silently diverge from a spec.
   Things only the owner can verify (real client data, a WebGPU browser,
   balance judgment) do **not** block you. Add them to the hand-off checklist
   (`DEVELOPMENT.md` §9) in the commit body and continue.

## Step 4: Verify

- `just check` must be green. For sim work also run `just sim-smoke` once
  it exists.
- Prove the task's **Done:** criterion with a test or a command whose output
  you quote in the report. A green build alone is not acceptance.
- Update the crate `README.md` if its surface changed, and the spec's change
  log if you clarified something.
- Background-job sandbox note: `just` shebang recipes fail there
  (`/run/user/1000` is not writable), so keep recipes as plain lines.

## Step 5: Finish and hand off

1. Final commit on the branch with `Task-Status: done` and
   `Last-Completed-Task: <this task>`.
2. Merge into main yourself (owner's standing instruction): fast-forward when
   possible. Never force-push or rewrite main. Re-run `just check` on main.
   There is no remote, so there is nothing to push.
3. Leave the worktree (`ExitWorktree` with `remove` if you created it this
   session; otherwise `git worktree remove` it), then delete the branch.
4. Tick the backlog item: `- [x]` plus
   `*(Done YYYY-MM-DD, merged to main, <short-hash>; <one-line note>)*`.
   Add any follow-up tasks you discovered at the end of the phase file.
5. If more tasks were requested (argument `N` or `all`), go back to Step 2.

## Report

End with:

- what was completed (task ids + titles, short hashes), and how acceptance
  was proven
- the current state: `Last-Completed-Task`, the next task in line, and any
  open branch or blocker
- owner hand-off items, if any
- then the `result:` line, e.g.
  `result: Completed task 1.1.1 Content types + ids (merged a1b2c3d); next up 1.1.2 Loader + validator.`
