# Spec: The board switches a task's Codex team on and off

- **Date:** 04-12-2026
- **Branch:** feat/board-codex-team-switch
- **Status:** Executed

## Context

In a reviewed task, Codex may lead (and run writers) only once the user puts
the task's team on Codex (`devagentics task codex-team <task> on`), because
Codex cannot turn its shell off: its shell can read host files. The board's
LEADER ACCOUNTS card lists only the accounts that may lead
(`board_view.rs:762`, `switch.can_lead`), so with the Codex team off the Codex
account is simply missing, and nothing on the board says why or lets the user
change it. The user looked for the Codex leader switch in the panel and could
not find it; only the command line can turn the Codex team on.

## Requirements

1. In a reviewed task, the LEADER ACCOUNTS card shows a **Codex team** switch
   row (id `codex-team`) whenever a registered account runs Codex, in both
   states: `[○━━ off]  Codex team  off · Codex may not lead or write here` and
   `[━━● on ]  Codex team  on · leader and writers may run on Codex`.
2. Space on that row turns the task's Codex team on or off, exactly as
   `devagentics task codex-team <task> on|off` does: the same state change
   (`codex_team`, and `codex_reviewers` turned on with it), the same task log
   line. The CLI and the board share one function.
3. The row's details (Enter) explain the trade-off: Codex's shell cannot be
   turned off; a worker's writes stay in its snapshot and nothing has network,
   but its shell can read host files; the leader moves to Codex only when its
   Codex account is on for the leader and the leader restarts.
4. After the switch, the board refreshes so the Codex account row appears in
   (or leaves) LEADER ACCOUNTS without a restart of the board.
5. The leader hears about the change, like the other account switches (task
   log, which the leader reads in its status).
6. A legacy (non-reviewed) task shows no Codex team row: Codex leads there
   already when its program can.

## Constraints

- No change to who may lead: `may_lead` / `reviewed_leader_allowed` stay as
  they are; the board only exposes the existing setting.
- Turning the Codex team off while the leader runs on Codex does not move or
  stop the leader by itself (same as the CLI today).
- No separate board switch for `codex-reviewers` in this change.
- Match the existing switch rows' look (pill, name column, muted status).

## Files Involved

| File | Action |
| ---- | ------ |
| `agentic/src/board.rs` | Modify — `Board` carries `codex_team` and whether any account runs Codex |
| `agentic/src/board_view.rs` | Modify — the `codex-team` row in LEADER ACCOUNTS and its details |
| `agentic/src/board_tui.rs` | Modify — Space on `codex-team` → `Action::ToggleCodexTeam`, applied and refreshed |
| `agentic/src/main.rs` / a shared module | Modify — one `set_codex_team(task, on)` used by the CLI and the board |
| `agentic/src/board_view_tests.rs`, `board_tui.rs` tests | Modify — rows, labels, key, toggle |
| `agentic/docs/usage.md` | Modify — LEADER ACCOUNTS paragraph mentions the Codex team switch |

## Success Criteria

- [ ] With the Codex team off, LEADER ACCOUNTS shows `Codex team` off and no
      Codex account row; Space turns it on and the Codex account row appears.
- [ ] Space again turns it off; state and task log match the CLI's.
- [ ] The row's details state the host-files trade-off and the restart.
- [ ] No row in a legacy task or when no account runs Codex.
- [ ] `cargo fmt --check`, `cargo test` pass; clippy shows no new warnings.
