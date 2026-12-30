# Using devAgentics

[The developer documentation](README.md) explains how devAgentics works:
the pieces, a task from start to finish, and every tool the leader and the
workers use.

devAgentics runs a team of agents on one task. You talk to one of them, the
**leader**; the leader opens the others (a planner, executors, any role you
write), gives each one order at a time, checks the results, and opens linked
draft pull requests for you to review. devws, the repo this folder is in,
shows it all: the panels, the states, the worktrees.

## Install

`./install.sh` in the devws checkout builds `devagentics` from this folder when
Rust is installed (`cargo install --path agentic --locked`, by hand if you
prefer). `devws agentic` and the `devws agent …` commands are in devws itself.

## Start a team

```sh
devws agentic                         # choose the repo and the branch
devws agentic owner/repo feat/login   # a branch of a GitHub repo
devws agentic ~/Projects/my-app       # a folder as it is
```

devws makes the worktree, calls `devagentics task start <folder>`, and opens
the workspace: the leader on the left, the team board beside it, the agents
under the board. Tell the leader your goal. The team's workspace is
`dev-<folder>-team`, so the folder's own workspace (`devws <folder>`,
`dev-<folder>`) can stay open beside it.

## The groups

Every role is in one of three groups (`group` in its file):

- **CTO**: the leader. It talks to you, starts the agents, sends every order
  and decides what is done.
- **Seniors** (a planner, a designer, a QA…) never write the repo. They plan
  an execution and answer questions about it. Every file is forbidden in
  their orders, so a change fails their report.
- **Factory floor** (the hammers) write the repo, and only run steps from a
  senior's execution plan that the CTO accepted.

## What happens

1. **Plan.** A read-only planner interviews you about the whole system and,
   with validated slices on, agrees the slice map with you. It proposes the
   baseline: the goal, non-goals, decisions, items and milestones. You approve
   it in the leader's chat (it records `approve`), or with `devagentics task
   approve <task>`. Agents that write can't start before.
2. **Setup.** The leader configures the runner (the containers checks run
   in) and the checks, and splits the work into lanes: back, front, docs…
   Each lane is a worktree of its own.
3. **Slices.** You start each slice you'll see: Grill me, Add a note or Go,
   on the board, the devws page or `devagentics slice start`.
4. **Work.** The leader gives each worker one order at a time. Workers edit
   in a container on a snapshot of the project, commit to their lane, run the
   order's checks and report. devAgentics verifies the report before the
   leader hears.
5. **Review.** The lane merged onto the task branch is checked on the whole
   suite, then a code-reviewer approves it, and the leader accepts it: it
   merges.
6. **Check.** When a slice's work is merged, its check card comes to you:
   Yes, Change, or No (its merges are reverted).
7. **Pull requests.** Each slice you say Yes to is pushed to one draft pull
   request per repo against main, each linking the others, with a Progress
   section. Ask the leader to push at any time. Once everything is done the
   pull requests are marked ready. You review them.
   `devagentics task publish <task> off` makes the leader ask before each push.

The leader asks you (`escalate`) for what it cannot decide.
[TASK_FLOW.md](TASK_FLOW.md) follows every stage in the code.

## The board

The column beside the leader runs `devagentics board <task>`. Above every
view, a rounded frame holds the task and branch with how many things need you
in its top edge (`● 2 need you`, hidden at none), the views, a progress bar of
accepted work (braille dots, `⣿` done and `⣀` left, which every terminal
draws as a texture): a reviewed task counts its baseline's items
(`4/56 · 7% · +24 helper steps`, the leader's plans, preflights and
corrections apart), a legacy task its steps; and a row per account with its
5-hour and week limit bars (green, yellow from 60 %, red from 85 %; narrow
panes keep the 5-hour bar). A pane too short for the frame keeps its top row.

The default **Overview** is one list of sections, each after a blank line and
left out when empty: **Needs you**, only what you must act on: a dispatcher problem, slices to
start or check, images to approve, the leader's question to you
(`● leader asks: …`), a plan revision, leader calls waiting for your
approval (`⚠ p7 open_prs · external · {…}`, with the exact arguments you
approve), and agents waiting or gone. Workers' questions go under **Questions
for the leader**, and failed steps under **Leader reviewing**; **Preview**, while the team runs an application for
you to look at (`◆ http://127.0.0.1:13000 · 3h40 left`, see
`preview_start`); **CTO**; **Leader reviewing** (steps reported,
failed, blocked or sent back, which the leader acts on); **Leader backlog**
(the steps it left); **Seniors** and
**Floor**, each agent with its number, id, program (and lane) and state
(cost and tokens are in the Usage view),
over a dim line with its current step, the steps it got accepted and its
retries; the number of queued orders; and **Done**, finished work by spec:
one row per spec whose steps are all accepted, newest first, with its step
count and retries (Enter lists its steps). A step's spec is the `spec` its
order named (`send_order`); without one, its id up to the last numbered
part (`H2f.3` and `H2f-execution` are `H2f`, `RP-B3-support` is `RP-B3`), or
the step alone. Specs read as code releases: the task is major version 1,
each spec a minor release in the order it started (`1.1.0`, `1.2.0`…), each
of its steps a patch (`1.2.1`, `1.2.2`…), with the leader's own names in the
details. The leader names new work this way: `task_status` gives it
`next_version`, and a spec already named as a release (`1.87.0`) keeps it.
Done has a fixed height of 15 rows and scrolls through the rest. The leader
is the CTO's first row; Enter on it shows its pane and state, effective
permissions, fallback (active or standby), whether the plan is approved and
the task paused, and its pending permission requests. A step the leader has
left, waiting more than 10 minutes while the leader is not working, moves to
the **Leader backlog** card under the CTO, with how long it has waited. It is
the leader's work, not yours, so it stays out of Needs you; to remind the
leader, write to it from its details. In the details of a NEEDS YOU row, a
step or the leader, Enter (or `m`, a click in the "To the leader" box, or a
paste) starts a message, and Enter sends it; an empty message is never sent.
The
frames use the devws menu's muted blue accent, while green marks successful
states. Selection skips section titles, second lines and blank lines, and the wheel
scrolls the whole list, down to the oldest done step. Panes under 60 columns
drop the week limit bar.

