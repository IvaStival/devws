# devAgentics documentation

This folder explains how devAgentics works, one topic per file. devAgentics
runs a reviewed team of AI agents on a project, inside
[devws](../../README.md) workspaces: a leader that plans with you, workers
that write code in sealed containers, independent reviewers, and checks you
can trust. You validate the result in small slices.

These pages are for developers who change devAgentics. They describe the
system as it is, and cite the code for each part. [`usage.md`](usage.md) is
the user's reference: starting a team, the board, settings.
[`../roles/leader.md`](../roles/leader.md) is the source of the leader's
rules. Here is the **why** and the **how** of each piece.

---

## Start here

1. [`ARCHITECTURE.md`](ARCHITECTURE.md): the whole design on one page, the
   team and the principles.
1. [`TASK_FLOW.md`](TASK_FLOW.md): a task from the workspace to the pull
   requests.
1. [`LESSONS.md`](LESSONS.md): what broke in real runs, and what changed
   because of it. It teaches the most.

---

## By category

| Category | Page | What it answers |
| --- | --- | --- |
| Overview | [`ARCHITECTURE.md`](ARCHITECTURE.md) | What devAgentics is, who does what, which ideas hold the design up |
| Workflow | [`TASK_FLOW.md`](TASK_FLOW.md) | How a task goes from the workspace to merged work and pull requests |
| The leader | [`LEADER.md`](LEADER.md) | How the leader runs, its tools, who decides what |
| Workers | [`WORKERS.md`](WORKERS.md) | How a worker runs, its one tool, lanes, orders, questions |
| Coordination | [`DISPATCHER.md`](DISPATCHER.md) | What happens every second: delivery, nudges, lost agents, retries |
| Isolation and checks | [`RUNNER_AND_CHECKS.md`](RUNNER_AND_CHECKS.md) | Where code runs, what it can see, how a check becomes evidence |
| Quality and merge | [`REVIEW_AND_MERGE.md`](REVIEW_AND_MERGE.md) | How work is reviewed and merged, and what happens when it fails |
| Validation | [`VALIDATION.md`](VALIDATION.md) | Milestones, the slices you check, previews, pull requests |
| State | [`STATE.md`](STATE.md) | Where everything is kept, and how writers never collide |
| Screens | [`BOARD_AND_WEB.md`](BOARD_AND_WEB.md) | What the board and the devws page show, and where it comes from |
| Phone | [`TELEGRAM.md`](TELEGRAM.md) | Answering and following the teams from Telegram |
| Integration | [`INTEGRATION.md`](INTEGRATION.md) | How devAgentics drives devws and each AI program |
| Reference | [`CONFIGURATION.md`](CONFIGURATION.md), [`CLI.md`](CLI.md) | Every setting, every command |
| Development | [`TESTING.md`](TESTING.md), [`EXTENDING.md`](EXTENDING.md) | How it's tested; how to add a role, a program, a tool |
| Measurement | [`BENCH.md`](BENCH.md) | Measuring a run with `devagentics bench` |
| History | [`LESSONS.md`](LESSONS.md), [`KNOWN_LIMITS.md`](KNOWN_LIMITS.md) | What went wrong and what changed; what isn't verified yet |
| Terms | [`GLOSSARY.md`](GLOSSARY.md) | The words every page uses |

A visual tour of the same system: [`overview.html`](overview.html).

---

## Where the other documents live

| Folder or file | Content |
| --- | --- |
| [`usage.md`](usage.md) | Using a team: starting one, the board, settings, commands |
| [`../roles/leader.md`](../roles/leader.md) | The leader's rules, built into the program |
| [`../roles/samples/`](../roles/samples/) | The other roles, installed into `~/.devagentics/roles/` |
| [`../roles/standards/`](../roles/standards/) | The coding standards given to agents |
| [`../../docs/guide/agentic.md`](../../docs/guide/agentic.md) | The short user guide shown in devws's menu |
| [`../../specs/plans/`](../../specs/plans/) | Specs and plans, dated |

Plans live in `specs/plans/`, not here: this folder describes the system as
it is.

---

## How to maintain

1. Changed how something behaves (a tool, a rule, a state field)? Update its
   page in the same pull request.
1. `scripts/test_agentic_docs.sh` (run by `scripts/check.sh`) fails when a
   leader tool, a `devagentics` command, a `DEVAGENTICS_*` variable or a
   `task.toml` key is missing from its page, or a link here is broken.
1. Diagrams in Mermaid, long ones vertical (`flowchart TB`), so they read
   without scrolling sideways.
1. Cite code by file and function, never line numbers: lines move.
1. No emojis, tables with `| --- |`, only paths that exist.
