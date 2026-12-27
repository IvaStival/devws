# Plan: devAgentics teams run on Opus 5.6

- **Date:** 24-12-2026
- **Branch:** feat/opus-5-6-teams
- **Status:** Executed (27-12-2026; running leaders move when restarted after the install)
- **Commits:** `6b09590`

## Context

Implements `spec.md` in this folder: move leaders and seniors from Opus 5.5 to
Opus 5.6, keeping 5.5 selectable.

## Step 1 — Update Claude Code and see what `opus` means

**Actions:**
- `brew upgrade --cask claude-code`. On 24-12-2026, Homebrew's cask still had
  2.1.352 (installed) while npm had 2.1.358: retry it, and check `claude
  --version`. Until the cask catches up, Step 4's settings change is the way
  to move seniors.
- From the scratchpad, run `claude -p --model opus --output-format json
  "Reply with just: ok"` and read `modelUsage`.

**Verification:**
- If it says `claude-opus-5-6`, seniors need no settings change: skip that
  part of Step 4.

## Step 2 — Branch and failing tests

**Files:**
- `agentic/src/team.rs`, `agentic/src/board_tui.rs` and any test that reads
  the leader role's default model

**Actions:**
- Create `feat/opus-5-6-teams`.
- Find the tests that assert the built-in leader's model (`grep -rn
  claude-opus-5-5 agentic/src`; 15 hits, most of them fixtures). Change only
  those to expect `claude-opus-5-6`.
- Add a test that `models()` for Claude contains `claude-opus-5-6` first and
  still contains `claude-opus-5-5`.

**Verification:**
- `cd agentic && cargo test`: the changed and new tests fail, and the rest
  pass.

## Step 3 — Leader role and model list

**Files:**
- `agentic/roles/leader.md`
- `agentic/src/providers/claude.rs`

**Actions:**
- In `leader.md`, set `model = "claude-opus-5-6"` and change the comment to
  "Opus 5.6 at medium".
- In `providers/claude.rs` `models()`, add `"claude-opus-5-6"` first.

**Verification:**
- `cd agentic && cargo test`, `cargo fmt --check` and
  `cargo clippy -- -D warnings` pass.

## Step 4 — Seniors and prices

**Actions:**
- Only if Step 1 showed `opus` still means 5.5: set `"model":
  "claude-opus-5-6[1m]"` in `~/.claude/settings.json`. Test that suffix with
  `claude -p --model 'claude-opus-5-6[1m]'` first, else use
  `claude-opus-5-6`. Do the same for the other Claude accounts' homes
  (`claude_work`).
- `config/tmuxinator/agent_prices.tsv`: add an Opus 5.6 row only with prices
  verified on Anthropic's pricing page. Otherwise leave it out and tell the
  user the header shows its cost as 0.

**Verification:**
- `~/.tmuxinator/agent_cli.sh default-models` shows the new defaults.

## Step 5 — Docs

**Files:**
- `agentic/docs/LEADER.md`, `CONFIGURATION.md`, `INTEGRATION.md`, `CLI.md`,
  `GLOSSARY.md`, `BOARD_AND_WEB.md`, `DISPATCHER.md`

**Actions:**
- Change the leader's model to Opus 5.6 / `claude-opus-5-6`. Where an
  example only shows a pin, keep it consistent.

**Verification:**
- `grep -rn "claude-opus-5-5\|Opus 5.5" agentic/docs agentic/roles` shows
  only intended mentions.

## Step 6 — Check, install, move the running teams

**Actions:**
- Run `scripts/check.sh`, then `./install.sh </dev/null`.
- Running teams: each leader moves the next time it is restarted, through
  `switch_leader` or the board. Seniors move when they are next started. Tell
  the user; restart nothing that is busy.
- Run the **lessons** skill, and commit with the **commit** skill.

**Verification:**
- A newly started leader runs `--model claude-opus-5-6`, and a new senior's
  transcript shows `claude-opus-5-6`.
- `scripts/check.sh` passes.

## Final Verification

1. `cd agentic && cargo test` (with fmt and clippy) passes.
2. `scripts/check.sh` passes.
3. A fresh team's leader and seniors run on `claude-opus-5-6`.