The board reads the team (states, usage, limits) in the background, so slow
readings never hold up keys or the wheel; every pending wheel turn is applied
before the board draws again.

Use Tab / Shift-Tab to move between six views:

- **Overview** shows what needs you, what is being built (the BUILDING card: the
  first part of the plan not done yet and its items still to do, in plain
  words), the team and the work done.
- **Agents** lists running and lost agents by group. `c` also shows the inactive
  role catalog. Each row distinguishes pane activity from its current order.
- **Plan** explains the plan's codes: each part (`D`: its release and what it
  delivers) with its progress, each item in plain words (`D4  Move reusable
  evidence inspectors and add system side panel`) and its state, and under it
  what serves it now (its plan step, the agent on it) and its tests (`D4-AT`,
  written first). Enter shows what the item does, when it is done and what it
  needs first. An agent's "now" line also names the item a helper step is for.
  A part that is a slice leads with its mark and status
  (`● S3  Login form · slice · waits for your check  2/2`), says why it waits
  when it does, and has a **Check card** row: Enter shows the card, what the
  leader went on, your answers, what was not verified and your verdicts.
- **Steps** shows unfinished work, each row marked (`✓` accepted, `⠋` ordered,
  `●` to review, `⚠` failed, blocked or sent back). `c` includes completed steps.
- **Activity** shows events newest first; Enter reveals the complete event text.
- **Usage** opens with **TEAM USAGE**: everything the team used, from every
  log of its leader and its workers, today, in 7 and 30 days and all time:
  the whole team, then each agent (most used first) and each model, in
  tokens and in US$ at API prices (`+` means a model without a price in
  `agent_prices.tsv`). It is read in the background every two minutes
  (`devws usage team <task>`). Below it: account limits and the leader's and
  running agents' usage. The devws menu's **◷ Usage history** (`devws
  usage`) sums every team, workspace, account and model on this machine.

The mouse works too: click a row to select it and click it again to open its
details, click a view's name in the header to show that view, and click
outside the details to close them. Use `j`/`k`, arrows, or the mouse wheel to select rows, PgUp/PgDn (`b`/space)
to move a page, and `g`/`G` or Home/End for the first/last row. Enter opens full,
wrapped details in a titled dialog inside the info panel, as tall as its
content (up to the pane), just below the selected row (above it when there
is no room below), with the board visible around it. The same movement keys scroll within the dialog; Esc or
`q` closes it and returns to the selected row. Selection and dialog scrolling
stay on the same item when the team refreshes; if that item disappears, its
dialog closes. Short panes keep attention counts and scrolling; `z` zooms the
pane and `?` shows all shortcuts in the same kind of dialog.

On an agent row, `o` goes to its workspace and `v` peeks it under the board;
peek again to send it back. The first nine agents also have direct `1`–`9`
shortcuts and `p` followed by a number to peek. Selected-row navigation works
with any number of agents. `L` returns to the leader by pane identity, `l`
toggles Activity, and `r` refreshes. `q` closes details/help, or quits the board; the team goes on, as its
dispatcher runs on its own.
The board runs the dispatcher while open, so quitting the board stops its
dispatcher.

The popup menu's **Team** tab opens these views or the leader, including from a
group workspace. It focuses the existing board and never starts another
dispatcher. Team sidebar entries show name and status on the first line and the model in a
dim line below when known. Long model identifiers wrap; narrow sidebars use
compact status icons. Normal workspaces retain branch, Git/PR, agent, and editor
details, with known models below the agent line. The current team opens
its tree; Right/Left expands or collapses it. Working and
attention counts remain visible on collapsed teams. Search includes hidden
agents and reveals their team path without replacing manual expansion choices.

The **ACCOUNTS** card, under the leader, has a switch for every account
registered in devws (`devws agent accounts`): `[━━● on ]` or `[○━━ off]`, with
its 5-hour and weekly use. Select one and press **Space** to turn it on or off
for this task. No new agent starts on an account that is off: a role falls
through to its next program that is on, and the leader never moves to one.
Agents already running keep running (a leader on an account you turned off
says `leader still on it`). The last account that is on stays on. The leader
hears every change and sees the switches in `task_status` (`accounts`, with
`enabled` for the global switch and `leader`/`senior`/`floor` for each
group's, with each group's picked model).

These are the global switches. Under them, **LEADER ACCOUNTS**, **SENIOR
ACCOUNTS** and **FLOOR ACCOUNTS** have a switch per account for that group of
this task: an agent starts only on an account that is on both globally and for
its group (a group switch that is on while the global one is off reads `off
in ACCOUNTS above`). Each group keeps at least one account on.

LEADER ACCOUNTS lists the accounts that can lead this task. The leader never
starts on, moves to or is picked onto an account that is off for it, even
when its own has run out, while the workers may keep using that account.
Turned off for the account it leads on now, the leader moves to its other
program once its turn is over; when that one cannot take over, the switch
stays on and the board says why.

