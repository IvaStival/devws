# Architecture: The Leader

The leader is the team's CTO. You talk to it; it plans with you, reads the
code, starts and stops agents, gives every order, reviews and accepts work.
It writes no code. It is an AI program (Claude Code, Codex, OpenCode or, for
legacy tasks, Antigravity) started by devAgentics with no tools of its own:
everything it does goes through the leader MCP server, `devagentics mcp
<task>`, where each rule of a reviewed task is enforced. This page covers how
the leader is launched, which program and account it runs on, how it moves
between them, how its turns start, its tools, and what it may decide without
you. `leader.rs`, `start.rs` and `mcp.rs` own it; its rules are in
[`../roles/leader.md`](../roles/leader.md).

---

## Overview

```mermaid
flowchart TB
    accTitle: How the leader runs
    accDescr: devagentics task start chooses the leader's program and writes leader.args and mcp.json. devws opens the leader pane with no built-in tools. The leader learns the project, then acts only through the leader MCP tools, which change the task state. The dispatcher nudges an idle leader when its inbox has a message. It also checks the leader's accounts and, after its turn, hands it over to another program or account with a handoff and a digest.

    start["devagentics task start<br/>start::start_task_with_workflow"]
    choose["Choose the program<br/>leader::choose, leader::led_by"]
    args["leader.args and mcp.json<br/>start::write_leader_args"]
    pane["Leader pane<br/>no built-in tools, MCP only"]
    learn["Learn the project<br/>project_overview, CLAUDE.md, README, memory"]
    tools["Leader MCP tools<br/>devagentics mcp: mcp.rs Server::call"]
    state["Task state<br/>~/.devagentics/tasks/&lt;id&gt;/"]
    nudge["Dispatcher nudge<br/>Check your inbox and continue."]
    inbox["application_workflow<br/>leader_inbox with ack"]
    watch["Board, every minute or when asked<br/>leader::hand_over"]
    handoff["Handoff note and digest<br/>memory_save kind handoff, notes::digest"]

    start --> choose
    choose --> args
    args --> pane
    pane --> learn
    learn --> tools
    tools --> state
    state -->|"a message for the leader"| nudge
    nudge --> pane
    pane --> inbox
    inbox --> tools
    state --> watch
    watch -->|"limit reached or move asked"| handoff
    handoff -->|"restart the pane on the other program"| args
```

---

## Why this approach?

