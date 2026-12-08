# Architecture: The Dispatcher

The dispatcher is the loop that keeps a team moving between the leader's
turns. Once a second it delivers what waits, wakes the leader, notices lost
and stalled agents, retries spent steps, reminds the leader of what it left,
and closes idle agents. It owns no rules of its own: it reads the task state
and calls the same code the tools use. It is its own process,
`devagentics watch <task>`, which the board starts in the background when
none runs (`watch::ensure_running`): closing or quitting the board no longer
stops the team. The code
is `Dispatcher` in `watch.rs`, with `background.rs` for long leader work and
`recovery.rs` for pause and resume.

---

## Overview

```mermaid
flowchart TB
    accTitle: One pass of the dispatcher
    accDescr: The dispatcher process takes the watch lock, then every second runs one pass under the control lock. For each agent it retries a refused startup, notices a gone panel or a stalled turn, and in a legacy task types the next message in. Then it withdraws finished references and forgets lost background runs. When the task is not paused it retries spent steps, reminds the leader of left steps, checks the budget and closes idle agents, then wakes the leader. Every minute, or when asked, the leader is handed over.

    lock["watch.lock<br/>one dispatcher per task"]
    tick["Dispatcher::tick<br/>every second, under control.lock"]
    agents["Each live agent<br/>startup refusal, gone panel, stall"]
    deliver["Legacy delivery<br/>Devws::send of the next message"]
    house["Housekeeping<br/>references withdrawn, background::forget_lost"]
    paused{"Paused?"}
    steps["Steps<br/>retry_spent_steps, remind_left_reviews"]
    limits["Budget and idle agents<br/>keep_within_budget, close_idle_agents"]
    nudge["Wake the leader<br/>nudge_the_leader or tell_the_leader"]
    handover["Every minute or when asked<br/>leader::hand_over"]

    lock --> tick
    tick --> agents
    agents --> deliver
    deliver --> house
    house --> paused
    paused -->|"no"| steps
    steps --> limits
    limits --> nudge
    paused -->|"yes"| handover
    nudge --> handover
    handover -->|"1 second later"| tick
```

---

## Why this approach?

| Alternative | Problem | What the design does |
| --- | --- | --- |
| The leader polls its workers | The leader is a model: it only acts in a turn, and a turn costs | A plain loop watches the panes and the state, and wakes the leader with one fixed line when something waits |
| Each tool sends its own messages to panes | Typing into a busy pane loses or corrupts the message | Tools only queue messages in the state; a reviewed worker's panel claims its own, a legacy pane gets typed into only when done or idle |
| Several dispatchers, one per board | Two passes deliver the same message, or restart the same agent twice | `watch.lock` lets one dispatcher run per task; the others' boards only show |
| Trust agents to report | A turn can end with no report, or a pane can vanish | A stall after a 2-minute grace and a gone pane are both told to the leader, once |
| Retry a failed step until it passes | Luck, not a fix, gets it through, at the cost of every attempt | Only a step that used every attempt gets one automatic retry, after 15 minutes; then a person decides |
| Run long checks inside a leader tool call | The leader's tools answer one call at a time, and stall for minutes | Long work runs in a background process, and its result comes to the inbox |
| Pause by stopping panes | A stop can close a pane and lose its work | Pause stops new work; `--interrupt` sends a turn interrupt with its intent recorded first, and resume re-queues each agent's current order |

---

## Where it runs

| Host | What runs | Code |
| --- | --- | --- |
| The board | Every 2 seconds, starts the dispatcher when no one holds the watch lock (its own session, errors to `watch.log`), and shows what it last wrote in `dispatcher.status`: its last error, or that it does not run or has not answered for 10 seconds | `board_tui::supervise`, `watch::supervise_for_board` |
| `devagentics watch <task>` | `Dispatcher::run`: the watch lock, expired previews, pruning, then every second a `tick`, a leader handover when one is asked or a minute has passed (`LEADER_EVERY`), and its status for the board, printing the log as it grows (the last 20 lines first). It becomes the new build after a reinstall, and ends when its task folder loses `task.toml` or `dispatcher.stop` asks it to (`watch::stop`, used by `task archive`). `--once` runs one pass, without a handover | `main.rs`, `Dispatcher::run`, `watch::format_line` |

