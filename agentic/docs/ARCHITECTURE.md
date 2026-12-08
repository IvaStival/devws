# Architecture: Overview of devAgentics

devAgentics turns one devws workspace into a team of AI agents. You talk to
the **leader**. The leader plans with you, then directs **workers** that
write the code, **reviewers** that read it independently, and **checks**
that run in sealed containers. Accepted work merges onto the task branch.
You check the result in small **slices**, and the team opens draft pull
requests at the end. The code is in `agentic/`, one Rust program:
`devagentics`.

---

## Overview

```mermaid
flowchart TB
    accTitle: The pieces of devAgentics
    accDescr: You talk to the leader. The leader acts only through its tools, which change the task state. The dispatcher delivers orders to workers, who run code in the runner's containers and report back through their tool. The board and the devws page show the same state.

    you["You<br/>approve the plan, start and check slices"]
    leader["Leader<br/>Claude Code with no shell (or Codex, read-only)"]
    tools["Leader tools<br/>devagentics mcp: every rule enforced here"]
    state["Task state<br/>~/.devagentics/tasks/&lt;id&gt;/"]
    dispatcher["Dispatcher<br/>every second, inside the board"]
    workers["Workers<br/>devagentics worker-panel, one turn per message"]
    worker_tool["worker tool<br/>execute, checkpoint, check, report"]
    runner["Runner<br/>Docker, a snapshot, no network"]
    screens["Board and devws page<br/>what the team does, what needs you"]

    you --> leader
    leader --> tools
    tools --> state
    state --> dispatcher
    dispatcher -->|"orders, answers, nudges"| workers
    dispatcher -->|"Check your inbox and continue."| leader
    workers --> worker_tool
    worker_tool --> runner
    worker_tool --> state
    state --> screens
    screens -->|"start, verdicts, approvals"| you
```

Three layers, each with a role the others don't share:

| Layer | Who | What it does |
| --- | --- | --- |
| Decision | You | Approve the baseline and the changes that are yours, start slices, give verdicts, approve images, answer the questions only you can |
| Coordination | The leader | Plans, reads the code, starts agents, gives orders, diagnoses failures, accepts work, opens pull requests. It writes no code |
| Execution | The workers | Plan, write, review and build images, each in its own role, lane and container |

---

## Why this approach?

| Problem with a team of agents | What the design does |
| --- | --- |
| An agent with a shell can skip any rule | A Claude leader has no shell, editor or web; a Codex leader only a read-only sandbox. Every change goes through devAgentics's tools, and each tool checks the rules |
| A worker can read secrets or break the live project | Workers run in containers on a snapshot without `.env`, keys or data, with no network. The live project is never mounted |
| Two agents edit the same files | Each area of the code is a lane with its own worktree; an order lists the files it may change |
| A check that passed once is trusted forever | Evidence belongs to one order, one commit and one configuration; any change makes it stale |
| Work merges because its author said it was done | A report is verified by devAgentics, the merge candidate is checked, and an independent reviewer approves that exact revision |
| A failing step is retried until it passes by luck | Ordering it again needs a diagnosis; the same cause with the same approach is refused; then an expert, then you and the leader together |
| A wrong requirement is found after a whole milestone | Work is cut into slices you check in five minutes; a No reverts only that slice |
| The team's state lives in one session's head | Everything is in the task folder and the log; a new leader starts from a digest and a handoff |
| Agents eat the machine | New agents wait while it is busy, and agent programs run under resource limits |

---

## Directory structure

```text
agentic/
  Cargo.toml
  src/
    main.rs                 the CLI: every subcommand
    task.rs, state.rs       task.toml, state.json and its locked transactions
    execution.rs            the baseline: items, contracts, milestones, slices, revisions
    workflow.rs             application_workflow: the reviewed workflow's actions
    mcp.rs                  the leader's MCP server
    leader.rs, start.rs     the leader's program, handover, task start
    team.rs, orders.rs      starting and stopping agents; orders, reports, accept
    worker_tools.rs         the worker panel and the worker tool
    watch.rs                the dispatcher
    runner.rs               containers, snapshots, preflight, execute, checkpoint
    check_profiles.rs       named checks and their evidence
    reviews.rs              reviews bound to a revision
    integration.rs          merge candidates, merges, reverts
    failures.rs, pairing.rs failures, diagnosis, attempts, the expert, pairing
    milestones.rs, slices.rs  validation: milestones and the slices you check
    board*.rs               the board screen
    web*.rs, http.rs        the devws page
    devws.rs                the bridge to devws (the board and images also call tmux)
    providers/              one module per AI program
  roles/
    leader.md               the leader's rules, built into the program
    samples/                the other roles
    standards/              coding standards for agents
  docs/                     this documentation

~/.devagentics/
  roles/                    installed roles (yours win over the samples)
  tasks/<id>/
    task.toml               repos, lanes, checks, limits
    state.json              the plan, steps, orders, agents, evidence
    log.jsonl               every event, one line each
    lanes/<name>/           a worktree per lane
    checks/, candidate-checks/, milestone-checks/   check runs and their logs
    workers/<agent>/        each worker's turns and results

<repo>/.devagentics/history/<task>/   inside the project, committed on the task branch
  history.json              the accepted steps, in order
  plan.md                   the plan
  plans/                    the seniors' execution plans
```