In a reviewed task Codex leads and runs writers only once you put the team
on Codex, because Codex cannot turn its shell off: a worker's writes stay in
its snapshot and nothing has network, but its shell can read host files.
Until then LEADER ACCOUNTS lists each Codex account as `off · needs the
Codex team`, and Space on it turns the team on: one switch lets Codex lead.
The **Codex team** row switches it either way, as
`devagentics task codex-team <task> on|off` does,
and the leader hears it. Codex reviewers come on with it. The leader moves to
Codex only when a Codex account is on for the leader and the leader restarts.

## Validated slices

A new reviewed task is worked in **validated slices**: wrong small, wrong
cheap. The leader first grills you about the whole system, then agrees the
**slice map** with you: how many slices, what each one lets you see, and
which ones build on which. Nothing is ordered before you approve it.

- **A slice** holds at most 3 steps and ends in a **check card** you can do
  in five minutes: what to open, at most 5 steps, and what you should see.
  Work you would not see (refactors, test setup, images) is an *internal*
  slice that checks and reviewers validate without you.
- **Where they stand.** The overview's **SLICES** card is the slice map:
  `SLICES · 3 of 8 checked`, then one row per slice in plan order with its
  mark (`●` needs you, `◐` under way, `○` queued, `✓` checked, `↺` No,
  starting again) and status: waits for you to start it, grill me (questions
  open), in progress (items done), work done and being checked, waits for
  your check, Yes, Change (its follow-up), or internal. PROGRESS adds
  `slices 3/8 checked`.
- **Starting it is yours** (NEEDS YOU, its dialog under the devws page's Needs you, or
  `devagentics slice start`): **Grill me** (the leader asks at most 7
  questions in its pane, each with its recommendation), **Add a note**, or
  **Go** (the leader goes on its recommendations, listed on the check card
  as assumptions).
- **Checking it is yours** once its steps are accepted and its checks pass:
  **Yes** (what builds on it may start), **Change** with a note (it becomes
  a small follow-up slice; nothing done is reset), or **No** (its merges are
  reverted on the task branch and it starts again; a revert that would
  conflict with later work is refused, so you answer Change instead).
- Slices that build on one you have not checked wait; independent ones go
  on, with at most 2 waiting for your check at once. Silence is never a Yes.
- Changing the slice map is yours; only the follow-up of your own Change is
  the leader's.

`devagentics task slices <task> off` works a task in milestones as before;
`on` makes an existing task plan its remaining work as slices.

On the board, OpenCode is offered to the floor: the `opencode` row under
ACCOUNTS is OpenCode's global switch and the one under FLOOR ACCOUNTS its
floor switch. Its senior and leader switches stay in the devws menu's OpenCode
screen (or `devagentics opencode switch senior|leader on`), off by default.
All of them are the home-wide settings of `opencode.toml`, so they hold for
every task.

The accounts are the ones devws runs (`devws agent accounts`): those
registered in `DEVWS_AGENTS`, then each installed program (Claude Code, Codex,
Antigravity) that no registered name runs, by its bare name.

