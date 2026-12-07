# Plan: The board switches a task's Codex team on and off

- **Date:** 04-12-2026
- **Branch:** feat/board-codex-team-switch (from origin/main)
- **Status:** Executed
- **Spec:** `spec.md` in this folder

## Context

Expose the existing `codex_team` task setting as a switch row in the board's
LEADER ACCOUNTS card, sharing one setter with `devagentics task codex-team`.
No change to who may lead (`leader::may_lead`).

## Step 1 — One setter for the Codex team (tests first)

**Files:** `agentic/src/team.rs` (next to the Codex policy), `agentic/src/main.rs`

**Actions:**
- Move the body of `TaskAction::CodexTeam` (main.rs:864) into
  `pub fn set_codex_team(task: &Task, on: bool) -> Result<()>`: sets
  `codex_team`, turns `codex_reviewers` on with it, logs the same line.
- `TaskAction::CodexTeam` calls it and keeps its printed message.
- Test: on sets both flags and logs; off clears `codex_team`, leaves
  `codex_reviewers` as it was.

**Verification:** the new test fails first, then passes; `cargo test team::`.

## Step 2 — The board knows the setting

**Files:** `agentic/src/board.rs`

**Actions:**
- `Board` gains `codex_team: bool` and `reviewed: bool` (from
  `state.codex_team`, `state.workflow == Reviewed`), set where `switches` are
  built (~board.rs:674); test helpers' `Board` values get defaults.

**Verification:** `cargo test board` compiles and passes.

## Step 3 — The `codex-team` row (tests first)

**Files:** `agentic/src/board_view.rs`, `agentic/src/board_view_tests.rs`

**Actions:**
- In `group_account_entries` for `Group::Cto`, after the account rows: when
  `board.reviewed` and any `switch.kind == Kind::Codex`, push an entry with id
  `codex-team`, label `{pill}  Codex team   on · leader and writers may run on
  Codex` / `off · Codex may not lead or write here`, tail `space: switch`.
- Its details: Codex's shell cannot be turned off; writes stay in a worker's
  snapshot and nothing has network, but its shell can read host files; the
  leader moves to Codex only when its Codex account is on for the leader and
  the leader restarts; Space turns it on/off, like `devagentics task
  codex-team <task> on|off`.
- Tests: off → row off and no `group:cto:codex`; on (with `can_lead` true) →
  row on and `group:cto:codex` present; legacy task or no Codex account → no
  row; details mention host files and the restart.

**Verification:** new tests fail first, then pass.

## Step 4 — Space switches it (tests first)

**Files:** `agentic/src/board_tui.rs`

**Actions:**
- `Action::ToggleCodexTeam`; Space on the selected `codex-team` row returns it.
- Dispatch: `crate::team::set_codex_team(task, !board.codex_team)`, set
  `board.codex_team`, then `entries_dirty`, `loader.refresh()` and the
  immediate refresh, as `ToggleAccount` does (the Codex account row then
  appears once `can_lead` is recomputed).
- Tests: Space on `codex-team` gives `ToggleCodexTeam`; applying it flips the
  task state both ways.

**Verification:** `cargo test board_tui`.

## Step 5 — Docs

**Files:** `agentic/docs/usage.md`

**Actions:** in the LEADER ACCOUNTS paragraph (~line 206), say that a
reviewed task lists Codex only with its Codex team on, and the `Codex team`
row switches it (same as `devagentics task codex-team`), with the trade-off.

**Verification:** read the paragraph.

## Final Verification

1. `cd agentic && cargo fmt --check && GIT_CONFIG_GLOBAL=/dev/null cargo test`.
2. `cargo clippy --all-targets -- -D warnings`: only the existing
   `idle.rs` `nonminimal_bool` error.
3. Install (`cargo install --path agentic --locked`), restart the Roboto
   board (Escape, q, `devagentics board main-2`), and switch the row off and
   on: the Codex account row leaves and returns under LEADER ACCOUNTS.
4. Status to Executed, commit via the commit skill, push, PR.

## Notes

- Step 1: the setter is `accounts::set_codex_team` (next to the other board switch setters) rather than in `team.rs`; it also tells the leader, as the other switches do.
- Final check 3: the row was verified on the Roboto board (`board --once`); not switched live, to keep the leader free of test messages. Unit tests cover both directions.