| Problem or Alternative | Problem | What the design does |
| --- | --- | --- |
| A leader with a shell and an editor | It could write code, merge or push outside every rule | The leader starts with no built-in tools; it acts only through MCP tools that check each rule |
| A leader that writes code | Its own work would have no independent review | Workers write all code; the leader reads it with `read_file`, `search_code`, `git_log`, `git_diff` |
| A leader that polls for news | Each poll rereads its whole context | The dispatcher types one fixed line when a message arrives and the leader is idle |
| One program for the leader | A used-up account stops the whole team | Two programs (the role's and its `[fallback]`), any account you pick, and OpenCode as a last resort |
| Moving the conversation to the new program | Programs do not share conversations | The outgoing leader saves a handoff note; the new one opens with it and a digest of the task state |
| Asking you for everything | You become the bottleneck | Each rule says who decides; the leader decides how work is done, you decide what is built |
| The leader's whole rules in every prompt | A long prompt costs every turn | Parts of `leader.md` (`<!-- part:x -->`) are left out and read on demand with `guide` |

---

## How the leader is launched

`devagentics task start <folder>` (`start::start_task_with_workflow`) creates
or finds the task, chooses the leader's program, and calls
`start::write_leader_args`. That writes `mcp.json` (the leader MCP server)
and `leader.args` next to the task. devws opens the leader pane with those
arguments. A new task is reviewed unless `--legacy` is given.

### Arguments per program

| Program | When | Function | What it gets |
| --- | --- | --- | --- |
| Claude Code | A reviewed task (the default adapter) | `worker_tools::leader_arguments` | `--restricted`, `--tools ""` (no built-in tool), `--strict-mcp-config` with the task's `mcp.json`, `--setting-sources ""`, `--no-chrome`, `--permission-mode dontAsk`, `--allowedTools mcp__devagentics` |
| Codex | A reviewed task with `devagentics task codex-team <task> on` | `worker_tools::codex_leader_arguments` | `-s read-only -a never`, the devagentics MCP server with every tool pre-approved, and a long tool timeout so `run_check` can wait |
| OpenCode | A reviewed task | `opencode_worker::run_leader`, `opencode_worker::leader_configuration` | An isolated configuration: every permission denied but the `devagentics_*` tools, no skills, no LSP |
| Any program that can lead | A legacy task | `agent_args::arguments` | The role's own settings and the MCP server |

Claude cannot turn its shell off, so it gets an empty tool list. Codex cannot
either: its leader runs in the read-only sandbox, so its shell can still read
host files. That is why Codex leads a reviewed task only when you put the
whole team on Codex. A reviewed leader on any other adapter is refused
("reviewed coordinator requires the verified Claude MCP-only adapter").
Slash commands stay in Claude's pane, so you can still type `/compact`,
`/mcp` or `/context`.

### Which programs may lead

| Program | Reviewed task | Legacy task | Code |
| --- | --- | --- | --- |
| Claude | yes | yes | `leader::reviewed_leader_allowed` |
| Codex | only with `codex-team` on | yes | `leader::reviewed_leader_allowed` |
| OpenCode | yes | no | `leader::may_lead` |
| Antigravity | no | yes | `leader::may_lead`, `Provider::can_lead` |

### Leader reads from the shell (`leader_cli`)

`devagentics task leader-cli <task> on` lets a reviewed leader read with one
shell command, `devagentics leader-read <task> progress | order <id> | inbox
| guide <topic>`, instead of an MCP call. It is opt-in per task and fails
closed:

| Program | How the shell is held to that one command | Code |
| --- | --- | --- |
| Claude | `--tools Bash` with `--allowedTools Bash(<command>:*)` under `dontAsk`, only on Claude versions the probe passed | `start::confines_leader_reads`, `scripts/probe_claude_leader.sh` |
| Codex | Its read-only sandbox | `start::confines_leader_reads` |
| OpenCode | Bash rules allow the command and deny `>`, `<` and backticks; only on the verified version | `opencode_worker::leader_configuration`, `scripts/probe_opencode_leader.py` |

On any other version the leader keeps the whole MCP catalog and the log says
why ("leader reads stay on MCP"). With reads on, the MCP server is started
with `--leader-cli-catalog`, which shortens the `task_status` and
`leader_inbox` descriptions, and the first message gets
`start::leader_cli_instructions`. Reopen the leader after switching it.

---

## Choosing the program

The built-in leader role runs on Claude (`claude-opus-5-6`, effort medium),
with Codex (`gpt-6.1-sol`, effort medium, approvals auto) as its
`[fallback]`. Your own `leader.md` can change both, or drop the fallback.

| Situation | What runs | Code |
| --- | --- | --- |
| You picked an account (`task start --leader <agent>`) | That account, whatever it has used; kept for the task | `leader::led_by` |
| An earlier pick exists | The pick, unless it has run out and its fallback may take over | `leader::choose` on `leader::led_by` |
| No pick | The role's program, or its fallback when the role's account has run out and the fallback may take over | `leader::choose` |
| Reviewed task, the fallback is not allowed (Codex without `codex-team`) | The role's program; the log says the fallback was blocked | `start::start_task_with_workflow` |

`leader::led_by` turns the leader role into a role on the picked account. Its
own agent leaves the role as it is. The fallback's agent swaps the two, so
the role's own program becomes the one to move back to. Another account of
the same program keeps the role's settings; an account of another program
takes that program's defaults. A model you picked for the leader on an
account on the board (`accounts::group_model`) replaces the role's.

### When the leader moves on its own

An account counts as run out at `leader::LIMIT_PERCENT` (95%) of its
5-hour window or of its week. `leader::reason_to_move` decides:

| The account it runs on | It moves to the other program when | Why |
| --- | --- | --- |
| Week at 95% | The other's week is under 95%, even if its 5-hour window is full | The week takes days to come back; the 5-hour window only hours |
| Only the 5-hour window at 95% | The other has room in both windows | So the leader never moves back and forth |
| Both programs run out (reviewed task) | OpenCode, when you turned the OpenCode leader on with a model and its account has credit | The team keeps going instead of waiting |
| On OpenCode | Back to the role's program, else its fallback, as soon as one has room in both windows | OpenCode is the last resort |

`leader::next_leader` also refuses an account you turned off for the leader,
one that failed devws's account check, and, in a reviewed task, a program
that may not lead it.

---

## Handover between programs and accounts

A handover restarts the leader pane on another program or account. The
conversation does not go with it: the new leader catches up from the task
state, the log and the team's memory.

| Trigger | Entry point | When the move is made |
| --- | --- | --- |
| Its account ran out | The board's loop calls `leader::hand_over` every minute | Once the leader's turn is over |
| The leader asks (`switch_leader`, no account) | `leader::request_switch` | Once its turn is over |
| The leader asks for an account (`switch_leader` with `account`) | `leader::request_lead` | Once its turn is over |
| You run `devagentics leader switch <task>` | `leader::request_switch`, then `leader::right_away` | Now, even mid-turn |
| You run `devagentics leader use <task> <account>` (or the devws menu's change leader) | `leader::request_lead`, then `leader::right_away` | Now, even mid-turn |
| You run `devagentics leader restart <task>` | `leader::request_restart`, then `leader::right_away` | Now, on the same account: it loads its tools and role as installed |
| You turn off the leader's account on the board | `leader::set_leader_account` | Now, to its other program |

Your moves are made at once because a leader that ran out never ends its
turn. A paused team makes only the moves you asked for.

### The handoff and the digest

`leader::hand_over` does the move in this order:

1. With the team's memory on, and the account not used up (100%), it asks the
   leader once to save a handoff (`leader::waits_for_handoff`): what it was
   doing, what it decided, what comes next. Then it waits up to
   `HANDOFF_WAIT` (10 minutes) for `memory_save` with kind `handoff`
   (`notes::save` marks it saved).
1. It builds what the new leader is handed (`leader::handed_memory`): the
   task's digest from its state (`notes::digest`), also saved in memory, and
   the two newest leader handoffs (`notes::newest`).
1. It writes new `leader.args` with a first message from `leader::take_over`:
   call `task_status` and `read_log`, read the project's CLAUDE.md, search
   the team's knowledge, tell you in one line, go on.
1. devws restarts the pane on the new agent, and the log records the move and
   whether a handoff went with it ("with its handoff", or why not).

A leader opened again on an existing task gets the same digest and handoffs
in its first message (`start::with_memory`).

The outgoing leader saves its handoff like this (a real call):

```json
{"tool": "memory_save", "kind": "handoff", "title": "core-firmware merged; next steps",
 "body": "Accepted desktop-shell (r412) and core-firmware (r420; protected tests byte-identical to b3d4507b). core-firmware-tests: … re-ordered as a re-check (o425, executor-32 …). Accept it light when it reports, then order core-wifi-setup to executor-32 (core-component-tests after). executor-38 on desktop-devices (o422). …"}
```

The new leader's first message then has this shape: `leader::take_over`,
the digest (`notes::digest`, sections only when they have lines), and the
handoffs (`notes::fenced`). Lists are trimmed:

```text
You take over as the leader from Claude: <why>. Its conversation is gone. Call task_status and read_log to catch up, …

Where the task stands (devAgentics, from its state):
The leader moved: <why>.

## Attention
- apps-bootstrap became strict after its work failed repeatedly

## Accepted (66 of 79)
desktop-design, fw-test-runner, fw-fix-wakeagent-cstring, …

## Open orders
- desktop-devices Devices, status and settings screens: fix review r454 · executor-38 · order o422

## Last in the log
- team (desktop-dev-launcher): accepted
- leader: saved handoff note: All M1 milestones validated with the launcher

The last leaders' handoffs (from the team's memory: … Search for more with memory_search.)
<<<memory
--- tasks/main-2/handoff/<stamp>-core-firmware-merged-next-steps.md
# core-firmware merged; next steps
…
>>>memory
```

---

## Compaction at a share of the context

`devagentics task compact-at <task> <share>` (10 to 90, or `off`) sets
`compact_at` in the state. Every agent then compacts its conversation once it
fills that share of the model's context, so each turn reads less.

| Program | How it gets the share | Code |
| --- | --- | --- |
| Claude | `--settings` with `CLAUDE_AUTOCOMPACT_PCT_OVERRIDE`, merged into devws's own Claude settings so its hooks stay | `context_limit::for_pane`, `context_limit::flags` |
| Codex | `model_auto_compact_token_limit`: that share of the model's window, read from Codex's model list | `context_limit::flags` |
| OpenCode, Antigravity | Nothing: they keep their own | `context_limit::flags` |

The leader takes a new share only when it starts again: run `devagentics
leader restart <task>`. After a compaction its rules tell it to read the full
`task_status` and learn the project again.

---

## How a turn starts

A reviewed leader never polls. The dispatcher in the board
(`Dispatcher::tick`) runs every second and calls `nudge_the_leader`:

1. The router (`router::settle`) first settles what code can: a writer's
   report whose checks passed goes to an idle code-reviewer, and, with
   `[router] auto_accept`, a clean approval is accepted. The leader reads the
   outcome as a notice, or the report with why code could not act.
1. It finds the newest message that wakes the leader (`router::wakes`): a
   notice never does, the user's messages wake it at once, and the rest wait
   until the inbox settles (30 seconds, at most 120). Nothing new since the
   last nudge, or the turn that asked you a question still running: it does
   nothing. See [`DISPATCHER.md`](DISPATCHER.md#the-router-which-messages-wake-it-and-when).
1. When the leader's pane is idle, it types a fixed line, never the message
   itself: "Check your inbox and continue." While a question to you is open,
   the line says to go on with the work the question does not touch.
1. The leader calls `application_workflow` action `leader_inbox`
   (`workflow::leader_inbox`): its messages, a line per live agent, ready work
   nobody started, staffing, and a `next` hint. It handles them, then passes
   their ids in `input.ack` on its next read (or `inbox_ack` alone). An empty
   inbox ends the turn.

After `escalate`, `keep_the_leader_waiting` marks the pane as waiting for you
until your answer starts its next turn. A legacy task is different: the
dispatcher types each message into the leader's pane (`tell_the_leader`).

### Learning the project

The first message tells the leader what to do before anything else:

| When | First message | Code |
| --- | --- | --- |
| A new reviewed task | `application_workflow` status, then learn the project, interview you, prepare the baseline, set up the runner through the exact-call permission flow, read the inbox with `leader_inbox` | `start::start_task_with_workflow` |
| A new legacy task | `task_status`, learn the project, say it is ready | `start::LEADER_FIRST` |
| A legacy task carrying on | `task_status`, read the plan, learn the project, say what is done | `start::LEADER_CONTINUES` |
| A handover | Catch up from `task_status`, `read_log`, CLAUDE.md and memory | `leader::take_over` |

Learning the project means `application_workflow` `project_overview`
(`runner::overview`), then `read_file` on the project's CLAUDE.md, AGENTS.md,
README and the docs they point to, then `memory_search` for the team's
knowledge. `leader.md` asks for it again after a move and after compaction.

---

## The leader's tools

These are every tool the leader MCP server accepts (`mcp.rs`, `tools` and
`Server::call_inner`). Each description in the catalog starts with its
effect (`mcp::effect`): `system` runs at once, `external` needs your
approval first. A test (`every_leader_tool_has_an_effect`) keeps every
tool labelled.

| Tool | Effect | What it does | Code |
| --- | --- | --- | --- |
| `application_workflow` | system (external for some actions) | The reviewed workflow, by `action` (see the next table) | `workflow::call` |
| `task_status` | system | Where the team stands: full (roles, accounts, failures, limits, recent log), `view=progress`, or `view=order` with an order id | `status::for_leader`, `status::progress`, `status::order` |
| `approve_plan` | system | Records your approval of the plan, only after your yes | `Team::approve` |
| `spawn_agent` | system | Starts a role in a repo or lane; with `account`, only there | `Team::spawn_agent_on` |
| `stop_agent` | system | Ends a task-owned agent; its worktree is free | `Team::stop_agent` |
| `add_lane` | system | A new lane worktree and branch | `lanes::add` |
| `add_repo` | external | Another repo on the task branch | `Team::add_repo` |
| `add_reference_repo` | external | Another project to read, never write: a folder, `owner/repo` or a URL at a branch; the read tools take its name as `repo` | `reference_repos::add` |
| `tell_user` | system | Its summary for the user, to read on their phone; logged as `user`, sent by the Telegram service ([`TELEGRAM.md`](TELEGRAM.md)) | `log::Kind::User` |
| `message_team` | system | Words to another team's leader on this machine (`task_status` lists `other_teams`), in its inbox; logged in both tasks as `team`. Its repos read as `<team>/<repo>` | `reference_repos::message`, `reference_repos::teams` |
| `send_order` | system | One order to one agent, with the step's and area's knowledge appended; after a failure, a `diagnosis` | `orders::send_order` |
| `amend_order` | system | Widens an open order's allowed files, keeping its id | `orders::amend` |
| `answer_question` | system | Answers a worker's question | `questions::answer` |
| `read_plan` | system | A senior's execution plan for a step; with `team`, another team's plan of that step (`other_teams` lists each team's 20 newest), read-only | `plans::read`, `plans::read_of_team` |
| `accept_step` | system | Accepts a reported step; a light item with `accept_reason` and no review | `orders::accept_step`, `reviews::accept_light` |
| `reject_step` | system | Sends a reported step back with the reason | `orders::reject_step` |
| `close_step` | system | Ends a waiting read-only step; nothing merges | `orders::close_step` |
| `allow_attempts` | system | More attempts for a step, while the factory floor has it | `orders::leader_allows_attempts` |
| `pair` | system | Pair programming with you on a step whose attempts are used: `story`, `start`, `execute`, `checkpoint`, `check`, `report`, `stop` | `pairing::call` |
| `reset_seat` | system | Resets a stale lane seat to the task branch; its old work is kept on a backup branch | `lanes::reset_seat` |
| `configure_checks` | system | A repo's named checks and environments | `check_profiles::configure` |
| `set_check` | system | A repo's legacy check command | `Team::set_check` |
| `run_check` | system | Runs an order's checks in the background; the result comes to the inbox | `workflow::call` action `run_check` |
| `read_check_log` | system | A check run's outcome and log tail; `of: candidate` for the merge check | `check_logs::read` |
| `snapshot_path` | system | Whether a path is in the containers' copy, and which rule decides | `runner::snapshot_decision` |
| `read_file` | system | A committed file with line numbers, a folder, or an image | `code_access::read_file`, `code_access::read_image` |
| `search_code` | system | Matching lines in committed code | `code_access::search_code` |
| `git_log` | system | Commits of the task branch, a lane or an order | `code_access::git_log` |
| `git_diff` | system | An order's work, a lane against the task branch, or between two names | `code_access::git_diff` |
| `read_log` | system | The task's log, filtered by kind | `Server::read_log` |
| `memory_save` | system | A note: decision, gotcha, handoff, finding or knowledge of an area | `notes::save` |
| `memory_search` | system | The team's notes for this task | `notes::search` |
| `graph` | system | The code graph, when you turned it on: `explain`, `path`, `query` | `graph::answer` |
| `previews` | system | Screenshot sets the team published; `view` shows one image | `previews::listing`, `mcp::preview_content` |
| `design_references` | system | Your images and the designers' rounds; `show` puts images on the page; `withdraw` takes a round back | `references::listing`, `references::show`, `references::withdraw` |
| `design_request` | system | A brief for the built-in designer: it starts one (or gives it to an idle one) on a new `design-<title>` step; its rounds go straight to the user, and you get a notice per round and the direction they take | `design::request` |
| `probe_worker` | system | Checks an idle OpenCode worker answers, without work | `worker_tools::probe` |
| `pause_task` | system | Stops deliveries; `interrupt` stops active turns | `Team::pause_mode` |
| `resume_task` | system | Resumes deliveries and restarts lost or blocked agents | `Team::resume_from` |
| `set_usage_limit_approval` | system | Records your answer on the usage guard | `Team::set_usage_limit_approval` |
| `authorize_action` | system | Records your yes or no on one pending external call | `Server::authorize_action` |
| `escalate` | system | Puts a decision to you and marks the leader as waiting | `Server::escalate` |
| `switch_leader` | system | Moves the leader to its other program, or to an `account`, after this turn | `leader::request_switch`, `leader::request_lead` |
| `open_prs` | external, system while `publish` is on | Pushes what is accepted and opens or updates one draft pull request per repo against main; ready when everything is done | `prs::publish` |

### External calls

An external call (`add_repo`, `add_reference_repo`, `open_prs` while the task's `publish` is off, and the `application_workflow`
actions `provision_roles`, `preview_start`, an `image_build` with
`reference_files`, and a `runner_configure` that changes `docker_host`,
raises `scratch_gb` or raises `timeout_seconds` past 900, see
`Server::leaves_project`) first takes no action.
`Server::authorized_call` records a pending permission request and answers
with its id. The board, the devws page and Telegram say in plain words
what it asks for and since when it waits, with the exact call under it
(`permission_text.rs`). The leader shows you the exact call. After your yes it calls
`authorize_action` with `approved=true`, then repeats the same call with
`approval_id`. The approval is bound to that tool and those exact arguments,
and is used once.

### `application_workflow` actions

Every action `workflow::call` accepts:

| Action | What it does |
| --- | --- |
| `status` | An outline of the workflow; `input.section` for one part in full (`workflow::compact`, `workflow::section`) |
| `guide` | A part of the leader's role its prompt leaves out, by `input.topic` |
| `proposal_example` | A valid baseline example; `variant: light` for a light one |
| `propose` | The whole next revision of the baseline, with `reason` |
| `amend` | Only what changes in the next revision, by id |
| `answer` | Records an answer to an interview question |
| `confirm`, `approve` | Records confirmation and approval of an exact revision |
| `milestones` | Each milestone and its status |
| `slices` | Each validated slice: check card, start choice, questions, verdicts, why it waits |
| `slice_grill` | Records the leader's questions (at most 7) for a slice |
| `slice_answer` | Records your answer to one of them, in your words |
| `validate_milestone` | Validates a milestone on the integrated code, in the background; the outcome comes to the inbox |
| `milestone_unverified` | What a milestone's checks did not verify |
| `diagnose` | The records behind an item's milestone verdict |
| `delegation_report` | Per step: attempts, orders, agents, wall time |
| `review_request` | Starts a code review of an order's merge candidate; the merge check runs in the background |
| `run_check` | Runs an order's checks in the background |
| `leader_inbox` | The leader's messages and the team; `input.ack` acknowledges handled ids |
| `inbox_ack` | Acknowledges ids only |
| `recover_turn` | Requeues a stopped worker's uncertain turn after explicit confirmation |
| `project_overview` | The project's shape, for learning it |
| `runner_configure` | The isolated runner's configuration, lane images included |
| `runner_images` | The local images |
| `image_build` | Builds a runner image on rootless Docker, in the background; its ID comes to the inbox. `reference_files` (`repo`, `commit`, `paths`, `prefix`) puts another project's committed files in the context as `reference.tar`, read rules applied, after your approval |
| `image_check` | The runner's isolation preflight on an image, changing nothing |
| `preflight_retry` | Allows an item's environment preflight again |
| `provision_roles` | Installs the specialist roles into `~/.devagentics/roles/` (external) |
| `preview_adoption`, `adopt` | Moves a legacy task onto the reviewed workflow |
| `preview_start` | Starts a preview image for you on `127.0.0.1` (external) |
| `preview_stop`, `preview_status` | Stops a preview; shows it |

### The most used tools, by example

These are real calls from task `main-2`, with their arguments and a
trimmed answer. Project names are replaced by `app`. A call is written
`{"tool": <name>, <arguments>}`, and `→` starts its answer.
[`TASK_FLOW.md`](TASK_FLOW.md#a-worked-example-one-step-start-to-finish)
follows one step through all of them.

`task_status` with `view=progress`, the cheap look between inbox reads:

```json
{"tool": "task_status", "view": "progress"}
→ {"task": "main-2", "workflow": "reviewed", "approved": true, "application_revision": 18,
   "active_step_count": 3,
   "active_steps": [{"id": "desktop-devices", "status": "reported", "attempts": 2},
                    {"id": "core-component-tests", "status": "ordered", "attempts": 1}, …],
   "agents": [{"id": "executor-32", "role": "executor", "lane": "apps-core", "working": true,
               "lost": false, "unavailable": false,
               "order": {"id": "o448", "step": "core-component-tests", "delivered": true}}, …],
   "live_agent_count": 4, "paused": false,
   "pending": {"inbox": 1, "questions": 0, "permissions": 0, "recovery": 0,
               "design_references": [], "usage_limit_approval": "not_requested"}}
```

`application_workflow` `leader_inbox`, after the nudge. The message is a
review verdict; `next` says what to do with it:

```json
{"tool": "application_workflow", "action": "leader_inbox"}
→ {"messages": [{"id": 531, "order": null,
     "text": "Reviewer code-reviewer-30 submitted review r527 of step core-firmware-info: changes requested (1 blocking, 0 other findings).\n… \nNext: …"}],
   "next": "handle the messages, then read again with ack [their ids]",
   "ready_not_started": [{"id": "fw-voice-host", "lane": "firmware", "rigor": "standard",
                          "allowed": ["app/src/assistant/ProviderSettings.h", …], "overlaps": []}],
   "staffing": {"host_slots": 8, "independent_lanes_ready": 1, "parallel_ready": 1, "suggested_writers": 1},
   "team": ["executor-32 executor · lane apps-core · claude · idle",
            "code-reviewer-30 code-reviewer · claude · working"]}
```

Once it handled message 531, the leader acknowledges it on its next read.
An empty inbox ends the turn:

```json
{"tool": "application_workflow", "action": "leader_inbox", "input": {"ack": [531]}}
→ {"acknowledged": [531], "messages": [], "next": "no messages: start the ready work below, or end your turn", …}
```

`send_order` after a failure: `read` lists what the worker reads first,
`targets` the files its checks focus on, and `diagnosis` is required:

```json
{"tool": "send_order", "agent": "executor-32", "step": "core-firmware-info",
 "title": "FirmwareImage getters: keep load bounded (review r527)",
 "allowed": ["apps/core/src/firmware.rs", "apps/core/tests/firmware_info.rs"],
 "read": ["apps/core/tests/firmware.rs"],
 "targets": ["apps/core/tests/firmware_info.rs"],
 "diagnosis": {"cause": "implementation_defect",
   "evidence": "Review r527 (code-reviewer-30): in 6f10120a, load streams the whole .bin to hash it …",
   "change": "Go back to the bounded read and make the hash getters say 'not computed' for a file over the limit …"},
 "text": "Fix r527's blocker; its finding is in this step's notes …"}
→ "Order o532 is queued for executor-32; it is typed in when executor-32 can take it. Its report will come to you."
```

`accept_step` after an approved review. The second line is a hint that the
same kind of failure keeps coming back in this lane:

```json
{"tool": "accept_step", "step": "core-firmware-info"}
→ "Accepted.\nimplementation_defect repeated in lane apps-core (core-firmware-info, core-pairing): make it impossible instead of noting it again. Fix it at the highest level that works: the design, then a type, then a check whose error names the fix, then a test; a standard or doc only for a judgment call."
```

`escalate` when only you can decide. `question`, `context` and
`what_waits` are required (`Escalation::text` in `mcp.rs`). This real call
is trimmed, and its `what_waits` is added, because the call predates that
field:

```json
{"tool": "escalate",
 "question": "The Claude account has used 95% of its weekly limit, so I can't start the code reviewer needed to merge finished work. How should I continue?",
 "context": "The core time-limit helper is finished and waiting for review … The two workers already running keep going either way.",
 "what_waits": "Merging the finished time-limit helper; the firmware update screen keeps being built.",
 "options": ["Allow Claude past its threshold for this task …",
             "Switch on Codex reviewers: you run `devagentics task codex-reviewers main-2 on` …",
             "Pause reviews until Claude's week resets …"],
 "recommendation": "Switch on Codex reviewers …"}
→ "The user will see you need them. Show them this message as it is in your reply, then stop:\n\n<the question, laid out as below>"
```

The question reaches you laid out by `Escalation::text`:

```text
The Claude account has used 95% of its weekly limit, so I can't start the code reviewer needed to merge finished work. How should I continue?

What happened: The core time-limit helper is finished and waiting for review …

What waits for your answer: Merging the finished time-limit helper; …

Options:
1. Allow Claude past its threshold for this task …
2. Switch on Codex reviewers: …
3. Pause reviews until Claude's week resets …

The leader recommends: Switch on Codex reviewers …
```

---

## Who decides what

`execution::user_approval_needed_given` decides whether a revision of the
baseline needs you. `application_workflow` status shows the answer in
`proposal_approval.needs_user`, with the changes the board shows you.

| Decision | Who | How |
| --- | --- | --- |
| The first baseline | you | The leader records `confirm` and `approve` after your yes |
| Goal, non-goals, decisions, scopes | you | Same; the board shows the changes under NEEDS YOU |
| Removing an item; taking protected tests away; changing whether an item writes tests | you | Same |
| Lowering an item's rigor | you | Same |
| Adding, removing or changing a milestone or slice (title, version, dependencies, slice shape); taking an item not accepted yet out of one | you | Same |
| Removing a repo's checks, or weakening one you approved | you | Same |
| How a step is carried out (files, behavior, acceptance, tests), new steps, more work in a milestone, new checks | leader | It approves the revision itself and tells you in its next summary |
| Taking an accepted item that stays in the plan out of a milestone | leader | Bookkeeping: its work is done and kept |
| The follow-up slice of your Change verdict | leader | `follows_change` with a dependency on the slice |
| Sharpening a slice's check card before it starts | leader | `amend` |
| More attempts while the factory floor has the step | leader | `allow_attempts` with the cause |
| More attempts after the floor failed 3 times (the expert's) | leader for 2 more, then you | `allow_attempts` once a step; past that `devagentics task attempts`; with every attempt used, you pair with the leader |
| Starting a slice and its verdict | you, or the leader with leader approves on | The board, the devws page or `devagentics slice`; the leader's `slice_start` and `slice_verdict` (Yes or Change, never No) |
| Workers past the 95% usage guard | you | The leader records your answer with `set_usage_limit_approval` |
| Anything outside the project (another repo, pull requests, role storage, a preview, another Docker daemon) | you | `authorize_action`, one exact call at a time |
| Accounts on or off, models, OpenCode switches, Codex team | you | The board, `devagentics opencode`, `devagentics task codex-team` |
| Orders, agents, reviews, accepting, resetting a seat | leader | Its own tools |
| Sending a report whose checks passed to an idle reviewer | code, for the leader | The router (`router.rs`), with `[router] auto_review` (on by default); the leader when no reviewer is free |
| Accepting an approval with nothing left to answer | leader, or code with `[router] auto_accept` | `accept_step`, or the router's `route_accept` (off by default) |

### Leader approves

With `devagentics task leader-approves <task> on` (or Space on the board's
"Leader approves" row, or its button on the devws page), what would wait for
you is settled by the leader, and each decision goes on your list
(`approvals.rs`, the board's LEADER APPROVES card, `devagentics task
approvals`):

- a slice's start (`slice_start`) and check (`slice_verdict` Yes or Change,
  with the screenshots it took as evidence);
- a call that leaves the project: it runs at once, with no `authorize_action`;
- a revision that needs you: `confirm` records it approved;
- a question with a recommendation: `escalate` answers "go ahead", unless the
  leader marks it `hard_to_undo`.

Still yours: `open_prs`, `add_repo`, `provision_roles`, another Docker
daemon, a No on a slice, and what the leader marks hard to undo. On the list,
OK takes a decision off; Undo reverts a slice with the slices started on it,
stops a preview or puts the runner back, or tells the leader you undid its
decision, with your words.

### The rule in action

A revision the leader approves itself: it only adds a step and puts it in a
milestone. `application_workflow` status shows (changes from a real
revision 19, `why` from `workflow.rs`):

```json
"proposal_approval": {
  "needs_user": false,
  "changes": ["Adds core-firmware-info (apps-core lane, change, standard): FirmwareImage getters for the confirm screen. May change: apps/core/src/firmware.rs, apps/core/tests/firmware_info.rs",
              "Changes desktop-firmware (Firmware update screen with confirm and refusal messages): its dependencies",
              "Adds core-firmware-info to the milestone m1-desktop (Mac desktop companion app)"],
  "why": "it changes only how steps are carried out, adds steps, adds work to a milestone, adds checks, or takes an accepted item that stays in the plan out of a milestone: confirm nothing, approve it yourself and tell the user in one line of your next summary what changed and why"}
```

The leader calls `approve` for that revision, and the log says who approved:

```json
{"at":1796403021,"kind":"approve","text":"the leader approved revision 19; affected contracts: desktop-firmware"}
```

A revision that needs you: it changes a decision. The `why` comes from
`execution::user_approval_needed_given`; the change line is an example:

```json
"proposal_approval": {
  "needs_user": true,
  "why": "it changes the plan (goal, non-goals, decisions or scopes)",
  "changes": ["Changes the decision d3"],
  "ask": "the board shows the user these changes under NEEDS YOU; ask in plain words: the problem with a concrete example, what each change does, what it must not touch, what yes and what no lead to, and your recommendation"}
```

After your yes, the leader records `confirm` and `approve`, and the log
says so:

```json
{"at":1796346808,"kind":"approve","text":"user confirmed planning understanding"}
{"at":1796346808,"kind":"approve","text":"user approved exact baseline revision 12; affected contracts: "}
```

---

## Roles, groups and lookup order

`Roles::load` builds the roles a task can use:

1. The built-in roles: only `leader`, from `roles/leader.md`, compiled into
   the binary (`roles::LEADER`).
1. Your roles in `~/.devagentics/roles/*.md`, which replace a built-in one of
   the same name.
1. The repo's roles in `.devws/roles/*.md`, which replace both.

`devagentics role list` shows each role and where it comes from. A role file
is TOML front matter between `+++` lines, then the instructions.

| Group | Who | Rule |
| --- | --- | --- |
| `cto` | The leader | A file named `leader` defaults to it |
| `senior` | Planner, code-reviewer, infra, designer, expert | Never writes the repo, except the `expert` role |
| `floor` | executor, backend-data, frontend-ui, api-integration, documentation | Writes the repo; must have `writes = true` |

A new reviewed task calls `roles::provision_specialists`, which installs the
sample roles (planner, backend-data, api-integration, frontend-ui,
documentation, code-reviewer, infra, expert) into `~/.devagentics/roles/`
with the shared and domain coding standards appended. It never overwrites a
role you already have. The leader can do the same later with
`application_workflow` `provision_roles`, which needs your approval.

---

## The leader's rules file and its guides

[`../roles/leader.md`](../roles/leader.md) is the leader's prompt. Parts of
it sit between `<!-- part:name -->` and `<!-- /part -->`:

| Part | In the prompt | Content |
| --- | --- | --- |
| `reviewed` | For a reviewed task | How the leader works in the reviewed workflow |
| `legacy` | For a legacy task | How the leader works in a legacy task |
| `accounts` | Never | Account limits, fallbacks, the usage guard |
| `slices` | Never | Validated slices: grilling, start choices, verdicts |
| `previews` | Never | When and how to have pages captured |

`roles::for_workflow` keeps the text outside any part plus the task's
workflow part. Worker roles use the same parts: a reviewed worker's prompt
leaves out the `legacy` part (the shell commands it does not have), a
legacy pane's the `reviewed` one (the `worker` tool). When a reviewed task
starts, its log names any role whose reviewed prompt still names a
legacy-only command (`roles::naming_legacy_commands`). The leader reads any other part with `application_workflow`
action `guide` and `input.topic` (`workflow::guide`, `roles::part`), or with
`devagentics leader-read <task> guide <topic>`. The guide reads your own
`leader.md` first, then falls back to the built-in one; an unknown topic
lists the parts there are (`roles::parts`).

---

## Accounts and usage gates

Accounts are switched per task on the board: one global switch, and one per
group (`cto`, `senior`, `floor`). `accounts.rs` keeps them.

| Gate | Applies to | Effect | Code |
| --- | --- | --- | --- |
| Account off for the task or the group | New agents of that group; the leader for `cto` | Never started there; a group keeps at least one account on | `accounts::off_for`, `accounts::disabled_for`, `accounts::set_group_enabled_among` |
| Refused by its provider before doing anything | A worker | The account is held back for 30 minutes (`accounts::HOLD_SECONDS`); the worker restarts on its next account | `worker_tools::hold_and_restart` |
| Failed devws's account check | Every agent | Skipped | `LaunchState::next_available`, `leader::unusable` |
| No credit left (prepaid) | Every agent | Skipped | `LaunchState::next_available` |
| 95% of the week or 5-hour window | New workers | Skipped unless you approved the override for the task | `LaunchState::next_available` |
| 95% of the week or 5-hour window | The leader | It moves to its other program (see above) | `leader::reason_to_move` |
| 100% of a window | Every agent | Always skipped: it cannot run; the leader moves without waiting for a handoff | `LaunchState::next_available`, `leader::used_up` |

A new worker tries its role's program, then the role's `[fallback]` and
`[[alternatives]]` (or the program's default alternative), then every other
account on for its group (`Role::worker_candidates`). No approval is needed
for that.

### Usage-limit approval

When no candidate could start and at least one was held back only by the 95%
guard, `Team::launch_worker` sets `usage_limit_approval` to `pending` and
tells the leader. The leader asks you, then records your explicit answer with
`set_usage_limit_approval` (`Team::set_usage_limit_approval`). After a yes it
calls `resume_task`, which restarts the blocked workers with their ids and
work. The approval:

- applies to this task only, and lasts until you revoke it (`approved=false`);
- survives restarts;
- lifts only the 95% guard: a used-up account (100%) and provider errors
  still stop a start;
- is never taken from plan approval;
- is not asked again after a no, unless you ask.

`task_status` shows it in `usage_limit_approval`, with the blocked accounts
and the next action.

---

## Practical guides

### How to see which program leads and why

```bash
devagentics task status <task>            # "leader": program, other, other_limits, switch_pending
devagentics leader choices <task>         # every account that can lead, and how it stands
grep '"leader"' ~/.devagentics/tasks/<task>/log.jsonl
```

The log's `leader` entries say why each move happened and whether a handoff
went with it. The code is `leader::status` and `leader::choices`.

### How to move the leader

```bash
devagentics leader switch <task> --reason "try Codex"    # to its other program, now
devagentics leader use <task> claude_work                # to an account you pick, now
devagentics leader restart <task>                        # same account, fresh session
```

Follow `leader::request_switch`, `leader::request_lead` and
`leader::request_restart`, then `leader::hand_over` in the board's loop
(`board_tui.rs`, `dispatch`).

### How to see the leader's exact launch arguments

`~/.devagentics/tasks/<task>/leader.args` holds the arguments, each ended by
a NUL byte; `mcp.json` beside it names the MCP server.

```bash
tr '\0' '\n' < ~/.devagentics/tasks/<task>/leader.args
```

### How to add a tool to the leader

1. Add its schema to `tools` in `mcp.rs`, with a description the leader can
   act on.
1. Give it an effect in `mcp::effect`: `system`, or `external` when it
   reaches outside the project.
1. Add its arm to `Server::call_inner`, calling into the module that does the
   work.
1. Name it in `../roles/leader.md` where the leader needs to know when to
   use it, and in this page's tool table.
1. Run `scripts/test_agentic_docs.sh`: it fails when a leader tool is missing
   from its page.

### How to add a guide topic

Wrap a section of `../roles/leader.md` in `<!-- part:name -->` and
`<!-- /part -->`. It leaves the prompt and becomes readable with
`application_workflow` action `guide`. Point to it from the prompt in one
line, as `leader.md` does for `accounts`.

### How to test a leader change

```bash
cd agentic && cargo test leader::      # moves, handovers, choices
cd agentic && cargo test start::       # launch arguments, leader reads
cd agentic && cargo test mcp::         # the tools
```

---

## References

| File | Responsibility |
| --- | --- |
| [`../src/leader.rs`](../src/leader.rs) | Choosing the program, moves, handovers, handoff and digest |
| [`../src/start.rs`](../src/start.rs) | Starting a task, the leader's first message and `leader.args` |
| [`../src/worker_tools.rs`](../src/worker_tools.rs) | Claude and Codex leader arguments |
| [`../src/opencode_worker.rs`](../src/opencode_worker.rs) | The OpenCode leader's isolated configuration |
| [`../src/mcp.rs`](../src/mcp.rs) | The leader MCP server: catalog, effects, permissions, dispatch |
| [`../src/workflow.rs`](../src/workflow.rs) | `application_workflow` actions, the inbox, guides |
| [`../src/watch.rs`](../src/watch.rs) | The dispatcher and the leader nudge |
| [`../src/board_tui.rs`](../src/board_tui.rs) | The board's loop that runs the dispatcher and handovers |
| [`../src/context_limit.rs`](../src/context_limit.rs) | Compaction at a share of the context |
| [`../src/execution.rs`](../src/execution.rs) | Which revisions need you |
| [`../src/roles.rs`](../src/roles.rs) | Roles, groups, lookup order, parts, specialists |
| [`../src/accounts.rs`](../src/accounts.rs) | Account switches per task and group, holds |
| [`../src/worker.rs`](../src/worker.rs) | Candidate selection and the 95% and 100% gates |
| [`../src/team.rs`](../src/team.rs) | Starting agents, usage-limit approval, pause and resume |
| [`../roles/leader.md`](../roles/leader.md) | The leader's rules and its guide parts |
| [`ARCHITECTURE.md`](ARCHITECTURE.md) | The whole design |
| [`TASK_FLOW.md`](TASK_FLOW.md) | A task from the workspace to the pull requests |
| [`GLOSSARY.md`](GLOSSARY.md) | The words this page uses |
| [`usage.md`](usage.md) | Using a team, the board, settings |
