# Spec: Team usage on the board, cost by model, current prices

- **Date:** 07-12-2026
- **Branch:** feat/team-usage-panel (from fix/usage-history-teams, #71)
- **Status:** Executed

## Context

The user wants to see total token use and cost: all of it in the devws menu,
and each team's own on its board. Since #71, the menu's **◷ Usage history**
(`usage_history.sh`) sums every agent's logs by workspace, agent team and
account, at API prices. Three gaps remain:

1. **The board's USAGE view shows only the leader.** It reads usage from devws
   per pane, and worker panels have none. On Roboto it shows $0.32, while the
   team really used hundreds of millions of tokens this week. Every worker's
   usage is in the usage-history rows already, under the folder
   `~/.devagentics/tasks/<task>/workers/<agent>`.
2. **No cost per model.** The rows carry no model, so the user can't see what
   each model costs.
3. **Codex's current models have no price.** gpt-6.1-sol (most used),
   gpt-6.2-sol, gpt-6-luna and codex-auto-review aren't in `agent_prices.tsv`,
   so their tokens show as "$0.00+".

## Requirements

1. **One source of truth.** `usage_history.sh` rows gain a **model** column.
   The log cache's format changes with it, so the old cache is ignored and
   rebuilt.
2. **Usage of one team:** `usage_history.sh team <task>`. It prints the
   team's totals for today, 7 days, 30 days and all time (tokens, US$, and
   whether any are unpriced), and a row per agent (leader, then each worker by
   id) and per model. It reads the same rows as the menu screen, so the board
   and the menu always agree.
3. **The board's USAGE view** shows a **TEAM USAGE** card from requirement 2:
   - the totals per period;
   - per agent, with its role;
   - per model.

   It's read in the background and refreshed every few minutes, so the board
   never waits on reading logs.
4. **The menu screen** gains a **BY MODEL** section, with the same periods.
5. **Prices:** add the missing Codex models to `agent_prices.tsv`, only with
   prices checked on OpenAI's published pricing, noting the source and the
   date as the file does. A model whose price can't be found stays unpriced
   and keeps its "+".

## Constraints

- No guessed prices.
- Costs stay "at API prices": an indication, as the menu screen already says.
- No spending figures in commits or pull requests (they're the user's
  private data).
- The board stays responsive: no log reading on the board's draw thread.

## Files Involved

| File | Action |
| ---- | ------ |
| `config/tmuxinator/usage_history.sh` | Modify: the model in rows; the `team` mode; the BY MODEL section |
| `config/tmuxinator/agents/*/agent.sh` (usage rows hooks) | Modify: emit the model |
| `config/tmuxinator/agent_prices.tsv` | Modify: the checked Codex prices |
| `agentic/src/devws.rs`, `board_usage.rs`, `board.rs`, `board_view.rs` | Modify: read the team's usage through devws, and the TEAM USAGE card |
| `scripts/test_usage_history.sh`, Rust tests | Modify: the model, team mode, by model, the card |

## Success Criteria

- [ ] `devws usage` shows a BY MODEL section. Codex models with a checked
      price are no longer "+".
- [ ] `usage_history.sh team main-2` gives the team's totals, per agent and
      per model.
- [ ] The Roboto board's USAGE view shows the team's real totals, not just the
      leader's.
- [ ] `./scripts/check.sh` passes.
