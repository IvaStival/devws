# Reference: The devagentics Command

`devagentics` is one Rust program with many subcommands, defined with clap
in `main.rs` (`Command` and the `…Action` enums) and dispatched in
`main::run`. Some are for you, some are run by devws or by the agents
themselves, and a few are servers other programs start. This page lists
every one, grouped by who runs it. `devagentics <command> --help` prints the
same arguments.

A `<task>` is a task id (`feat-login`); `devagentics task list` shows them.
Commands that name no task and say "this pane" find their task from
`TMUX_PANE`: they work only in a team agent's pane.

---

## Tasks

`devagentics task <action>` (`TaskAction`).

| Command | Arguments | What it does |
| --- | --- | --- |
| `devagentics task start` | `<folder> [--legacy] [--leader <agent>]` | Makes the task for a worktree, or finds it; writes `leader.args` and `mcp.json`; prints the task id, the leader's account and the arguments file (`start::start_task_with_workflow`). New tasks are reviewed; `--legacy` makes a legacy one. `devws agentic` runs it |
| `devagentics task leader` | `<folder>` | The account that leads a worktree's team: its task's leader, or the leader role's when there is no task yet (`start::leader_for`) |
| `devagentics task approve` | `<task>` | You approve the plan: agents that write may start (`Team::approve`) |
| `devagentics task status` | `<task>` | Where the team stands, as JSON: what the leader sees (`status::summary`) |
| `devagentics task report` | `<task> [--json]` | What delegating each step took: attempts, orders, agents, wall time, workers' tokens (`delegation::report_for`) |
| `devagentics task pause` | `<task> [--interrupt]` | Stops new deliveries and new agents; `--interrupt` also stops running turns |
| `devagentics task resume` | `<task>` | Takes the pause off and starts again the agents whose panels went |
| `devagentics task cancel` | `<task>` | Stops every agent; the worktrees stay |
| `devagentics task prune` | `<task>` | Forgets the sources of finished checks and stopped agents, which slow every state read, removes the opencode runtimes of stopped agents and all but the 5 newest code graphs of each repo (`runner::prune`, `graph::prune`), and removes review checkouts and the refs of settled candidates (`review_checkouts::sweep`) |
| `devagentics task archive` | `<task> [--delete-lanes] [--force]` | Puts a stopped task away: saves its history, frees its checkouts and snapshots, and moves its folder to `<home>/archive/`, so its id is free again. Lanes stay unless `--delete-lanes`, which removes only clean lanes whose commits the task branch holds (`--force`: every lane). Branches are never deleted (`archive::archive`) |
| `devagentics task codex-reviewers` | `<task> on\|off` | Lets Codex run the read-only code reviewers |
| `devagentics task codex-team` | `<task> on\|off` | Puts the whole reviewed team, leader included, on Codex (`accounts::set_codex_team`) |
| `devagentics task slices` | `<task> on\|off` | Works the task in validated slices, or in milestones (`slices::set_enabled`) |
| `devagentics task leader-approves` | `<task> on\|off` | The leader settles what would wait for you (slice starts and checks, routine permissions, plan revisions, questions it recommends an answer for) and lists each to check after; pushes, another Docker daemon and what is hard to undo still ask (`approvals::set_enabled`) |
| `devagentics task approvals` | `<task> [--ok ID \| --undo ID [--note TEXT]]` | What the leader approved in your place, to check: OK takes it off the list; Undo reverts a slice with what started on it, revokes a permission, or sends a decision back to the leader (`approvals.rs`) |
| `devagentics task publish` | `<task> on\|off` | Pushes each slice's Yes to the draft pull request by itself and lets `open_prs` run without approval, or asks first (`prs::set_publish`) |
| `devagentics task leader-cli` | `<task> on\|off` | A reviewed leader reads status with `devagentics leader-read`; refused on a legacy task |
| `devagentics task compact-at` | `<task> <10-90>\|off` | Agents compact at that share of the model's context (`context_limit::parse`) |
| `devagentics task routing` | `<task> on\|off` | Routes items by risk, or gives every item the standard process; writes `task.toml` |
| `devagentics task graph` | `<task> on\|off` | The code graph for the leader and workers; `on` checks Graphify runs |
| `devagentics task reference` | `<task> add <spec> --branch <b> [--name <n>]`, `<task> list`, `<task> remove <name>` | Another project to read, never write (`reference_repos::add`) |
| `devagentics task attempts` | `<task> <step> <limit>` | Lets one step have `limit` attempts in all (`orders::allow_attempts`) |
| `devagentics task list` | none | Every task: branch, phase, steps accepted, agents running |

