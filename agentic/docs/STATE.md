# Architecture: Task State

A team keeps everything it knows in files. There is no database and no
server.

- `~/.devagentics/` holds your roles and one folder per task.
- A task's folder holds its settings, its state, its log, its plans, and
  the folders of its checks, workers and lanes.
- The repo holds a copy of the team's history, so the work can go on from
  another machine.
- ai-memory holds the notes agents leave for each other.

Several programs change the same task at the same time: the leader's MCP
server, the dispatcher (`devagentics watch`), each worker's panel, and
`devagentics` commands. They never collide, because every change goes
through one locked transaction.

---

## Two folders named `.devagentics`

There are two, in two different places. Don't mix them up.

| | The task folder | The history in the repo |
| --- | --- | --- |
| Where | `~/.devagentics/tasks/<task>/`, in your **home** folder | `<repo>/.devagentics/history/<task>/`, **inside the project** |
| What it is | The team's live working state: everything this page lists | A small copy of the team's history |
| What it holds | Settings, state, log, locks, lanes, check runs, workers… | Only `history.json`, `plan.md` and `plans/` |
| In git? | No. It never leaves this machine | Yes. Committed on the task branch at each accepted step |
| What it's for | Running the team | Going on with the work from another machine |

```text
~/.devagentics/tasks/feat-system-observer/      in your home: the task folder
  task.toml  state.json  log.jsonl  ...         (all the files below)

~/Projects/app/.devagentics/history/feat-system-observer/   in the project
  history.json                                  the accepted steps, in order
  plan.md                                       the plan
  plans/                                        the seniors' execution plans
```

