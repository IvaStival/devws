# Plan: devAgentics phase 6c: approval carry-over on a moved base

- **Date:** 08-12-2026
- **Branch:** feat/agentic-review-carry-over
- **Status:** Executed
- **Spec:** `spec.md` in this folder

## Step 1: The same change on a moved base (tests first)

**Files:** `integration.rs`
- Add `has_candidate_checks`, `Ends`, `same_change_on_a_moved_base` and `patch_id`.
- Tests:
  - a base move and a catch-up merge pass;
  - an own commit is refused;
  - a shared file is refused.

## Step 2: Carrying an approval (tests first)

**Files:** `reviews.rs`, `state.rs`, `workflow.rs`, `router.rs`
- Add `carry_over_from`, `start_or_carry`, `carry`, `finish_carry`, `Settings.carry_over` and `State.carried_reviews`.
- `review_request` without a reviewer and the router call `start_or_carry`; add the background action `review_carry_over`.
- Tests: off; refused without candidate checks; eligible with them; a shared file refused.

## Step 3: Visible

**Files:** `workflow.rs` (status `carried_from`), `prs.rs` (pull request section), `bench.rs`
- Test: the pull request section.

## Step 4: Docs and lessons

## Final Verification

1. `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test`
2. `./scripts/check.sh`
