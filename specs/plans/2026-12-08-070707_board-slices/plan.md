# Plan: The board shows the slice map and each slice's status

- **Date:** 08-12-2026
- **Branch:** feat/board-slices
- **Status:** Pending
- **Spec:** `spec.md` in this folder

## Context

The status is derived in `slices.rs`, carried by the PLAN part
(`board_plan.rs`), and drawn in three places in `board_view.rs`: the PLAN
view, a new SLICES card in the overview, and the header's PROGRESS line.
Nothing new is stored. Each step is written test first.

## Step 1: `slices::status` (tests first)

**Files:** `agentic/src/slices.rs`

**Actions:**
- `pub enum Status`, one variant per status in the spec's table:
  - `Internal { done, total }`
  - `Yes`
  - `Change { follow_up: Option<String> }`
  - `WaitsForCheck`
  - `BeingChecked`
  - `Grilling { open }`, where `open` is 0 while the leader hasn't asked
    its questions yet
  - `InProgress { done, total }`
  - `WaitsForStart`
  - `Queued { why }`
  - `StartsAgain { round }`
- `pub fn status(state: &State, id: &str) -> Option<Status>`:
  - `None` for a milestone that isn't a slice;
  - the spec's precedence, reusing `validated`, `answered`, the `Record`
    and `hold`;
  - items done means accepted or closed steps.
- `Status::label()` (a few words) and `Status::mark()` (one character),
  for the board.
- A test for each status, built on the existing test state helpers in
  `slices.rs`.

**Verification:** `cargo test --bin devagentics slices::`

## Step 2: Slice data on the PLAN part (tests first)

**Files:** `agentic/src/board_plan.rs`

**Actions:**
- `pub struct SliceView` holding:
  - `status`, `internal`;
  - `check` (open, steps, expect);
  - `assumed`;
  - `questions` (question, recommendation, answer);
  - `verdicts` (verdict, note, round);
  - `waits`, the reason from `hold`.
- `PlanPart.slice: Option<SliceView>`, filled in `parts()` for milestones
  with `slice`.
- Tests: a slice part carries its view; a plain milestone has `None`.

**Verification:** `cargo test --bin devagentics board_plan`

## Step 3: The PLAN view (tests first)

**Files:** `agentic/src/board_view.rs`, `agentic/src/board_view_tests.rs`

**Actions:**
- In `plan_entries`, a slice part's header adds ` · slice` (or
  ` · internal`) and its status, for example
  `● waits for your check`.
- When it waits, a line under the header says why.
- A `Check card` row whose Enter detail shows:
  - the card (open, steps, expect);
  - the assumptions it went on;
  - the questions and your answers;
  - what wasn't verified;
  - the verdicts, with their notes and rounds.
- The status shortens to its mark on narrow panes.
- Tests:
  - the slice header and rows, and the card detail;
  - a waiting slice's reason;
  - a narrow width;
  - a plan with no slices renders exactly as before (snapshot of the
    existing test).

**Verification:** `cargo test --bin devagentics board_view`

## Step 4: The SLICES card in the overview (tests first)

**Files:** `agentic/src/board_view.rs`, `agentic/src/board_view_tests.rs`

**Actions:**
- In `overview`, after NEEDS YOU and before BUILDING, a section
  `SLICES · N of M checked` (Yes or Change counts as checked; internal
  slices are counted as checked once their items are done). It has one row
  per slice in plan order: mark, id, title, status. Enter shows the same
  detail as the PLAN view's card row.
- No section when the plan has no slices.
- Tests: the card and its count; the order; no card without slices.

**Verification:** `cargo test --bin devagentics board_view`

## Step 5: The slice count in PROGRESS (tests first)

**Files:** `agentic/src/board_view.rs`, `agentic/src/board_view_tests.rs`

**Actions:**
- In the header's PROGRESS summary, append ` · slices N/M checked` when
  the plan has slices. The count comes from the same function as the SLICES
  card.
- Test: the header with and without slices
  (`the_header_has_the_count_the_tabs_the_progress_and_limit_bars` keeps
  passing).

**Verification:** `cargo test --bin devagentics board_view`

## Step 6: Docs

**Files:** `agentic/docs/usage.md`

**Actions:**
- The board section describes the SLICES card, the slice marks in PLAN,
  and the slice count in PROGRESS.
- Once #75 is merged, `BOARD_AND_WEB.md` and `VALIDATION.md` get the same,
  in this PR or a follow-up, whichever lands second.

## Final Verification

1. `cd agentic && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test`.
1. `./scripts/check.sh` passes.
1. A task state with slices (a test fixture copied into a temporary
   `DEVAGENTICS_HOME`):
   - `devagentics board <task> --once --view plan` shows the slices;
   - `--view overview` shows the SLICES card;
   - `main-2` (no slices) looks unchanged.
1. Install, restart the server team's board, and check the running slices
   team there.
1. Commit, push, mark #77 ready.
