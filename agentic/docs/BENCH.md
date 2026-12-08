# Architecture: Bench

`devagentics bench` measures a finished team run after the fact, so a change
to how the team works (the reviewed workflow, a new gate, risk routing,
another model) is judged by what it does to delivery, not by how a run felt.
One run proves nothing: agents vary from run to run. Compare many runs of the
same fixed scope.

---

## Overview

```mermaid
flowchart TB
    accTitle: One benchmark run, from fixture to report
    accDescr: bench_team.sh copies a fixture into a fresh git repo on a branch of its own and prints the commands to start the team. Optionally bench_setup.sh configures the task's runner and checks from the fixture. You start the team, give the leader GOAL.md unchanged and answer by the fixture's script. While the team works, devAgentics appends sizes to the telemetry ledger if the task has the marker file. When the team stops, devagentics bench report reads the state, the log, the team's usage and the ledger, and prints the measures or JSON. bench compare puts two runs side by side.

    fixture["Fixture<br/>agentic/bench/fixtures/&lt;name&gt;"]
    prepare["scripts/bench_team.sh<br/>a fresh committed copy, branch bench/&lt;mode&gt;-&lt;time&gt;"]
    setup["scripts/bench_setup.sh (optional)<br/>runner.json, checks.json, code graph on or off"]
    run["The team runs on your accounts<br/>GOAL.md unchanged, answers from SCRIPT.md"]
    marker["benchmark-telemetry in the task folder<br/>opt-in"]
    ledger["benchmark-telemetry.jsonl<br/>sizes and counts, no payloads"]
    sources["state.json, log.jsonl, team usage"]
    report["devagentics bench report &lt;task&gt; [--json]"]
    compare["devagentics bench compare &lt;first&gt; &lt;second&gt;"]

    fixture --> prepare
    prepare --> setup
    setup --> run
    run --> sources
    marker --> ledger
    run --> ledger
    sources --> report
    ledger --> report
    report --> compare
```

---

## Why this approach?

| Alternative | Problem | What the bench does |
| --- | --- | --- |
| Judge a change by one run | Agents vary run to run; one good run is luck | Many runs per way of working, compared by median and spread |
| Measure live, inside the team | Measuring would change what is measured | Read the task's state, log and usage after it stops |
| Count only success | A run that succeeded after many corrections looks the same as a clean one | First-pass share, corrective orders, corrections by cause, escaped defects |
| Log every payload | Exports would carry prompts, code and arguments | The ledger keeps sizes and counts only, and only when asked |
| Trust a cost that misses agents | An unpriced agent makes a run look cheaper | Price coverage is reported; cost per success only when every agent is priced |

---

## Fixtures

| Fixture | What it is | Useful for |
| --- | --- | --- |
| `notes` | A small two-lane app (an HTTP API and its client sharing one contract), with acceptance tests that fail until the team builds it | Lanes, contracts, review |
| `bugfix-one-file` | A one-line bug in one file, with acceptance tests that fail until it is fixed | Risk routing: it should be taken as light (no planner, no reviewer) |
| `publisher-gaps` | A real project at a fixed commit (`source.commit`), with acceptance tests laid over it, a `SCRIPT.md` of the user's answers, `runner.json` and `checks.json` | A realistic run; needs `BENCH_SOURCE` set to that project's repo |

`scripts/bench_team.sh <fixture> <legacy|reviewed> [folder]` copies the
fixture into a fresh git repo, commits it, switches to
`bench/<mode>-<time>` and prints the commands to start the team. It starts
no agent: the team runs on your accounts. The folder defaults to
`~/Projects/devws-bench/<fixture>-<mode>-<time>` and must not exist.

`scripts/bench_setup.sh <folder> <fixture> <on|off>` makes the reviewed task
and configures its runner and checks from the fixture, with the code graph on
or off. `scripts/bench_start.sh <fixture> <name> <on|off>` does both, opens
the team and sends `SCRIPT.md`'s first message once the leader's first turn
is over.

---

## What the report measures

`bench::report` reads the task; `bench::build` computes the measures from the
state and the log; `bench::render` prints them; `--json` prints the
`Report` itself.

