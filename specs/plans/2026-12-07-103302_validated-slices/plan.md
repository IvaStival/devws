# Plan: devAgentics validated slices (wrong small, wrong cheap)

- **Branch:** stacked on `feat/measure-delegation`; one branch and PR per phase.
- **Spec/plan folder:** saved as `specs/plans/<date>_validated-slices/` (spec =
  the decisions below, plan = the phases) when execution starts.

## Context

Roboto's data (07-12-2026): 40 steps needed 67 extra attempts. About 1/3 came
from plan revisions changing contracts mid-flight, 1/4 from agent lifecycle and
1/3 from real defects. 15 h went to waiting for reviews. Milestones were
"validated" by checks without the user ever running the product. The user
wants **wrong small, wrong cheap**: work split into small slices they validate,
with grilling so the requirements come from them rather than the leader's
assumptions. The design was settled in a 21-question grilling.

## Settled design

- **Grilling, two levels.** A whole-system grilling at task start. The leader
  and user then agree the **slice map** together (title, what you'll see,
  dependencies). No work starts before the user approves it. Whole-system
  answers are plan decisions, as today.
- **A slice is a small milestone:** at most ~3 items, ending in a **check
  card** the user can do in 5 minutes or less (**Open**: preview, `dev.sh`,
  screenshots; **Do**: at most 5 steps; **Expect**). Slices with no visible
  result are **internal**: no card, no user wait, validated by checks and
  reviewers only.
- **Slice start card:** "slice N is next".
  - **Grill me:** at most 7 questions, each with a recommendation. Unanswered
    ones hold the slice.
  - **Add a note:** the note joins the slice's guidance and the slice starts.
  - **Go:** the leader proceeds on its recommendations, which are listed as
    assumptions on the check card.

  The slice waits for the user's pick.
- **Check card** appears automatically once every item of the slice is
  accepted **and** its milestone validation passes.
- **Verdicts:**
  - **Yes:** dependents may start.
  - **Change** + note: the leader adds a follow-up slice right after it, with
    no map re-approval; nothing done is reset.
  - **No:** the slice's merges are reverted newest-first. On a conflict the
    revert is refused and Change offered instead. Then the steps are reset
    and the start card is shown again.
- **Flow:** dependents of an unvalidated slice wait, independent slices
  continue, and at most **2 unvalidated visible slices** are in flight
  (counted from first order to Yes). Silence is never a yes.
- **Map changes:** a slice from the user's own Change goes in directly. Any
  other map change the leader makes (merge, drop, add, reorder) needs the
  user.
- **Surfaces:** a board NEEDS YOU card with keys, the devws web page and the
  CLI. The leader is told at once. Grilling stays a conversation in the
  leader's pane, with a board card while questions wait.
- **Scope:** the default for new reviewed tasks; existing tasks opt in by
  re-planning.
- **Storage decision (mine):** per-slice grill answers, start choices and
  verdicts live in `State.slices` (runtime), not in the plan. Otherwise every
  answer would force a revision, and verdicts would stale milestone evidence
  (`milestones::ready` compares the whole `Milestone`).

## Phases (each: tests first, `cargo test`/clippy/fmt, PR stacked on the last)

### P1 Slice plan fields, validation, approval rules, setting
- **Data:** `Milestone.slice: Option<Slice>` and
  `Slice { internal, check: CheckCard { open, steps, expect }, follows_change }`
  in `agentic/src/execution.rs`. In `state.rs`: `validated_slices: bool` and
  `slices: BTreeMap<String, slices::Record>`. New `agentic/src/slices.rs`.
- **Validation** in `Application::validate`:
  - a visible slice has at most 3 items, a non-empty Expect and at most 5 Do
    steps;
  - each item belongs to at most one slice;
  - a cross-slice item dependency requires a milestone dependency;
  - `follows_change` names an existing slice and depends on it.

  `execution::store` refuses unsliced, unaccepted milestones when the setting
  is on.
- **Approval** (`milestones_changed`, `user_approval_needed_given`, which
  gains `asked_changes`):
  - adding or removing a slice, or flipping internal, is the user's;
  - check-card edits are the leader's;
  - a `follows_change` slice is the leader's only after a recorded Change.

  `changes()` prints what each new slice shows.
- **Setting:** `slices::set_enabled` (pattern: `accounts::set_codex_team`) and
  CLI `devagentics task slices <task> on|off`.

### P2 Slice start, per-slice grilling, the gate
- **State:** `slices::Record { start: {choice, note, at}, offered_at,
  questions: Vec<Decision>, grilled_at, first_order_at, card_at, verdicts,
  round }`.
