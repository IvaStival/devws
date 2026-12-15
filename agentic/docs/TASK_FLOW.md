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
    accDescr: The workspace starts and the leader learns the project. A planner interviews you and proposes the baseline, which you approve. The leader sets up the runner, checks and lanes, then starts agents and gives orders. A worker executes, checkpoints, checks and reports. The merge candidate is checked and reviewed, then accepted and merged. When a slice's items are merged you check it: Yes lets dependent work start, Change adds a follow-up slice, No reverts it. Each Yes is pushed to a draft pull request, marked ready when everything is done.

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
    prs["12. Pull requests<br/>one draft per repo, updated on each Yes"]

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
| 12 | Pull requests | On each slice's Yes (and when you ask the leader): the branch is pushed and one draft PR per repo against main opens or is updated, each linking the others, with Progress and Not verified sections; marked ready when everything is done | `prs::publish` |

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

## A worked example: one step, start to finish

This follows one real step, `core-firmware-info`, through task `main-2`. It
adds read-only getters to a `FirmwareImage` type in the `apps-core` lane.
Its first attempt failed review, so it shows a failure too. Project names
are replaced by `app`, paths under your home folder by `~`, and long texts
are trimmed (`…`). A leader tool call is written `{"tool": <name>,
<arguments>}`, and `→` starts its answer.

### 1. The leader approves a revision that adds the step

The step did not exist in the approved baseline. The leader added it and
approved the revision itself, because it only adds a step
(`log.jsonl`):

```json
{"at":1796403018,"kind":"plan","text":"application baseline revised: The firmware confirm screen needs the image's version, board, API, size, limit, SHA-256 match and modules, but FirmwareImage exposes no getters and apps/core is outside the desktop lane. A small apps-core item adds them first."}
{"at":1796403021,"kind":"approve","text":"the leader approved revision 19; affected contracts: desktop-firmware"}
```

### 2. The order

The leader's first order, `o524`, as `state.json` keeps it (the text is
trimmed; the step's notes from the team's memory follow it):

```json
{
  "id": "o524",
  "step": "core-firmware-info",
  "agent": "executor-32",
  "text": "Add read-only getters to FirmwareImage for the desktop firmware confirm screen … No behaviour change to load/check/update; the protected suite apps/core/tests/firmware.rs must pass unchanged. … Done: rust-fmt, rust-clippy and rust-test pass.",
  "allowed": ["apps/core/src/firmware.rs", "apps/core/tests/firmware_info.rs"],
  "read": ["apps/core/tests/firmware.rs", "scripts/firmware_manifest.py", "design/desktop/screens/06-firmware-2.html"],
  "targets": ["apps/core/tests/firmware_info.rs"],
  "base": "7365282b…",
  "status": "closed"
}
```

### 3. The work, the report and the first review

The worker checkpointed, reported, and a code-reviewer was started for the
merge candidate (`log.jsonl`):

```json
{"at":1796403034,"kind":"order","agent":"executor-32","step":"core-firmware-info","text":"Add read-only getters to FirmwareImage …"}
{"at":1796403034,"kind":"delivered","agent":"executor-32","text":"queued message claimed by managed worker turn"}
{"at":1796403169,"kind":"review","agent":"executor-32","step":"core-firmware-info","text":"isolated source checkpoint validated and committed"}
{"at":1796403507,"kind":"report","agent":"executor-32","step":"core-firmware-info","text":"Added the FirmwareImage getters … (commit 6f10120a). rust-fmt, rust-clippy and rust-test pass …"}
{"at":1796403530,"kind":"review","agent":"code-reviewer-30","step":"core-firmware-info","text":"review r527 requested"}
{"at":1796405036,"kind":"review","agent":"code-reviewer-30","step":"core-firmware-info","text":"review r527 submitted"}
```

### 4. The failure, and the diagnosis

The reviewer asked for changes. The leader read it in its inbox:

```text
Reviewer code-reviewer-30 submitted review r527 of step core-firmware-info: changes requested (1 blocking, 0 other findings).
Changes requested on r527 (candidate 956c5a07, source 6f10120a, target 7365282b, tree efe4879d). There is one blocker: `FirmwareImage::load` no longer stays bounded for an oversized .bin. …
```

The leader sent the step back, then ordered it again. `send_order` refuses
a new order without a diagnosis after a failure, so the leader gave one
(trimmed tool calls):

```json
{"tool": "reject_step", "step": "core-firmware-info",
 "reason": "Review r527: FirmwareImage::load now hashes the whole of an oversized .bin, so loading is no longer bounded …"}

{"tool": "send_order", "agent": "executor-32", "step": "core-firmware-info",
 "allowed": ["apps/core/src/firmware.rs", "apps/core/tests/firmware_info.rs"],
 "read": ["apps/core/tests/firmware.rs"],
 "targets": ["apps/core/tests/firmware_info.rs"],
 "diagnosis": {
   "cause": "implementation_defect",
   "evidence": "Review r527 (code-reviewer-30): in 6f10120a, load streams the whole .bin to hash it, so an oversized file is read to the end instead of stopping past LARGEST_LIMIT as before.",
   "change": "Go back to the bounded read and make the hash getters say 'not computed' for a file over the limit, instead of hashing it whole."},
 "text": "Fix r527's blocker; its finding is in this step's notes … load reads no more of the .bin than before …"}
```