Two folders share the name `.devagentics`. The one in your home is the
team's live state and never goes into git. The one in the project holds
only the history, so the work can go on from another machine.
[`STATE.md`](STATE.md) describes every file and field of both.

---

## The team

Roles are Markdown files with front matter: program, model, effort, group,
whether the role writes. The leader's is built in. `roles::provision_specialists`
installs the specialists from `agentic/roles/samples/` into
`~/.devagentics/roles/` (planner, code-reviewer, infra, expert and the floor
roles but the executor); `designer.md` and `executor.md` are samples you copy
yourself. A repo can add its own in `.devws/roles/`, which wins.

| Group | Role | Writes code? | What it is for |
| --- | --- | --- | --- |
| cto | `leader` | no | Plans with you, reads the code, finds why work fails, starts and stops agents, gives orders, accepts work |
| senior | `planner` | no | Interviews you, writes the baseline and each step's execution plan |
| senior | `code-reviewer` | no | Reviews a step's merge candidate independently |
| senior | `infra` | no | Diagnoses the runner, builds and tries images |
| senior | `designer` | no | Proposes design references for you to approve |
| senior | `expert` | yes | Takes over a step the floor failed 3 times, and fixes it at the root |
| floor | `executor`, `backend-data`, `frontend-ui`, `api-integration`, `documentation` | yes | Implement one step at a time, in one lane |

A senior that writes is refused unless it is the expert (`roles.rs`). Each
role names its program (Claude, Codex, OpenCode or Antigravity). In reviewed
tasks Antigravity is refused (it has no reviewed adapter), and Codex works
only when `task codex-reviewers` or `task codex-team` is on. When the
account is off, used up or refused, the next account on for the role's
group is tried. See [`LEADER.md`](LEADER.md) and [`WORKERS.md`](WORKERS.md).

Workers sit in two extra devws workspaces, `<session>-floor` and
`<session>-seniors`, four panes each. The leader and the board share the
main workspace.

---

## The principles

| Principle | What it means in practice | Where it is |
| --- | --- | --- |
| A rule is code, judgment is the model | Every rule is checked by the tool that would break it, never left to the prompt | `mcp.rs`, `workflow.rs`, `orders.rs` |
| Nothing writes before you approve | Until the plan is approved, only roles that don't write may start | `Team::spawn_agent` in `team.rs` |
| The leader changes things only through its tools | A Claude leader has no built-in tools, only devAgentics's, all pre-approved; a Codex leader reads in a read-only sandbox | `worker_tools::leader_arguments`, `worker_tools::codex_leader_arguments` |
| Work stays in its lane and files | `checkpoint` refuses files outside the order and changes to protected tests | `runner::checkpoint` |
| Sealed execution | A snapshot without secrets or data, no network, the live project never mounted | `runner.rs` |
| Evidence is exact | A result is bound to an order, a commit and a configuration | `check_profiles.rs` |
| Nothing merges unreviewed | Candidate checks pass and a reviewer approves that revision | `reviews.rs`, `integration.rs` |
| Failures are understood | A diagnosis before ordering again; the same cause and approach is refused | `failures.rs` |
| Wrong small, wrong cheap | You check each slice; a No reverts only its merges | `slices.rs`, `integration::revert_merges` |
| One source of truth | The task folder and its log; the board and the page read it, never their own copy | `task.rs`, `state.rs`, `log.rs` |
| Every refusal explains itself | A refusal names the item, the rule it breaks and what fixes it, and has a test on its wording | across the tools |
| The machine is the user's | New agents wait while it is busy; agent programs run under resource limits | `host_load.rs`, `config/tmuxinator/agent_limits.sh` |