- **Gate:** `slices::hold(state, app, item)`, called from `Application::ready`
  (execution.rs:948), so both `workflow::ready_work` and `orders::send_order`
  obey it. It holds for:
  1. a visible dependency slice not validated;
  2. the limit of 2 reached;
  3. no start choice;
  4. Grill questions missing or unanswered.

  Internal slices take only the first.
- **Stamping and guidance:** `send_order` stamps `first_order_at` and appends
  the user's note and answers ("Q → A") to writer orders, so they reach the
  worker.
- **Leader actions:** `slice_grill {milestone, questions}` (at most 7, each
  with a recommendation) and `slice_answer`. `milestones` gains slice state
  and `hold`.
- **CLI:** `devagentics slice list|start (--grill|--note|--go)`.
- `remind_left_reviews` skips slices waiting for a start.

### P3 Check card and verdicts Yes/Change, on board, web and CLI
- **Card trigger:** `milestones::validate`'s success sets `card_at` for a
  visible slice.
- **Verdicts:** `slices::verdict` (Yes/Change; Change needs a note; the leader
  is told). `slices::asked_changes` feeds `user_approval_needed_in`.
- **Board:** start, questions and check cards under NEEDS YOU
  (`board_view.rs` ~1358), and a picker dialog in `board_tui.rs`:
  - start: g Grill me / n Add a note / o Go;
  - check: y Yes / c Change / n No, with confirmation.

  Copies the `SendReferences` action pattern.
- **Web:** new `web_slices.rs` (pattern: `web_previews::respond`), with
  `POST slice/<m>/start|verdict` and the cards on the team page.
- **CLI:** `devagentics slice verdict <task> <m> yes|change|no [--note]`.

### P4 No: revert and reset
- **Merge history:** `State.merges` records every step merge
  (`integration::merge`). Older merges fall back to the journal.
- **Revert:** `integration::revert_merges`:
  - checks every repo first (task branch, clean, commits are ancestors);
  - `git revert --no-commit -m 1` newest first;
  - on conflict aborts everywhere and fails with "answer Change to fix
    forward";
  - otherwise one commit per repo: "Revert slice M: the user said No".
- **Reset:** extract `reset_steps` from `execution::confirm`
  (execution.rs:1377-1428) and reuse it. New `FailureKind::SliceRejected`
  (not a defect, so it uses no attempts). The round goes up, the start card
  shows again, and the leader is told.

### P5 Leader guidance, tool text, default on
- **`roles/leader.md`:** the whole-system grilling, then the slice map, then
  per-slice starts. A `guide topic=slices` part. Starts and verdicts are
  board-driven, not escalated.
- **`mcp.rs`:** tool text for the new actions.
- **Status:** `validated_slices`.
- **Default on:** `start.rs` turns the setting on for new tasks only
  (revision 0).

### P6 Report
- `delegation.rs`: per slice, the user-wait time (start, grilling, verdicts)
  and the verdicts and reverts. Totals in `devagentics task report`.

## Risks
- **Older binaries:** `Milestone` is `deny_unknown_fields`, so an older
  dispatcher or board can't parse a sliced plan. Restart them after
  upgrading. `State.slices` is safe because of `newer_fields`.
- **Revert conflicts** with later independent slices: refuse and offer
  Change, never force.
- **Missing merge history:** merges before `State.merges` existed only have
  the last journal per step; say so when the fallback is used.
- **Old tasks stay ungated:** the setting is off and their milestones have no
  slice.

## Verification
1. **Per phase:** `cd agentic && cargo fmt --check && cargo clippy
   --all-targets -- -D warnings && cargo test`, with each phase's tests
   written first (see the phases).
2. **End of P4:** a temp-repo test reverts fast-forward and beside-history
   merges, and refuses on conflict with nothing changed.
3. **End of P5:** `./scripts/check.sh` passes. Install, start a small new
   reviewed task, and walk it:
   1. whole-system grilling, then approve the slice map;
   2. "slice 1 is next", then Add a note;
   3. the item runs; checks pass; the check card appears on the board and the
      web page;
   4. answer Change: a follow-up slice is added without re-approval;
   5. answer No on another slice: its merges are reverted and the start card
      returns;
   6. confirm the limit of 2 holds a third independent slice.
4. **End of P6:** `devagentics task report` shows waits and verdicts.
5. Each phase's PR body lists what it did not verify.

## Outcome (07-12-2026)

| Phase | PR |
| ----- | -- |
| P1 Slice plan fields, validation, approval rules, setting | #64 |
| P2 Slice start, per-slice grilling, the gate | #65 |
| P3 Check card, verdicts, board/web/CLI | #66 |
| P4 No: revert and reset | #67 |
| P5 Leader guidance, default on | #68 |
| P6 Report | #69 |

Not verified: the live end-to-end walk on a new task with real agents (Verification 3); each phase is covered by unit tests, the revert by real temporary git repos.
