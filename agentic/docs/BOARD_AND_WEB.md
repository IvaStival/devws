# Architecture: Board and Web Page

You follow a team in two places. The **board** is a terminal program beside
the leader (`devagentics board <task>`): what needs you, what is being
built, the team, the accounts and the usage. It also runs the task's
dispatcher, so closing it stops the team's delivery. The **devws page** is a
small web server for the machine on `127.0.0.1:13100`: every team, the images
waiting for your approval, your own reference images, the slices and the
previews. Both read the same task state; neither keeps state of its own
beyond what you marked as seen.

---

## Overview

```mermaid
flowchart TB
    accTitle: How the board and the devws page get their data
    accDescr: devagentics board starts two threads. The dispatcher thread holds the task's watch lock, starts the devws page in the background and runs the dispatcher every second. The screen side has a loader thread that builds a Board from the task state, the roles and devws every two seconds, and a screen loop that draws the latest Board, answers keys and the mouse, and turns your actions into state changes. The devws page reads the same task folders and answers only your own connections.

    command["devagentics board &lt;task&gt;<br/>board_tui::run"]
    dispatch["Dispatcher thread<br/>watch::lock, Dispatcher::tick every second,<br/>leader::hand_over"]
    web_start["web::start_in_background<br/>a detached devagentics web"]
    loader["Loader thread<br/>Board::build every 2 s:<br/>state, roles, devws panes, usage"]
    usage["UsageReader<br/>agents every 30 s,<br/>devws usage team every 120 s"]
    screen["Screen loop<br/>board_view::entries, screen,<br/>keys, mouse, dialogs"]
    actions["Your actions<br/>slices, accounts, attempts,<br/>messages to the leader"]
    state["Task state<br/>state.json, log.jsonl, board-seen.json"]
    web["devws page<br/>web.rs on 127.0.0.1:13100"]

    command --> dispatch
    command --> loader
    dispatch --> web_start
    web_start --> web
    loader --> usage
    loader --> screen
    screen --> actions
    actions --> state
    state --> loader
    state --> web
    dispatch --> state
```

---

## Why this approach?

| Alternative | Problem | What the design does |
| --- | --- | --- |
| The dispatcher inside the board | Quitting the board, or closing its pane, stopped the whole team | The dispatcher is its own process; the board starts it when none runs and shows its status. `watch.lock` keeps it to one per task |
| Read the team on the screen thread | Reading usage and limits takes seconds; keys and the wheel freeze | A loader thread reads; the screen takes each reading when it is ready |
| Rebuild every row on each refresh | Selection jumps when rows move | Rows have stable ids (`agent:<id>`, `step:<id>`); navigation reconciles by id |
| Show everything the team does as "needs you" | Real decisions drown | NEEDS YOU holds only what you must act on; the leader's work goes under the leader |
| Ask devws for the whole usage history every refresh | It reads every log | The team history is read every two minutes |
| A web framework for the page | Dependencies and attack surface for a few forms | `http.rs`: one request per connection, a strict content security policy |
| A page key or password | One more secret to keep | The page answers only connections opened by your own user's processes |
| One page server per task | Ports to manage, links that change | One page for the machine, every team under `/team/<task>/` |

---

## The board

### Threads

`board_tui::run` starts a supervisor thread and the screen. The supervisor
starts the task's dispatcher when none runs and reads what it last said; when
the screen ends, the dispatcher goes on.

| Part | What it does | Code |
| --- | --- | --- |
| Supervisor thread | Every 2 seconds: starts `devagentics watch <task>` in the background when no dispatcher holds `watch.lock`, and reads its `dispatcher.status`. Its last error, or that it does not run or has stopped answering, shows as a NEEDS YOU row | `board_tui::supervise`, `watch::supervise_for_board` |
| Loader thread | Builds a `Board` every 2 seconds, or at once after an action. A failed reading keeps the last board and shows why | `Loader` in `board_tui.rs`, `board_tui::load` |
| Screen loop | Draws the latest board, answers keys, mouse and paste, runs your actions, and checks the tmux pane option `@devagentics_board_view` on each refresh | `board_tui::show`, `board_tui::screen_loop` |
| Activity reader | Reads `log.jsonl` only in the Activity view, and only when its size or time changed | `ActivityReader` in `board_tui.rs` |

