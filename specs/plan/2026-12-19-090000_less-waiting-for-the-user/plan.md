# Less waiting for the user: the leader approves, the user checks after

**Status:** Built: `scripts/check.sh` passes. Differences from the plan: the board's OK and Undo keys are y and x on a row of the list (Undo opens a box for your words; Enter undoes); phone alerts go out for what devws already alerts on (an agent waiting for you, a team that stopped), not yet a separate "N approvals to check" alert.

## Context

The teams lose hours waiting for the user. Measured from the logs (an
escalation to the user's next answer, so overnight counts too):

| Team | Waits | Hours | Largest kinds |
| --- | --- | --- | --- |
| feat-system-observer | 232 | ~500 | questions 183 h, permissions 95 h, runner 64 h, previews 50 h, attempts 46 h, plan revisions 41 h, slice checks 17 h |
| feat-refactor (Owl) | 20 | ~46 | permissions 22 h, slice checks 17 h |

Of 67 permission requests, 49 were `preview_start`.

The user asked for a mode where the leader approves in their place and keeps
a list of what it approved, for the user to check afterwards; plus the expert
getting more tries, and a phone notification for what still needs them.

## In plain words

1. **A "leader approves" mode, per task.**
   ```
   devagentics task delegate feat-refactor on     # or off; also on the board
   ```
   While it's on, the leader settles these itself instead of waiting for you:
   - **slice checks:** it opens the preview, checks the slice's Expect list
     itself, and gives Yes, Change or No with what it saw (screenshots
     attached);
   - **routine permissions:** previews, scratch and longer runs, image builds
     with another team's files, reference repos;
   - **plan revisions** that need your approval;
   - **questions** that have its recommendation: it takes its recommendation.

   **Always still asks you:** anything that leaves this machine (pushing,
   pull requests), another Docker daemon, provisioning roles, and anything
   the leader marks as hard to undo (a product name, an app ID, deleting
   data).
2. **A list "Approved by the leader, for you to check".** It's shown on the
   board and first on the devws page, newest first, one row per decision:
   ```
   Approved by the leader · 5 to check
   [Slice]      SL2A · Live dots stop at the consumer   Yes  · 2 screenshots   ›
   [Preview]    p412 · owl image on port 23600           allowed               ›
   [Question]   Retention default                        took: 24 h            ›
   [Revision]   r19 · adds the CSV export step           approved              ›
   ```
   Clicking a row opens what the leader saw and why, with:
   - **OK:** it leaves the list;
   - **Undo:** for a slice, the same as your No today (its work is reverted
     and redone); for a decision or revision, it goes back to the leader with
     your words as a new answer; for a permission, it's revoked (a running
     preview stops).

   The list survives turning the mode off, until you've gone through it.
3. **Work continues while a slice waits for a check,** yours or the
   leader's. Slices that build on it may start (still at most 2 unchecked at
   once). If a slice gets a No or an Undo, the slices that started on it are
   undone with it: open orders closed, merges reverted newest first, and
   redone after. The confirmation names them first.
4. **The expert gets 2 more tries without you.** After the floor fails a
   step, the leader may give the expert up to 2 more attempts itself, with
   why. After that, it asks you.
5. **All of it on the board (the info panel).**
   - **The switch:** on the overview, under NEEDS YOU, a row
     `◉ on  Leader approves · 5 to check` (or `○ off  Leader approves`).
     Select it and press Space to turn the mode on or off, as the Codex team
     switch works today. Its detail pane says what the leader settles and
     what still comes to you.
   - **The list:** a section `APPROVED BY THE LEADER · 5 to check` under
     NEEDS YOU, newest first. Each row's detail pane shows the decision, the
     leader's reason and its evidence (preview ids to open on the page).
     `y` marks it OK, `x` undoes it (asking to confirm, and naming the slices
     an Undo would revert). The devws page shows the same list with buttons.
6. **A phone notification when something still needs you.** With
   `DEVWS_NTFY_TOPIC` in devws's `.env`, devws's alerts (an agent waits for
   you, a team stopped, "5 approvals to check") also go to your phone
   through the ntfy app. This works on Linux and macOS.
   - The text goes to ntfy.sh, or to your own server with
     `DEVWS_NTFY_SERVER`. Pick a topic name nobody can guess.

## Approach

- **Mode:** `TaskConfig.delegate: bool` (task.toml), `task delegate` CLI, a
  board switch row (`board_view.rs`, built like `codex_team_entry`, Space
  toggles through the same code as the CLI) and its section of delegated
  rows (`y` OK, `x` Undo with confirmation, in `board_tui.rs`); `task_status.delegate` tells the leader, and its role
  explains what it may settle and what it must still ask.
- **Approvals log:** `State.delegated: Vec<Delegated>`
  `{id, kind, subject, decision, evidence (text, preview ids), at, checked: Option<Verdict OK|Undo>}`.
  Written by every path below; read by the board, the page and
  `devagentics task delegated <task>`.
- **Permissions:** in `Server::call`, with delegate on, a call that
  `leaves_project` but isn't "always ask" (`open_prs`, a `docker_host`
  change, `provision_roles`, `add_repo`) runs at once and is recorded. Undo
  revokes it (`preview_stop` for a preview, previous runner config restored).
- **Slices:** a new leader action `slice_verdict` (only in delegate mode),
  with `verdict`, `note` and `evidence` (preview ids it published); it goes
  through `slices::record_*` as the user's does, tagged by the leader. Undo
  is `record_no`.
- **Revisions and questions:** `confirm`/`approve` of a revision needing
  the user are accepted from the leader in delegate mode and recorded; a
  question escalation with a recommendation is recorded as its decision
  (`assumed` with `by: leader`), and Undo turns it into a user answer back to
  the leader. Escalations the leader marks `hard_to_undo` still wait.
- **Building ahead:** `slices::hold` stops holding items for an unchecked
  ancestor; `in_flight` counts them; `record_no` reverts the slice and the
  slices that started on it before the verdict.
- **Expert tries:** `orders::leader_allows_attempts` allows, once per step,
  up to `EXPERT_TRIES_WITHOUT_USER = 2` attempts beyond the floor's failures.
- **Phone:** `alert.sh post_notification` also posts to the ntfy topic with
  curl (background, 10 s limit) when `DEVWS_NTFY_TOPIC` is set; documented in
  `docs/guide/configuration.md`.

## Tests first

- Delegate off: everything asks as today. On: a preview, a runner change
  and a revision go ahead and are recorded; `open_prs` and a `docker_host`
  change still ask; turning it off keeps the list.
- The leader's slice Yes is recorded as the leader's; Undo reverts it, and the
  slices that built on it, as a No does.
- A recommended question is decided and listed; one marked hard to undo
  waits.
- OK and Undo from the CLI, the board keys and the page; the board shows the
  switch with its count and the section; Space on the switch flips the mode.
- Expert tries: 2 from the leader, a third needs the user.
- Building ahead: not held; the limit still holds; a No reverts the dependent.
- ntfy: curl stub called with the topic and text; not called without the
  topic; a hanging curl doesn't block.
- `scripts/check.sh`.

## Verification

Install, `devagentics task delegate feat-refactor on`, and see Owl's next
preview and slice check go ahead and appear in the list on the page; Undo one
to see it reverted. Set `DEVWS_NTFY_TOPIC` and get a test alert on the phone.