The switches are described in [`CONFIGURATION.md`](CONFIGURATION.md), with
what each one prints.

`task list` prints one line per task: id, branch, phase, steps accepted and
agents running (real output, shortened):

```text
$ devagentics task list
feat-system-observer  feat/system-observer  approved  131 of 134 steps accepted  2 agents running
feat-test-agentic  feat/test-agentic  planning  0 of 0 steps accepted  0 agents running
main  main  approved  33 of 42 steps accepted  0 agents running
main-2  main  approved  66 of 79 steps accepted  0 agents running
```

`task status` prints one JSON object; these are some of its fields from a
real task (the rest left out):

```json
{
  "task": { "approved": true, "branch": "main", "id": "main-2", "max_agents": 3,
            "paused": false, "workspace": "dev-app" },
  "leader": { "program": "claude (claude-opus-5-6)", "other": "codex (gpt-6.1-sol)",
              "other_limits": { "five_hour_percent": 0, "week_percent": 95 },
              "other_run_out": true, "switch_pending": null },
  "reviewed_workflow": { "accepted_items": 62,
    "application": { "approved_revision": 36, "confirmed_revision": 36,
                     "items": 73, "revision": 36 }, "…": "…" },
  "steps": [ { "id": "desktop-pairing", "status": "accepted", "orders": 2,
               "attempt_limit": 5, "failures": null, "title": "…", "version": null } ],
  "waiting_for_you": 0,
  "…": "accounts, agents, lanes, plan, recent_log, roles and more"
}
```

`task report` prints a summary line, then one line per step: status,
attempts, orders, wall time, the workers' use and the agents (real output,
usage figures hidden):

```text
$ devagentics task report main-2
66 steps accepted, 32 on the first try, 1.7 attempts on average; workers used — tokens, $—
p1                           closed    attempts 3  orders 3   1058m    — tokens $—    planner-1, planner-2, planner-3
desktop-design               accepted  attempts 2  orders 2     53m    — tokens $—    executor-1, ui-designer-1
fw-fix-wakeagent-cstring     accepted  attempts 3  orders 3    101m    — tokens $—    executor-10, executor-2, executor-4
desktop-pairing              accepted  attempts 2  orders 2     30m    — tokens $—    executor-52
…
Shared across steps (in the totals only): executor-10, executor-11, …
Note: tokens come from each worker's turns; a cost only from usage recorded when it stopped; …
```

---

## Slices

`devagentics slice <action>` (`SliceAction`): the slices you check.

| Command | Arguments | What it does |
| --- | --- | --- |
| `devagentics slice list` | `<task>` | Each slice as JSON: its check card, your start choice and verdicts, why it waits (`slices::overview`) |
| `devagentics slice start` | `<task> <milestone> [--grill] [--note <text>] [--go]` | Starts a slice: be grilled first, add a note, or let the leader go on its recommendations (`slices::start`) |
| `devagentics slice verdict` | `<task> <milestone> yes\|change\|no [--note <text>]` | Your verdict on a slice's check card: `change` with a note says what to change; `no` reverts the slice (`slices::verdict`) |

A task that works in milestones, or has no slice waiting, lists none:

```text
$ devagentics slice list main-2
[]
```

Starting and judging a slice look like this (illustrative milestone id):

```bash
devagentics slice start main-2 m2-iphone --note "Try it on the real phone first"
devagentics slice verdict main-2 m2-iphone change --note "The pairing screen hides the code"
```

---

## The leader

`devagentics leader <action>` (`LeaderAction`): the leader's program and
account. Each one acts now, even in the middle of the leader's turn.

| Command | Arguments | What it does |
| --- | --- | --- |
| `devagentics leader switch` | `<task> [--reason <text>]` | Moves the leader to its other program, its role's or its fallback's (`leader::request_switch`) |
| `devagentics leader use` | `<task> <agent> [--reason <text>]` | Moves the leader to an account you pick, any that can lead; it starts there from then on (`leader::request_lead`) |
| `devagentics leader restart` | `<task> [--reason <text>]` | Starts the leader again on its account, with its tools and role as installed now (`leader::request_restart`) |
| `devagentics leader choices` | `<task>` | The accounts that can lead: name, program and how each stands, tab-separated |

`leader choices` on a real task, with an account name replaced:

```text
$ devagentics leader choices main-2
claude	claude	leads now
codex	codex	turned off for this task
<account>	claude	turned off for this task
```

To move the leader to the Codex account once it is turned on:

```bash
devagentics leader use main-2 codex --reason "Claude's week limit is close"
```

`devagentics leader-read <task> <view>` (`LeaderReadView`) is the read-only
CLI of a leader with `leader-cli` on. It must run from the task's primary
worktree root, on a reviewed task with `leader_cli` on, and prints compact
JSON cut to the same size as the MCP tool's answer.

| Command | Arguments | What it does |
| --- | --- | --- |
| `devagentics leader-read <task> inbox` | none | The leader's pending messages, without acknowledging them |
| `devagentics leader-read <task> progress` | none | Compact task progress |
| `devagentics leader-read <task> order` | `<id>` | One order and its check evidence |
| `devagentics leader-read <task> guide` | `<topic>` | A part of the leader's role its prompt leaves out (`accounts`, `reviewed`, `legacy`…) |

---

## Roles and programs

`devagentics role <action>` (`RoleAction`). `--repo <folder>` makes that
repo's `.devws/roles/` count.

| Command | Arguments | What it does |
| --- | --- | --- |
| `devagentics role list` | `[--repo <folder>]` | Every role: group, account, model, effort, approvals, reads or writes, and where it comes from |
| `devagentics role set` | `<role> [--model <m>] [--effort <e>] [--approvals <a>] [--repo <folder>]` | Changes those settings in the role's file; an empty value removes one. Agents started from then on use it |
| `devagentics role choices` | `<role> model\|effort\|approvals [--repo <folder>]` | The values the role's program takes for a setting, one a line; for a model, the known ones |
| `devagentics skill list` | `[--repo <folder>]` | Every skill: its name, where it comes from (built in, `~/.devagentics/skills/`, the repo's `.devws/skills/`), what it is for and which roles, lanes and paths it fits (`skills.rs`) |
| `devagentics skill show` | `<name> [--repo <folder>]` | A skill's whole text |

`role list` prints one row per role: name, group, account, model, effort,
approvals, reads or writes, and where the file is (real output, shortened;
`-` is the program's default):

```text
$ devagentics role list
code-reviewer  senior  codex        -                  -       never       reads   ~/.devagentics/roles
executor       floor   claude       -                  -       auto        writes  ~/.devagentics/roles
hammer-claude  floor   claude       claude-sonnet-5-5  low     auto        writes  ~/.devagentics/roles
hammer-codex   floor   codex        gpt-5.6-luna       low     never       writes  ~/.devagentics/roles
leader         cto     claude       claude-opus-5-6    medium  -           reads   built in
planner        senior  claude       -                  high    -           reads   ~/.devagentics/roles
ui-designer    senior  codex        gpt-6.1-sol        medium  never       reads   ~/.devagentics/roles
```

`role choices` for a Claude role's effort and approvals:

```text
$ devagentics role choices executor effort
low
medium
high
xhigh
max
$ devagentics role choices executor approvals
default
acceptEdits
plan
auto
bypassPermissions
```

`devagentics opencode <action>` (`OpencodeAction`): the home-wide OpenCode
switches in `opencode.toml`.

| Command | Arguments | What it does |
| --- | --- | --- |
| `devagentics opencode show` | none | The switches, the groups' models and the account, tab-separated |
| `devagentics opencode switch` | `global\|floor\|senior\|leader on\|off` | Turns a switch on or off. `global` is mandatory: while off, OpenCode runs no agent |
| `devagentics opencode model` | `floor\|senior\|leader <provider/model>` | The model a group runs on OpenCode; an empty one removes it |
| `devagentics opencode account` | `<name>` | The devws account that runs OpenCode; it must be an OpenCode account |

---

## Plans, references and history

`devagentics plan <action>` (`PlanAction`).

| Command | Arguments | What it does |
| --- | --- | --- |
| `devagentics plan write` | `[--task <task>]` (plan on stdin) | From an agent's pane: the task's plan until you approve one, then a senior's execution plan for its ordered step (`plans::store`). With `--task`, the task's plan from anywhere |
| `devagentics plan show` | `<step> [--task <task>]` | Prints a step's execution plan; the task defaults to this pane's |

`devagentics references <action>` (`ReferencesAction`): design references.

| Command | Arguments | What it does |
| --- | --- | --- |
| `devagentics references url` | `<task>` | The page where you see and answer them |
| `devagentics references list` | `<task>` | What waits for your answer, and what you answered |
| `devagentics references give` | `<task> <image> [--note <text>]` | Gives the designers an image of your own |
| `devagentics references show` | `<task> <step> <path>="<note>"…` | Puts images the team made on the page for you to answer |
| `devagentics references withdraw` | `<task> <step> --reason <text>` | Takes back a step's images that no longer matter |
| `devagentics references view` | `<task> <id>` | Draws one image in this terminal (`u1`, or `G9/1/r2` from `list`) |
| `devagentics references answer` | `<task> <step> [--approve r1,r3] [--reject r2] [--comment-on r2="…"] [--comment <text>]` | Answers a step's waiting references |

`references url` prints the team's page; `references answer` answers from
the terminal instead (the step and image ids are examples):

```text
$ devagentics references url main-2
http://127.0.0.1:13100/team/main-2/
$ devagentics references answer main-2 desktop-design --approve r1,r3 --reject r2 \
    --comment-on r2="Too much contrast in the header"
```

`devagentics history <action>` (`HistoryAction`).

| Command | Arguments | What it does |
| --- | --- | --- |
| `devagentics history save` | `<task>` | Writes what the task accepted, its plan and execution plans into `.devagentics/history/<task>/` and commits them on the task branch (`history::save`). Each accepted step does it too |

---

## Commands agents run

Run by an agent in its own pane; the task comes from `TMUX_PANE`. Every
legacy agent may run them without asking (`agent_args::OWN_COMMANDS`, with
`plan write` and `plan show`).

| Command | Arguments | What it does |
| --- | --- | --- |
| `devagentics ask` | `<question>` | A floor agent asks about its order; the senior who planned it answers, or the leader (`questions::ask`) |
| `devagentics answer` | `<question> <answer>` | A senior answers a question it was asked (`questions::answer`) |
| `devagentics report` | `--order <id> done\|blocked <summary>` | An agent reports on its order; the report is verified, and kept as a note for later agents (`orders::report`) |

---

## Checks, orders, reviews and the workflow

| Command | Arguments | What it does |
| --- | --- | --- |
| `devagentics check run` | `--order <id> [--task <task>]` | Runs the named checks for an exact delivered order, from the leader's or that agent's pane; prints the evidence as JSON and fails when a check fails (`check_profiles::run`) |
| `devagentics order amend` | `<id> --allow <glob>… --reason <text> [--task <task>]` | Widens an open order's allowed files, keeping its id; refused from a worker's pane (`orders::amend`) |
| `devagentics review-submit` | `<task> <review> --input <json>` | Submits a review (`verdict`, `findings`, `summary`) from its assigned read-only reviewer pane (`reviews::submit`) |
| `devagentics workflow` | `<task> <action> [--input <json> \| --input-file <file>]` | One action of the reviewed workflow, the same as the leader's `application_workflow` tool; prints JSON (`workflow::call`) |

`devagentics workflow` actions: `status`, `guide`, `proposal_example`,
`preview_start`, `preview_stop`, `preview_status`, `runner_images`,
`project_overview`, `preflight_retry`, `leader_inbox`, `inbox_ack`,
`preview_adoption`, `provision_roles`, `runner_configure`, `image_build`,
`image_check`, `recover_turn`, `adopt`, `answer`, `propose`, `amend`,
`confirm` (or `approve`), `review_request`, `run_check`,
`validate_milestone`, `milestones`, `slices`, `slice_grill`,
`slice_answer`, `delegation_report`, `milestone_unverified`, `diagnose`.

---

## Screens

| Command | Arguments | What it does |
| --- | --- | --- |
| `devagentics board` | `<task> [--once] [--width <n>] [--height <n>] [--view <view>]` | The team board and the dispatcher: the workspace's team pane (`board_tui::run`). `--once` prints it as text and runs no dispatcher; width defaults to 100, height 0 is as many rows as it takes. Views: `overview`, `agents`, `plan`, `steps`, `activity`, `usage` |
| `devagentics watch` | `<task> [--once]` | The dispatcher and the log as plain lines (`watch::Dispatcher`); starts the devws page when it does not run. `--once` is one pass |
| `devagentics telegram` | none, or `setup`, `status`, `off` | The teams in your Telegram group, a topic per application: what needs you with buttons, your words to the leader, `/status`; with no action the service itself, which a board starts once paired (`telegram::run`, [`TELEGRAM.md`](TELEGRAM.md)) |
| `devagentics web` | none | The devws page on `http://127.0.0.1:13100` (`DEVAGENTICS_WEB_PORT`): every team, its images to approve and its reference images; one for the machine, which a board starts when it does not run (`web::run`) |

---

## Measurement

`devagentics bench <action>` (`BenchAction`).

| Command | Arguments | What it does |
| --- | --- | --- |
| `devagentics bench report` | `<task> [--json] [--leader-transcript <file>…]` | Measures a run: first-pass acceptance, corrections and their causes, waits, what you had to do. A leader transcript counts its CLI reads; repeat it for a leader that moved (`bench::report`) |
| `devagentics bench compare` | `<first> <second>` | Two tasks' runs side by side (`bench::compare`) |

---

## Servers and panes started by other programs

These read standard input or run a pane. You do not run them by hand.

| Command | Arguments | Started by | What it does |
| --- | --- | --- | --- |
| `devagentics mcp` | `<task> [--leader-cli-catalog]` | The leader's program, from `mcp.json` or its `-c` flags | The leader's tools as an MCP server on stdin and stdout (`mcp::Server`). `--leader-cli-catalog` (hidden) gives the narrower catalog of a leader that reads with `leader-read` |
| `devagentics worker-mcp` | `<task> <agent> --identity <file>` | A reviewed worker's turn | The worker's one tool, `worker`, as an MCP server (`worker_tools::mcp`) |
| `devagentics worker-panel` | `<task> <agent> --identity <file> [--model <m>]` | `agent_runner.sh --devagentics-worker` | A reviewed worker's pane: one turn of its program per message (`worker_tools::panel`) |

---

## Hidden commands

Left out of `--help` (`hide = true`); other programs start them.

| Command | Arguments | Started by | What it does |
| --- | --- | --- | --- |
| `devagentics opencode-leader` | `<task> --command <devagentics> [--model <m>] [--leader-cli] -- <message>` | `agent_runner.sh --devagentics-leader` | A reviewed leader on OpenCode, in its isolated configuration (`opencode_worker::run_leader`) |
| `devagentics preview-forward` | `<task>` | The preview code | Forwards `127.0.0.1` ports to a task's preview sockets (`preview::forward`) |
| `devagentics image-placeholders` | `<columns> <rows> [--caption <text>]` | An image dialog | Draws the placeholders the terminal shows an image in (`terminal_image::draw_placeholders`) |

---

## Practical guides

### How to start and follow a task

```bash
devws agentic <repo> <branch>               # runs devagentics task start
devagentics task list
devagentics task status <task>
devagentics board <task> --once --view steps
```

### How to stop a team for a while

```bash
devagentics task pause <task> --interrupt
devagentics task resume <task>
```

### How to add a subcommand

1. Add a variant to `Command`, or to an `…Action` enum, in `main.rs`, with
   a doc comment: clap uses it as the help text.
1. Handle it in `main::run`; keep the logic in its module and test it there.
1. Add it to this page: `scripts/test_agentic_docs.sh` fails when a
   subcommand is missing.

---

## References

| File | Responsibility |
| --- | --- |
| [`../src/main.rs`](../src/main.rs) | Every subcommand and its arguments |
| [`../src/start.rs`](../src/start.rs) | `task start`, `task leader` |
| [`../src/team.rs`](../src/team.rs) | `task approve`, `pause`, `resume`, `cancel` |
| [`../src/leader.rs`](../src/leader.rs) | `leader switch`, `use`, `restart`, `choices` |
| [`../src/slices.rs`](../src/slices.rs) | `slice list`, `start`, `verdict` |
| [`../src/workflow.rs`](../src/workflow.rs) | `workflow` actions |
| [`../src/worker_tools.rs`](../src/worker_tools.rs) | `worker-panel`, `worker-mcp` |
| [`../src/mcp.rs`](../src/mcp.rs) | `mcp` |
| [`../src/board_tui.rs`](../src/board_tui.rs) | `board` |
| [`../src/watch.rs`](../src/watch.rs) | `watch`, the dispatcher |
| [`../src/web.rs`](../src/web.rs) | `web` |
| [`../src/references.rs`](../src/references.rs) | `references` |
| [`../src/bench.rs`](../src/bench.rs) | `bench` |
| [`CONFIGURATION.md`](CONFIGURATION.md) | What the switches change |
| [`INTEGRATION.md`](INTEGRATION.md) | Who starts the server commands |
