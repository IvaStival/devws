# Plan: devAgentics phase 6b: reviewer timeouts

- **Date:** 08-12-2026
- **Branch:** feat/agentic-review-timeouts
- **Status:** Executed
- **Spec:** `spec.md` in this folder

## Step 1: Abandoned reviews (tests first)

- **`state.rs`:** add `abandoned_reviews` and `reviews_nudged`, both skipped when empty.
- **`reviews.rs`:** add `Abandon`, `Settings`, `is_open`, `deciding`, `abandon` and `idle_reviewer_except`. `pending`, `request` and `submit` use them.
- **`idle.rs`, `board.rs`, `runner.rs`, `worker_tools.rs`, `lanes.rs`:** read `is_open` and `deciding`.
- **`task.rs`:** add `[reviews]`.

## Step 2: Quiet reviewers (tests first)

- **`reviews.rs`:** `quiet_reviews(state, settings, last_turn, now)` returns `Nudge` or `Reassign`.
- **`watch.rs`:** add `watch_pending_reviews(now, command)` and `reassign_review`, called from `tick`.

## Step 3: Bench, rules, docs

- **`bench.rs`:** add `reviews_abandoned`.
- **Docs and rules:** `roles/leader.md`, and in `agentic/docs`: `REVIEW_AND_MERGE.md`, `DISPATCHER.md`, `CONFIGURATION.md`, `GLOSSARY.md` and `usage.md`. Add a row to `docs/LESSONS.md`.

## Final Verification

1. `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test`
2. `./scripts/check.sh`