| Measure | Meaning |
| --- | --- |
| accepted steps, first pass | Steps accepted with one order and no review asking for changes, and their share |
| corrective orders | Orders after a step's first |
| reviews (asking changes) | Independent reviews, and those that sent work back. A light acceptance signed by the leader is not a review |
| light acceptances, items by rigor | Light items accepted on the leader's reason without a reviewer, and how the items are routed now |
| corrections by category | Blocking review findings by cause (`requirement_ambiguity`, `stale_plan_interface`, `scope_omission`, `environment_mismatch`, `implementation_defect`, `integration_defect`, `test_weakening`), plus failed candidate checks as integration defects |
| busy | Recorded seconds per kind of work (checks, candidate checks, worker turns, queue and review waits), summed over agents, so they overlap |
| recorded elapsed | The same intervals with overlaps counted once. A task from before intervals were kept shows a lower bound |
| user | Escalations, approvals, permission requests and extra attempts you allowed |
| graph queries | Questions agents asked the code graph |
| milestones ready, integrated | Milestones whose integrated validation passes for the current code; integrated when there are milestones and every one is ready |
| review rounds per reviewed step | Submitted reviews per step that had one |
| escaped defects | Work failures recorded on a step after it was first accepted: a lower bound, as a defect found in another step's check is not traced back |
| leader calls per accepted step | Leader tool calls and `leader-read` reads, from the ledger; each call rereads the leader's context, so this drives its cost. Unknown when telemetry is off |
| failures by cause | Every step failure by the cause the leader diagnosed (`undiagnosed` without one), how many diagnosed ones were not the work's fault (no attempt charged), and each one caused by devAgentics, with its step, order and summary: a queue of tool bugs |
| tokens in / out / cache (live panes) | What the live panes' current conversations used |
| tokens and cost, every log | The team's whole use, all time, from every log of the leader and the workers (`devws usage team`) |
| cost at API prices | Each agent's all-time reading from that history (the leader's under `leader`); without a history, the live panes and the usage recorded when agents stopped |
| cost per integrated success | The run's cost, only when it integrated and every agent was priced; otherwise unknown or none |
| cost by role | Each role's cost and share: leader, planner, reviewer, writers |
| agent price coverage | Agents observed, agents with unpriced usage, agents missing |

`bench compare` runs `bench::report` on both tasks and prints a line per
measure, side by side (`bench::compare`).

### Price coverage

`estimated_api_cost` in the JSON (`CostCoverage::from_readings`):

| Field | Meaning |
| --- | --- |
| `observed_usd` | The sum of the priced readings; null when no reading had a price |
| `observed_agents` | Agents with a reading (the leader counts as one) |
| `unpriced_agents` | Agents whose usage includes a model with no price |
| `missing_agents` | Agents expected but not read |

When `unpriced_agents` or `missing_agents` is not zero, any amount is a
priced subtotal, and `cost_per_integrated_success` is null
(`cost_per_integrated_success` in `bench.rs`). Readings cover the panes and
archived logs available; earlier leader sessions can be absent. The `usage`
object keeps the raw token counters.

---

## Payload telemetry

Recording is opt-in, per task. `telemetry::start` checks for an empty file
named `benchmark-telemetry` in the task folder
(`${DEVAGENTICS_HOME:-~/.devagentics}/tasks/<task>`); when it is there,
records are appended to `benchmark-telemetry.jsonl` beside it
(`telemetry::record`, file mode 0600). Remove the file to stop.

| Record | Written by | What it holds |
| --- | --- | --- |
| `mcp` | `telemetry::mcp`, from the leader's server (`mcp::Server::serve`) and the worker's (`worker_tools::mcp`) | Agent, operation, request, response and content bytes, catalog size, failed, duration |
| `cli` | `telemetry::cli`, from `devagentics leader-read` | The view as `cli:<view>`, output bytes, failed, duration |
| `worker_turn_started` | `worker_tools::panel` | Agent, program, model, order, attempt, prompt bytes and its parts (role, standards, tool and graph instructions, message) |
| `worker_turn_finished` | `worker_tools::panel` | Failed, duration, the turn's stream usage and its source |

The ledger never holds prompt text, tool arguments or responses.
`telemetry::summary` turns it into `payload_telemetry` in the JSON report:
calls, failures, total bytes and p50 and p95 response bytes by surface and
operation, and worker turn coverage. MCP byte counts exclude line delimiters
and measure the local protocol. Interrupted turns may have a start without a
finish.

Worker stream usage (`telemetry::worker_usage`) keeps an absent counter
unknown and separates uncached input, cache reads, cache writes, output and
reasoning where the program reports them. It is separate from team usage and
cost. Codex records with version 2 and `usage_source: codex_thread_delta`
subtract the previous total of the same resumed thread; when that previous
attempt has no complete result, the delta is unknown. Version 1 Codex records
can hold cumulative thread counters: for such a run, deduplicate the
transcript's usage records by thread and response, and use one source per
turn.

Operations the ledger names apart, so their cost can be compared:

| Surface | Operations |
| --- | --- |
| Leader | `task_status.progress`, `task_status.order`, `application_workflow.leader_inbox`, `.inbox_ack`, `.proposal_example`, `.guide`, `.status`, every tool with an effect, `cli:<view>` (`mcp::leader_operation`) |
| Worker | `status.brief`, `execute.compact`, `plan_read.outline`, `.excerpt`, `.section`, and each action (`worker_tools::worker_operation`) |