New tasks use the **reviewed** workflow, which these pages describe. Tasks
from before it keep the **legacy** workflow (`Workflow::Legacy` in
`execution.rs`): interactive panes with their program's own tools, reports
through `devagentics report`, a host check command, and merging on accept
without a separate review.

### The principles by example

Each example below is what an agent really gets when it meets the rule.
The messages are copied from the code; the step, order and file names are
filled in with plausible values. A whole step, with real data, is in
[`TASK_FLOW.md`](TASK_FLOW.md#a-worked-example-one-step-start-to-finish).

**Nothing writes before you approve.** The leader tries to start a writer
before you approved the plan (`Team::spawn_agent_on` in `team.rs`):

```text
the plan is not approved: the user approves it (the leader calls approve_plan once they say yes, or `devagentics task approve main-2`); until then only roles that do not write may start
```

**The leader changes things only through its tools.** The start of a Claude
leader's `leader.args`, one argument per line (an empty argument is shown
as `""`): no built-in tools, only the task's MCP server
(`worker_tools::leader_arguments`):

```text
--restricted
--tools
""
--strict-mcp-config
--mcp-config
~/.devagentics/tasks/main-2/mcp.json
--setting-sources
""
--no-chrome
--permission-mode
dontAsk
--allowedTools
mcp__devagentics
```

**Work stays in its lane and files.** A worker whose order allows only
`apps/core/src/firmware.rs` also edited `apps/core/src/lib.rs`, then called
`checkpoint` (`runner::checkpoint`):

```text
checkpoint outside approved source scope: apps/core/src/lib.rs
```

**Evidence is exact.** A check result names the order, its revision, the
base and head commits, and the whole check configuration
(`checks/<run>/evidence.json`, trimmed). Any change to one of them makes it
stale:

```json
{"order": "o532", "revision": 0, "base": "6f10120a…", "head": "08ce3fde…",
 "configuration": "[{\"environments\":{…},\"checks\":{…}}]", "phases": [{"profile": "rust-test", "outcome": "passed", …}]}
```

**Nothing merges unreviewed.** The leader accepts a step whose candidate
has no review, or one that is not approved (`reviews::require_approval`):

```text
independent code review required before merge
review is not approved
```

**Failures are understood.** The leader orders a failed step again without
a diagnosis (`failures::resolve`):

```text
step core-firmware-info failed (ChangesRequested, order o524): Changes requested on r527 …. Find the cause before ordering it again, then give send_order a diagnosis {cause, evidence, change}. Find the cause of core-firmware-info before ordering it again: read_check_log o524, git_diff at=o524, read_file or search_code where it points, the review findings. Then send_order with a diagnosis {cause, evidence, change}; a re-check after stale evidence or the environment needs none and costs no attempt.
```

It fails again for the same cause, and the leader sends the same order to
the same agent (`failures::resolve`):

```text
step core-firmware-info failed again for ImplementationDefect after an order that already targeted it (Go back to the bounded read and make the hash getters say 'not computed' for a file over the limit, instead of hashing it whole.). The approach is the same: agent executor-32, the same contract, plan, files and targets. Change it (another agent, an amended contract or plan, other read or targets, or split the step), or close_step it, or escalate.
```

**The machine is the user's.** The leader starts an agent while the machine
is past its limits (`host_load::busy`):

```text
this machine is busy: load 2.3 per CPU (limit 1.5), 6% memory free (limit 10%). New agents wait until it has room: reuse an idle agent, stop one, or try again in a few minutes (task.toml [host] sets the limits)
```

---

## References

| File | Responsibility |
| --- | --- |
| [`../roles/leader.md`](../roles/leader.md) | The leader's rules |
| [`../src/main.rs`](../src/main.rs) | Every `devagentics` command |
| [`../src/state.rs`](../src/state.rs) | The task state and its fields |
| [`../src/execution.rs`](../src/execution.rs) | The baseline and its revisions |
| [`../src/mcp.rs`](../src/mcp.rs) | The leader's tools |
| [`../src/worker_tools.rs`](../src/worker_tools.rs) | The worker panel and tool, and how both programs are launched |
| [`TASK_FLOW.md`](TASK_FLOW.md) | A task from the workspace to the pull requests |
| [`LESSONS.md`](LESSONS.md) | Why the design looks like this |