The answer was `Order o532 is queued for executor-32; it is typed in when
executor-32 can take it. Its report will come to you.` The failure is now
kept in `state.json`, `step_failures`, with `"kind": "changes_requested"`,
the diagnosis, and `"resolved_by": "o532"`.

### 5. The worker's turn

One turn of the worker, from `workers/executor-32/control/turns.jsonl`.
Each line is one call of its only tool, `worker`, and a trimmed result:

```text
worker {"action": "status", "input": {"view": "brief"}}
  → {"lane": "apps-core", "order": {"id": "o532", "profiles": ["rust-fmt", "rust-clippy", "rust-test"],
     "allowed": [...], "read": ["apps/core/tests/firmware.rs"], "targets": [...]}, "role": "executor"}
worker {"action": "execute", "input": {"command": "… edit firmware.rs …; cargo clippy …; cargo test …"}}
  → {"stdout": "FMT-OK\nCLIPPY 0\nTEST 0\n… test loading_a_huge_file_stays_bounded ... ok\ntest result: ok. 8 passed …",
     "success": true, "timed_out": false}
worker {"action": "checkpoint", "input": {"summary": "fix(core): FirmwareImage::load stays bounded; no hash for an oversized .bin (o532, review r527)."}}
  → {"changed": ["apps/core/src/firmware.rs", "apps/core/tests/firmware_info.rs"]}
worker {"action": "check", "input": {}}
  → {"order": "o532", "base": "6f10120a…", "head": "08ce3fde…", "passed": true, "phases": [
     {"profile": "rust-fmt", "outcome": "passed", "exit_code": 0, …},
     {"profile": "rust-clippy", "outcome": "passed", "exit_code": 0, …},
     {"profile": "rust-test", "outcome": "passed", "exit_code": 0, …}]}
worker {"action": "report", "input": {"outcome": "done", "order": "o532", "summary": "Fixed r527's blocker (commit 08ce3fde …"}}
  → {"result": "Reported to the leader, who will review it. Wait for the next order."}
```

`execute` ran in a container on the worker's snapshot; `checkpoint`
copied only the order's files into the lane and committed them; `check`
ran the order's checks on that commit.

### 6. The evidence

The check run is in `checks/o532-<time>-<pid>/`: `evidence.json` and one
log per check (`phase-0.log`…). The evidence is bound to the order, its
revision, its base and head commits, and the check configuration:

```json
{
  "order": "o532",
  "revision": 0,
  "base": "6f10120adb2a9994f6b8ec85fb457f6cc2e4c043",
  "head": "08ce3fde98115de52f4064db05a69c5f5751f61c",
  "configuration": "[{\"environments\":{…},\"checks\":{…}}]",
  "phases": [{"profile": "rust-test", "outcome": "passed", "exit_code": 0,
              "diagnostic": "Named check passed in source-only, non-networked container", …}]
}
```

### 7. The review request and the verdict

The leader asked for a review of the new candidate (trimmed result). The
merge check runs in the background, in `candidate-checks/<tree>-<time>/`:

```json
{"tool": "application_workflow", "action": "review_request",
 "input": {"step": "core-firmware-info", "order": "o532", "reviewer": "code-reviewer-30"}}

→ {"id": "r540", "order": "o532", "author": "executor-32", "reviewer": "code-reviewer-30",
   "candidate": {"source": "08ce3fde…", "target": "4b44cdc4…", "tree": "4b8d14df…", "commit": "d23a2bfd…"},
   "verdict": null, "submitted_at": null}
```

The merge check ran the repo's candidate checks (`host-container`,
`py-tests`) and both passed. The reviewer approved:

```text
Reviewer code-reviewer-30 submitted review r540 of step core-firmware-info: approved (0 blocking, 0 other findings).
Approved: r540 (candidate d23a2bfd, source 08ce3fde, target 4b44cdc4, tree 4b8d14df). This revision resolves the r527 blocker. …
```

### 8. Accept and merge

The leader accepted. The candidate merged onto the task branch, and
`state.json` `integrations` records it:

```json
{"tool": "accept_step", "step": "core-firmware-info"}
→ "Accepted.\nimplementation_defect repeated in lane apps-core (core-firmware-info, core-pairing): make it impossible instead of noting it again. …"

"core-firmware-info": {"step": "core-firmware-info", "review": "r540", "repo": "app",
  "candidate": {"source": "08ce3fde…", "target": "4b44cdc4…", "tree": "4b8d14df…", "commit": "d23a2bfd…"},
  "merged": true, "accepted": true}
```

The second line of the answer is a hint: the same kind of failure happened
twice in this lane, so the leader should fix its cause once for all. The
log ends the step:

```json
{"at":1796408101,"kind":"review","agent":"code-reviewer-30","step":"core-firmware-info","text":"review r540 submitted"}
{"at":1796408108,"kind":"review","step":"core-firmware-info","text":"accepted"}
{"at":1796408108,"kind":"memory","agent":"leader","step":"core-firmware-info","text":"saved decision note: core-firmware-info accepted: FirmwareImage getters: keep load bounded (review r527)"}
{"at":1796408109,"kind":"memory","agent":"leader","step":"core-firmware-info","text":"saved knowledge note: implementation_defect in core-firmware-info"}
```

The step ends `accepted` with `"attempts": 2`.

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