Each row under LEADER, SENIOR and FLOOR ACCOUNTS shows the model that group's
agents start on that account with. The leader starts on a model picked for it
the next time it starts on that account, at a handover or a restart, since a
restart loses its conversation. A model marked `*` is a default, nothing picked
for this task: each of the group's roles brings its own (the floor's rule
applied), and a role that names none runs its program's own (`devws agent
default-models`: the account's config, else Codex's first listed model,
Claude's Opus, agy's Gemini 4 Carbon). OpenCode's default is the devws menu's
model. **Enter** on it
drops a picker down under the row: **Default**, the models devws knows for the
program (for opencode and Antigravity, what `opencode models` or `agy models`
lists with your logins, `devws agent models <account>`), and **Type a model…**
to write any other. The pick
holds for this task only and replaces the role's model for that group on that
account; Default goes back. For opencode, Default is the devws menu's model.
The leader hears every change, and `task_status` shows the picks (`accounts`:
`senior_model`, `floor_model`). Agents already running keep their model.

Details are laid out for reading: `Label: value` lines with the label in
bold, JSON arguments over indented, tinted lines, inline numbered items and
long paragraphs one per line, and `code` and **bold** marked. A NEEDS YOU
row turns grey once you open its details and shows `✉` once you write to
the leader from it. The board keeps this in the task folder
(`board-seen.json`), and a row whose text changes is new again.

A permission row says what the leader wants to do (`Start a preview of the
app, for you to open`); its details say what that does on this machine,
since when it waits, and last the exact call.

The details of every NEEDS YOU row (a permission, a question, an agent that
needs you, a step the leader left), of a step, and of the leader have a **To the
leader** box: press **m** to write in it, **Enter** sends, **Esc** cancels. The
leader gets it with what it is about (the permission's call and status, the
question, the step's status and attempts) and is woken to read it; a leader
waiting for you takes it as your answer.

`devagentics board <task> --once` prints an overview without a dispatcher;
`--view overview|agents|plan|steps|activity|usage` selects another view, and
`--width`/`--height` set the printed dimensions.

## Rules devAgentics keeps

- One agent that writes per worktree: when the repo has lanes, only in a
  lane, one per seat. A lane's first writer takes the lane's worktree; another
  takes the lane's next seat, a worktree and branch of its own with the lane's
  files, image and checks, up to `max_seats` (2, in `task.toml`). Two seats
  never hold orders whose files may overlap: their `allowed` globs must part
  at a folder before a wildcard (`web/Team/**` and `web/History/**`), or the
  order is refused with the other order named.
- No agent that writes before you approve the plan; a new plan needs approval
  again.
- At most `max_agents` writers running (3 by default), and as many read-only agents
  (planners, reviewers) apart, so an idle senior never keeps a writer from
  starting. No new agent starts while this machine is busy: a 1-minute load
  above 1.5 per CPU or under 10% memory free (`task.toml` `[host]`
  `load_per_cpu`, `memory_free_percent`). The leader is told why, the board
  shows a HOST card, and an idle agent can still be reused. Check containers
  are counted against Docker's own CPUs and memory (on macOS, Docker
  Desktop's VM), so they never overcommit it. Every agent panel, and the
  programs a worker panel starts for its turns, run inside devws's agent
  resource limits: a systemd slice on Linux, a lower priority on macOS
  (`devws agent resources`). An agent with nothing open (no order, message, question or review, and for a
  writer no step waiting to merge) is closed after `idle_close_minutes` (30, in
  `task.toml`; 0 keeps them), a reviewer after 15, so it can take the next review: idle, it uses no tokens but
  holds memory, and woken hours later it pays for its whole conversation again.
  It leaves a handoff note in the team's memory first, which the next agent
  finds with `memory_search`. The leader also stops agents at the end, near a
  limit, or to make room.
- No new agents on an account at 95% of its week or five-hour limit. Workers
  automatically try available alternatives, including Claude → Codex, without
  asking you again. Their role, lane and queued work stay the same. See
  [worker availability](WORKERS.md).
- Project-local agent start, stop and replacement require no extra approval.
  Adding another repository still asks first; publishing pull requests asks
  only in a task whose `publish` setting is off.
- **The leader has two programs**: its role's and its role's `[fallback]`
  (the built-in leader's are Claude, and Codex `gpt-6.1-sol`, effort medium).
  It moves from the one it runs on to the other, either way:
  - **on its own**, when the account it runs on has used 95% of its 5-hour
    window or of its week, unless the other's has too (then it stays);
  - **when asked**: tell the leader (it calls `switch_leader`), or run
    `devagentics leader switch <task>`. Refused when the other account has
    run out.
  - **to any account you pick**: **⇄ Change leader…** in the devws menu's
    Team tab, or `devagentics leader use <task> <account>`
    (`devagentics leader choices <task>` lists those that can lead). It
    takes over once the leader's turn is over and leads from then on.
    Refused for an account that is off, has run out, or cannot lead.

  At start the leader starts on its role's program, or on the other when
  that one has run out. While it runs, the board hands it over once it has
  finished its turn: its pane restarts on the other program, which catches up
  from `task_status` and the log (the conversation does not go with it) and
  tells you. The board's leader row says `· fallback` while it runs on the
  fallback, `task_status`'s `leader` shows both programs, and the log says
  why each move happened. The leader keeps its two-program policy; your own
  `leader.md` sets its fallback, or none (then it never moves):

  ```toml
  [fallback]
  agent = "codex"
  model = "gpt-6.1-sol"
  effort = "medium"
  approvals = "auto"   # Codex's reviewer answers, not you
  ```
- A senior changes no files; the factory floor runs only an accepted plan's
  steps.
- Agents talk to the leader, and a hammer to the senior whose plan it
  follows. They cannot push, open pull requests, or start agents.

## Commands

| Command | What it does |
| ------- | ------------ |
| `devagentics task start <folder> [--leader <agent>]` | Make the task for a worktree, or find it; prints its id, the leader's agent and its arguments file (what `devws agentic` calls). `--leader` names the devws agent that leads, kept for the task |
| `devagentics task leader <folder>` | The devws agent that leads the worktree's team now, or the leader role's with no task yet |
| `devagentics task approve <task>` | Approve the plan (the leader does it when you say yes) |
| `devagentics task status <task>` | Where the team stands, as JSON |
| `devagentics task slices <task> on\|off` | Work the task in validated slices (on by default for new reviewed tasks): small slices you check before what builds on them starts |
| `devagentics slice list <task>` | Each slice: its check card, your start choice, the leader's questions, your verdicts and why it waits |
| `devagentics slice start <task> <milestone> --grill\|--note "…"\|--go` | Start a slice: be grilled first, add a note, or let the leader go on its recommendations |
| `devagentics slice verdict <task> <milestone> yes\|change\|no [--note "…"]` | Your verdict on a slice's check card |
| `devagentics task report <task> [--json]` | What delegating each step cost: attempts, orders, agents, wall time and the workers' tokens (from their turns), with how many steps were accepted on the first try; the leader reads it as `application_workflow` `delegation_report` |
| `devagentics task pause\|resume\|cancel <task>` | Stop new deliveries and agents; start again the agents whose panels went; stop every agent |
| `devagentics task archive <task> [--delete-lanes] [--force]` | Put a finished, stopped task away in `~/.devagentics/archive/`: its history is saved first, and its id is free again. `--delete-lanes` also removes lanes whose work is merged and clean |
| `devagentics task list` | The tasks |
| `devagentics leader switch <task> [--reason "<why>"]` | Move the leader to its other program once its turn is over |
| `devagentics leader use <task> <account> [--reason "<why>"]` | Move the leader to that account once its turn is over (the devws menu's Change leader) |
| `devagentics leader restart <task> [--reason "<why>"]` | Start the leader again on its account once its turn is over, with its handoff: after an update, it loads its new tools and role |
| `devagentics leader choices <task>` | The accounts that can lead, and how each stands |
| `devagentics role list [--repo <path>]` | The roles and where each comes from |
| `devagentics role set <role> [--model M] [--effort E] [--approvals A] [--repo <path>]` | Changes those settings in the role's file; an empty value removes one |
| `devagentics role choices <role> model\|effort\|approvals [--repo <path>]` | The values the role's program takes for a setting |
| `devagentics plan write` | Store a plan from standard input (a senior runs it): the overall plan until you approve one, then the execution plan of the step it was ordered |
| `devagentics plan show <step>` | Print a step's execution plan (a hammer runs it) |
| `devagentics web` | The devws page on http://127.0.0.1:13100 (`DEVAGENTICS_WEB_PORT`): every team, its images to approve and its reference images; a board starts it when it does not run |
| `devagentics references url\|list <task>` | The team's page on the devws page; what waits for you and what you answered |
| `devagentics references give <task> <image> [--note "…"]` | Give the designers an image of your own |
| `devagentics references show <task> <step> <file>="note" …` | Put images the team made (files in the task's folder) on the page for you to answer, a note each |
| `devagentics references withdraw <task> <step> --reason "…"` | Take back a step's images that no longer matter; a finished step's leave on their own |
| `devagentics references view <task> <id>` | Draw one image in this terminal with chafa (`u1`, or `G9/1/r2` from `list`) |
| `devagentics references answer <task> <step> --approve r1 --reject r2,r3 [--comment-on r1="…"] [--comment "…"]` | Answer a step's waiting references without the page: each one approved or rejected |
| `devagentics ask "<question>"` | A hammer asks about its order; the senior who planned it is told |
| `devagentics answer <q…> "<answer>"` | A senior answers; the answer is typed into the hammer |
| `devagentics report done\|blocked --order <order-id> "<text>"` | An agent reports (run by the agent, in its pane) |
| `devagentics board <task> [--once] [--view <view>]` | The team board (and the dispatcher): the workspace's team pane. `--once` prints it as text |
| `devagentics watch <task> [--once]` | The dispatcher alone, with the log as plain lines |
| `devagentics mcp <task>` | The leader's tools, as an MCP server on stdio |
| `devagentics task leader-cli <task> on\|off` | Opt a reviewed task in or out of direct Leader status reads, on any leader program whose shell can be held to that one command (Codex; Claude Code 2.1.331, the versions `scripts/probe_claude_leader.sh` passed; OpenCode 1.19.6); otherwise the leader stays on MCP |
| `devagentics task compact-at <task> 50\|off` | Have the task's Claude and Codex agents compact their conversation once it fills this share (10–90%) of the model's context: managed workers from their next turn, the leader after `devagentics leader restart <task>`, panel agents when they start again. Claude takes the share (`CLAUDE_AUTOCOMPACT_PCT_OVERRIDE` through `--settings`); Codex takes the share of the model's window in tokens (`model_auto_compact_token_limit`). OpenCode and Antigravity keep their own |
| `devagentics leader-read <task> progress` | Compact JSON progress from the opted-in task's primary worktree root |
| `devagentics leader-read <task> order <id>` | Compact JSON order and check evidence from the same worktree root |
| `devagentics leader-read <task> inbox` | Pending Leader messages, roster and ready work. Acknowledge handled IDs through MCP. |
| `devagentics leader-read <task> guide <topic>` | A part of the leader's role its prompt leaves out (`accounts`, `reviewed`, `legacy`, `previews`); the same text as `application_workflow action=guide` |

The leader's tools are listed in [LEADER.md](LEADER.md), and every command in
[CLI.md](CLI.md).

## Roles

A role is a Markdown file: settings between `+++` lines, then the agent's
instructions.

```markdown
+++
agent = "codex"        # a DEVWS_AGENTS name: claude, codex, antigravity, claude_work…
model = "gpt-5"        # optional
effort = "high"        # optional
writes = true          # whether it changes the repo it works in
group = "floor"        # cto, senior or floor; by default floor if it writes, else senior
sandbox = "workspace-write"   # optional (Codex)
approvals = "on-request"      # optional: Codex's -a, or Claude's permission mode;
                              # "auto" works without asking you (Claude's auto
                              # mode, Codex's --approve-for-me). Without it,
                              # Claude runs the leader in auto mode, a role
                              # that writes in acceptEdits, the rest in default
description = "Writes the tests"   # optional: the board's line for the role
references = false     # optional: shows the user images to approve, and plans
                       # only from the ones they approve (a designer)
+++
You write the tests for the step you are given…
```

### The team's history in the repo

A task's state lives in `~/.devagentics/tasks/<task>/`, on the machine that
runs it. So that the work can go on elsewhere, every accepted step also
writes the team's history into the repo and commits it on the task's
branch: `.devagentics/history/<task>/` with `history.json` (the accepted
steps, in order, with their version, which in a reviewed task is the item's
scope; whether the plan was approved; the baseline, reviews and
integrations), `plan.md` and the seniors' execution plans in `plans/`. The
commit, which names the step, takes only those files, so an
agent's work in progress in the same worktree is left alone, and the work
check ignores that folder. When saving fails, the step stays accepted and
the log says why.

Push the branch, start the team on it on another machine (`devws agentic`),
and the new task loads that history: Done and its release versions are as
they were, `next_version` goes on from the highest, the plan is still
approved, and the execution plans are back. The leader is told it continues,
reads `task_status` and the plan, and tells you what is done and what comes
next. Agents and open orders do not carry over: the leader starts new ones.

`devagentics history save <task>` writes and commits the history at any time,
for example before you push the branch to carry on elsewhere.

The factory floor runs on Claude Sonnet or Codex Luna only (`gpt-6-luna`):
a floor role's model, and its alternatives' when the account runs out, stay
only when they are a Sonnet or a Luna; anything else (Opus, Claude's
default) becomes one of them.

Only the `leader` is built in. Every other role is a file of yours: put them in
`~/.devagentics/roles/<name>.md`, or in a repo's `.devws/roles/`; a file with
a file named `leader` replaces the built-in one, and a repo's beats yours.

To change a role's model, effort or approvals without opening its file, use
**⚙ Team roles** in the devws menu's Agent tab, or `devagentics role set`. It
rewrites only those lines of the file the role comes from, and takes only the
values the role's program knows (Claude: effort `low` to `max`, approvals
`default`, `acceptEdits`, `plan`, `auto`, `bypassPermissions`; Codex: effort
`minimal` to `xhigh`, approvals `untrusted`, `on-request`, `never`, `auto`);
any model name may be typed. Agents started from then on use it; running ones
keep theirs. The leader is not changed this way: Change leader moves it.

Codex asks "Trust this folder?" in a folder its settings do not trust, and a
task's lanes are new folders. So when devws starts a Codex agent in a folder
inside `~/.devagentics/tasks` (`$DEVAGENTICS_HOME/tasks`), it adds that folder
as trusted to the account's `config.toml`, as answering the question would.
It never trusts another folder for you.
`roles/samples/` in this repo has a planner (a senior) and an executor (the
factory floor) to copy from; the
leader sees the roles there are in `task_status` and uses only those.

## Skills

A **skill** is know-how for this project in a Markdown file: how to build and
test the firmware, what "done" means for a test, what a reviewer looks for.
devAgentics offers each order the skills that fit it, and the worker reads
one in full only when it needs it. A skill is text only: it adds no tool, no
script and no file to the containers.

```markdown
+++
description = "Build and test the ESP-IDF firmware: idf.py targets, the test runner"
roles = ["executor", "code-reviewer"]   # optional: only these roles
lanes = ["firmware"]                     # optional: only orders in these lanes
paths = ["firmware/**"]                  # optional: orders whose files match
+++
How to build the firmware…
```

- **Where they live.** The name is the file name (lowercase letters, digits,
  hyphens), and the description is one line of at most 200 characters.
  Skills come from three places, each replacing the one before for the same
  name:
  - built in;
  - yours, in `~/.devagentics/skills/`;
  - the repo's, in `.devws/skills/`.

  A project can replace a built-in skill with its own.
- **Built in:**
  - `shared-standards` (every worker's turn carries it);
  - `backend-standards` and `frontend-standards`;
  - `acceptance-tests`: what "done" means for a test, and never weakening
    one;
  - `reviewing-a-candidate`: the reviewer's checklist;
  - `runner-images`: an image with every tool its checks call.
- **Orders.** When the leader sends an order, the skills whose rules all
  match (the agent's role, its lane, the order's files) are listed at the
  end, one line each. The worker reads one with `worker action=skill
  name=<name>`, on Claude, Codex or OpenCode.
- **Roles.** `skills = ["backend-standards"]` in a role's settings adds
  those skills' text to its instructions when an agent starts. A misspelled
  name refuses the start, naming the fix. New roles from
  `roles/samples/` name their skills this way; role files you already have
  keep what they hold.
- **The leader.** A skill with `roles = ["leader"]` is the leader's own:
  it lists them with `application_workflow action=guide topic=skills` and
  reads one by its name.
- **Seeing them.**
  - `devagentics skill list [--repo <path>]` lists every skill and where it
    comes from.
  - `devagentics skill show <name>` prints one.
  - A step's details on the board say `Skills: offered a, b · read a`, and
    the Activity view shows both lines.

## Where things are

`~/.devagentics/tasks/<task>/` (`DEVAGENTICS_HOME` changes it) holds:

| File | What |
| ---- | ---- |
| `task.toml` | The branch, the workspace, the repos, their checks |
| `state.json` | Agents, steps, orders, plans, questions, what waits to be delivered |
| `log.jsonl` | Everything that happened, written by devAgentics only |
| `plans/<step>.md` | The seniors' execution plans (a reviewed task keeps its plan in `state.json`; legacy tasks also have `plan.md`) |
| `lanes/<name>/` | Each lane's worktree |
| `leader.args`, `agents/*.args`, `mcp.json` | How the agents were started |
| `checks/<order>-<time>-<pid>/` | Each check run: `evidence.json` and its logs |
| `candidate-checks/`, `milestone-checks/` | The merge checks and milestone checks |
| `workers/<agent>/` | Each worker's raw turns and results |

Every file and folder, with an example of each: [STATE.md](STATE.md).

The state is exact and kept under a lock; ai-memory is for what the team
learned, not for where it stands. With ai-memory installed, devAgentics keeps
each report, each step decision and, when the leader moves, where the task
stood and the outgoing leader's handoff, in the `devagentics-tasks` project
(`tasks/<task>/`). A new leader opens with them, and an order carries what the
agents before saved about its step. Agents add notes with `memory_save` and
find them with `memory_search`. See them in ai-memory's web UI (the devws
menu's Agent › Memory…).

## After a restart

`devws restore` leaves an agent team alone. Run `devws agentic <folder>` to
get the leader back (it finds the same task), then `devagentics task resume
<task>` to start the agents whose panels went, each told its open order again
in a new conversation.

## Settings

| Variable | Default | What |
| -------- | ------- | ---- |
| `DEVAGENTICS_HOME` | `~/.devagentics` | Where tasks and your roles are |
| `DEVAGENTICS_DEVWS` | `devws` | The devws command |
| `DEVAGENTICS_TMUX` | `tmux` | The tmux command (for pane markers) |
| `DEVAGENTICS_GH` | `gh` | The GitHub CLI |
| `DEVAGENTICS_CHECK_TIMEOUT` | `900` | Seconds a legacy host check may run (a reviewed check uses the runner's and the profile's `timeout_seconds`) |

Every setting: [CONFIGURATION.md](CONFIGURATION.md). The board in detail: [BOARD_AND_WEB.md](BOARD_AND_WEB.md).

## Antigravity agents

An Antigravity account (`agy`, kind `antigravity` in devws) runs any role in a
legacy task, the leader too. Reviewed tasks (the default) refuse it. Its arguments are `-i <first message>`,
`--model`, `--effort` and `--mode`. `--mode` is the role's `approvals`
(`accept-edits`, `auto` or `plan`), else `accept-edits` for a role that writes
and agy's own asking for the rest. A role that writes also gets `--add-dir`
for the folders it writes in outside its worktree.

Its session's `--settings` let the `devagentics report|plan|ask|answer`
commands run without asking, as Claude's `--allowedTools` does, and, for the
leader, its tools (`mcp(devws_devagentics/*)`). agy reads MCP servers only
from plugins in its config folder: devws's plugin
(`~/.gemini/config/plugins/devws`, installed on every agy start) serves the
leader's tools from the `--mcp-config` file devAgentics passes, which devws
takes off agy's command line.

The floor runs Gemini Flash (`gemini-3.8-flash-medium`, or the Flash the role
names). With no fallback named, an agent falls back to Codex. A reviewed task
refuses Antigravity: it has no locked-down worker adapter.

## OpenCode workers

Floor and senior agents can run on [opencode](https://opencode.ai) to save
Claude and Codex usage, on a cheap model such as Zen's DeepSeek Flash. The
devws menu's **◆ OpenCode** screen (Agent tab) does it all; the same is
`devagentics opencode`:

```bash
devagentics opencode show                          # switches, models, account
devagentics opencode switch global on              # mandatory: off, nothing runs on opencode
devagentics opencode switch floor on               # and/or: senior
devagentics opencode model floor opencode/<model>  # from `opencode models`
devagentics opencode switch leader on              # a reviewed leader, when Claude and Codex run out
devagentics opencode model leader opencode/<model> # a stronger one you pay for
```

- **Switches.** The global switch is mandatory: while it is off, the floor's
  and the seniors' switches are kept but ignored (`show` says `ignored`), and
  no agent runs on opencode, even one whose role names it. With both on, a
  group's agents try opencode first, on the group's model, and fall back to
  their role's Claude or Codex program when opencode cannot start them. These
  switches do not move the leader. A reviewed task's leader runs on opencode
  when you pick an opencode account to lead it, or as its last resort: with
  `devagentics opencode switch leader on` and `devagentics opencode model
  leader <provider/model>`, a leader whose program and fallback have both used
  95% of a window moves to opencode on that model when the account has credit
  left (the devws menu's balance; unknown or zero credit keeps it waiting), and
  moves back to its own program, or else the fallback, once one has room. On
  opencode it runs in an isolated configuration with only the leader's tools;
  legacy tasks never use it. Saved
  in `~/.devagentics/opencode.toml`;
  agents started from then on follow it.
- **Account.** The screen registers the `opencode` devws agent (its folder is
  opencode's data folder's parent, `~/.local/share`) and runs `opencode auth
  login`: pick OpenCode Zen and paste its key. devws keeps no key.
- **Usage and credit.** What opencode agents used is in the board's USAGE
  card, the header and `devws usage`, at what Zen billed. Zen has no balance
  API: enter the balance on the screen (Set balance) and devws counts what was
  spent since against it. An account with nothing left takes no new agents;
  a credit or limit error from the provider makes the agent fall back too.
- **What each may do.** Legacy floor agents run `devws-floor` (edits allowed),
  seniors `devws-senior` (no edit tools). Reviewed workers use the managed
  MCP-only adapter: reads, edits, commands, checkpoints and reports go through
  authenticated worker tools. Read-only roles remain read-only.
- **Reviewed teams.** OpenCode floor and senior workers use the existing
  switches and models, whatever program the leader runs: a task put on Codex
  tries Codex before Claude, but OpenCode switched on for a group stays first. The adapter
  verifies its isolated configuration before becoming ready; unsupported
  versions or inherited tool configuration cause startup fallback. Conversations
  continue by exact session ID. After a turn claims work, a failure retains it
  for explicit recovery instead of automatically replaying it.

- **A refused worker moves on by itself.** When a worker's account refuses
  it (no credit, a usage or rate limit) before the worker did anything, the
  dispatcher restarts that worker on its next account with the same work, and
  the account takes no new agents of the task for 30 minutes (`task_status`
  accounts show `held`). A turn that already used a tool still waits for an
  explicit recovery.

- **Pick the account.** A new agent tries its role's programs, then every
  other account that is on for its group. Ask the leader for a specific one
  ("start a hammer on opencode"): `spawn_agent` with `account` starts it
  there or fails with the reason, with no fallback.

- **Verify a reply.** Ask the leader to call `probe_worker` with the ID of a
  ready, idle managed OpenCode worker. The worker uses its selected model and
  sends the result to the leader's inbox. The probe checks an exact reply
  with worker tools disabled. It creates no order, execution item, or checks.
  Reviewed work still goes through `send_order` with an accepted execution item.

## Known limits

- An opencode account's credit left is an estimate from the balance you
  entered.
- A message for the leader is typed in when the leader is done or idle. If you
  are typing in its input at that moment it lands in your draft.
- A planner or executor starts by answering "ready"; its first order waits for
  that answer.

The rest, with where each lives in the code: [KNOWN_LIMITS.md](KNOWN_LIMITS.md).

## Risk routing and budgets (reviewed tasks)

Each baseline item has a `kind` (change, bugfix, feature, interface,
investigation), and devAgentics computes how much process it gets from facts
about the item. No agent judges it.

- **light**: a change or bug fix in at most 3 file patterns that no other
  lane builds on. The leader accepts it after a passing merge check, with a
  written reason and no reviewer agent.
- **strict**: anything touching auth, migrations, SQL, Docker, CI or
  dependency files, changing stored data, sharing an interface with another
  lane, or with 2 failures of its own work. It gets a test-first item and a
  reviewer.
- **standard**: everything else, which is today's review.

The leader may raise an item's rigor, never lower it below the computed one.
Lowering an approved item's rigor needs you.

In `task.toml`:

```toml
routing = "off"        # every item at least standard: the full review, as before

[budget]               # optional; nothing is limited without it
max_tokens = 3000000   # what the team's models processed, as the panes report it (an estimate)
max_hours = 4
```

At 80% of a limit the leader is told once. At the limit the task pauses,
nothing is lost, and you are asked. To go on, raise the limit and run
`devagentics task resume <task>`.

### The leader router

The leader is woken less, so it costs less. A notice (a review handed over,
an account change) waits for its next wake. Other messages wait up to 30
seconds for others to join them, and your messages wake it at once. A
writer's report whose checks passed goes to an idle code-reviewer without the
leader. In `task.toml`:

```toml
[router]               # optional; these are the defaults
enabled = true         # false: every message wakes the leader at once, as before
settle_seconds = 30
auto_review = true
auto_accept = false    # true: an approval with nothing left to answer is accepted without the leader
```

`DEVAGENTICS_ROUTER=off` turns it off on the machine. `devagentics bench report`
counts the leader's wakes and the router's moves. More:
[DISPATCHER.md](DISPATCHER.md#the-router-which-messages-wake-it-and-when).

### Quiet reviewers

A reviewer that takes no turn for 20 minutes on a pending review is reminded
once. At 40 minutes, or at once when its panel is lost, the review moves to
another idle code-reviewer, and the leader gets a notice. With none free, the
leader is asked to start one. In `task.toml`:

```toml
[reviews]              # optional; these are the defaults, 0 turns one off
nudge_minutes = 20
reassign_minutes = 40
carry_over = false     # true: an approval survives a base that moved beside it
```

With `carry_over = true`, an approval that went stale only because other
work merged into the task branch stands for the new candidate. That needs
the same change, no file in common with that work, and passing candidate
checks (the repo must have some). No reviewer reads the new combination, so
each such step is listed in the pull requests under "Approvals carried
over", and `devagentics bench report` counts them.

## Reliable execution

Orders, amendments, interrupt and resume: [WORKERS.md](WORKERS.md) and [DISPATCHER.md](DISPATCHER.md). Named checks and their evidence: [RUNNER_AND_CHECKS.md](RUNNER_AND_CHECKS.md).

A step gets the task's `max_attempts` (5, in `task.toml`) failures of its
work: failed checks, reviews asking for changes, and failures the leader
diagnosed as the work's. Re-checks after stale evidence, revision resets,
stopped agents and the environment cost none, and every re-order after a
failure carries the leader's diagnosis (see
[REVIEW_AND_MERGE.md](REVIEW_AND_MERGE.md)).
Tasks started before this count from zero; a step that had already failed
needs one diagnosis. When they are used, devAgentics waits 15 minutes and gives
the step one more attempt on its own; if that fails too, the step shows a red
✕ "failed" and waits for the leader. The leader settles it without asking
you: when the next attempt can succeed, it gives the step more with
`allow_attempts` (its reason in the log and its next summary); otherwise it
changes the approach or closes the step. You can still allow more yourself
with `devagentics task attempts <task> <step> <limit>`. In reviewed tasks,
candidate checks test each merge candidate before its review, system checks
(`system` in a repo's check configuration) start the application and run its
smoke or end-to-end tests at every milestone, protected tests cannot be changed by the work they judge, and `devagentics task
codex-reviewers <task> on` lets Codex run the read-only reviewers.

## Measuring a team

`devagentics bench report <task>` (`--json` to collect runs) and `devagentics
bench compare <a> <b>` measure finished runs: first-pass acceptance,
corrections by cause, waits, what you had to do and the cost.
`scripts/bench_team.sh notes <legacy|reviewed>` prepares a fresh run of the
fixed `notes` fixture. See [BENCH.md](BENCH.md).

## Worker usage-limit approval

When every worker account the task may use has reached the local 95% guard,
or is switched off for the task, the leader asks for your
explicit approval to continue above it for this task. It records the answer with
`set_usage_limit_approval`, then calls `resume_task` after approval to restart
existing blocked workers. During resume, an unavailable worker with no pane
or outstanding work can stay available for retry if a different worker is
running. The leader's inbox explains why each worker was skipped.
Approval survives restarts until revoked and applies
only to this task. Tell the leader to revoke it to guard future launches again;
running workers are left in place. Denial is not repeatedly prompted. Provider
quota errors remain enforced. See [LEADER.md](LEADER.md).
