# Read another team's plans; a nudge is always submitted

**Status:** Built: `scripts/check.sh` passes. `other_teams` lists each team's 20 newest plans (a team can hold 150).

Added after the install, at the user's request: each tmux call that types
(`send-keys`, `paste-buffer`, Enter) has a time limit, `DEVWS_SEND_SECONDS`
(10 s). On Dec 13 and 14 a `tmux send-keys` call hung for about 4 minutes,
froze the dispatcher, and typed nothing; the dispatcher still logged a
delivery. Past the limit the call is stopped and the send fails, so that
dispatcher pass ends with the problem on the board and the next pass tries
again.

## Context

Two things stopped Owl (`feat-refactor`) from getting PublisherProvider's Rust
plan:

1. **A plan is out of reach.** The PublisherProvider team's planner wrote
   `RS-handover-plan` (465 lines), stored in the task's own folder
   (`~/.devagentics/tasks/feat-system-observer/plans/RS-handover-plan.md`).
   Owl's leader reads the other team's committed code, but not its plans,
   and a message (8,000 characters at most) can't carry a 40,000-character
   plan.
2. **A nudge stuck in the leader's prompt.** At 07:44 the dispatcher typed
   "Check your inbox and continue." into the PublisherProvider leader's
   prompt, but the Enter after it was lost (the session had just compacted
   while idle). The text has sat there since. Every later send then sees
   text in the input, takes it for the user typing, and refuses with "busy
   (typing)", so the leader never wakes again. It happened on Dec 8 and Dec
   13 too.

## In plain words

1. **A leader reads another team's plans.** `task_status`'s `other_teams`
   lists each team's plans by step, for example
   `"plans": ["RS-handover-plan", …]`. `read_plan` takes a `team`:
   `read_plan {team: "feat-system-observer", step: "RS-handover-plan"}`.
   Workers get the same through `plan_read` with `team`, with the usual
   pages (`outline`, `section`, `excerpt`), so Owl's planner can read the
   handover plan by itself. Read-only, as with the other team's code.
2. **A nudge is always submitted.** After typing, `devws agent send` checks
   the agent's input box: if the text is still there, it presses Enter
   again, up to 3 times, half a second apart. If it is still there, the
   send fails with a clear message, rather than reporting success.
3. **A stuck nudge clears itself.** When the input box already holds exactly
   the text being sent (an earlier send whose Enter was lost), the send
   presses Enter instead of refusing with "busy (typing)". The user's own
   draft still blocks the send, as today.

## Approach

### Plans of another team (`agentic/src`)

- `plans.rs`: `pub fn steps(task) -> Vec<String>` lists `plans/*.md` (a
  folder listing, no read of the other team's 30+ MB `state.json`), and
  `pub fn read_other(task, team, step)`: the sibling task
  (`Task::sibling`), the same team rules as `reference_repos::message`
  (not itself, must exist), and `step` validated (no `/` or `..`).
- `reference_repos::Team` gets `plans: Vec<String>`.
- `mcp.rs`: `read_plan` gains an optional `team`; its description says so.
- `worker_tools.rs`: `plan_read` with `team` reads that team's plan through
  `plans::worker_view`; its description says so.
- Docs: `LEADER.md` (`read_plan`), `WORKERS.md` (`plan_read`).

### Sure sends (`config/tmuxinator/agent_cli.sh`)

- `input_text <pane>`: the input box's text, as `user_is_typing` reads it
  (from the prompt glyph to the box's lower border, wrapped lines joined,
  dimmed suggestion and colours removed, spaces squeezed).
- `send`: before the busy check, if `input_text` equals the text being sent
  (spaces squeezed), only press Enter. After Enter, while `input_text` still
  equals the text, press Enter again, up to 3 times; then fail
  ("the text stayed in <pane>'s input"), which devAgentics already reports
  as a failed send.
- A multi-line message (bracketed paste) is checked the same way, on its
  first line.

## Tests first

- `scripts/test_agent_cli.sh`:
  - a prompt pane whose input already shows `nudge`: `send <pane> nudge` is
    delivered (Enter reaches it), with no "busy";
  - a pane that ignores the first Enter and keeps showing the text: the send
    presses Enter again and the message arrives;
  - the existing case stays: the user's own draft refuses the send.
- `plans.rs` / `reference_repos.rs`: another team's plans are listed in
  `other_teams`; `read_plan` with `team` returns it; this team, an unknown
  team and a step with `..` are refused.
- `worker_tools.rs`: `plan_read` with `team` gives the outline and a
  section of the other team's plan.

## Verification

1. `cd agentic && cargo test`, then `scripts/check.sh`.
2. Install, then from Owl's side:
   `read_plan {team: "feat-system-observer", step: "RS-handover-plan"}`.
3. The PublisherProvider leader's stuck "Check your inbox and continue." is
   submitted by the dispatcher's next pass after the install.
