# Plan: devAgentics phase 2: trustworthy usage, cost and failure numbers

- **Date:** 08-12-2026
- **Branch:** `feat/agentic-measurement`
- **Status:** Executed

## Context

Implements [spec.md](spec.md). The roadmap also planned numbered rotation of `turns.jsonl` and filling `Agent.usage` from the ledger on stop. Both were dropped, as the spec's constraints say: the ledger and devws's history became the sources, so neither is needed any more.

## Step 1: Usage ledger

**Files:**
- `agentic/src/usage_ledger.rs` (new)
- `agentic/src/worker_tools.rs`
- `agentic/src/telemetry.rs`
- `agentic/src/main.rs`

**Actions:**
- `Entry` holds the turn's time, order or review, program, model, and input, cache and output tokens.
- `append` and `read` write and read the ledger.
- `step_of` and `tokens_by_step` attribute each turn to the step it served.
- The panel computes `telemetry::worker_usage` on every turn and appends one ledger line (probes excepted), through `record_turn_usage`. Telemetry reuses the same value.

**Verification:**
- `a_finished_turn_appends_its_usage_to_the_ledger` passes.
- `ledger_lines_are_attributed_to_their_steps` passes.

## Step 2: Step report from the ledger

**Files:**
- `agentic/src/delegation.rs`

**Actions:**
- `report` takes the ledgers. An agent with a ledger is split by step and is never counted as shared.
- An agent without a ledger keeps the old rule, now reading `turns.old.jsonl` too.

**Verification:**
- `an_agent_with_two_steps_splits_its_usage_by_step` passes.
- `a_reviewers_ledger_counts_for_the_step_it_reviewed` passes.
- The existing tests still pass.

## Step 3: Bench from the history, failures by cause

**Files:**
- `agentic/src/bench.rs`

**Actions:**
- `apply_history` reads each agent and the leader from `devws usage team`'s all-time rows, for cost coverage, cost by role and `logged_usage`.
- `failures_by_cause`, `failures_not_the_work` and `devagentics_failures` are added to the report and printed.

**Verification:**
- `bench_reads_every_agent_from_the_team_history` passes.
- `bench_shows_failures_caused_by_devagentics` passes.
- On the real data, `devagentics bench report main-2` shows:
  - 746,699,289 tokens and $301.57;
  - the leader at $143.71 (48%);
  - 121 agents observed, 8 missing (agents that never ran);
  - 10 failures caused by devagentics.

## Step 4: Docs

**Files:**
- `agentic/docs/BENCH.md`
- `WORKERS.md`
- `STATE.md`
- `KNOWN_LIMITS.md`
- `docs/LESSONS.md`

**Verification:**
- `scripts/test_agentic_docs.sh` passes.

## Step 5: Two fixes the full gate found

The full gate failed in two suites.

**`test_agentic_cross`:** the board exited with "devws agent state failed: not a pane id: ".
- Cause: `spawn_agent` reserves an agent in the state before its pane opens, with an empty pane id. A board refresh in that window asked devws about it.
- The baseline (`b63d032`) and Phase 1 (`665dace`) passed in single runs, so it depends on timing. Phase 2 did not cause it.
- Fix: `Board::build` shows such an agent as waiting and does not ask devws about it.
- Regression test: `an_agent_reserved_before_its_pane_opens_does_not_stop_the_board`.

**`test_agent_limits`:** it failed because this session runs inside a devws agent pane and inherits `DEVWS_IN_LIMITS`.
- Fix: the test clears the variable in `reset`.

**Correction to Phase 1:** its plan says `scripts/check.sh` passed. That was misread from `tail`'s exit status. Phase 1 had the same `test_agent_limits` failure from the environment.

## Final Verification

1. `cargo test`: 805 unit tests and 14 flow tests pass, 9 ignored.
2. `cargo fmt` and `cargo clippy --all-targets -- -D warnings` are clean.
3. `scripts/check.sh` passes.

## Finding for later phases

All 10 failures the leader blamed on devAgentics in `main-2` are the same thing. A step's check evidence went stale because another step merged on top of it, or because the check configuration changed. The leader then had to reject the step and order a re-check by hand.

This is a candidate for a later phase: re-check such a step automatically instead of recording it as a failure.

## Commits

- `5f80cc4` fix(agentic): board survives an agent reserved before its pane opens
- `b418b62` feat(agentic): per-turn usage ledger, real costs in bench, failures by cause