Roles are loaded again on every reading, so a role file added while the team
runs shows up.

### Data model

`Board::build` in `board.rs` turns the task state, the roles and devws's
answers about each pane into plain data; `board_view.rs` turns that into
rows. Nothing in the view changes the state.

| Part of `Board` | Source |
| --- | --- |
| Task, branch, phase, approved, paused | `task.toml`, `state.json` |
| The leader: pane, state, permissions, fallback, usage | devws, `leader.rs`, the leader's role |
| `roles` with their agents (state, program, lane, current step, accepted steps, retries) | roles, `state.agents`, devws pane states |
| `plan` | `board_plan::parts_with_reports` |
| `steps`, `leader_review`, `stale_review`, `done`, `done_specs`, `progress` | `state.steps`; a step waiting more than `STALE_REVIEW_SECS` while the leader is idle is stale |
| `step_tries`, `step_next` | `failures.rs`: failed of allowed tries, and whether an expert or pairing takes the step |
| `permissions`, `approval`, `leader_question` | `state.permissions`, a revision waiting for you, the leader's latest escalation |
| `slices` | `slices.rs`: slices to start or to check |
| `references`, `references_page`, `given_references`, `previews`, `preview` | `references.rs`, `previews.rs`, `preview.rs`, `web.rs` |
| `accounts`, `switches`, `opencode`, `group_models`, `default_models`, `codex_team`, `reviewed` | devws accounts and limits, `accounts.rs`, `opencode.toml`, the state |
| `host_busy` | `host_load.rs` |
| `queue`, `questions` | `state.queue`, `state.questions` |
| `usage`, `team_history` | `board_usage::UsageReader` |
| `details` | The full text of each row, by row id; the view never cuts it |

### Header

Above every view: the task and branch, with `● N need you` when anything
does; the view names; a `PROGRESS` bar of accepted work (a reviewed task
counts its baseline's items and shows helper steps apart, a legacy task its
steps); and one line per account with its 5-hour and week limits (green,
yellow from 60%, red from 85%; panes under 60 columns keep the 5-hour bar).
An OpenCode account shows its credit left instead. Each view but Overview
has a caption with its keys. The header is framed when the pane is wide and
tall enough (`board_view::header`).

### Views

`board_view::View`; Tab and Shift-Tab cycle them in this order.

| View | What it shows | Code |
| --- | --- | --- |
| `overview` | Cards: NEEDS YOU, HOST (when the machine is busy), BUILDING (the first unfinished plan part and its items left), PREVIEWS, DEVWS PAGE, PREVIEW, then the CTO card with the leader, LEADER REVIEWING, QUESTIONS FOR THE LEADER, LEADER BACKLOG and the account cards, then SENIORS and FLOOR with each agent, QUEUE, USAGE and DONE (finished specs, newest first) | `board_view::overview` |
| `agents` | Every agent by role: number, id, pane state, what it does now, group. `c` adds the roles not running | `board_view::entries` |
| `plan` | Each plan part with its progress and what it did not verify, each item in plain words, what serves it and its tests | `board_view::plan_entries`, `board_plan.rs` |
| `steps` | WAITING FOR REVIEW, NEEDS ATTENTION, BEING WORKED ON; `c` adds DONE and SIDE JOBS, CLOSED. Each step shows its failed and allowed tries | `board_view::steps_entries` |
| `activity` | The log, newest first, printed by `watch::format_line`; Enter shows the whole entry | `board_view::entries` |
| `usage` | TEAM USAGE, then each account's limits, then the leader's and each agent's usage with the team's total | `board_view::team_history_entries`, `account_lines`, `usage_lines` |

This is a real overview (`devagentics board main-2 --once --width 100 --view
overview`), with cards left out where it says `…` and usage figures hidden.
Nothing waits for you, so there is no NEEDS YOU card:

```text
╭─ main-2 · main ──────────────────────────────────────────────────────────────╮
│  [overview]  agents  plan  steps  activity  usage                            │
│  PROGRESS  ⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣀⣀⣀ 62/73 · 84% · +17 helper steps · Approved     │
│  claude  5h ▓▓▓▓░░░░░░  35%   wk ▓▓▓▓▓░░░░░  51%                             │
╰──────────────────────────────────────────────────────────────────────────────╯
╭─ BUILDING · m2-iphone 0/9 ───────────────────────────────────────────────────╮
│ ▸ ◆ iPhone app and phone voice backend                          Enter: about │
│   · apps-ios-deps            Add the voice-backend crate and its de… waiting │
│         tests first: apps-workspace-m2-tests · waiting                       │
│   …                                                                          │
╭─ DEVWS PAGE ─────────────────────────────────────────────────────────────────╮
│   ◆ http://127.0.0.1:13100/team/main-2/ · no images of yours yet · y: copy … │
╭─ CTO ────────────────────────────────────────────────────────────────────────╮
│   L  leader           claude · claude-opus-5-6 · medium               ✓ done │
╭─ ACCOUNTS ──────────────────────────────────────────────────── space on/off ─╮
│   [━━● on ]  claude       5h 35%  wk 51%                                     │
│   [○━━ off]  codex        5h  0%  wk 95%                                     │
│   …                                                                          │
╭─ USAGE ───────────────────────────────────────────────── cost at API prices ─╮
│   leader      — in     — out                                              $— │
╭─ DONE · 3 ───────────────────────────────────────── 61 steps · newest first ─╮
│   ✓ 1.2.0  Milestone ready: Rollback and press-to-pair 14 steps · 11 retries │
│   ✓ 1.0.0  Milestone ready: Mac desktop companion app  39 steps · 31 retries │
╰──────────────────────────────────────────────────────────────────────────────╯
↑↓ select · Enter details · o go · v peek · Tab views · ? help
```

(The frames are narrowed here to fit the page.) The PLAN view lists every
part with its milestone version and progress, then its items (some left out
here):

```text
╭─ m1-1-actions  Assistant-action plugins · 1.1.0  7/7 ─────────────────────────╮
│   ✓ proxy-action-store     Server/actions.py: manifest validation, s… accepted │
│   ✓ proxy-action-routes    Proxy /actions routes and action tools on… accepted │
│   ✓ catalogue-actions      Curated assistant-action manifests         accepted │
│   ✓ desktop-actions        Plugins screen: assistant actions with a … accepted │
│   ✓ docs-m1-1              Document assistant-action plugins          accepted │
╰───────────────────────────────────────────────────────────────────────────────╯
╭─ m2-iphone  iPhone app and phone voice backend · 2.0.0  0/9 ──────────────────╮
│   · voice-backend-skeleton Voice-backend stub source before the crat…  waiting │
│   · infra-rust-image-m2    Rebuild the runner image for the M2 depen…  waiting │
╰───────────────────────────────────────────────────────────────────────────────╯
```

The USAGE view starts with TEAM USAGE: the team, each agent and each model
over four periods, cost and tokens side by side (figures hidden here):

```text
╭─ TEAM USAGE ──────────────────────────────────────────────────────────────────╮
│ ▸                    today           7 days          30 days         all time │
│   whole team         $— —            $— —            $— —            $— —     │
│   per agent                                                                   │
│     leader           $— —            $— —            $— —            $— —     │
│     executor-32      ·               $— —            $— —            $— —     │
│     code-reviewer-29 ·               $— —            $— —            $— —     │
│     …                                                                         │
│   per model                                                                   │
│     claude-opus-5-6  $— —            $— —            $— —            $— —     │
│     gpt-6.1-sol      ·               $— —            $— —            $— —     │
│   every log of the leader and the workers, at API prices (+: a model without… │
│   claude        5 h 35%   week 51%                                            │
│   leader  in —      out —      cache —      $—                                │
│   tokens read from each agent's log; cost at API prices                       │
╰───────────────────────────────────────────────────────────────────────────────╯
```

A `·` is a period in which that agent or model did nothing.

