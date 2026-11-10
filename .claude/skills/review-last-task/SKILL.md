---
name: review-last-task
description: Review the most recently completed wow-dungeon-idle backlog task (found from the Task / Last-Completed-Task commit trailers on main) against its owning spec, its Done criterion, and the repo rules, then fix the confirmed issues, merge the fixes to main, and record the review. Use when asked to "review the last task", "check what the last session did", "audit and fix the last task", or /review-last-task.
argument-hint: "[task-id]"
---

# Review and fix the last completed task

`/continue-dev` builds one backlog task per session. This skill is the
second pass: it checks that the last finished task really meets its spec,
then fixes whatever does not. It is the same project and has the same rules.
Commit format, trailers, worktree flow, and merge policy are defined in
`.claude/skills/continue-dev/SKILL.md` and `docs/DEVELOPMENT.md` §7. Follow
them.

Paths: `REPO=~/wow-dungeon-idle/repo`, `PLAN=~/wow-dungeon-idle/planning`.

## Arguments

- none: review the task named by `Last-Completed-Task` on `main`.
- a task id like `1.1.2`: review that task instead.

## Step 1: Orient

Read `$REPO/CLAUDE.md`, `$PLAN/README.md`, `docs/DEVELOPMENT.md` §3–§6, and
the owner's standing notes as continue-dev Step 1 says: from their full path, since
an empty session memory does not mean there are none. That step's rules apply
here too: never push without asking, and put both of its rules and the triage rule
below in the subagent's brief. If `$PLAN` is missing, stop with `needs input:`.

## Step 2: Identify the task and its changes

```bash
T=$(git -C "$REPO" log main -1 --format='%(trailers:key=Last-Completed-Task,valueonly)')   # unless an id was given
git -C "$REPO" log main --format='%H %(trailers:key=Task,valueonly,separator=) %(trailers:key=Task-Status,valueonly,separator=) %(trailers:key=Review-Of,valueonly,separator=) %s'
```

- The task's commits are every commit on main with `Task: $T` and no
  `Review-Of` trailer. Pre-convention tasks such as 1.0.1 have no trailers:
  use the commit hash recorded on the task's backlog line.
- The review range is from the parent of the first task commit to the last
  task commit. List the files with `git diff --stat <base>..<last>` and read
  the full diff.
- **Already reviewed?** If main has a commit with `Review-Of: $T`, or the
  backlog line already says `Reviewed`, say so and ask whether to re-review.
  With no argument, stop there; do not review the same task twice.
- If main has later work from another task on top, review only this task's
  range. Make fixes on top of current main.
- If there are unmerged task branches (`git branch --no-merged main`),
  mention them in the report. Do not touch them.

## Step 3: Review

Read the task's backlog entry (title, Spec, tags, **Done:**) and the owning
spec sections in full. An issue task (`I<N>.<k>`) has its entry in
`$PLAN/issues/issue-N.md` or `$PLAN/issues/completed/issue-N.md`, where its notes
also go; the issue (`just issues issue N`) and the owner's approval notes are
part of its spec. Then check each item and write down the findings with
`file:line`:

1. **Acceptance.** Is the "Done:" criterion actually demonstrated by a test
   or command? Run it. A missing or vacuous test is a finding.
2. **Spec conformance.** Go tag by tag through the requirements the task
   names. For each `[TAG-NNN]`: implemented as specified (formulas, worked
   numbers, ordering, edge cases), and referenced by a test? Unimplemented or
   divergent behavior is a finding. Note behavior the spec does not ask for.
3. **Non-negotiables** (`CLAUDE.md`): sim purity (no floats, `HashMap`,
   `std::time`, threads, fs, unsafe, or RNG outside `idle_sim::rng` in
   `idle-sim`/`idle-content`), presentation never decides outcomes, wenilla
   confined, no hardcoded tuning or boss/class/dungeon special cases, no
   Blizzard assets, headless-first.
4. **Determinism checklist** (`DEVELOPMENT.md` §5): iteration order, RNG
   streams, overflow (`saturating_*`/widening), panics on content input,
   goldens regenerated with a reason.
5. **Correctness.** Real bugs: logic errors, off-by-one, wrong error paths,
   `apply()` mutating before validating, unhandled cases.
6. **Tests and docs.** Tests carry tags. Crate `README.md`, module docs,
   spec change log, and any `justfile` recipe that was `_pending` this task
   are updated.
7. **Bookkeeping.** Commits carry correct trailers; the backlog line is
   ticked with the right hash.

**Independent pass.** Spawn one `general-purpose` subagent for a review not
anchored on yours. Give it the review range, the backlog entry, the owning
spec paths, and `CLAUDE.md`, but **not** your findings. Ask it for
correctness bugs and spec divergences with `file:line` and a concrete failing
scenario. Merge its findings with yours.

**Verify every finding before acting.** Reproduce it with a test, a command,
or a precise reading of the code against the spec text. Drop anything you
cannot confirm, and drop anything that is just taste.

## Step 4: Triage

Put each confirmed finding into one of three buckets:

- **Fix now:** spec divergence, failing or missing acceptance, a rule
  violation, a correctness bug, a missing tag test, stale docs or bookkeeping.
- **Owner/ADR:** the fix needs a design decision that v1 content can actually
  reach, contradicts an Accepted spec, or is on the "requires an ADR or the owner"
  list in `CLAUDE.md`. Write the question or a proposed ADR in `$PLAN/adr/`. Do not
  fix it.
- **Note:** everything else: real, but belonging to a later task, too big for a
  review fix, or an edge case v1 content cannot reach. Keep current behaviour and
  leave a plain note on the task's backlog line. **Do not add a backlog task.** The
  owner's rule is that reviews fix confirmed bugs in scope and leave the rest as
  notes (`no-new-adrs-finishing-phase`), because follow-up tasks and ADRs kept
  a phase from finishing. List the notes in the report.

## Step 5: Fix

If there is nothing in "Fix now", skip to Step 6.

1. Branch `fix/review-<task-id-with-dashes>` from main, in a worktree under
   `.claude/worktrees/` (same flow as continue-dev Step 3.1).
2. For each fix, first write a test that fails because of the issue, then
   fix it. Keep fixes inside the task's scope. No drive-by refactors.
3. `just check` must be green, and the task's Done criterion must pass again.
4. Commit (one commit per logical fix is fine), using the subject
   `<area>: <summary> [review <task-id>]` and these trailers:
   ```
   Task: <task-id>
   Task-Status: done
   Last-Completed-Task: <unchanged: the current value on main>
   Review-Of: <task-id>
   Co-Authored-By: <attribution line from the system reminder>
   ```
   The body lists each finding fixed (with tags) and how it was proven.
5. Finish as in continue-dev Step 5: leave the worktree with `keep`, merge into main
   yourself (fast-forward when possible), re-run `just check` on main, remove the
   worktree and delete the branch. Do not push; report how far main is ahead and ask.

## Step 6: Record the review

On the task's backlog line, append:
`*Reviewed YYYY-MM-DD: <N fixed, hash> | clean; <owner questions / notes>.*`

When the review is clean and needs no code commit, the backlog note is the
record.

## Report

- the task reviewed, the commit range, and how acceptance was re-proven
- findings: fixed (with hashes), sent to the owner/ADR, left as notes, and
  dropped as unconfirmed (one line each)
- whether `just check` on main is green
- end with a `needs input:` line if owner questions block further work.
  Otherwise end with a `result:` line, e.g.
  `result: Reviewed task 1.1.2 Loader + validator: 3 issues fixed (merged c0ffee1), 1 note left.`
