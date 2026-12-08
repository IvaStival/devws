# Architecture: Decisions and Lessons of the Design

This page teaches the most to anyone building a team of agents. It tells
where devAgentics broke in real runs and what changed because of it. The
numbers are ratios and durations from real tasks (mostly the Roboto team in
December 2026), never token or cost totals. Each fix's own lesson, row by
row, is in the devws log [`../../docs/LESSONS.md`](../../docs/LESSONS.md);
this page is about the design.

---

## Overview

```mermaid
flowchart TB
    accTitle: The history of the devAgentics design
    accDescr: It started as a planner, a leader and interactive agents that merged on accept. Real runs showed agents could bypass rules and merge unreviewed work, which led to the reviewed workflow with sealed containers. Then failures repeated, which led to diagnosis, the expert and pairing. Then the plan kept changing under the team and requirements were found wrong late, which led to validated slices. Along the way, the machine itself became the bottleneck, which led to load-aware scheduling and resource limits.

    legacy["The first design, 03-11-2026<br/>a planner, a leader, interactive agents, merge on accept"]
    bypass["Agents with shells skip rules<br/>unreviewed work merged"]
    reviewed["The reviewed workflow<br/>leader without a shell, sealed runner, reviews bound to a revision"]
    repeat["The same failures came back<br/>retries without understanding"]
    diagnosis["Diagnosis, the expert, pairing<br/>a cause before a new order"]
    churn["Plans changed under the team<br/>wrong requirements found late"]
    slices["Validated slices, 07-12-2026<br/>wrong small, wrong cheap"]
    machine["The machine became the bottleneck<br/>overloaded Docker VM, slow checks"]
    limits["Load-aware scheduling and limits<br/>host check, resource limits"]

    legacy --> bypass
    bypass --> reviewed
    reviewed --> repeat
    repeat --> diagnosis
    diagnosis --> churn
    churn --> slices
    reviewed --> machine
    machine --> limits
```

---

## What the team learned

| Lesson | What happened | What changed |
| --- | --- | --- |
| A rule in a prompt doesn't hold; a rule in a tool does | In the first design, agents ran with their program's own tools. A leader with a shell could run `git merge` itself, and an agent could edit files outside its step | The reviewed workflow: the leader has no shell, and every action goes through a tool that checks the rule (`worker_tools::leader_arguments`, `mcp.rs`) |
| Whoever writes the code can't judge it | Merging on the author's "done" let in broken integration and weakened tests | A verified report, a merge candidate checked on the whole suite, and an independent reviewer bound to that exact revision (`reviews.rs`, `integration.rs`) |
| A worker on the host can reach what it shouldn't | Workers ran in the live project, with `.env` files and the network in reach | Containers on a snapshot, no network, the live project never mounted, an isolation preflight on every image (`runner.rs`) |
| Retrying isn't fixing | Steps failed again for the same reason, each retry costing a full attempt | A new order after a failure needs a diagnosis, and the same cause with the same approach is refused (`failures.rs`) |
| Some steps are beyond the floor | A step failed the same way across floor workers | After 3 floor failures an expert takes over; when every attempt is used, the user and the leader pair on it (`failures::FLOOR_TRIES`, `pairing.rs`) |
| Most lost time was process churn, not wrong agents | On Roboto only 48% of steps were accepted on the first try. A third of the extra attempts came from plan revisions that changed a step's contract (the plan passed revision 27) and from check changes that made evidence stale. A quarter came from agent lifecycle: agents stopped with an order open, or blocked on a missing tool | Validated slices: the user agrees the slice map first, and checks each small slice before work builds on it (`slices.rs`) |
| Reviews were the longest wait | Workers worked about 51 hours, while steps waited about 15 hours for reviews; testing was about 12% of the time | Reminders to the leader of steps waiting for it more than 10 minutes, and review records that make a stalled review visible (`watch.rs`) |
| A requirement found wrong late costs a milestone | Whole milestones were built on a misunderstanding the user would have seen in five minutes | Each slice ends in a five-minute check card; a No reverts only that slice (`integration::revert_merges`) |
| Passing checks are read as more than they are | A milestone's green checks were taken to mean "works on the device" | A milestone records what it did not verify, shown on the board and in a Not verified section of each pull request (`milestones::set_unverified`) |
| A refusal that doesn't say why stalls the team | "milestone has missing review evidence" sent the leader to the user to ask what it meant | Every refusal names the item, the rule and the fix, with a test on its wording, and the leader can `diagnose` a milestone verdict |
| The machine is a shared resource | Docker Desktop's VM had 4.8 GB, and up to four check containers of 4 GB ran at once: checks ran several times slower | Host slots counted from what Docker really has, new agents wait while the machine is busy (`host_load.rs`), and agent programs run under resource limits |
| The leader is the most expensive agent | On Roboto the leader used about two thirds of the team's tokens in a week | Compaction at a share of the context (`context_limit.rs`), and small, focused workers for the work itself |
| The state can't live in one session | A leader that ran out of usage took what it knew with it | A digest of the task and a saved handoff for the next leader (`leader::hand_over`); history committed to the repo (`history.rs`) |
| macOS is not Linux | `/proc`, `awk -v` with newlines, `$TMPDIR` ending in `/`, `/var` as a link, Docker in a VM: each broke something | The portability rules in `CLAUDE.md`, and `scripts/check.sh` passing on macOS |

