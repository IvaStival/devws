# Spec: The board shows the slice map and each slice's status

- **Date:** 08-12-2026
- **Branch:** feat/board-slices
- **Status:** Specified

## Context

A team on the server now works in validated slices, and the board doesn't
show where development stands. Today:

- NEEDS YOU shows a slice only while it needs you: to start it, to answer
  the leader's questions, or to check it (`board_view::slice_entry` from
  `slices::cards`). Once started, a slice disappears from the board until
  its check card arrives.
- The PLAN view lists every milestone and its items (`board_plan::parts`),
  but it doesn't say which milestones are slices, whether a slice is
  internal, its status, why it waits, or its check card.
- The overview's BUILDING card shows the first unfinished milestone, with
  nothing about slices.

So you can't see the slice map, which slice the team is working on, which
ones are queued and why, or which ones you've already approved.

The data already exists: `slices::hold` says why an item waits,
`slices::validated` and the `slices::Record` (start, questions, verdicts,
round, card) tell the rest. Nothing new needs to be stored.

## Requirements

1. **One status per slice, worked out in one place.** A new
   `slices::status(state, id)` returns the slice's status from what's
   already stored, in this precedence:

   | Status | When |
   | --- | --- |
   | Internal | An internal slice. It also shows its items' progress, since checks and reviewers validate it |
   | Yes | Your latest verdict this round is Yes |
   | Change | Your latest verdict is Change. It names the follow-up slice when one exists (`follows_change`) |
   | Waits for your check | Its check card is shown and not answered |
   | Being checked | Every item is accepted, and the card isn't shown yet: the leader still has to run `validate_milestone` |
   | Grilling | You chose Grill me and N questions are still open, or the leader hasn't asked them yet |
   | In progress | Work is ordered: items done out of total |
   | Waits for you to start | Next, with no start choice yet |
   | Queued | It waits for a slice it builds on, or for a free place (at most 2 wait for your check); the reason comes from `slices::hold` |
   | No, starts again | Your last verdict was No: reverted, round N, waiting for your new start |

2. **PLAN view.** A slice's part header shows that it is a slice and its
   status, for example `S3  Login form · slice  ● waits for your check  2/2`.
   An internal slice is marked `internal`. Under the header:
   - a line saying why it waits, when it waits;
   - a "Check card" row. Enter on it shows the full card (`open`, `steps`,
     `expect`), the assumptions it went on (Go), your answers to the
     grilling questions, what wasn't verified, and the verdicts so far, with
     their notes and rounds.

   Milestones that aren't slices look exactly as they do today.

3. **Overview: a SLICES card,** only when the task has slices. It's the
   slice map:
   - one row per slice, in plan order: its id, title, a status mark and the
     status in a few words;
   - a heading with the count, for example "SLICES · 3 of 8 checked";
   - Enter on a row shows the same detail as in the PLAN view.

   NEEDS YOU keeps showing the slices that need you, as today.

4. **PROGRESS** in the header adds the slice count for a task with slices,
   for example `· slices 3/8 checked`.

5. **`devagentics board --once`** prints all of it, so it can be checked on
   the server without a running board.

## Constraints

- **No new state:** the status is derived, read-only, on the loader thread
  like the rest of the board.
- **No change to the slice rules:** what waits, starts and reverts stays as
  it is (`slices::hold`, `verdict`, `record_no`).
- **Tasks without slices look exactly as they do now:** no SLICES card, no
  slice marks.
- **Narrow panes:** the status shortens before the title is cut, like the
  other cards.
- **Out of scope:**
  - the devws page's Slices section (it shows only the slices waiting for
    you; reusing `slices::status` there is a later change);
  - the CLI's `slice list` output.

## Files Involved

| File | Action |
| ---- | ------ |
| `agentic/src/slices.rs` | Modify: `Status` and `status(state, id)`, with tests for each status |
| `agentic/src/board_plan.rs` | Modify: `PlanPart` gains `slice: Option<SliceView>` (status, internal, card, questions, verdicts, why it waits) |
| `agentic/src/board_view.rs` | Modify: slice headers, the why-it-waits line and the Check card row in the PLAN view; the SLICES card in the overview; the slice count in PROGRESS |
| `agentic/src/board_view_tests.rs` | Modify: tests for the PLAN view, the SLICES card, narrow widths, and a task without slices |
| `agentic/docs/usage.md` | Modify: the board section describes the SLICES card and the slice marks in PLAN |

## Success Criteria

- [ ] `slices::status` gives each status in the table, with a test for each.
- [ ] `devagentics board <task> --once --view plan`, on a task with slices,
      shows each slice's mark, status, why it waits, and its check card row.
- [ ] `--view overview` shows the SLICES card with the count and one row per
      slice. A task without slices shows no card.
- [ ] PROGRESS shows `slices N/M checked` only when the task has slices.
- [ ] A task without slices renders exactly as before; the existing board
      tests pass unchanged.
- [ ] `./scripts/check.sh` passes.