---

## Leader CLI reads

A reviewed task's leader can read progress, an order or its inbox with a
plain command instead of an MCP call: `devagentics task leader-cli <task> on`,
then reopen the leader. It runs `devagentics leader-read <task>
progress|order <id>|inbox` (and `guide`), with the same readers and limits
as MCP. Each program confines the leader's shell to that one command; an
unverified program version falls back to MCP only (`start::verified_version`,
`start::confines_leader_reads`). See [`LEADER.md`](LEADER.md).

Telemetry counts each read as a leader call named `cli:<view>`. Codex's
read-only sandbox can refuse that ledger write while the read works, so pass
the leader's transcripts, once per program it ran on:

```bash
devagentics bench report <task> --leader-transcript <rollout-or-session.jsonl>
```

The report then shows `leader CLI reads (ledger / transcripts)` and counts
the larger of the two in leader calls per accepted step (`bench::leader_calls`).
A transcript call counts only when it is one plain
`<devagentics> leader-read <task> <view>` for this task and its result
succeeded (Codex `exit_code` 0, a Claude tool result without an error).
Mentions in prompts, `printf` or `echo`, chains, failed reads and calls with
no result are not counted; a transcript given twice counts once
(`bench::cli_reads_in_transcripts`).

A CLI inbox read leaves messages pending; the leader acknowledges them with
`application_workflow` `inbox_ack`. The MCP `leader_inbox` call takes
`input.ack` in the same request. Count both commands on the split path when
comparing it with the combined call.

---

## Practical guides

### How to run one measured run

1. Prepare the copy:

   ```bash
   scripts/bench_team.sh notes reviewed       # or: notes legacy
   ```

1. Optionally, record payloads: `touch ~/.devagentics/tasks/<task>/benchmark-telemetry`
   before sending the goal. Keep the same setting across every run of a
   comparison.
1. Start the team with the printed commands. Give the leader `GOAL.md`
   unchanged, and answer its questions the same way every run (for
   `publisher-gaps`, exactly as `SCRIPT.md` says).
1. When the team has stopped:

   ```bash
   devagentics bench report <task> --json > runs/notes-reviewed-1.json
   devagentics bench compare <legacy task> <reviewed task>
   ```

### How to measure risk routing

Run pairs on the same fixture. Arm A has routing off (every item gets a
planner-led baseline and a reviewer); arm B has it on, the default. Turn it
off for arm A after the task starts and before you give the leader the goal:

```bash
devagentics task routing <task> off
```

Both arms run the same build. The pass rule is in the engineering-workflows
plan, milestone M8: B must lower the median cost per integrated success by
more than half of A's run-to-run range and by at least 10%, with no fewer
delivered runs and no more escaped defects. On `bugfix-one-file`, a B run with
no light acceptance measured nothing about routing.

### How to compare two ways of working

1. Run each at least ten times on the same fixture, from a fresh copy each
   time, with the same models and answers.
1. Compare distributions (median and spread of first-pass share,
   corrections, elapsed time, user interventions and cost), not single runs.
1. Count a run as delivered only when the fixture's acceptance tests pass on
   the task's branch and its milestones are ready.
1. Record what changed between the series: devws version, models, limits.
   A difference smaller than the spread within a series is not a result.

### How to measure the leader CLI pilot

Use matched tasks with `leader-cli` on and off. Keep the response views,
model, checks and fixture the same. Compare provider usage through merge and
milestone validation, and pass the leader's transcripts to the report. Both
arms keep MCP; the CLI arm advertises the narrower `task_status` schema.

---

## References

| File | Responsibility |
| --- | --- |
| [`../src/bench.rs`](../src/bench.rs) | The report, its measures, render and compare |
| [`../src/telemetry.rs`](../src/telemetry.rs) | The opt-in ledger and its summary; worker stream usage |
| [`../src/main.rs`](../src/main.rs) | `devagentics bench report` and `bench compare` |
| [`../bench/fixtures/`](../bench/fixtures/) | The fixtures |
| [`../../scripts/bench_team.sh`](../../scripts/bench_team.sh) | Prepares a run |
| [`../../scripts/bench_setup.sh`](../../scripts/bench_setup.sh) | Sets up its task from the fixture |
| [`../../scripts/bench_start.sh`](../../scripts/bench_start.sh) | Prepares, sets up and starts a run |
| [`../../scripts/test_bench.sh`](../../scripts/test_bench.sh) | Tests the preparation |
| [`../../specs/plan/2026-11-22-135300_engineering-workflows/plan.md`](../../specs/plan/2026-11-22-135300_engineering-workflows/plan.md) | The risk-routing pass rule (M8) |
