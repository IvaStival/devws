# Spec: devAgentics phase 6c: approval carry-over on a moved base

- **Date:** 08-12-2026
- **Branch:** `feat/agentic-review-carry-over` (from `feat/agentic-review-timeouts`, #86)
- **Status:** Executed

## Context

An approval is bound to one exact merge candidate (`reviews::validate`).
Another step merging into the task branch, or the lane catching up with it,
makes the approval stale. That costs a whole new review, though the step's
own change is the same. `runner.rs` even tests this: an unrelated commit
on the branch refuses `accept_step`.

The user decided, through the roadmap session: opt-in and guarded.
- Off by default (`[reviews] carry_over = false`).
- Allowed only when the repo has candidate check profiles; refused otherwise.
- Always visible:
  - `carried_from` on the record;
  - the board (log), `task_status` and the pull request body say "carried over from rN";
  - bench counts `carried_reviews`.

## Requirements

1. **`reviews::carry_over_from(order)`** gives None when it doesn't apply, or the approval carried, or why not. The rules:
   - the newest review not abandoned is an independent approval;
   - the contract, revision and base are unchanged;
   - the repo has candidate checks;
   - **`integration::same_change_on_a_moved_base`:**
     - the lane took only catch-up merges;
     - the patch-id is the same;
     - no file is shared between what the branch changed and the step's change.
2. **`review_request` without a reviewer** (`reviews::start_or_carry`, also used by the router) carries over when it may:
   - a background `review_carry_over` runs the candidate checks, then `reviews::carry` records a new approved review bound to the new candidate, with the old verdict and findings;
   - the carry is recorded in `State.carried_reviews` (`Review` refuses unknown fields), with its summary "Carried over from rN" and a log line on the step;
   - the leader gets an accept route (`finish_carry`);
   - a refusal is logged, and an idle reviewer takes the review.
3. **Visible:**
   - `carried_from` in the status's reviews;
   - a pull request section "Approvals carried over" for accepted steps;
   - bench `approvals carried over`, which leaves carries out of review rounds.
4. **Docs:** REVIEW_AND_MERGE, CONFIGURATION, GLOSSARY, KNOWN_LIMITS, usage and the leader's rules.

## Constraints

- Never without candidate checks, and never for a light acceptance.
- Never when the step's own change differs, or shares a file with what moved.
- After a catch-up merge, the order's own evidence must be re-checked first: `bind` requires it, a known limit until the stale-evidence re-check lands.

## Success Criteria

- [x] The same change on a moved base, including after a catch-up merge, is accepted; an own commit or a shared file is refused (tests).
- [x] Off by default; refused without candidate checks; eligible with them (test).
- [x] A base that changed the step's file is refused (test).
- [x] The pull request section names accepted carried steps only (test).
- [x] `cargo test`, clippy, the docs test and `scripts/check.sh` pass.
