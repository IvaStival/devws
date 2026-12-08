# Architecture: Flow of a Task

A task is one piece of work for a team: a branch, its repos and its folder
`~/.devagentics/tasks/<id>/`. This page follows a reviewed task from the
workspace to the pull requests, naming the code at each stage. The topic
pages go deeper into each part.

---

## Overview

```mermaid
flowchart TB
    accTitle: A task from the workspace to the pull requests
    accDescr: The workspace starts and the leader learns the project. A planner interviews you and proposes the baseline, which you approve. The leader sets up the runner, checks and lanes, then starts agents and gives orders. A worker executes, checkpoints, checks and reports. The merge candidate is checked and reviewed, then accepted and merged. When a slice's items are merged you check it: Yes lets dependent work start, Change adds a follow-up slice, No reverts it. When every step is accepted, draft pull requests open.

    start["1. Workspace<br/>devws agentic: task start, leader and board"]
    learn["2. The leader learns the project<br/>project_overview, CLAUDE.md, README, memory"]
    baseline["3. Baseline<br/>a planner interviews you and proposes; you approve"]
    setup["4. Runner and checks<br/>runner_configure, configure_checks, images"]
    lanes["5. Lanes and agents<br/>add_lane, spawn_agent"]
    slice["6. You start a slice<br/>Grill me, Add a note or Go"]
    order["7. Order<br/>send_order: files, read, targets"]
    work["8. Work<br/>execute, checkpoint, check, report"]
    review["9. Review<br/>merge candidate, its checks, a code-reviewer"]
    accept["10. Accept<br/>merge onto the task branch"]
    failed["A failure<br/>diagnosis, then a new order"]
    validate["11. Validation<br/>validate_milestone, the slice's check card"]
    prs["12. Pull requests<br/>open_prs: one draft per repo"]

    start --> learn
    learn --> baseline
    baseline --> setup
    setup --> lanes
    lanes --> slice
    slice --> order
    order --> work
    work --> review
    review -->|"approved"| accept
    review -->|"failed or changes needed"| failed
    work -->|"check failed or blocked"| failed
    failed --> order
    accept --> validate
    validate -->|"Yes or Change"| order
    validate -->|"No: the slice is reverted"| slice
    validate -->|"every step accepted"| prs
```

---

## Why this approach?

| Alternative | Problem | What the flow does |
| --- | --- | --- |
| Start coding from the first message | A misunderstood goal costs the whole task | A planner interviews you, and nothing writes before you approve the baseline |
| One agent does everything | It plans, writes and judges its own work | Planning, writing and reviewing are different roles, and only workers write |
| Validate at the end | A wrong requirement is found after everything is built on it | Slices you check in five minutes, before anything builds on them |
| Merge when the author says done | The author can't see what it broke | The report is verified, the merge candidate is checked on the whole suite, and a reviewer approves it |
| Retry what failed | The same mistake costs attempt after attempt | Each new order after a failure carries the leader's diagnosis |

---

## The stages

| # | Stage | What happens | Code |
| --- | --- | --- | --- |
| 1 | Workspace | `devws agentic` runs `config/tmuxinator/agentic.sh`: `devws worktree ensure`, then `devagentics task start <folder>` creates or opens the task and writes `leader.args` and `mcp.json`, then `devws open --template agentic` opens the leader pane beside `devagentics board <task>` | `start::start_task`, `start::write_leader_args` |
| 2 | The leader learns | The dispatcher types "Check your inbox and continue." when a message waits and the leader is idle. At the start, after a handover and after compaction, the leader reads `project_overview`, the project's CLAUDE.md, AGENTS.md and README, and the team's knowledge | `Dispatcher::tick`, `roles/leader.md` |
| 3 | Baseline | A read-only planner interviews you about the whole system and, with slices on, agrees the slice map with you. It proposes the baseline (goal, non-goals, decisions, scopes, items, milestones or slices). You confirm and approve | `execution::store`, `Team::approve` |
| 4 | Runner and checks | The runner is configured after an isolation preflight in a real container; named checks per repo and lane; an infra senior builds lane images | `runner::configure`, `runner::image_check`, `check_profiles.rs`, `images.rs` |
| 5 | Lanes and agents | Each area gets a worktree; agents start in a lane once the account is on, under 95% of its usage, and the machine isn't busy | `lanes::add`, `Team::spawn_agent`, `host_load::busy_now` |
| 6 | Slices start | A slice you see waits for your start choice; with Grill me, for your answers to at most 7 questions; at most 2 slices wait for your check at once | `slices::start`, `slices::hold` |
| 7 | Order | The lane catches up with the task branch; the leader's `send_order` tool attaches the step's notes and the area's knowledge; after a failure, the order needs the leader's diagnosis | `Server::call_inner` in `mcp.rs`, `orders::send_order`, `lanes::catch_up`, `notes::knowledge_for` |
| 8 | Work | One turn of the worker's program per message. `execute` in its snapshot, `checkpoint` to its lane, `check` for evidence, `report` (verified before the leader hears) | `worker_tools::panel`, `runner::execute`, `runner::checkpoint`, `orders::report_as` |
| 9 | Review | The merge candidate is built and its checks run in the background; a code-reviewer reads it and submits a verdict for that revision | `reviews::request`, `integration::candidate`, `reviews::submit` |
| 10 | Accept | The approved candidate merges; the merge is recorded; the team's history is committed to the repo | `orders::accept_step`, `integration::merge`, `history::save` |
| 11 | Validation | A milestone is validated on the integrated code, with what it didn't verify. A slice's check card goes to you: Yes, Change or No | `milestones::validate`, `slices::verdict`, `integration::revert_merges` |
| 12 | Pull requests | Once every step is accepted: the branch is pushed and one draft PR per repo opens, each linking the others, with a Not verified section | `prs::open_prs` |

