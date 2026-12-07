# Plan: Team usage on the board, cost by model, current prices

- **Date:** 07-12-2026
- **Branch:** feat/team-usage-panel (from fix/usage-history-teams, #71)
- **Status:** Executed
- **Spec:** `spec.md` in this folder

## Context

All the numbers come from `usage_history.sh`'s rows, so the board and the
menu agree. Rows gain a model, which gives a BY MODEL section in the menu and
a per-model breakdown on the board. A new `team <task>` mode feeds the board's
TEAM USAGE card. Codex prices are added only once checked.

## Step 1: The model in every row (tests first)

**Files:**
- `config/tmuxinator/agents/10-claude/agent.sh` (`claude_messages`)
- `config/tmuxinator/agents/20-codex/agent.sh` (`codex_messages`)
- `config/tmuxinator/agents/40-antigravity/agent.sh` (`antigravity_messages`)
- `config/tmuxinator/agents/30-opencode/usage.sh` (`rows`)
- `config/tmuxinator/usage_history.sh`
- `scripts/test_header.sh`, `scripts/test_usage_history.sh`, the OpenCode
  usage test

**Actions:**
- Each `messages` line gains a last field, the model (`-` when unknown).
  Existing readers keep reading fields 1–7.
- `usage_history.sh`:
  - `rows` passes the model through as its last column;
  - its cache entry's fingerprint line gets a format version (`v2:`), so
    entries written before this are read again.
- Tests: the model column in each producer and in `rows`; an old cache entry
  is re-read.

**Verification:** `scripts/test_header.sh`, `scripts/test_usage_history.sh`,
`scripts/test_opencode_usage.sh`.

## Step 2: BY MODEL in the menu screen (tests first)

**Files:** `config/tmuxinator/usage_history.sh`, `scripts/test_usage_history.sh`

**Actions:**
- `show` adds a **BY MODEL** section after ACCOUNTS: the same periods, the
  same `+` for unpriced.
- Test: two models land in their own rows, with their costs.

## Step 3: One team's usage, `usage_history.sh team <task>` (tests first)

**Files:** `config/tmuxinator/usage_history.sh`, `config/tmuxinator/devws`
(the `devws usage` entry), `scripts/test_usage_history.sh`

**Actions:**
- `team <task>` prints tab-separated lines that the board reads:
  `<section> <name> <tokens> <US$> <unpriced>` for each period.
  - Sections: `total`, `agent` (the leader: rows in the team's leader
    folders; workers: `workers/<id>` under the task), and `model`.
- `devws usage team <task>` runs it.
- Test: the leader and two workers of one team; another team's rows are left
  out.

## Step 4: TEAM USAGE on the board (tests first)

**Files:** `agentic/src/devws.rs`, `agentic/src/board_usage.rs`,
`agentic/src/board.rs`, `agentic/src/board_view.rs`,
`agentic/src/board_view_tests.rs`

**Actions:**
- `Devws::team_usage(task) -> Option<TeamTotals>`, parsing Step 3's lines.
  The fake devws in the tests answers it.
- The board's loader reads it at most every 2 minutes, on the loader
  thread, never on the draw.
- The USAGE view puts a **TEAM USAGE** card first:
  - the totals for today, 7 days, 30 days and all time (tokens, $, `+`);
  - then per agent (with its role);
  - then per model.

  The leader-only rows stay below it.
- Tests: parsing; the card's rows and order; nothing shown when there's no
  data yet.

## Step 5: Codex prices, checked

**Files:** `config/tmuxinator/agent_prices.tsv`

**Actions:**
- Look up gpt-6.1-sol, gpt-6.2-sol, gpt-6-luna and codex-auto-review on
  OpenAI's published pricing.
- Add only the prices that can be confirmed, with the source and date in the
  header comment.
- Leave a model unpriced when its price can't be found, and say so in the
  PR.

## Step 6: Docs

**Files:** `README.md` and `agentic/docs/usage.md`: the menu screen's BY
MODEL section, the board's TEAM USAGE card, and `devws usage team`.

## Final Verification

1. `./scripts/check.sh` passes.
2. Install, then:
   - `devws usage` shows BY MODEL;
   - `devws usage team main-2` gives the team's totals;
   - the Roboto board's USAGE view shows TEAM USAGE with workers, not only the
     leader.
3. Commit (no spending figures), push, and open a PR.
