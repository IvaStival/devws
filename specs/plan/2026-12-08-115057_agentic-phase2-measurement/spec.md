# Spec: devAgentics phase 2: trustworthy usage, cost and failure numbers

- **Date:** 08-12-2026
- **Branch:** `feat/agentic-measurement`, stacked on `feat/agentic-cleanup-archive-roles`
- **Status:** Executed

## Context

Phase 2 of the devAgentics improvement roadmap. On task `main-2` the reports contradict what devws's own logs hold:

| Source | What it said about main-2 |
| --- | --- |
| `devagentics task report` | 0 tokens on every step of `executor-32`, and of any agent that worked more than one step; $0.00 |
| `devagentics bench report` | "1 observed, 128 missing" agents, $0.32 (the leader's current conversation only) |
| `devws usage team main-2` | 746.7M tokens and $301.57 in all. The leader used 467.9M tokens ($143.71); `executor-32` 42.7M ($14.75) |

Why, from the code:

- `Agent.usage` is filled only by `team::stop_agent` from a tmux option managed workers never set. Lost agents skip it altogether. Result: 0 of 128 agents have it.
- `delegation::report` gives a step tokens only from agents that worked on that step alone. It reads `turns.jsonl` but not `turns.old.jsonl`, and leaves out reviewers, who have no orders.
- Per-turn usage (`telemetry::worker_usage`, which knows Codex's cumulative counters) is computed only when benchmark telemetry is on, and is never kept.
- `bench::report` reads only the live panes and `Agent.usage`. It ignores `devws usage team` history, which the board already reads and which has every agent's priced all-time use.
- Failures the leader diagnosed as caused by devAgentics itself (10 in `main-2`) appear nowhere in bench.

## Requirements

1. After every managed worker turn (not response probes), one line is appended to `workers/<agent>/usage.jsonl` with these fields: time, order, review (the reviewer's pending review), program, model, and input, cache and output tokens. They come from `telemetry::worker_usage`, whether or not benchmark telemetry is on.
2. `devagentics task report` attributes each ledger line to its step, through its order or its review's order. An agent with a ledger has its usage split by step instead of being dropped as shared. Reviewers count. An agent without a ledger (older tasks) keeps today's rule, but its tokens now include `turns.old.jsonl`.
3. `devagentics bench report`, when `devws usage team` history is available:
   - takes each agent's reading and the leader's from the history's all-time agent rows, for cost coverage and cost by role;
   - prints the history's all-time team tokens and cost.
   Without history it behaves as today.
4. `devagentics bench report` shows failures by diagnosed cause (plus undiagnosed), the share of failures whose cause is not the work, and each failure caused by `devagentics` with its step and summary.
5. `--json` output carries the new fields. Existing fields keep their meaning.

## Constraints

- The ledger lives beside the worker's turns, not in `state.json`, which is already 10 MB.
- No change to how turns run or what is sent to providers. A failed ledger write is printed in the panel and never fails a turn.
- Don't guess costs in Rust: prices stay in devws (`agent_prices.tsv`, `devws usage team`).
- Raw-turn rotation and `Agent.usage` stay as they are. The ledger and the history replace them as sources.
- No new task.toml settings.

## Files Involved

| File | Action |
| ---- | ------ |
| `agentic/src/usage_ledger.rs` | Create: entry type, append, read, per-step attribution |
| `agentic/src/worker_tools.rs` | Modify: compute turn usage always, append the ledger line, reuse it for telemetry |
| `agentic/src/telemetry.rs` | Modify: `TokenUsage` is `Clone` |
| `agentic/src/delegation.rs` | Modify: steps from the ledger; fallback reads `turns.old.jsonl` |
| `agentic/src/bench.rs` | Modify: readings and tokens from the history; failures by cause |
| `agentic/docs/BENCH.md`, `STATE.md`, `WORKERS.md`, `KNOWN_LIMITS.md` | Modify: ledger, report sources, limits lifted |
| `docs/LESSONS.md` | Modify: a row |

## Success Criteria

- [ ] `a_finished_turn_appends_its_usage_to_the_ledger` and `ledger_lines_are_attributed_to_their_steps` pass.
- [ ] `an_agent_with_two_steps_splits_its_usage_by_step` and `a_reviewers_ledger_counts_for_the_step_it_reviewed` pass, and the existing delegation tests still pass.
- [ ] `bench_reads_every_agent_from_the_team_history` and `bench_shows_failures_caused_by_devagentics` pass.
- [ ] Against the real data, `devagentics bench report main-2` shows about 746.7M tokens, a cost near $301, a leader cost near $143, coverage with no missing agents, and 10 failures caused by devagentics.
- [ ] `cargo test`, `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` and `scripts/check.sh` all pass.