A failure at stage 8, 9 or 10 is recorded with its kind, and the leader
diagnoses it before ordering the step again. After 3 failures on the floor
an expert takes the step; when every attempt is used, you and the leader
pair on it. See [`REVIEW_AND_MERGE.md`](REVIEW_AND_MERGE.md).

---

## States of a step

| Status | Meaning | Who acts |
| --- | --- | --- |
| `ordered` | An agent is working on it | the agent |
| `reported` | Done and verified; waits for review | leader |
| `failed` | Its check or the merge check failed | leader |
| `blocked` | The agent couldn't go on | leader |
| `rejected` | Sent back | leader: order it again or close it |
| `accepted` | Kept, and merged when it was a lane's work | nobody |
| `closed` | Ended without its work: its report was used, or it isn't needed | nobody |
| `exhausted` | Failed after every attempt and the one automatic retry | leader: more attempts, another approach, or close it |

`StepStatus` in `state.rs`. The board's "waiting for the leader" list is
every reported, failed, blocked, rejected and exhausted step.

---

## States of an agent

| Field | Meaning |
| --- | --- |
| `live` | Its pane is there |
| `ready` | It answered its first message; orders may be delivered |
| `lost` | Its pane went (a restart, a closed pane); the leader has been told why |
| `unavailable` | Every program and account it could start on failed or refused; resuming the task may retry it |

`Agent` in `state.rs`. Each agent also has its role, group, lane and seat,
and the devws account it runs as.

---

## Practical guides

### How to see where a task stands

```bash
devagentics task status <task>          # what the leader sees
devagentics board <task> --once         # the board, printed once
tail -f ~/.devagentics/tasks/<task>/log.jsonl
```

### How to find why a step failed

1. `devagentics task status <task>`: the step's `failures`, newest first.
1. The check run under `~/.devagentics/tasks/<task>/checks/` (or
   `candidate-checks/` for the merge check): its logs and evidence.
1. The worker's raw turns: `workers/<agent>/control/turns.jsonl`.

### How to follow one order through the code

Start at `orders::send_order`, then `Dispatcher::tick` (delivery),
`worker_tools::call` (the worker's actions), `orders::report_as`,
`reviews::request` and `orders::accept_step`.

---

## References

| File | Responsibility |
| --- | --- |
| [`../src/start.rs`](../src/start.rs) | Starting a task and its leader |
| [`../src/execution.rs`](../src/execution.rs) | The baseline, revisions and who approves them |
| [`../src/orders.rs`](../src/orders.rs) | Orders, reports, accept, reject, close |
| [`../src/reviews.rs`](../src/reviews.rs) | Reviews |
| [`../src/integration.rs`](../src/integration.rs) | Candidates, merges, reverts |
| [`../src/slices.rs`](../src/slices.rs) | The slices you check |
| [`../src/prs.rs`](../src/prs.rs) | Draft pull requests |
| [`LEADER.md`](LEADER.md) | Who decides what |
| [`REVIEW_AND_MERGE.md`](REVIEW_AND_MERGE.md) | What happens when work fails |