When you open the project in your editor, you see only the second one. To
see the task folder, open `~/.devagentics/tasks/<task>/`, or run
`devagentics task status <task>`. The history is described in
[The history in the repo](#the-history-in-the-repo).

### Which files a task has

Not every task folder has every file:

- **A legacy task** (created before reviews, like `feat-system-observer`)
  has only the basics: `task.toml`, `state.json`, `log.jsonl`, the locks,
  `leader.args`, `mcp.json`, `agents/`, `plan.md`, `plans/`, `lanes/` and
  `checks/`.
- **A reviewed task** (the default now, like `main-2`) also has the runner,
  review and worker folders: `workers/`, `candidate-checks/`,
  `review-candidates/`, `images/`…
- **Some folders appear only when a feature is used**: `previews/` when the
  team shows you a preview, `references/` when a designer shows images,
  `graphs/` when the code graph is on.

The table in [The task folder, file by file](#the-task-folder-file-by-file)
says when each one exists.

---

This page explains every file and folder, who writes it, who reads it, and
what is inside, with a short real example. In the examples, project names
are replaced by `app`, paths under your home folder are written `~`, and
secrets, ids and usage figures are placeholders. Words such as step, order,
lane and evidence are explained in [`GLOSSARY.md`](GLOSSARY.md).

---

## Overview

```mermaid
flowchart TB
    accTitle: Who reads and writes a task's state
    accDescr: The leader's MCP server, the dispatcher, the worker panels and the devagentics commands change a task only through Task::transaction, which holds state.lock, rewrites state.json atomically and appends to log.jsonl. Terminal effects also take control.lock, and one dispatcher per task holds watch.lock. Readers such as the board and the devws page take a shared lock. Accepted steps commit the history to the repo, and notes go to ai-memory.

    writers["Writers<br/>leader MCP server, dispatcher,<br/>worker panels, devagentics commands"]
    control["control.lock<br/>one effect at a time"]
    tx["Task::transaction<br/>state.lock, exclusive"]
    state["state.json<br/>the exact state"]
    log["log.jsonl<br/>what happened"]
    readers["Readers<br/>board, devws page, task status<br/>state.lock, shared"]
    watch["watch.lock<br/>one dispatcher per task"]
    folders["Task folders<br/>checks, workers, lanes, plans"]
    history["History in the repo<br/>.devagentics/history/&lt;task&gt;/"]
    memory["ai-memory<br/>project devagentics-tasks"]

    writers --> control
    control --> tx
    writers --> tx
    tx --> state
    tx --> log
    state --> readers
    log --> readers
    watch --> writers
    writers --> folders
    state -->|"after an accepted step"| history
    writers -->|"reports, decisions, handoffs"| memory
```

---

## Why this approach?

| Alternative | Problem | What the design does |
| --- | --- | --- |
| Keep the state in the leader's conversation | A compaction, a crash or a handover loses it | The state is in files. A new leader reads them |
| Let each program write its own file | Programs disagree on what is open | One `state.json`, changed only by `Task::transaction` |
| Write the file in place | A reader can see half a file | Write a temporary file beside it, then rename it |
| Rewrite the state on every look | Waiting readers read a big file again and again | A transaction that changed nothing writes nothing |
| Hold the lock while a check runs | Every other writer waits for minutes | Checks run without the lock, and are checked again before they are saved |
| Fail on an unknown field | An old program still running after an upgrade breaks, or drops new data | New fields have defaults, and unknown fields are kept as they are |
| Keep the history only on this machine | The work cannot go on elsewhere | Each accepted step commits the history to the task branch |
| Keep the state in ai-memory | Notes are short summaries, found by search | ai-memory keeps notes. The task folder keeps the exact state |

---

## The home folder, file by file

The home folder is `~/.devagentics`. Set `DEVAGENTICS_HOME` to use another
one (`Home::from_env` in `home.rs`).

```text
~/.devagentics/
  roles/            your roles
  opencode.toml     OpenCode switches (only once you set them)
  runner-slots/     one lock file per container slot
  web.log           errors of the devws page
  tasks/            one folder per task
  archive/          tasks put away with `devagentics task archive`
```

### roles/

This folder holds your roles: one Markdown file per role.

| | |
| --- | --- |
| Holds | A TOML header between `+++` lines (program, model, effort, group, `writes`), then the agent's instructions |
| Written by | You, or `devagentics role set`, which changes only the lines it sets |
| Read by | `Roles::load` in `roles.rs`, each time the board refreshes and each time an agent starts |
| Note | Only the leader is built in. A file named `leader.md` replaces it. A repo's `.devws/roles/` wins over this folder |

```text
+++
description = "Factory floor: does one step of a senior's plan in its worktree"
agent = "claude"
writes = true
group = "floor"
approvals = "auto"
+++
You are on the factory floor of an agent team…
```

### opencode.toml

This file holds the OpenCode switches for every task.

| | |
| --- | --- |
| Holds | `enabled` (the global switch), `account` (the devws account that runs opencode), and `[floor]`, `[senior]`, `[leader]`, each with `enabled` and `model` |
| Written by | The devws menu, through `OpencodeSettings::save` in `opencode.rs` |
| Read by | `OpencodeSettings::load`, when an agent starts and when the board refreshes |
| Missing file | Everything is off |
| Unknown keys | Refused |

No machine here has one yet. This is the shape the code writes:

```toml
enabled = true
account = "opencode"

[floor]
enabled = true
model = "<provider>/<model>"

[senior]
enabled = false

[leader]
enabled = false
```

### runner-slots/

This folder holds one empty file per container slot: `slot-0`, `slot-1`…

| | |
| --- | --- |
| Why | A busy machine would run too many containers at once, and checks would time out |
| How | Before a check starts a container, it locks a free slot file. It keeps the lock while the container runs. When no slot is free, it waits |
| How many | As many as the Docker daemon's CPUs and memory allow |
| Code | `runner.rs` (`free_slot`, `take_slot`) |

```text
runner-slots/
  slot-0  slot-1  slot-2  slot-3  slot-4
```

### web.log

This file holds the error output of the devws page.

| | |
| --- | --- |
| Written when | A board starts the page in the background (`web::start_in_background`). It is emptied at each start |
| Read by | You, when the page does not answer |

```text
devws page: http://127.0.0.1:13100
```

### tasks/

This folder holds one folder per task. A folder counts as a task only when
it has a `task.toml` (`Home::task_ids`).

---

## The task folder, file by file

A task's folder is `~/.devagentics/tasks/<id>/`.

- The id is the task branch made safe for a folder name (`task::slug`):
  `feat/login` becomes `feat-login`. A second task on the same branch gets
  `-2` (`main-2`).
- `Task::create` makes the folder with `task.toml` and an empty state.
- `Task::open` refuses a folder without `task.toml`.
- Most folders appear only when their feature is used. A legacy task (from
  before reviews) has only the first few files.

```text
~/.devagentics/tasks/main-2/
  task.toml  state.json  log.jsonl              settings, state, events
  state.lock  control.lock  watch.lock          locks (empty files)
  dispatcher.status  watch.log                  the dispatcher's last pass and its errors
  leader.args  mcp.json  agents/                how agents were started
  board-seen.json                               what you saw on the board
  plans/  plan.md                               plans
  lanes/  workers/                              worktrees and workers
  checks/  candidate-checks/                    check runs
  milestone-checks/  preflight-checks/
  review-candidates/  runner-probe/  images/  operations/
  references/  previews/  preview/              what you look at
  background/  graphs/  leader/                 optional features
```

| Path | In one line | When it exists |
| --- | --- | --- |
| [`task.toml`](#tasktoml) | The task's settings | Every task |
| [`state.json`](#statejson) | The exact state: plan, steps, orders, agents, evidence… | Every task |
| [`state.lock`](#statelock), [`control.lock`](#controllock), [`watch.lock`](#watchlock) | Locks | Every task (`control.lock` from its first locked effect) |
| `dispatcher.status`, `watch.log`, `dispatcher.stop` | The running dispatcher's pid, last pass time and last error, for the board; its error output; a request to stop it (`watch::stop`) | Once a dispatcher ran on its own |
| [`log.jsonl`](#logjsonl) | One line per event | Every task |
| [`plan.md`](#planmd), [`plans/`](#plansstepmd) | The legacy plan, and the seniors' execution plans | `plan.md`: legacy tasks. `plans/`: once a senior writes a plan |
| [`leader.args`](#leaderargs), [`mcp.json`](#mcpjson), [`agents/`](#agentsagentargs) | How the leader and each worker were started | Every task |
| [`board-seen.json`](#board-seenjson) | Which NEEDS YOU rows you opened or answered | Once you open a NEEDS YOU row |
| [`benchmark-telemetry`](#benchmark-telemetry-and-benchmark-telemetryjsonl) | Optional payload measurements | Only when you turn measuring on |
| [`lanes/`](#laneslane) | One git worktree per lane | Once the leader adds a lane |
| [`workers/`](#workersagent) | Each worker's files and snapshot | Reviewed tasks |
| [`checks/`](#checksrun) and the other `*-checks/` | Check runs and their logs | `checks/`: every task that ran a check. The others: reviewed tasks |
| [`review-candidates/`](#review-candidatesreview-n) | What a reviewer reads | Reviewed tasks |
| [`runner-probe/`](#runner-probelane-main-or-check), [`images/`](#imagesname), [`operations/`](#operationsorderlock) | Runner probes, lane images, per-order locks | Reviewed tasks |
| [`references/`](#referencesstepround-and-referencesuser), [`previews/`](#previewsid), [`preview/`](#preview) | Images and previews for you | Only when the team shows you images or a preview |
| [`background/`](#backgroundkeylog), [`graphs/`](#graphsrepotree), [`leader/`](#leader) | Background runs, code graphs, an OpenCode leader | Only when used |

### task.toml

This file holds the task's settings.

| | |
| --- | --- |
| Type | `TaskConfig` in `task.rs` |
| Written when | The task is created (`Task::create`), and when a repo, a lane or a check profile is added (`Task::write_config`) |
| Read by | `Task::config`, in almost every operation |
| Old files | A missing key gets its default, so an old file still loads |
| Full reference | [`CONFIGURATION.md`](CONFIGURATION.md). `scripts/test_agentic_docs.sh` fails when a key is missing there |

Every key:

| Key | Default | What it does |
| --- | --- | --- |
| `id` | required | The task id. Also the folder name |
| `branch` | required | The task branch. Accepted work merges into it |
| `workspace` | required | The devws session of the leader's workspace |
| `max_agents` | 3 | How many agents may run at once. Writers and read-only agents each get this many places (`State::live_agents`) |
| `max_attempts` | 5 | How many orders a step gets. A review that asks for changes counts too. Then devAgentics waits and gives one more try. Then the step is exhausted |
| `max_seats` | 2 | How many writers one lane may have at once. Each gets its own seat (`lanes::seat`) |
| `idle_close_minutes` | 30 | Minutes an agent may sit with nothing open before it is closed (`idle.rs`). 0 never closes it |
| `routing` | `on` | `on` routes items by risk. `off` gives every item at least the standard review (`execution::RoutingMode`) |
| `[host]` `load_per_cpu` | 1.5 | Load per CPU above which new agents wait (`host_load::HostLimits`) |
| `[host]` `memory_free_percent` | 10.0 | Free memory, in percent, below which new agents wait |
| `[budget]` `max_tokens` | none | The most the team may process. At 80% the leader is told. At 100% the task pauses |
| `[budget]` `max_hours` | none | The most hours since the task started. Same rule |
| `[[repos]]` | none | Each repo: `name`, `worktree`, and `check` (the legacy done-command) |
| `[[lanes]]` | none | Each lane: `name`, `repo`, `globs` (its files), `branch` (`<task branch>--<lane>`), `worktree` |
| `[check_profiles.<repo>]` | none | The named checks of a repo. See below |

`[check_profiles.<repo>]` holds:

| Key | What it does |
| --- | --- |
| `environments.<name>` | Environment variables for checks: `values`, and `sources` (variables copied from your environment) |
| `checks.<name>` | One named check: `command`, `environment`, `timeout_seconds` (900 by default), `requires`, `test_evidence` (the check must write a test count) |
| `selected` | The checks an order runs by default |
| `candidate` | The checks run on each merge candidate, before review |
| `system` | The checks that start the application and test it, run at each milestone |
| `lanes.<lane>.<name>` | A lane's own command for a check name |

See [`RUNNER_AND_CHECKS.md`](RUNNER_AND_CHECKS.md) for how checks run.

`[budget]` is left out of the file when it is empty, and refuses unknown
keys. `references_port` is an old key: it is still read, so old files load,
but never written.

```toml
id = "main-2"
branch = "main"
workspace = "dev-app-team"
max_agents = 3
max_attempts = 5
max_seats = 2
idle_close_minutes = 30
routing = "on"

[check_profiles.app]
selected = ["host-container", "py-tests"]
candidate = ["host-container", "py-tests"]

[check_profiles.app.checks.actions-unit]
command = "bash -c 'cd test && python3 -B test_actions.py'"
environment = "default"
timeout_seconds = 300
requires = []
test_evidence = true

[[repos]]
name = "app"
worktree = "~/Projects/app"

[[lanes]]
name = "design"
repo = "app"
globs = ["design/**"]
branch = "main--design"
worktree = "~/.devagentics/tasks/main-2/lanes/design"
```

### state.json

This file holds everything that changes while the task runs.

| | |
| --- | --- |
| Type | `State` in `state.rs` |
| Written by | Only `Task::transaction`. It writes a temporary file, then renames it. It writes nothing when nothing changed |
| Read by | `Task::state`: the leader's tools, the dispatcher, the worker panels, the board, the devws page, `devagentics task status` |
| Old files | Every field has a default, so an old state still loads |
| Size | It grows with the task. A long task's state can reach several megabytes |

The fields fall into groups. Each group below has a table and a real
example.

#### Plan

| Field | What it holds |
| --- | --- |
| `approved` | `true` once you approved the plan. Agents that write may start only then |
| `workflow` | `legacy` or `reviewed` (`execution::Workflow`) |
| `application` | The approved plan, called the baseline: `revision`, `goal`, `non_goals`, `decisions`, `scopes`, `items` (each item's contract), `milestones`, `interfaces`, `check_configuration`, `confirmed_revision`, `approved_revision` |
| `application_proposal` | A plan or change waiting for approval |
| `application_revisions` | Each past change: the `previous` plan, the `reason`, the items it `affected` |
| `plans` | Which steps have a senior's execution plan, and who wrote it. The text is in `plans/<step>.md` |

```json
"workflow": "reviewed",
"approved": true,
"application": { "revision": 36, "goal": "Two companion apps…", "items": { "…": "…" } },
"plans": [{ "step": "infra-shellcheck-image", "author": "infra-6" }]
```

#### Steps and orders

A step is an item being worked. An order is one instruction to one agent
for one step.

| Field | What it holds |
| --- | --- |
| `steps` | Each step: `id`, `title`, `status`, `attempts`, `spec` (left out when none), `review_since` (when it started waiting for the leader) |
| `orders` | Each order: `step`, `agent`, `text`, `allowed` and `forbidden` files, `check`, `base` commit, `status` (`open` or `closed`), `delivered`, `stalled`, `plan`, `read`, `targets` |
| `amendments` | Each time an open order got more files: `order`, `revision`, `allowed`, `reason`, `source` |
| `order_revisions` | The revision of each amended order. Absent means 0 |
| `order_profiles` | The checks chosen for each order when it was given |
| `contract_bindings` | The item contract each order was given. A review checks it did not change |
| `reset_orders` | Orders whose work was left behind when a seat was reset (`lanes::reset_seat`). Left out when empty |
| `reminded_reviews` | Steps the leader was reminded it left waiting, and since when |
| `questions` | A worker's question about its order: `id`, `from`, `to` (an agent or `leader`), `order`, `text`, `answer` |

A step's `status` is one of `ordered`, `reported`, `failed`, `blocked`,
`rejected`, `accepted`, `closed`, `exhausted`. See
[`TASK_FLOW.md`](TASK_FLOW.md).

```json
"steps": [{
  "id": "infra-shellcheck-image",
  "title": "Runner image with shellcheck for the desktop-tools lane",
  "status": "closed",
  "attempts": 1,
  "spec": "1.0.0"
}],
"orders": [{
  "id": "o82", "step": "core-skeleton", "agent": "executor-7",
  "text": "Create apps/core/src/lib.rs containing only the crate doc comment…",
  "allowed": ["apps/core/src/lib.rs"], "forbidden": [], "check": null,
  "base": "9e831de…", "status": "closed", "delivered": true, "stalled": false,
  "plan": null, "read": [], "targets": ["apps/core/src/lib.rs"]
}],
"amendments": [{
  "order": "o545", "revision": 1,
  "allowed": ["apps/core/tests/component_tests.rs"],
  "reason": "q551 option (a): only that test may change.",
  "source": "leader MCP"
}],
"order_profiles": { "o98": ["py-syntax"] },
"questions": [{
  "id": "q581", "from": "executor-42", "to": "leader", "order": "o579",
  "text": "Order o579 names step core-poll-until, but plan_read reports it has no execution plan.",
  "answer": "Confirmed… Hold implementation until I accept that plan."
}]
```

#### Evidence, reviews and merges

Evidence is a check result tied to one order, one commit and one set of
checks. It goes stale when any of them changes.

| Field | What it holds |
| --- | --- |
| `check_evidence` | Each order's latest check: `order`, `revision`, `base`, `head`, `configuration` (the checks as text), `run` (its `evidence.json`), `phases` |
| `candidate_evidence` | Each merge candidate's checks, by git tree: `repo`, `source`, `target`, `tree`, `configuration`, `phases` |
| `reviews` | Each review: `id`, `order`, `author`, `reviewer`, the plan and order revisions, `base`, `source`, `target`, evidence hashes, the `candidate`, `verdict`, `findings`, `summary` |
| `integrations` | For each step, its merge: `review`, `repo`, `candidate`, `merged`, `accepted` |
| `merges` | Every merge into the task branch, oldest first. A slice's No reverts them |
| `milestone_evidence` | Each milestone's check on the merged code: `baseline`, `version`, the `milestone` as checked, its results |
| `milestone_unverified` | What each milestone's checks did not cover, written by the leader |
| `environment_preflight` | For each item, its last environment check: `fingerprint` and `failure` |
| `timing` | Time spent per kind of work, and how far the log was read (see [Telemetry and timing](#telemetry-and-timing)) |

```json
"reviews": [{
  "id": "r840", "order": "o837", "author": "executor-58",
  "reviewer": "code-reviewer-54", "baseline_revision": 36, "order_revision": 0,
  "base": "dc3f846…", "source": "dc3f846…", "target": "8572574…",
  "candidate": { "source": "dc3f846…", "target": "8572574…",
                 "tree": "7909606…", "commit": "2cc6a19…" },
  "verdict": "approved", "findings": [],
  "summary": "Approve r840. No blocking findings…"
}],
"integrations": { "proxy-action-tests": {
  "step": "proxy-action-tests", "review": "r291", "repo": "app",
  "candidate": { "source": "9d99c84…", "target": "f5b182d…",
                 "tree": "70db3a6…", "commit": "f5c9535…" },
  "merged": true, "accepted": true
}},
"environment_preflight": { "proxy-action-tests": {
  "fingerprint": "7fbeafa…", "failure": null
}}
```

One finding inside a review:

```json
{ "file": "design/previews/capture.mjs", "line": 1, "severity": "info",
  "blocking": false, "rationale": "Acceptance says 'nothing committed'…",
  "resolution": null, "category": null }
```

#### Slices

A slice is a small part of the plan you check yourself in about five
minutes.

| Field | What it holds |
| --- | --- |
| `validated_slices` | `true` when the plan is worked in slices |
| `publish` | `true` (a new task) when devAgentics pushes and updates the draft pull request itself: `open_prs` needs no approval and a slice's Yes publishes (`devagentics task publish`) |
| `leader_approves` | `true` while the leader settles in the user's place what would wait for them (`devagentics task leader-approves`). Left out when `false` |
| `approvals` | What the leader decided in the user's place (`approvals::Approval`): `id` (`a1`…), `kind` (`slice`, `slice_start`, `permission`, `revision`, `question`), `title`, `decision`, `reason`, `evidence`, `at`, the value it replaced (`before`), and `checked` once the user said OK or Undo |
| `leader_expert_tries` | Steps the leader already gave the expert's 2 extra attempts, past the floor's |
| `publish_again` | A Yes came during a background publish: it publishes once more when that one ends. Left out when `false` |
| `slices` | Each slice's run (`slices::Record`): see below |

| Slice field | What it holds |
| --- | --- |
| `round` | Which try this is. A No starts a new round |
| `start` | How you started it: `choice` (`grill`, `note` or `go`), your `note`, `at` |
| `questions` | The leader's questions: `id`, `question`, `recommendation`, your `answer` |
| `grilled_at`, `first_order_at`, `card_at` | When the questions were answered, the first order went out, and the check card reached you |
| `verdicts` | Your answers: `verdict` (`yes`, `change` or `no`), `note`, `at`, `round`, `waited` (seconds), `reverted` (merge commits a No undid) |

No task here has run slices yet. A record looks like this:

```json
"slices": { "s1": {
  "round": 1,
  "start": { "choice": "grill", "at": 1796000000 },
  "questions": [{ "id": "g1", "question": "…", "recommendation": "…", "answer": "…" }],
  "grilled_at": 1796000100, "first_order_at": 1796000200, "card_at": 1796003000,
  "verdicts": [{ "verdict": "yes", "at": 1796003300, "round": 1, "waited": 300 }]
}}
```

#### Failures and attempts

| Field | What it holds |
| --- | --- |
| `step_failures` | Why each step failed, oldest first: `at`, `order`, `kind`, `summary`, the leader's `diagnosis`, and `resolved_by` (the order that followed) |
| `attempt_limits` | Steps you allowed more attempts than `max_attempts` |
| `step_retries` | Steps that used every attempt: their one extra try is `waiting` (until a time) or `granted` |
| `diagnosis_waivers` | Steps you allowed to fail again for the same cause, once |

A failure `kind` says what went wrong (`failures::FailureKind`):
`check_failed`, `changes_requested`, `check_timeout`, `integration_failed`,
`review_blocked`, `agent_blocked`, `leader_rejected`, `check_environment`,
`stale_evidence`, `agent_stopped`, and a few more. A `diagnosis` has a
`cause`, the `evidence`, the `change` the next order makes, and after a
repeat the shared `premise`.

```json
"step_failures": { "apps-bootstrap": [{
  "at": 1796337915, "order": "o227", "kind": "changes_requested",
  "summary": "Acceptance lines 1 and 2 hold… Acceptance line 3 fails.",
  "diagnosis": { "cause": "plan_defect",
                 "evidence": "Review r233 (blocking): …",
                 "change": "Each member now declares every crate the items will use from it…" },
  "resolved_by": "o236"
}]}
```

#### The leader

| Field | What it holds |
| --- | --- |
| `leader_agent` | The devws account the leader runs on now. Empty means its role's |
| `leader_pick` | The account you picked when the team opened |
| `leader_switch` | A move to the leader's other program that was asked for, and why |
| `leader_restart` | `true` when that move is a restart on the same account. Left out when false |
| `leader_switch_now` | `true` when you asked: the move happens at once. Left out when false |
| `leader_handoff` | The handoff note asked for before a move: `asked_at`, and `saved` |
| `leader_nudged` | The newest message the leader was nudged about |
| `leader_wait` | `no`, `asked` or `shown`: the leader asked you something and waits |
| `leader_cli` | `true` when the leader reads through `devagentics leader-read` instead of MCP (`devagentics task leader-cli`). Left out when false |

```json
"leader_agent": "claude",
"leader_pick": "claude",
"leader_switch": null,
"leader_handoff": null,
"leader_nudged": 843,
"leader_wait": "no"
```

#### Accounts

| Field | What it holds |
| --- | --- |
| `disabled_accounts` | Accounts you turned off for this task on the board |
| `disabled_group_accounts` | Accounts you turned off for one group (`cto`, `senior`, `floor`) |
| `group_models` | The model you picked for a group on an account |
| `account_holds` | Accounts a provider refused, held back `until` a time, with the `reason` |
| `restart_on_next_account` | Workers refused that way. The dispatcher restarts them on their next account |
| `usage_limit_approval` | Your answer to starting workers past the usage threshold: `not_requested`, `pending`, `approved` or `denied` |
| `usage_limit_blocks` | The accounts and usage windows that blocked the last start |

```json
"disabled_accounts": ["<account>"],
"disabled_group_accounts": { "cto": ["<account>"] },
"group_models": {},
"account_holds": {},
"usage_limit_approval": "denied",
"usage_limit_blocks": [{ "account": "<account>", "week_percent": 0, "five_hour_percent": 0 }]
```

#### Workers and the runner

| Field | What it holds |
| --- | --- |
| `agents` | Each agent: `id`, `role`, `agent` (the devws account), `repo`, `session`, `pane`, `writes`, `group`, `lane`, `seat`, `live`, `unavailable`, `ready`, `lost`, `usage` (kept once it stops), `shows_references`, `paired` |
| `worker_launches` | How each worker started: its `role`, the `candidates` it could start on, `next`, the one `selected`, `failures`, `blocked_accounts`, `percentage_blocks` |
| `queue` | Messages waiting to be given to an agent or the leader: `id`, `to`, `text`, `order` |
| `message_created` | When each waiting message was made |
| `worker_turns` | The message each worker is working on right now |
| `worker_sessions` | The conversation id of each worker, for programs that resume one (Codex, OpenCode as `opencode/<worker>`) |
| `next_id` | The last number given to an agent, order, review, question or message |
| `recovery` | Interrupts written down before they happen, so a crash can be recovered (`recovery.rs`) |
| `runner` | The runner settings: `image`, `source_paths`, `protected_paths`, `timeout_seconds`, `docker_host`, `image_mounts`, `memory_mb`, `cpus`, and each lane's image |
| `runner_workspaces` | Each worker's snapshot: `snapshot`, `source`, `base`, the hash of each file at the start (`original`), `executable`, `readonly`, `order` |
| `runner_identities` | Each worker's identity file |
| `background_runs` | The leader's long jobs running in the background: `what`, `started_at`, `pid`, `waits_for` |
| `permissions` | Leader calls that need your yes: `id`, `tool`, `arguments`, `effect` (`system`, `external`, `destructive`), `status` (`pending`, `authorized`, `denied`, `consumed`), `asked_at` |

```json
"agents": [{
  "id": "executor-58", "role": "executor", "agent": "claude",
  "repo": "app", "session": "dev-app", "pane": "%374",
  "writes": true, "group": "floor", "lane": "desktop-tools", "seat": 1,
  "live": false, "unavailable": false, "ready": true, "lost": false,
  "usage": null
}],
"worker_launches": { "executor-1": {
  "role": { "name": "executor", "agent": "claude", "…": "…" },
  "candidates": ["…"], "next": 1,
  "selected": { "agent": "claude", "model": "sonnet", "effort": null,
                "approvals": "auto", "sandbox": null },
  "failures": [], "blocked_accounts": [], "percentage_blocks": []
}},
"queue": [{ "id": 844, "to": "executor-32",
            "text": "ANSWER to q558 from leader: …", "order": null }],
"worker_sessions": { "planner-8": "<session id>" },
"runner_identities": { "code-reviewer-33":
  "~/.devagentics/tasks/main-2/workers/code-reviewer-33/identity-91daa9c9f227" },
"permissions": [{ "id": "p818", "tool": "open_prs", "arguments": {},
                  "effect": "external", "status": "consumed" }],
"next_id": 844
```

#### Switches

| Field | What it holds |
| --- | --- |
| `paused` | `true` while the task is paused: nothing new is delivered or started |
| `codex_reviewers` | Codex may run the read-only reviewers (`devagentics task codex-reviewers`) |
| `codex_team` | The whole team, leader included, may run on Codex (`devagentics task codex-team`) |
| `compact_at` | When agents compact their conversation, as a share of the context (`devagentics task compact-at`). Left out when not set |
| `graph_enabled` | The code graph is on for this task (`devagentics task graph`) |

```json
"paused": false, "codex_reviewers": true, "codex_team": true, "graph_enabled": false
```

#### What you look at

| Field | What it holds |
| --- | --- |
| `preview` | The running application the team started for you |
| `references` | The designers' image rounds: `step`, `agent`, `round`, `status`, `items` (`id`, `file`, `kind`, `note`, your `verdict`) |
| `user_references` | Images you gave the designers |
| `user_references_given` | How many images you ever gave, so a new one never reuses an id |
| `previews` | Screenshot sets of finished work: `id`, `step`, `agent`, `captured_at`, `summary`, `items` (`id`, `file`, `kind`, `caption`), your notes. Left out when empty |

```json
"references": [{
  "step": "desktop-design-r2", "agent": "leader", "round": 5, "status": "approved",
  "items": [{ "id": "r1", "file": "r1.png", "kind": "png",
              "note": "Display test now uses the real face…", "verdict": "approved" }]
}],
"previews": [{
  "id": "P4", "step": "previews-desktop-r2", "agent": "executor-55",
  "captured_at": 1796599314,
  "summary": "Desktop UI after the layout fixes…",
  "items": [{ "id": "p1", "file": "p1.png", "kind": "png",
              "caption": "Component tests, top, 1024x700" }]
}]
```

#### Unknown fields

| Field | What it holds |
| --- | --- |
| `newer_fields` | Every field this program does not know, kept as it is (`#[serde(flatten)]`) |

Why: after an upgrade, an old program and a new one may save the same file.
Without this, the old one would delete what the new one added.

A real state still has `"expert_allowed": {}`, a field no current program
knows. It is kept and written back unchanged.

### state.lock

An empty file used as a lock.

| | |
| --- | --- |
| Exclusive | `Task::transaction`, for the whole read, change and write |
| Shared | `Task::state`, so a reader sees a whole file. It creates the file when missing |

See [Transactions and locks](#transactions-and-locks).

### control.lock

An empty file used as a lock. It makes effects happen one at a time.

| | |
| --- | --- |
| Taken by | `Task::control_lock`: `Dispatcher::tick`, `Team::add_repo`, `Team::set_check`, `Team::spawn_agent_on`, `Team::pause_mode`, `Team::resume_from`, `Team::set_usage_limit_approval`, `leader::hand_over`, and when checks, reviews, merges and slices are saved |
| Order | Always taken before `state.lock`, never inside it |
| Why | Pause must wait for an effect already started, and two launches must not race |

### watch.lock

An empty file used as a lock. Only one dispatcher may run per task.

| | |
| --- | --- |
| Taken by | `watch::lock`, when `devagentics watch` starts (a board starts one in the background when the lock is free) |
| If taken | A board shows the team and the dispatcher's status; a second `watch` is refused |
| Released | When the program ends |

### log.jsonl

This file holds one line per event, oldest first. It is never rewritten,
only appended to.

| | |
| --- | --- |
| Line | `log::Entry`: `at` (seconds since 1970), `kind`, `agent` and `step` when they apply, `text` |
| Written by | Only devAgentics, through `Tx::log`, in the same transaction as the change it describes. A failed change logs nothing |
| Read by | `Task::log_lines`, the board's Activity view, `devagentics watch` (printed by `watch::format_line`), `performance::update`, `notes::digest` |

| Kind | Written when |
| --- | --- |
| `start` | A task starts, or loads its history |
| `order` | An order is given |
| `report` | A worker reports |
| `check` | A check runs |
| `review` | A review is asked or given, or you change a switch |
| `plan` | A plan is written |
| `approve` | Something is approved |
| `spawn` | An agent starts |
| `stop` | An agent stops, or old workers are cleaned up |
| `pause` | The task pauses or resumes |
| `repo` | A repo, a reference repo or a lane is added or changed |
| `delivered` | A message reaches an agent |
| `lost` | An agent's pane goes, or it stops without reporting |
| `escalate` | The leader asks you something |
| `pr` | Pull requests open |
| `question` | A worker asks a question |
| `answer` | A question is answered |
| `leader` | The leader's program is chosen or changes |
| `memory` | A note is saved in ai-memory, or saving fails |
| `budget` | The team nears or reaches its budget |
| `team` | A leader messages another team's leader (`reference_repos::message`) |
| `user` | The leader's words for the user (`tell_user`), which Telegram sends to their phone |

```json
{"at": 1796258923, "kind": "spawn", "agent": "planner-1", "text": "planner in app on claude / default model"}
{"at": 1796258945, "kind": "delivered", "agent": "planner-1", "text": "queued message claimed by managed worker turn"}
{"at": 1796322456, "kind": "repo", "text": "lane design of app (design/**) at ~/.devagentics/tasks/main-2/lanes/design"}
{"at": 1796334959, "kind": "answer", "agent": "leader", "text": "q165 to executor-15: ok to all six, with two precisions: …"}
```

### plan.md

This file holds the plan of a legacy task.

| | |
| --- | --- |
| Written when | An agent writes the plan before you approve it (`plans::store`, `Team::write_plan`). A new plan must be approved again |
| Read by | The board, `history::save` |
| Reviewed tasks | They have no `plan.md`. Their plan is `application` in `state.json` |

```markdown
# Plan: Easy-to-read event flow drawing (web dashboard)

## Context
…
```

### plans/<step>.md

This folder holds the seniors' execution plans: one file per step.

| | |
| --- | --- |
| Written when | A senior with an open order on the step saves its plan (`plans::store_execution`). The step and author go into `state.plans` |
| Approved when | The leader accepts that step |
| Extra | When you approved designer images for the step, they are added at the end, so the floor and the reviewers see them |
| Read by | Workers, through `plans::worker_view`: `full`, `outline` (headings), `excerpt` (some lines) or `section` (one heading). `plans::read` gives the whole text |

```markdown
# i1 — Runner image: host tests + Rust toolchain

## Image

- **ID:** `sha256:d82ca2d…` (tag `devws-runner/app:host`, arm64)
- **image_mounts:** none.
```

### leader.args

This file holds the leader program's arguments, separated by NUL
characters (shown as `␀`).

| | |
| --- | --- |
| Holds | Permission flags, the MCP configuration, the model and effort, then the first prompt: the leader's instructions |
| Written when | The task starts, and at each leader handover (`start::write_leader_args`, `leader::hand_over`) |
| Read by | devws, which starts the leader's program with it |

```text
--restricted␀--tools␀␀--strict-mcp-config␀--mcp-config␀~/.devagentics/tasks/main-2/mcp.json␀
--permission-mode␀dontAsk␀--allowedTools␀mcp__devagentics␀--model␀<model>␀--effort␀medium␀
You are the leader of an agent team: its CTO. …
```

### mcp.json

This file tells the leader's program where its tools are: one MCP server,
`devagentics mcp <task>`.

| | |
| --- | --- |
| Written with | `leader.args` (`start::write_leader_args`, `agent_args.rs`) |
| Read by | The leader's program |

```json
{
  "mcpServers": {
    "devagentics": {
      "alwaysLoad": true,
      "args": ["mcp", "main-2"],
      "command": "~/.cargo/bin/devagentics"
    }
  }
}
```

### agents/<agent>.args

This folder holds how each worker was started: one file per worker,
NUL-separated.

| | |
| --- | --- |
| Holds | For a managed worker: its panel command, the task, the agent, and its identity file |
| Written when | A worker starts (`Team::launch` in `team.rs`) |
| Read by | devws, which starts the worker's pane with it |

```text
--devagentics-worker␀~/.cargo/bin/devagentics␀main-2␀code-reviewer-1␀--identity␀
~/.devagentics/tasks/main-2/workers/code-reviewer-1/identity-5823db8051c2␀
```

### board-seen.json

This file holds which NEEDS YOU rows you already opened or answered on the
board.

| | |
| --- | --- |
| Holds | `opened` and `told`: lists of keys. A key is the row id plus a hash of the row's text, so a changed row counts as new |
| Written when | You open a row's details, or write to the leader from it (`seen::Marks`) |
| Read by | The board, to grey opened rows and mark answered ones (`Marks::apply`) |

See [`BOARD_AND_WEB.md`](BOARD_AND_WEB.md).

```json
{"opened":["approval:32#9c4a8d64992f4826","leader-asks#2d0cecf0048dab1a"],
 "told":["leader-asks#2d0cecf0048dab1a"]}
```

### benchmark-telemetry and benchmark-telemetry.jsonl

These files measure a benchmark run. They are optional.

| | |
| --- | --- |
| `benchmark-telemetry` | An empty file you create. While it exists, recording is on (`telemetry::start`) |
| `benchmark-telemetry.jsonl` | One line per MCP call, leader read and worker turn: sizes, counts, durations. Never the prompts, arguments or answers. Only you can read it (mode 600) |
| Written by | `telemetry::record`, `telemetry::mcp`, `telemetry::cli` |
| Read by | `devagentics bench` (`telemetry::summary`) |

No task here has one. A line looks like this:

```json
{"version":1,"kind":"mcp","at":1796000000,"agent":"leader","operation":"task_status","request_bytes":0,"response_bytes":0,"content_bytes":0,"failed":false,"duration_ms":0}
```

### lanes/<lane>/

This folder holds one git worktree per lane. A lane is an area of the code
with its own branch.

| | |
| --- | --- |
| Branch | `<task branch>--<lane>`. A second seat is `lanes/<lane>.<n>/` on `<lane branch>.<n>` |
| Created by | `lanes::add`; seats by `lanes::seat` |
| Changed by | `lanes::catch_up` (catches up with the task branch before an order), `runner::checkpoint` (commits a worker's allowed files) |
| Read by | The merge candidate, built from the lane |

```text
lanes/design/
  .git           gitdir: ~/Projects/app/.git/worktrees/design
  .devagentics/  apps/  design/  docs/  scripts/  …
```

### workers/<agent>/

This folder holds one worker's files.

| Entry | What it is | Code |
| --- | --- | --- |
| `control/turns.jsonl` | Everything the worker's program printed, one JSON event per line | `worker_tools::panel` |
| `control/mcp.json` | The worker's one tool: `devagentics worker-mcp <task> <agent> --identity <file>` | `worker_tools.rs` |
| `identity-<nonce>` | A secret that proves a tool call comes from this worker's session. Never share it | `runner::prepare` |
| `source-<nonce>/` | The worker's snapshot: a copy of the project without secrets, data and protected files | `runner.rs` |
| `scratch/` | Drafts, such as a designer's images | `references.rs` |
| `results/<identity>/` | Saved command output, within a size budget, guarded by `capture.lock` | `runner.rs` |
| `usage.jsonl` | One line per managed turn: `at`, the `order` or `review` it served, `program`, `model`, `input`, `cache`, `output` tokens. Read by `task report` | `usage_ledger.rs` |

Snapshots and scratch folders are removed when a worker stops, and when a
dispatcher starts (`runner::prune_at_start`). A worker that cannot run again
also loses `control/opencode-isolated/`, its private OpenCode runtime (about
180 MB); its turns and results stay.

```text
workers/executor-1/
  identity-3af75023fcdc
  control/mcp.json
  control/turns.jsonl
```

One line of `turns.jsonl`, trimmed:

```json
{"type":"system","subtype":"init","cwd":"~/.devagentics/tasks/main-2/workers/executor-1/control","session_id":"<session id>","tools":["mcp__devagentics_worker__worker"],"model":"<model>","permissionMode":"dontAsk"}
```

Check runs get worker folders too. They hold only an identity, and a
snapshot while they run:

| Folder | For |
| --- | --- |
| `workers/candidate-<tree>/` | A merge candidate's checks (`integration.rs`) |
| `workers/milestone-<id>-<nanos>-<repo>/` | A milestone's checks (`milestones::validate`) |
| `workers/preflight-<fingerprint>/` | An environment preflight (`runner::preflight`) |

### checks/<run>/

This folder holds one check run of an order. Its name is
`<order>-<nanoseconds>-<process id>`.

| Entry | What it is |
| --- | --- |
| `evidence.json` | The result: `order`, `revision`, `base`, `head`, `configuration`, `run`, and one `phase` per check (`profile`, `outcome`, `exit_code`, `seconds`, `diagnostic`, `log`) |
| `phase-<n>.log` | The output of check number n |
| `results-<n>/` | A folder the container sees as `/artifacts`. A check that counts tests writes `DEVAGENTICS_RESULT` (`/artifacts/result.json`) there |

| | |
| --- | --- |
| Written by | `check_profiles.rs` |
| Saved to the state | Only when the run is still current: then it becomes `state.check_evidence` |
| Read by | The leader (`read_check_log`), reviewers, the board |

```text
checks/o837-1796607780179432000-2687/
  evidence.json  phase-0.log  results-0/
```

```json
{
  "order": "o837", "revision": 0,
  "base": "dc3f846…", "head": "dc3f846…",
  "configuration": "[{\"environments\":…",
  "run": "~/.devagentics/tasks/main-2/checks/o837-…/evidence.json",
  "phases": [{ "profile": "dev-launcher-suite", "outcome": "passed",
               "exit_code": 0, "seconds": 14,
               "diagnostic": "Named check passed in source-only, non-networked container",
               "log": "~/.devagentics/tasks/main-2/checks/o837-…/phase-0.log" }]
}
```

### candidate-checks/<tree>-<nanos>/

This folder holds the checks of one merge candidate: a lane's work merged
with the task branch, checked on the whole suite before review.

| | |
| --- | --- |
| Holds | `evidence.json`, `phase-<n>.log`, `results-<n>/`, and a `source` checkout while it runs |
| Written by | `integration.rs` |
| Saved to the state | `state.candidate_evidence`, by git tree |

```text
candidate-checks/1c9e…-1796…/
  evidence.json  phase-0.log  phase-1.log  results-0/  results-1/
```

### milestone-checks/<id>-<nanos>/

This folder holds a milestone's checks on the merged code, including the
checks that start the application.

| | |
| --- | --- |
| Holds | The same files: one phase per check and repo |
| Written by | `milestones::validate` |
| Saved to the state | `state.milestone_evidence` |

```text
milestone-checks/m1-desktop-1796610807023407000/
  evidence.json  phase-0.log … phase-15.log  results-0/ … results-15/
```

### preflight-checks/<fingerprint>/

This folder holds an item's environment check, run before its order. The
fingerprint changes when what the item depends on changes.

| | |
| --- | --- |
| Holds | `phase-<n>.log`, `results-<n>/` |
| Written by | `runner::preflight` |
| Saved to the state | `state.environment_preflight` |

### review-candidates/review-<n>/

This folder holds, for a moment, a git worktree of the exact code a
reviewer reads, for review `r<n>`.

| | |
| --- | --- |
| Named by | `review_checkouts::path` |
| Lives | Only while the reviewer's snapshot is copied from it, at the review request and when a reviewer is started again mid-review (`review_checkouts::with_checkout`). The reviewer reads its snapshot |
| Its commit | Kept by the ref `refs/devagentics/candidates/<task>/<tree>` in the repo until its step is accepted or closed (`review_checkouts::pin`) |
| Swept | `task prune` and every dispatcher start remove folders older builds left, and the refs of settled candidates (`review_checkouts::sweep`) |

Why: builds before this kept one worktree per review for good. One task
collected 69 of them, 6.9 GB, and as many stale worktrees in the project's
git.

### runner-probe/<lane, main or check>/

These are empty folders. The isolation preflight mounts them in a container
to test that the runner is sealed.

| Folder | Used by |
| --- | --- |
| `check` | `runner::configure` |
| `main`, `<lane>` | `runner::image_check`, for each lane image |

### images/<name>/

This folder holds a lane image the team built.

| | |
| --- | --- |
| Holds | `context/` (the copied files and the `Dockerfile`) and `build.log` |
| Written by | `images.rs` |
| Result | An image tagged `devws-runner/<repo>:<name>`, recorded in `state.runner` |

```text
images/rust/
  build.log
  context/Dockerfile
  context/apps/…
```

### operations/<order>.lock

These are empty lock files, one per order.

| | |
| --- | --- |
| Why | Only one check or report may run at a time for an order |
| Taken by | `check_profiles::operation`. It waits half a second, then refuses |
| Released | When the program ends, even if it crashes |

### references/<step>/<round>/ and references/user/

These folders hold images.

| Folder | What |
| --- | --- |
| `references/<step>/<round>/` | A designer's images for a step, one folder per round: `r1.png`, `r2.html`… |
| `references/user/` | The images you gave the team |

| | |
| --- | --- |
| Written by | `references.rs` |
| Read by | The devws page and the board's images menu |
| In the state | `state.references`, `state.user_references` |

```text
references/desktop-design-r2/
  1/  2/  3/  4/  5/
references/desktop-design-r2/5/
  r1.png  r2.html  r3.png  …
```

### previews/<id>/

This folder holds one set of screenshots of finished work (`P1`, `P2`…).

| | |
| --- | --- |
| Written by | `previews::publish`, which also adds the set to `state.previews` |
| Read by | The board and the devws page |

```text
previews/P1/
  p1.png  p2.png  …  p30.png
```

### preview/

This folder holds the sockets of the application the team runs for you
(`preview/sockets/`). `preview.rs` starts it; `preview::expire` ends it.

### background/<key>.log

This folder holds the output of the leader's long jobs, one log per job
(`review-o12`). Written by `background.rs`. The job is listed in
`state.background_runs`.

### graphs/<repo>/<tree>/

This folder holds the code graph of a repo at one commit tree, when the
graph is on. Written by `graph.rs`. Each is about 100 MB, so `task prune`
and every dispatcher start keep only the 5 newest of each repo
(`graph::prune`); an older tree's graph is rebuilt, in seconds, when asked
for. A `<tree>.building-…` folder is one still being built.

### leader/

This folder holds the files of the OpenCode leader adapter, when the leader
runs on OpenCode. Written by `opencode_worker.rs`.

### Temporary and foreign files

- `*.tmp` files exist for a moment: every safe write goes there first, then
  is renamed.
- Anything not listed on this page was not written by devAgentics. One real
  task holds two source folders an agent once wrote there by mistake.

---

## Transactions and locks

`Task::transaction` is the only way to change the state. It does this:

1. Lock `state.lock` for itself alone.
1. Read `state.json`. If it is missing, start from an empty state.
1. Run the change. The change may also add log lines (`Tx::log`).
1. If the change fails, stop: nothing is written, neither state nor log.
1. If the state changed, write it to `state.tmp`, then rename it to `state.json`.
1. Append the log lines to `log.jsonl`.
1. Unlock.

| Lock | Kind | Taken by | What it protects |
| --- | --- | --- | --- |
| `state.lock` | exclusive | `Task::transaction` | Writers never lose each other's changes |
| `state.lock` | shared | `Task::state` | Readers always see a whole file |
| `control.lock` | exclusive | `Task::control_lock` | Effects, launches, pause, handover and settings changes happen one at a time |
| `watch.lock` | exclusive, try once | `watch::lock` | One dispatcher per task |
| `operations/<order>.lock` | exclusive, wait half a second | `check_profiles::operation` | One check or report at a time per order |
| `runner-slots/slot-<n>` | exclusive, try once | `runner.rs` | One container per slot |
| `capture.lock` | exclusive | `runner.rs` | A worker's saved output stays within budget |

Two more rules:

- Long work never holds `state.lock`. A check notes its inputs, runs, then
  checks the inputs again under `control.lock` before it saves anything.
  Stale results stay on disk but never change the state.
- A reader that waits for changes (a worker's panel) looks at
  `Task::state_stamp`, the file's time and size. It reads the file again
  only when they change.

---

## Forward compatibility

After an upgrade, a leader's MCP server may still run the old program. The
old and the new program then save the same `state.json`.

| Rule | Where | Effect |
| --- | --- | --- |
| `#[serde(default)]` | `State`, and new fields of `Agent`, `Order`, `Step`, `TaskConfig` | An old file loads: missing fields get defaults |
| `newer_fields` | `State` | Unknown fields are kept and written back |
| `skip_serializing_if` | Rarely used fields (`leader_cli`, `compact_at`, `previews`, `reset_orders`, a step's `spec`) | The file stays small, and old programs see nothing new |
| `skip_serializing` | `TaskConfig::references_port` | An old key is read, then dropped |
| `deny_unknown_fields` | The plan's types (`Application`, `Milestone`, `Slice`, `CheckCard`, `Contract`…), `Budget`, check profiles, reviews, diagnoses, `OpencodeSettings` | A typo is refused instead of ignored |

These two goals conflict. The plan's types refuse unknown fields because
agents write them. So an old program cannot read a new field in
`Milestone`. When you add one, give it `#[serde(default)]` and restart the
running programs.

---

## The history in the repo

The task folder exists only on one machine. So after each accepted step,
devAgentics also commits the team's history to the task branch, in the
first repo (`history.rs`).

```text
<repo>/.devagentics/history/<task>/
  history.json
  plan.md          (legacy tasks)
  plans/<step>.md
```

| Step | What happens | Code |
| --- | --- | --- |
| Save | After each accepted step, or with `devagentics history save <task>` | `history::save` |
| Commit | Only this folder. It is added with `--force`, so it is kept even when `.devagentics/` is ignored. Message: `chore(team): record <step> <title>` | `history::save` |
| Load | A new task on a branch with a history takes back the accepted steps, the approval and the plans | `history::load` |
| Review | A branch that changed only in this folder does not make a review stale | `history::only_history_since` |

Agents and open orders are not carried over. If saving fails, the step
stays accepted and the log says why.

```text
ac2b8bf chore(team): record desktop-dev-launcher Launcher: re-check under the dev-launcher-suite profile
8572574 chore(team): record previews-desktop-r2 Re-capture desktop screens after the layout fixes
```

### history.json

| Field | What it holds |
| --- | --- |
| `task`, `branch` | The task and its branch |
| `approved` | Whether the plan was approved |
| `application` | The plan (reviewed tasks) |
| `reviews` | The reviews of accepted work (reviewed tasks) |
| `integrations` | The merges of accepted work (reviewed tasks) |
| `next_id` | The id counter, so a loaded task never reuses an id (reviewed tasks) |
| `steps` | The accepted steps, in order: `id`, `title`, `attempts`, `version` (the item's scope in a reviewed task, the spec's release in a legacy one) |

```json
{
  "task": "main-2", "branch": "main", "approved": true,
  "application": { "…": "…" }, "reviews": ["…"], "integrations": { "…": "…" },
  "next_id": 843,
  "steps": [
    { "id": "desktop-design", "title": "Redesign plan for the companion app's reference images (round 2)",
      "attempts": 2, "version": "desktop" },
    { "id": "fw-test-runner", "title": "test/run.sh: --skip option and discovered python suites",
      "attempts": 2, "version": "firmware" }
  ]
}
```

### plan.md and plans/

Copies of the task's `plan.md` and every `plans/*.md` (`history::save`).
`history::load` copies them back into a new task folder.

---

## Memory in ai-memory

The task folder keeps the exact state. ai-memory keeps short notes for the
agents that come later.

| | |
| --- | --- |
| How | devAgentics runs ai-memory's command itself (`memory::AiMemory`). `DEVAGENTICS_AI_MEMORY` names another command |
| Project | `devagentics-tasks`, under `tasks/<task>/` |
| Without ai-memory | Notes are skipped. Nothing else changes |
| Size | A note's body is cut at `memory::MAX_BODY` |

Where a note goes (`notes::path_of`):

| Note | Path |
| --- | --- |
| Knowledge about an area | `tasks/<task>/knowledge/<area>/knowledge-<time>-<title>.md` |
| About one step | `tasks/<task>/steps/<step>/<kind>-<time>-<title>.md` |
| Anything else | `tasks/<task>/<kind>/<time>-<title>.md` |

Kinds of notes (`NoteKind` in `memory.rs`):

| Kind | Written by | What for |
| --- | --- | --- |
| `decision` | agents | A decision and why |
| `gotcha` | agents | A trap to avoid |
| `handoff` | agents | What the next agent needs. The leader writes one before it moves |
| `finding` | agents | Something learned |
| `knowledge` | agents | How an area of the code works. Needs an `area` |
| `report` | devAgentics | Every worker report and review verdict (`notes::record_report`) |
| `digest` | devAgentics | Where the task stood when the leader moved (`notes::digest`) |

Reading notes back:

- `notes::search`, `notes::newest`, `notes::about_step`.
- `notes::knowledge_for`: every order carries the knowledge of its lane and
  of the folders above its files.
- `notes::fenced` wraps what is read back and marks it as history, not as
  instructions.
- A note devAgentics saves on its own never stops the work if saving fails
  (`notes::record`). The failure is logged as `memory`.

```text
What the team knows about step desktop-dev-launcher (from the team's memory: …)
<<<memory
--- tasks/main-2/steps/desktop-dev-launcher/report-20261207-014109999-desktop-dev-launcher-blocked-order-o833.md
# desktop-dev-launcher blocked · order o833
…
>>>memory
```

---

## Telemetry and timing

| What | Where | When | Code |
| --- | --- | --- | --- |
| Timing | `state.timing` | Always | `performance::Timing::record`, `performance::update` |
| Payload sizes | `benchmark-telemetry.jsonl` | Only while `benchmark-telemetry` exists | `telemetry.rs` |

Timing records intervals by kind of work (`queue_wait`, `worker_turn`,
`checks`, `graph_queries`…). `Timing::summary` adds them up per kind, and
also gives the real elapsed time, so work done in parallel is not counted
twice. `performance::update` reads the log forward in small chunks. The
leader sees the summary in its status.

```json
"timing": {
  "intervals": [
    { "category": "queue_wait", "start": 1796258945, "end": 1796258945 },
    { "category": "worker_turn", "start": 1796258946, "end": 1796259055 }
  ],
  "log_offset": 0, "log_events": 0, "unknown_historical_timing": true
}
```

---

## Practical guides

### How to look at a task's state

```bash
devagentics task status <task>                         # what the leader sees
jq '.steps' ~/.devagentics/tasks/<task>/state.json     # one part of the state
tail -f ~/.devagentics/tasks/<task>/log.jsonl          # events as they happen
```

Read `state.json`, but never edit it while the team runs. Your change would
be lost at the next transaction, or would overwrite one.

### How to find a check's output

1. Find the order in `state.json` (`check_evidence.<order>.run`).
1. Open that folder under `checks/`.
1. Read `evidence.json`, then the `phase-<n>.log` of the failed phase.

### How to add a field to the state

1. Add it to `State` in `state.rs`. Use `#[serde(default, skip_serializing_if = …)]` when it is usually empty.
1. Change it only inside `Task::transaction`.
1. Add a test that an old state without it still loads, like `compatibility_tests` in `state.rs`.
1. Add it to this page, in its group.

### How to add a setting to task.toml

1. Add the field to `TaskConfig` with `#[serde(default = …)]`.
1. Name it in [`CONFIGURATION.md`](CONFIGURATION.md). `scripts/test_agentic_docs.sh` fails otherwise.
1. Add it to the table on this page.

### How to add a file or folder to the task folder

1. Build its path from `Task::dir` in one function of the module that owns it.
1. Write it safely (a temporary file, then rename) when others may read it.
1. Add a `###` section to this page, with an example.

### How to add a log kind

1. Add a variant to `log::Kind`. It is written in snake case.
1. Log it with `Tx::log`, inside the transaction that makes the change.
1. Teach `watch::format_line` to print it, if it needs more than its name.

### How to carry a task to another machine

1. Run `devagentics history save <task>`.
1. Push the task branch.
1. On the other machine, run `devws agentic <folder>`. The new task loads the history.

### How to record payload sizes for a benchmark

Create an empty `benchmark-telemetry` file in the task folder before the
goal is sent. Delete it to stop. See
[`BENCH.md`](BENCH.md).

---

## References

| File | Responsibility |
| --- | --- |
| [`../src/home.rs`](../src/home.rs) | The home folder and the task ids |
| [`../src/task.rs`](../src/task.rs) | `task.toml`, transactions, the state and control locks |
| [`../src/state.rs`](../src/state.rs) | Every field of `state.json` |
| [`../src/log.rs`](../src/log.rs) | The log's lines and kinds |
| [`../src/watch.rs`](../src/watch.rs) | The dispatcher's lock and how the log is printed |
| [`../src/plans.rs`](../src/plans.rs) | The legacy plan and the execution plans |
| [`../src/history.rs`](../src/history.rs) | The history committed to the repo |
| [`../src/memory.rs`](../src/memory.rs) | ai-memory, note kinds and paths |
| [`../src/notes.rs`](../src/notes.rs) | A task's notes: saving, searching, knowledge, digests |
| [`../src/performance.rs`](../src/performance.rs) | Timing |
| [`../src/telemetry.rs`](../src/telemetry.rs) | Optional payload measurements |
| [`../src/seen.rs`](../src/seen.rs) | The board's seen marks |
| [`../src/check_profiles.rs`](../src/check_profiles.rs) | Check runs, evidence and the per-order lock |
| [`../src/runner.rs`](../src/runner.rs) | Snapshots, identities, container slots, preflights |
| [`../src/lanes.rs`](../src/lanes.rs) | Lane worktrees and seats |
| [`../src/opencode.rs`](../src/opencode.rs) | `opencode.toml` |
| [`RUNNER_AND_CHECKS.md`](RUNNER_AND_CHECKS.md) | How evidence is made and saved |
| [`usage.md`](usage.md) | Where things are, for users |
| [`CONFIGURATION.md`](CONFIGURATION.md) | Every setting |
| [`BOARD_AND_WEB.md`](BOARD_AND_WEB.md) | The board that reads this state |
| [`GLOSSARY.md`](GLOSSARY.md) | The words this page uses |