---

## The goals, in order

When two goals conflict, the one above wins.

1. **Safe.** Nothing writes without your approval, nothing reaches secrets
   or the network, nothing merges unreviewed.
1. **Correct.** Work is accepted on exact evidence and an independent review,
   and you check what you'll use.
1. **Cheap to be wrong.** Mistakes are found small: in a slice, a diagnosis,
   a refusal that explains itself.
1. **Economical.** The leader stays small; workers carry the area's
   knowledge so they don't re-read the code.

---

## How to read the history

| Where | What it holds |
| --- | --- |
| [`../../specs/plans/`](../../specs/plans/) | Each change's spec and plan, dated, with the why |
| [`../../docs/LESSONS.md`](../../docs/LESSONS.md) | One row per fix: what happened, what it cost, what changed |
| `devagentics task report <task>` | A task's numbers: first-try acceptance, attempts, time per stage |
| `git log -- agentic/` | The commits; their messages name the behavior |

---

## Practical guides

### How to record a new lesson

1. Fix the bug with its regression test, as `CLAUDE.md` asks.
1. Add its row to [`../../docs/LESSONS.md`](../../docs/LESSONS.md) (in
   Claude Code, `/lessons` does it).
1. When the lesson changes the design, add it to the table above, with the
   evidence from a real run as ratios, and the code that now holds it.
1. Prefer a tool or a test over a sentence in a prompt: the first lesson on
   this page.

### How to measure a run

`devagentics task report <task>` shows each step's attempts and time, and how
long slices waited for the user. [`BENCH.md`](BENCH.md) compares runs.

---

## References

| File | Responsibility |
| --- | --- |
| [`../../docs/LESSONS.md`](../../docs/LESSONS.md) | The per-fix lessons log |
| [`../src/failures.rs`](../src/failures.rs) | Failures, diagnosis, attempts |
| [`../src/slices.rs`](../src/slices.rs) | Validated slices |
| [`../src/host_load.rs`](../src/host_load.rs) | The busy-machine gate |
| [`../../specs/plans/2026-12-06-221208_agentic-improvement-roadmap/`](../../specs/plans/2026-12-06-221208_agentic-improvement-roadmap/) | The roadmap that came from the Roboto analysis |
| [`../../specs/plans/2026-12-07-103302_validated-slices/`](../../specs/plans/2026-12-07-103302_validated-slices/) | Why slices |
