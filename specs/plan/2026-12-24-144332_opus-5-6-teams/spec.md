# Spec: devAgentics teams run on Opus 5.6

- **Date:** 24-12-2026
- **Branch:** feat/opus-5-6-teams (from main once fix/token-cache-incremental is merged, or from it)
- **Status:** Executed

## Context

Opus 5.6 (`claude-opus-5-6`) is out and works on the user's account: on
24-12-2026, `claude -p --model claude-opus-5-6` answered with modelUsage
`claude-opus-5-6`. The teams still run on Opus 5.5:

- **Leaders:** the built-in role `agentic/roles/leader.md` pins
  `model = "claude-opus-5-5"`. The running leaders of `main`,
  `feat-merge-gpxs` and `feat-phone-app` show `--model claude-opus-5-5`.
- **Seniors** (planner, code-reviewer, infra, expert and the rest) name no
  model. They get Claude Code's default: `opus[1m]` from
  `~/.claude/settings.json`, or `opus` on `claude_work`. In Claude Code
  2.1.352, `opus` still means `claude-opus-5-5`: that was tested, and all 7
  recent transcripts show it. Version 2.1.358 is out.
- **The board** only offers the models in the list in
  `agentic/src/providers/claude.rs` (`models()`). That list has no 5.6.
- **`hammer-claude`** is pinned to `claude-sonnet-5-5` in the user's own
  `~/.devagentics/roles/hammer-claude.md` on purpose. It stays.

## Requirements

1. The built-in leader role pins `claude-opus-5-6` at the same effort,
   `medium`.
2. `providers/claude.rs` `models()` lists `claude-opus-5-6` first, and keeps
   `claude-opus-5-5` so tasks and roles that pin it stay valid.
3. Seniors run on Opus 5.6: either Claude Code ≥ 2.1.358 maps `opus` to 5.6,
   or every Claude account's `settings.json` sets `"model":
   "claude-opus-5-6"`, with the 1M context kept where the account had
   `opus[1m]`.
4. The docs that name the leader's model say Opus 5.6:
   `agentic/docs/{LEADER,CONFIGURATION,INTEGRATION,CLI,GLOSSARY,BOARD_AND_WEB,DISPATCHER}.md`.
5. Tests that assert the default leader model expect `claude-opus-5-6`.
   Tests that only use 5.5 as a fixture stay as they are.
6. Running teams move once their agents restart: the leader through
   `switch_leader` or a restart from the board, and seniors when they are
   next started. Nothing restarts a busy agent.

## Constraints

- Don't touch `hammer-claude`'s Sonnet pin or the Codex models.
- Don't rewrite the 5.5 test fixtures, which only stand in for "some Claude
  model".
- The price of Opus 5.6 is unknown. If `config/tmuxinator/agent_prices.tsv`
  has no 5.6 row, the header shows its cost as 0. Add the row only with
  verified prices, else say so.

## Files Involved

| File | Action |
| ---- | ------ |
| `agentic/roles/leader.md` | Modify: model `claude-opus-5-6` and its comment |
| `agentic/src/providers/claude.rs` | Modify: add `claude-opus-5-6` to `models()` |
| `agentic/src/{team,leader,status,board_tui}.rs` | Modify: only tests that assert the default leader model |
| `agentic/docs/*.md` (7 files) | Modify: the leader's model |
| `config/tmuxinator/agent_prices.tsv` | Modify, if verified prices exist: an Opus 5.6 row |
| `~/.claude/settings.json` and other Claude accounts | User config: only if the CLI's `opus` does not mean 5.6 |
| `docs/LESSONS.md` | Modify, only if something surprised |

## Success Criteria

- [ ] A new team's leader starts with `--model claude-opus-5-6` (`ps`).
- [ ] A new senior's transcript shows `"model":"claude-opus-5-6"`.
- [ ] The board offers Opus 5.6 for Claude.
- [ ] `cd agentic && cargo test` and `scripts/check.sh` pass.