The NEEDS YOU card holds, in order: a dispatcher problem, slices to start or
check, designers' images to approve, the leader's question to you, a plan
revision waiting for you, leader calls waiting for your authorization, and
agents waiting or gone. Agents' questions, steps to review and the leader's
backlog are the leader's work and stay under the CTO.

A designer's quick round (the built-in `designer`, see
[VALIDATION.md](VALIDATION.md#quick-rounds-the-built-in-designer)) pops its
contact sheet up over the panels once, when the board runs in tmux
(`board_tui::new_sheets`). Its answer menu takes any answer: the tries you
approve, a note alone, or a comment on one try, which goes in the note by its
letter. The devws page does the same (`data-direct` on its review page).

### Usage

`board_usage::UsageReader` reads usage for the board.

| Reading | How often | Source |
| --- | --- | --- |
| Each running agent and the leader | When older than 30 seconds, all panes in one devws call | `Devws::usages` (`devws agent usage <panes>`) |
| A stopped agent | Never again: its last reading is in `state.agents` | `Agent::usage` |
| TEAM USAGE: the whole team, each agent and each model, today, 7 days, 30 days and all time, from every log of the leader and the workers | Every 120 seconds | `Devws::team_usage` (`devws usage team <task>`), parsed by `TeamHistory::parse` |

Costs are shown at API prices; a `+` marks a model without a price. When devws
cannot answer (an older devws, an unreadable log), the card is left out and
the board goes on. The overview's USAGE card shows each agent and the team
in tokens and cost; agent rows themselves show no cost.

### Details and messages

Enter (or a second click) on a row opens its details in a dialog next to
the row, from `Board::details`. `details_view::text` lays it out: `Label:
value` lines with a bold label, JSON over lines and tinted, list items one
per line, `code` and **bold** marked. The words are never changed.

In the details of a NEEDS YOU row, a step or the leader, Enter, `m`, a
click in its box or a paste starts a message to the leader; Enter sends it
with `leader::tell`, which names what it is about. An empty message is never
sent.

### Seen marks

Opening a NEEDS YOU row's details marks it `Opened` (grey); writing to the
leader from it marks it `Told` (✉). `seen::Marks` keeps the marks in
`board-seen.json`, keyed by the row's id and a hash of its text, so a changed
row is new again and a restarted board remembers. See
[`STATE.md`](STATE.md).

### Menus

| Menu | Opens on | Keys | Effect |
| --- | --- | --- | --- |
| `SlicePicker` | A slice in NEEDS YOU | to start: `g` Grill me, `n` Add a note, `o` Go; to check: `y` Yes, `c` Change (with a note), `n` twice No | `slices::start`, `slices::verdict` |
| `ReferencesPicker` | Images to approve | per image approve or reject, `c` comment, `n` note, `s` send, `y` link | The step's references are answered |
| `PreviewsPicker` | A set of previews | a note per image and a general one | `previews::send_notes` |
| `ImagesMenu` | `i` on the DEVWS PAGE row or a references row | Enter draws the image, `y` copies its browser link | `terminal_image::show` |
| `ModelPicker` | Enter on an account under SENIOR or FLOOR ACCOUNTS | a known model or a typed one; Default clears it | `accounts::set_group_model` |

No asks twice because it reverts the slice's merges.

### Accounts

The account cards sit under the CTO.

| Card | Space does | Code |
| --- | --- | --- |
| ACCOUNTS | Turns an account on or off for this task; the last one on stays on. Also the OpenCode global switch | `accounts::set_enabled_among` |
| LEADER ACCOUNTS | Allows or forbids the leader on an account; turned off where it leads, it moves once its turn is over | `leader::set_leader_account` |
| SENIOR ACCOUNTS, FLOOR ACCOUNTS | Turns an account on or off for that group; FLOOR also has OpenCode's floor switch. Enter picks the group's model | `accounts::set_group_enabled_among`, `accounts::set_group_model` |
| Codex team (under LEADER ACCOUNTS, reviewed tasks) | Puts the whole team on Codex or takes it off, as `devagentics task codex-team` does. A Codex account listed as `off · needs the Codex team` turns it on | `accounts::set_codex_team` |

A switch shows its new state at once, before the next reading.

### Keys

`?` shows them all (`HELP` in `board_tui.rs`).

| Key | Action |
| --- | --- |
| Tab, Shift-Tab, a click on a view's name | Next, previous or that view |
| `j`/`k`, arrows, wheel | Select a row; scroll an open dialog |
| PgUp/PgDn, `g`/`G`, Home/End | A page; the first or last row |
| Enter, a second click | Details |
| Esc, `q` | Close the dialog; `q` with nothing open quits the board (the dispatcher goes on) |
| `y` | Copy the open dialog, or the page's link on a references row |
| `+` on a step | One more attempt; the leader is told (`orders::allow_one_more`) |
| Space, Enter on an account | Its switch; its group's model |
| `o`, `v`, `1`–`9`, `p` then a digit | Go to or peek an agent |
| `L`, `l`, `c`, `r`, `z` | Leader, Activity, show more, refresh, zoom |

### The devws menu

The popup's Team tab opens a view on the existing board: it sets the pane
option `@devagentics_board_view` (`workspace_actions.sh`), and the board
takes and clears it on its next refresh (`take_view_request` in
`board_tui.rs`). It never starts a second board, which would start a second
dispatcher.

### Seeing the board without a running team

`devagentics board <task> --once` prints the board as text and exits,
without a dispatcher: `--view` picks the view, `--width` the columns (100 by
default), `--height` the rows (0: as many as it takes). It reads usage and
the team history at once instead of waiting for their intervals
(`board_tui::once`, `board_view::plain`). Tests and scripts use it too.

---

## Terminal images

`terminal_image.rs` draws an image in a tmux popup over your panes.

| Terminal | How |
| --- | --- |
| Ghostty, kitty, WezTerm (`terminal_image::shows_images`) | The PNG goes to the terminal with the kitty graphics protocol through tmux passthrough; a popup runs the hidden `devagentics image-placeholders` command, which prints the placeholder characters the terminal draws the image in, with its note above |
| Any other terminal in tmux | `chafa` draws it in coloured characters in a popup (`terminal_image::chafa_popup`) |
| Outside tmux | The board leaves its screen and `chafa` draws it until Enter (`view_image` in `board_tui.rs`) |

`devagentics references view` uses the same code.

---

## The devws page

### The server

| Part | What it does | Code |
| --- | --- | --- |
| Port | `127.0.0.1` only, `DEVAGENTICS_WEB_PORT` or 13100 | `web::port` |
| Start | `devagentics web` serves until stopped; a second one finds the port taken and says so | `web::run` |
| Background start | A board's dispatcher (and `devagentics watch`) starts it when nothing answers on the port: a detached process in its own session, so closing the board leaves it running, with errors in `~/.devagentics/web.log` | `web::start_in_background` |
| Reinstall | Every 3 seconds it checks whether its binary was replaced, and runs the new one in its place | `hand_over_when_reinstalled` in `web.rs` |
| Who may connect | Only connections opened by your own user: on Linux from `/proc/net/tcp`, on macOS from `lsof`. Others get 403. Over SSH, forward the port | `is_users_own`, `web::owner`, `web::lists_client` |
| HTTP | One request per connection, read whole within size limits; every response carries a content security policy that allows only the page's own scripts and images; designers' mockups get a sandboxed one | `http.rs` (`read_request`, `write_response`, `PAGE_POLICY`, `MOCKUP_POLICY`, `multipart`, `form_fields`, `escape`) |
| Look | One dark stylesheet and the frame of each page: a terminal look (near-black navy, a mint accent, amber for what waits on you, coral for what undoes work), monospace text with headings in a sans, each section title followed by a rule, outlined buttons, `>_ devws` in the top bar. No web fonts: the page never calls out | `web_design::STYLE`, `web_design::page`, `web_design::document`, `web_design::state_pill` |

### Routes

| Method and path | What | Code |
| --- | --- | --- |
| `GET /` | Every team: running ones first, then the others; each card says what waits for you | `web::respond`, `teams_page` |
| `GET /team.js`, `/review.js`, `/previews.js` | The page's scripts | `web_team::TEAM_SCRIPT`, `REVIEW_SCRIPT`, `web_previews::PREVIEWS_SCRIPT` |
| `GET /team/<task>/` | A team. Its head: **Running** when its dispatcher holds the lock (`watch::is_running`), else **Stopped**, how many agents, and the leader's program. Then Needs you (one amber row per thing waiting, named for what it asks, such as *Needs your review* for a slice to check, and a button that opens its dialog: the whole item, a field for your words and its answers; a slice's dialog puts the files it names beside its numbered review checklist, what the checks did not cover as warnings on top, and No: revert it, Change, Yes), previews, the **Agent roster** (agent and role, group, model, state, step), **Reference images** as one strip of thumbnails with **Add reference images** (drop on the strip or paste anywhere too) and a viewer (← →, its note, Remove image), and the history of your answers, one row per round | `web_team::respond`, `team_page`, `web_needs::section`, `web_slices::dialog_body`, `needs_you::items` |
| `GET /team/<task>/state.json` | A short hash of what the page shows, Needs you included; the page reloads every 5 seconds when it changes, unless a dialog is open or you are typing | `web_team.rs` (`stamp`) |
| `GET /team/<task>/review/<step>` | The carousel of a step's images, one at a time | `review_page` |
| `POST /team/<task>/answer/<step>` | Your verdict and comment per image, and a note | `answer` |
| `GET /team/<task>/history/<step>/<round>` | A round you answered | `history_page` |
| `GET /team/<task>/file/<step>/<round>/<name>`, `/user/<name>` | A designer's image, or yours | `round_file`, `user_file` |
| `POST /team/<task>/upload`, `/remove/<id>` | Give images to the team (drop, paste or choose), or remove one | `upload`, `references::remove_given` |
| `GET /team/<task>/check/<id>` | A slice waiting for your check, whole: what the team made, where it is, how to test it (the builders' guides), what was proven and what nobody verified, with No: revert it, Change, Yes at its foot. Its dialog's **Open the full document →** and the board's slice entry link here; 404 once answered | `web_slices::respond`, `check_doc::assemble` |
| `POST /team/<task>/slice/<id>/start`, `/verdict` | Start a slice or give its verdict, as on the board, from its dialog | `web_slices::respond` |
| `GET /team/<task>/file?path=<path>`, `&download=1` | A file a slice names, read from the task branch under the leader's rules (never secrets, data or protected paths): Markdown formatted, other text with its line numbers; or its bytes to save. A slice's dialog links every file its card names (`code_access::committed_paths`) | `web_files::respond`, `code_access::committed_file` |
| `POST /team/<task>/tell` | Your words to the leader about a Needs you item (`about`: its id; `choice`: approve or reject a revision, allow or deny a call), as the board's message box sends them | `web_needs::respond`, `needs_you::answer` |
| `GET /team/<task>/previews/<set>`, `/preview-file/<set>/<name>`; `POST /previews/<set>/notes` | A set of previews, its images, your notes | `web_previews::respond` |

On a machine with two running teams, the routes of one team look like this
(`main-2` is the task id; step, round, set and slice ids are examples):

```text
GET  http://127.0.0.1:13100/                                 every team
GET  http://127.0.0.1:13100/team/main-2/                     the team's page
GET  http://127.0.0.1:13100/team/main-2/state.json           {"stamp":"b719ca5b43e87903"}
GET  http://127.0.0.1:13100/team/main-2/review/desktop-design     the step's images
POST http://127.0.0.1:13100/team/main-2/answer/desktop-design     your verdicts and note
GET  http://127.0.0.1:13100/team/main-2/history/desktop-design/1  round 1 as you answered it
GET  http://127.0.0.1:13100/team/main-2/previews/P4          a set of previews
POST http://127.0.0.1:13100/team/main-2/slice/<id>/verdict   a slice's verdict
```

The teams page itself reads, in text:

```text
Teams
Every devAgentics team on this machine.
Running
  main      leader on claude · 0 agents · nothing waits for you
  main-2    leader on claude · 0 agents · nothing waits for you
Not running
Teams whose workspace is closed: old tasks and benchmarks.
  feat-test-agentic   leader on nothing yet · 0 agents · nothing waits for you
```

A connection from another user gets `403`; an unknown team id is not found.

A team id is accepted only when the home lists it (`web.rs`, `team`), so no
path leaves the task folders. Links the board and the leader hand out come
from `web::team_url`, `web::review_url` and `web::previews_url`.

---

## Practical guides

### How to see the board without a running team

```bash
devagentics board <task> --once                     # the overview, as tall as it takes
devagentics board <task> --once --view steps --width 120
devagentics board <task> --once --view usage
```

### How to add a row to a view

1. Add what it needs to `Board` in `board.rs` and fill it in `Board::build`.
1. Build its `Entry` in `board_view.rs` with a stable id (`kind:<id>`), its
   label and its full detail text.
1. Mark it `attention` only when you must act on it; that puts it in NEEDS
   YOU and the header count.
1. Test the rows in `board_view_tests.rs`, and the printed board with
   `board_tui::once`.

### How to add a key or an action

Add an `Action` variant in `board_tui.rs`, map the key in
`Interaction::key`, run it in `screen_loop`, and call `loader.refresh()`
after a state change so the board shows it at once. Add the key to `HELP`.

### How to add a section to the team page

Write a `section(base, state)` function returning HTML through
`web_team::section` (as `web_previews::section` does), escape every value with
`http::escape`, and add its routes in a `respond` function that
`web_team::respond` calls first. Add what changes it to the `stamp`, so
open pages reload. Something the user must act on goes in `needs_you::items`
instead: it gets a row and a dialog under Needs you, and the stamp already
covers it.

### How to run the page on another port

Set `DEVAGENTICS_WEB_PORT` for the board and for `devagentics web`; every
link they hand out uses it.

---

## References

| File | Responsibility |
| --- | --- |
| [`../src/board.rs`](../src/board.rs) | The board's data, built from the state, the roles and devws |
| [`../src/board_tui.rs`](../src/board_tui.rs) | The terminal loop, the loader, the dispatcher thread, menus and actions |
| [`../src/board_view.rs`](../src/board_view.rs) | Views, rows, navigation and drawing |
| [`../src/board_view_tests.rs`](../src/board_view_tests.rs) | Tests of the views |
| [`../src/board_plan.rs`](../src/board_plan.rs) | The PLAN view's data |
| [`../src/board_usage.rs`](../src/board_usage.rs) | Usage readings and TEAM USAGE |
| [`../src/details_view.rs`](../src/details_view.rs) | The details dialog's layout |
| [`../src/seen.rs`](../src/seen.rs) | NEEDS YOU seen marks |
| [`../src/terminal_image.rs`](../src/terminal_image.rs) | Images in the terminal |
| [`../src/web.rs`](../src/web.rs) | The devws page's server, who may connect, the teams page |
| [`../src/http.rs`](../src/http.rs) | Minimal HTTP and its security policy |
| [`../src/web_team.rs`](../src/web_team.rs) | A team's page, references and uploads |
| [`../src/needs_you.rs`](../src/needs_you.rs) | What waits for you, and your words about it to the leader |
| [`../src/web_needs.rs`](../src/web_needs.rs) | Needs you on the page: its list and dialogs |
| [`../src/web_files.rs`](../src/web_files.rs) | A committed file on the page: formatted, or downloaded |
| [`../src/web_slices.rs`](../src/web_slices.rs) | A slice's dialog and answers on the page |
| [`../src/web_previews.rs`](../src/web_previews.rs) | Previews on the page |
| [`../src/web_design.rs`](../src/web_design.rs) | The page's look |
| [`../../config/tmuxinator/workspace_actions.sh`](../../config/tmuxinator/workspace_actions.sh) | The menu's requests to the board |
| [`../../docs/architecture/team-navigation.md`](../../docs/architecture/team-navigation.md) | The sidebar, the popup and the board |
| [`usage.md`](usage.md) | The board for users |
| [`STATE.md`](STATE.md) | The state the board reads |
| [`DISPATCHER.md`](DISPATCHER.md) | The dispatcher the board runs |