`watch::lock` takes an exclusive lock on `watch.lock` in the task folder.
The lock is held while the dispatcher runs and released when its process
ends.

---

## One pass: `Dispatcher::tick`

The whole pass holds `control.lock` (`Task::control_lock`), the lock every
tool that starts, stops, orders or reconfigures takes. The state is read
after the lock, so a pass never acts on a state a tool is changing.

| # | Step | Code | When |
| --- | --- | --- | --- |
| 1 | For each live agent that isn't lost or paired: a provider refused its startup (`Devws::startup_failure`) before it was ready → `Team::retry_startup` | `tick` | Not paused, not ready, pane not gone |
| 2 | Its pane is gone → `lose` | `Dispatcher::lose` | Always |
| 3 | It ended its turn with an open delivered order and no report → `watch_for_a_stall` | `Dispatcher::watch_for_a_stall` | Not paused, the agent not in recovery |
| 4 | A legacy pane that answered its first message is marked ready | `Dispatcher::make_ready` | Pane done |
| 5 | Legacy only: types its first queued message into it (`Devws::send`); delivered → removed from the queue and the order marked delivered | `Dispatcher::delivered` | Ready, not paused, pane done or idle |
| 6 | Keeps the leader marked as waiting for the user while its question is open | `Dispatcher::keep_the_leader_waiting` | Always |
| 7 | Withdraws design references of finished steps from the user's view | `references::of_finished_steps`, `references::withdraw` | Always |
| 8 | Forgets background runs whose process is gone | `background::forget_lost` | Always |
| 9 | Gives spent steps their retry | `Dispatcher::retry_spent_steps` | Not paused |
| 10 | Reminds the leader of steps it left waiting | `Dispatcher::remind_left_reviews` | Not paused |
| 10b | Reminds a quiet reviewer, and moves the review of one quiet too long or gone ([REVIEW_AND_MERGE.md](REVIEW_AND_MERGE.md#quiet-reviewers-and-abandoned-reviews)) | `Dispatcher::watch_pending_reviews` | Reviewed, not paused |
| 11 | Checks the budget, at most every 30 seconds | `Dispatcher::keep_within_budget` | Not paused |
| 12 | Closes idle agents | `Dispatcher::close_idle_agents` | Not paused |
| 13 | Settles routed leader messages: a passing report goes to review, a clean approval is accepted when allowed | `router::settle` | Reviewed, not paused after this pass |
| 14 | Wakes the leader: a reviewed leader is nudged once its inbox settles, a legacy one gets its messages typed in | `Dispatcher::nudge_the_leader`, `Dispatcher::tell_the_leader` | Not paused after this pass |

A reviewed worker is never typed into: its panel claims its next message
itself (`worker_tools::panel`). The dispatcher's part for a reviewed worker
is steps 1 to 3 and idle close.

### A step's life, as the log shows it

This is one real step, `core-client`, as `devagentics watch` prints its log
(`watch::format_line`: time, kind, agent, step, text). Some lines are
trimmed and some leader nudges are left out. In short: order queued →
claimed by the worker's panel → leader nudged → checkpoint → report → review
requested → review submitted → accepted.

```text
06:01:41 order     executor-32 core-client  Your four choices are confirmed: (1) put_settings returns …
06:01:41 delivered executor-32  queued message claimed by managed worker turn
06:17:15 delivered leader  nudged to read its inbox
06:35:07 review    executor-32 core-client  isolated source checkpoint validated and committed
07:19:44 report    executor-32 core-client  Implemented DeviceClient in apps/core/src/client.rs …
07:19:44 check     executor-32 core-client  executor-32 reports step core-client done. Report: …
07:19:45 delivered leader  nudged to read its inbox
07:20:04 review    code-reviewer-23 core-client  review r377 requested
07:20:04 delivered code-reviewer-23  queued message claimed by managed worker turn
07:22:08 review    code-reviewer-23 core-client  review r377 submitted
07:22:09 delivered leader  nudged to read its inbox
07:22:15 review    - core-client  accepted
```

Only the `nudged` lines are the dispatcher's. The worker's panel writes the
`claimed` lines, and the tools write the rest.

---

## Waking the leader

A reviewed leader reads its own inbox with `leader_inbox`, so nothing would
start its next turn. `nudge_the_leader` sends a fixed line when a message
that wakes it is newer than the last nudge, the inbox has settled, and its
pane is done, idle, or marked waiting only by an answered escalation. No
message text is typed in.

### The router: which messages wake it, and when

Every leader message carries a route (`state::Route`), and the router
(`router.rs`) decides what wakes the leader (`router::wakes`). Each wake
rereads the leader's whole context, which makes the leader the team's
most expensive agent.

| Route | Written by | Wakes the leader |
| --- | --- | --- |
| `act` | every message not listed below; all of them in a task from an older build | once the inbox settles |
| `urgent` | the user's messages from the board, slice starts and verdicts, the budget at 80%, a lost panel | at once |
| `notice` | a passed merge check that handed over a review, account and Codex-team changes, an account that refused an agent, a slice whose work passed its checks, OpenCode probes, each move the router made | never: read with the next wake |
| `review` | a writer's report whose checks passed (`orders::report_route`) | no: the router settles it first |
| `accept` | an approval with no blocking finding, no second opinion advised and no question from the reviewer (`reviews::verdict_route`) | no: the router settles it first |

The inbox settles when the newest waking message is `settle_seconds` old (30
by default), or the oldest has waited `MAX_WAIT_SECONDS` (120), so a steady
trickle can't hold the leader off.

Before the nudge, `router::settle` turns each `review` and `accept` message
into a `notice` or an `act`. It queues the message again under a new id, so
a leader that already read past the old one is still woken.

- **review:**
  - the router calls `reviews::start` with `reviews::idle_reviewer`, as the
    leader's `review_request` without a reviewer does;
  - when the step is light, its order isn't the step's latest, or no
    code-reviewer is free, the leader gets an `act` saying why;
  - the router never spawns an agent.
- **accept:**
  - only with `auto_accept`, a background run (`workflow route_accept`) does
    what the leader's `accept_step` does (`orders::accept_and_record`);
  - otherwise the leader gets an `act`.

`leader_inbox` hides `review` and `accept` messages for the second they wait,
so the leader never acts on what code is already doing. Each move is a
`route` log line, and `bench` counts the wakes and the moves.

`[router] enabled = false` in `task.toml`, or `DEVAGENTICS_ROUTER=off`,
gives the behaviour from before the router: every message wakes the leader
at once and nothing is routed.

### The nudge

| Situation | Line typed | Code |
| --- | --- | --- |
| A new inbox message | `Check your inbox and continue.` | `LEADER_NUDGE` |
| A new message while its question to the user is open | `Check your inbox and continue with the work your question does not touch. …` | `LEADER_NUDGE_WAITING` |
| The turn that asked the user is still running | nothing | `LeaderWait::Asked` |

After a nudge, `leader_nudged` is the newest message id, and the leader's
recovery entry is cleared. A leader waiting for the user is woken too, so
the team's reports don't wait on one question; its question stays asked, and
`keep_the_leader_waiting` marks its pane as waiting again when that turn
ends.

A legacy leader gets every waiting message typed in as one text
(`tell_the_leader`), when its pane is done or idle.

The full text of `LEADER_NUDGE_WAITING`:

```text
Check your inbox and continue with the work your question does not touch. Your
question to the user is still open: do not ask it again; their answer comes to
you.
```

Each nudge leaves one log line counting the unread messages by route. While
the leader's question is open, the text ends with "(its question to the user
stays open)".

```json
{"at":1796258989,"kind":"delivered","agent":"leader","text":"nudged to read its inbox: 2 act, 1 notices"}
```

---

## Lost and stalled agents

| Event | Detection | What happens | Code |
| --- | --- | --- | --- |
| Startup refused | A typed provider error in the pane's transcript or startup marker, before `ready` | The pane is closed and the next candidate starts; an `Other` error or no candidate left marks the agent `unavailable` and tells the leader | `Team::retry_startup`, `Team::startup_blocked` |
| Account refused a worker before it did anything | The panel set `restart_on_next_account` and ended | The pane is gone, so `lose` restarts the worker on its next account (`Team::restart_on_next_account`) with its order again. Not while paused. A failed restart is told to the leader | `Dispatcher::lose` |
| Pane gone | `PaneState::Gone` | The agent is marked `lost`, and the leader hears once: the panel is gone, the error its last turn ended with (`worker_tools::last_error`), its open order, and that `devagentics task resume` starts it again | `Dispatcher::lose` |
| Stalled | Pane `done` with an open, delivered order, no open question, not waiting for the user's answer on references, for longer than `STALL_GRACE` | The order is marked `stalled` and the leader hears once: "stopped without reporting on order … ask it, or stop it" | `Dispatcher::watch_for_a_stall` |

The account a refusal came from is held back from new agents for 30 minutes
(`accounts::HOLD_SECONDS`). The hold is written by the worker's panel
(`worker_tools`, `hold_and_restart`), and `accounts::disabled_for` leaves
held accounts out of every new start until it expires.

When the stall clock starts is kept in the dispatcher's memory only. A
dispatcher restart starts every grace over.

**A stall, from a real task.** planner-1 got order o4 at 21:49:05. Its turn
ended without a report, and 2 minutes later the dispatcher logged:

```json
{"at":1796259177,"kind":"lost","agent":"planner-1","step":"p1","text":"stopped without reporting"}
```

The leader's inbox got (`Dispatcher::watch_for_a_stall`):

```text
planner-1 stopped without reporting on order o4 (step p1): ask it, or stop it.
```

**A lost agent.** When a pane goes, the log line is:

```json
{"at":1796305305,"kind":"lost","agent":"planner-2","text":"its panel is gone."}
```

The leader hears the same once (`Dispatcher::lose`). With no failed last
turn and no open order, the message is only:

```text
planner-2's panel is gone. `devagentics task resume` starts it again.
```

With them, it also says "Its last turn failed: <error>" and "It had order
<id> (step <step>)." before the last sentence.

---

## Spent steps and left reviews

`retry_spent_steps` looks at each step that ended blocked, failed or
rejected and has used its attempts (`failures::work_failures` at or past
`orders::attempt_limit`). Only failures of the work count as attempts.

| State in `step_retries` | Next pass | The leader hears |
| --- | --- | --- |
| none | `Waiting { at: now + RETRY_AFTER_SECS }` | "Step … used its N attempts. devAgentics retries it once at 14:05: then send its order again." |
| `Waiting`, time reached | The step's attempt limit is raised by one; `Granted` | "Step … has one more attempt now: send its order again." |
| `Granted`, and the step ended badly again | The step becomes `exhausted` | Give more attempts with `allow_attempts` and say why, change the approach, or close it |
| `Waiting`, the step no longer spent | The wait is removed | nothing |

**A spent step, step by step.** No real task has spent a step yet, so this
example is illustrative; the texts are the exact ones of
`Dispatcher::retry_spent_steps`. Step `core-client` fails its 5th attempt at
14:50. The leader hears:

```text
Step core-client used its 5 attempts. devAgentics retries it once at 15:05: then send its order again.
```

At 15:05 the limit goes up to 6, the log gets "devAgentics allowed one more
attempt after a wait", and the leader hears:

```text
Step core-client has one more attempt now: send its order again.
```

If that order fails too, the step becomes `exhausted`, the log gets
"failed: attempts and retry used", and the leader hears:

```text
Step core-client failed after 6 attempts and a retry. When the next attempt can succeed (the cause is understood, or was devAgentics or the environment), give it more with allow_attempts and say why; when it keeps failing the same way, change the approach or close it.
```

`remind_left_reviews` finds steps waiting for the leader (reported, failed,
blocked, rejected, exhausted) for longer than `board::STALE_REVIEW_SECS`.
It sends them in one message (accept, reject or close each) and records the
wait it reminded of in `reminded_reviews`, so each wait is reminded once.

A real reminder, as the log shows it, and the message the leader got:

```json
{"at":1796307753,"kind":"review","agent":"leader","text":"reminded of steps left waiting: p1"}
```

```text
These steps have been waiting for you for a while, and the user sees them as open problems: p1. Settle each now: accept_step what you keep, reject_step what must be done again, close_step a read-only step whose report you used or that nothing needs any more. A blocked step you cannot settle: say what it waits for.
```

---

## Budget, idle agents and handovers

| Duty | What it does | Code |
| --- | --- | --- |
| Budget | When `task.toml` has a `[budget]`, at most every `BUDGET_EVERY`: at 80% of a limit the leader is told once per limit; at the limit the task pauses, the leader's pane is marked waiting, and an escalation says how to go on | `Dispatcher::keep_within_budget`, `watch::spend` |
| Idle close | An agent with nothing open past its allowed time leaves a handoff note and is stopped. See [`WORKERS.md`](WORKERS.md#idle-close) | `Dispatcher::close_idle_agents`, `idle.rs` |
| Leader handover | In `Dispatcher::run`'s loop, not in `tick`: when one is asked (`leader::switch_pending`) or every `LEADER_EVERY`. The move waits for the leader's turn to end, and for its handoff note up to 10 minutes (`HANDOFF_WAIT`) | `watch.rs` (`Dispatcher::run`, `handover_due`), `leader::hand_over` |

An idle close, from a real task's log:

```json
{"at":1796261688,"kind":"stop","agent":"infra-1","text":"closed after 30 minutes with nothing open; its handoff note is in the team's memory"}
```

Two real handovers. In the first, the user asked for the move and the
leader saved no handoff note within 10 minutes. In the second, the board
moved the leader on its own, because an account neared its limit.

```json
{"at":1796414749,"kind":"leader","text":"the leader will move to codex (gpt-6.1-sol): The user asked to move the leader to Codex (Claude is at 95% of its week)."}
{"at":1796414751,"kind":"leader","text":"the leader was asked for its handoff before it moves"}
{"at":1796415353,"kind":"leader","text":"the leader moved to codex (gpt-6.1-sol): The user asked to move the leader to Codex (Claude is at 95% of its week). (without a handoff: none was saved in time)"}
{"at":1796440254,"kind":"leader","text":"the leader was asked for its handoff before it moves"}
{"at":1796440316,"kind":"leader","text":"the leader moved to claude (claude-opus-5-5): codex has used 97% of its 5-hour window (with its handoff)"}
```

---

## Background runs

Some leader work takes minutes. The leader's tools answer one call at a
time, so that work runs in a process of its own (`background.rs`), and the
outcome comes to the leader's inbox.

| Function | What it does |
| --- | --- |
| `background::start` | Refuses when the same key runs. Starts `devagentics workflow <task> <action> --input <json>` with `background: true`, in its own session (`setsid`) so it outlives the leader's turn and pane, stderr to `background/<key>.log`. Records the run (what, start time, pid, the agent it `waits_for`) |
| `background::finish` | The action calls it at its end: the record goes and the leader hears the message |
| `background::expected` | How long the last 5 runs of the kind took, for the leader to plan around |
| `background::running` | The runs for `task_status` |
| `background::forget_lost` | Each pass: a run whose process is gone without finishing is removed, and the leader hears "stopped without a result: ask for it again" |
| `background::process_alive` | Linux: reads `/proc/<pid>/stat`, a zombie counts as gone. macOS, with no `/proc`: `kill(pid, 0)` (EPERM counts as alive), then `ps -o stat=` to rule out a zombie |

| Key | Started by | Ends with |
| --- | --- | --- |
| `review <order>` | `reviews::start` (`application_workflow action=review_request`): the merge check, then the review handed to the reviewer, who `waits_for` it and is not idle meanwhile | `reviews::finish_background` |
| `check <order>` | `application_workflow action=run_check` | `background::finish` with the checks' outcome |

---

## Pause, interrupt and resume

Pause and resume are in `team.rs` (`Team::pause_mode`, `Team::resume_from`)
and `recovery.rs`. Both hold the control lock, so the dispatcher never runs
a pass in the middle.

| Command | Leader tool | What it does |
| --- | --- | --- |
| `devagentics task pause <task>` | `pause_task` | Sets `paused`: nothing is delivered, no panel claims a message, no agent starts, no step is retried, no idle agent is closed. Running turns go on |
| `devagentics task pause <task> --interrupt` | `pause_task` with `interrupt: true` | Also interrupts running turns (`recovery::interrupt`) |
| `devagentics task resume <task>` | `resume_task` | Restarts lost agents and re-queues each interrupted agent's current work (`recovery::queue_resumption`), then lifts the pause |

`recovery::interrupt` targets every live agent and the leader's pane,
skipping the pane that asked and agents already interrupted. Only a pane
that is working or waiting is interrupted. For each one it first records the
intent in `state.recovery` ("interruption pending"), then calls
`Devws::interrupt` (`devws agent interrupt <pane>`), then records whether it
was acknowledged. devws sends the program's interrupt keys (Ctrl-C for
Claude and Codex, Escape twice for OpenCode, Escape for Antigravity:
`interrupt_keys` in each module under `config/tmuxinator/agents/`) and waits about 4
seconds for the pane to be done or idle; it never closes the pane. Any
failure leaves the task paused with the reasons.

`Team::resume_from` keeps the task paused while it works:

1. Restarts every lost agent, or one whose pane is gone (`Team::relaunch`),
   which checks a free place, a free worktree and an approved plan for a
   writer, and re-queues its open order or review. An unavailable agent with
   no work may be skipped; when it is, the leader is told.
1. `recovery::queue_resumption` refuses to go on while a recovering pane is
   still busy ("task remains paused"). Then: the leader gets
   `RESUME: Read task_status and continue the authoritative current work.`;
   a worker with an open order gets that order again, marked undelivered
   (a managed worker's recovery ends when its turn claims it,
   `worker_tools::claim_message`; a legacy pane's when it is typed in);
   a reviewer gets its review again (`reviews::resumption`); any other entry
   is removed. Queued copies are replaced, so repeating resume duplicates
   nothing.
1. Lifts the pause.

A leader handover made by the board on its own waits while the task is
paused; one the user asked for is still made.

---

## Constants

| Constant | Value | Where | What it controls |
| --- | --- | --- | --- |
| Pass interval | 1 second | `main.rs` (`watch`) | Time between passes |
| `LEADER_EVERY` | 60 seconds | `watch.rs` | How often the leader's account is looked at for a handover |
| `SUPERVISE` | 2 seconds | `board_tui.rs` | How often the board checks that the dispatcher runs |
| `STATUS_STALE_SECS` | 10 seconds | `watch.rs` | A dispatcher whose status is older is reported as not answering |
| `STALL_GRACE` | 120 seconds | `watch.rs` | How long an agent may sit done with an open order before the leader hears |
| `RETRY_AFTER_SECS` | 15 minutes | `watch.rs` | The wait before a spent step's one retry |
| `BUDGET_EVERY` | 30 seconds | `watch.rs` | How often the budget is checked |
| `BACKLOG` | 20 lines | `watch.rs` | The log lines `devagentics watch` starts with |
| `LEADER_NUDGE`, `LEADER_NUDGE_WAITING` | fixed text | `watch.rs` | What wakes a reviewed leader |
| `DEFAULT_SETTLE_SECONDS` | 30 seconds | `router.rs` | Default `[router] settle_seconds`: how long the newest message waits for others |
| `MAX_WAIT_SECONDS` | 120 seconds | `router.rs` | The longest a waking message waits for the inbox to settle |
| `STALE_REVIEW_SECS` | 600 seconds | `board.rs` | When a step left waiting is reminded |
| `DEFAULT_NUDGE_MINUTES`, `DEFAULT_REASSIGN_MINUTES` | 20, 40 minutes | `reviews.rs` | Defaults of `[reviews]`: when a quiet reviewer is reminded, and when its review moves |
| `HOLD_SECONDS` | 30 minutes | `accounts.rs` | How long a refusing account takes no new agents |
| `REVIEWER_IDLE` | 15 minutes | `idle.rs` | The most a reviewer stays idle |
| `DEFAULT_IDLE_CLOSE_MINUTES` | 30 | `task.rs` | Default `idle_close_minutes` |
| `DEFAULT_MAX_ATTEMPTS` | 5 | `task.rs` | Default `max_attempts` before the retry |
| `HANDOFF_WAIT` | 10 minutes | `leader.rs` | How long a handover waits for the leader's handoff note |

---

## Practical guides

### How to watch the dispatcher work

```bash
devagentics watch <task>          # its own pass loop, printing the log as it grows
devagentics watch <task> --once   # one pass, then exit
tail -f ~/.devagentics/tasks/<task>/log.jsonl
```

`devagentics watch` refuses to start while a board runs the dispatcher for
the same task: "a dispatcher is already running for this task".

### How to find why a message was not delivered

1. `devagentics task status <task>`: is the task `paused`? Is the agent
   `ready`, `lost` or `unavailable`?
1. A reviewed worker claims its message itself: look for an entry in
   `worker_turns` (an uncertain turn blocks the next one) and at the pane.
1. A legacy pane gets a message only when it is done or idle
   (`Dispatcher::tick`).

### How to pause a team without losing work

```bash
devagentics task pause <task> --interrupt
devagentics task status <task>    # the recovery entries, interrupted or not
devagentics task resume <task>
```

Do not use `devws agent stop` to pause: it may close the pane.

### How to change a timing

The constants are in the table above. A timing that is a setting
(`idle_close_minutes`, `max_attempts`, `[budget]`) is in `task.toml`. Tests
for each duty are in `watch.rs`, such as
`a_spent_step_is_retried_once_after_a_wait_then_marked_failed` and
`only_one_dispatcher_runs_per_task`.

---

## References

| File | Responsibility |
| --- | --- |
| [`../src/watch.rs`](../src/watch.rs) | The dispatcher, its pass and its lock |
| [`../src/board_tui.rs`](../src/board_tui.rs) | The board's dispatcher thread and the leader handover timing |
| [`../src/background.rs`](../src/background.rs) | Long leader work in background processes |
| [`../src/recovery.rs`](../src/recovery.rs) | Interrupts and resumption |
| [`../src/team.rs`](../src/team.rs) | Pause, resume, restarts and startup retries |
| [`../src/idle.rs`](../src/idle.rs) | When an idle agent is closed |
| [`../src/accounts.rs`](../src/accounts.rs) | Account holds after a refusal |
| [`../src/leader.rs`](../src/leader.rs) | The leader's handover |
| [`../../config/tmuxinator/agent_cli.sh`](../../config/tmuxinator/agent_cli.sh) | `devws agent interrupt` and `stop` |
| [`WORKERS.md`](WORKERS.md) | How a worker runs and claims its messages |
| [`TASK_FLOW.md`](TASK_FLOW.md) | A task from the workspace to the pull requests |
| [`GLOSSARY.md`](GLOSSARY.md) | The words this page uses |
