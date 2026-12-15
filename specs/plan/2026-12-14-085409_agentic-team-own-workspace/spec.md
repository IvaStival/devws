# Spec: an agent team gets a workspace of its own, beside the folder's workspace

- **Date:** 14-12-2026
- **Branch:** fix/agentic-team-own-workspace
- **Status:** Executed

## Context

The user opened a workspace on Roboto (`devws`), then an agent team on the same folder (`devws agentic`). The team never opened. What happened:

- Both templates name their session after the folder: `dev.yml` and `agentic.yml` both use `name: dev-<folder>`, `bin/devws` computes `dev-${project_root:t}`, and `start::session_name` gives the task's `workspace = "dev-Roboto"`.
- `dev-Roboto` was already open, so `tmuxinator start agentic` attached to it instead of creating one.
- devws then set `@devws_task main-2` on the plain workspace.

The result is a plain workspace marked as a team, with no leader and no board. A team on a folder that already has a workspace can't open, and the folder's workspace gets the team's mark: the two are mixed.

The user wants to open both, separately.

## Requirements

1. **Team name.** A team's workspace is `dev-<folder>-team`:
   - in `agentic.yml`'s `name`;
   - in `bin/devws`'s session computation (from the template: `agentic` adds `-team`);
   - in `start::session_name` for a new task's `workspace`.
   - `.` and `:` become `_` as today. Group workspaces follow from it (`dev-Roboto-team-seniors-1`), with no change there.
2. **The folder's workspace stays `dev-<folder>`.** Opening it while the team runs, or the team while it is open, gives two workspaces. Neither touches the other's panes or options.
3. **`devws open --task` never marks a workspace of another template.** If the session it would mark exists with a different `@devws_template`, it fails with a clear message and changes nothing. This is a guard against any future name clash.
4. **Existing tasks are moved when they reopen.** When `task start` reopens a task:
   - its `workspace` is rewritten to the new name, unless that workspace is alive as a team (`@devws_template agentic`). A running PortfolioBook team keeps its session and is moved the next time it opens.
   - A restore of a saved team (`template = agentic` rows) already defers to devAgentics, so nothing changes there.
5. **The Roboto mix is cleaned up.** Reopening the `main-2` team:
   - moves it to `dev-Roboto-team`;
   - removes the stray `@devws_task` from `dev-Roboto` when that session is not a team (its template is not `agentic`), so the sidebar lists it as a plain workspace again.

## Constraints

- Plain workspaces' names, saved state and restore don't change.
- No running session is renamed: tmux panes, the leader's pane ids and worker records stay as they are.
- The sidebar groups a team by `@devws_task` and `@devws_team_of`, not by name. Check that it shows `dev-Roboto-team` as the team, and that it strips only `dev-` in the status line.
- `workspace_actions.sh`'s rename and new-workspace name checks stay as they are.
- macOS and Linux, and no dependence on the user's own tmux config in tests.

## Files Involved

| File | Action |
| ---- | ------ |
| `config/tmuxinator/agentic.yml` | Modify: `name: dev-<folder>-team` |
| `bin/devws` | Modify: team session name from the template; refuse to mark another template's workspace |
| `agentic/src/start.rs` | Modify: `team_session_name`; move a reopened task's workspace; tests |
| `agentic/src/team.rs` | Modify: the expected session in tests |
| `agentic/src/devws.rs` | Modify: fake `open_workspace` names the team session |
| `config/tmuxinator/session_picker.sh` | Check: shows the team and the folder's workspace as two entries; test |
| `scripts/test_*.sh` (agentic and workspace suites) | Add: a team and a plain workspace on one folder coexist; the guard refuses |
| `agentic/docs/*`, `docs/LESSONS.md` | Modify: session names; a lessons row |

## Success Criteria

- [ ] With `dev-Roboto` open, `devws agentic ~/Projects/Roboto` opens `dev-Roboto-team` with the leader and the board, and `dev-Roboto` is unchanged.
- [ ] With the team open, `devws ~/Projects/Roboto` opens or switches to `dev-Roboto`, not the team.
- [ ] `devws open --task X` against an existing workspace of another template fails and changes nothing.
- [ ] A reopened `main-2` task records `workspace = "dev-Roboto-team"`, and `dev-Roboto` loses the stray task mark.
- [ ] `cargo test`, `scripts/check.sh` pass.
