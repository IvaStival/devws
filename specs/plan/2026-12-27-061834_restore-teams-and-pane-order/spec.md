# Spec: Restore team workspaces after a restart, and put panes back in their saved places

- **Date:** 27-12-2026
- **Branch:** fix/restore-teams-and-pane-order (from an up-to-date `origin/main`)
- **Status:** Executed

## Context

Two failures after the Mac restarted on 27-12-2026 at 06:12.

### 1. Team workspaces are lost after the first save

`save_state.sh` rewrites `~/.devws-state/sessions.tsv` from the workspaces
open at that moment. `restore_state.sh` skips every team workspace
(`template = agentic`): it prints "an agent team (task …); devagentics brings
it back", and nothing does. The first save after the restore, at 06:13, then
dropped every team row.

On 24-12, the restore skipped 4 team workspaces, which had to be brought
back by hand: `devws agentic <worktree>`, run detached, then `devagentics
task resume <task>`. On 27-12, all of them were gone from the saved list.
The documented way, "After a restart" in `docs/guide/agentic.md` (`task
resume` alone), fails: it needs the team's workspace to be open already
("can't find window"), and Docker running ("the Docker daemon … is not
running").

### 2. Panes come back in the wrong places

`restore_state.sh` builds a workspace from the template (picker, editor,
agent, terminal) and then splits every extra pane beside the terminal. Only
then does it run `tmux select-layout <saved layout>`. A layout string gives
its cells to the panes in pane order. The restore's pane order isn't the
saved one: a saved `extra-agent` at index 3 and the main `agent` at index 5
come back in other indexes. Each pane therefore lands in another pane's
cell, the sizes are right but the panes are swapped. `dev-Games`, with
picker, editor, extra agent, terminal and agent, came back out of order.

The save that followed the restore recorded the swapped order, so the
original Games layout is lost. The user has to arrange it once more after
the fix.

## Requirements

1. **Teams are restored.** For each saved team workspace whose task still
   exists and is not cancelled or archived, the restore opens its workspace
   as `devws agentic <root>` does, detached (no switch-client or attach),
   then runs `devagentics task resume <task>`. The floor workspaces
   (`… · Floor`, `*-team-floor`) are not opened by the restore: devAgentics
   opens them when their agents start.
2. **Docker first.** When a team needs Docker and it doesn't answer, macOS
   starts Docker Desktop (`open -a Docker`) and waits for it, with a bounded
   timeout. On Linux, the restore waits for the user's rootless daemon
   without starting anything.
3. **Nothing is lost when a team can't come back.** A team row the restore
   could not bring back (Docker down, an error) stays saved: later saves keep
   it until a restore brings it back, or until the user closes the team or
   its task ends. `devws restore` tries again, and the restore says which
   teams are still waiting and why.
4. **Closing a team still forgets it.** Closing a team workspace on purpose
   (`--closing`), or cancelling or archiving its task, removes its row, as
   closing a workspace does today.
5. **Panes go back to their saved places.** Before applying the saved
   layout, the restore orders the panes so that each one sits at the index
   its role was saved at (picker, editor, agent, terminal, extras in saved
   order). `select-layout` then gives each pane its own cell.
6. **The terminal keeps its role.** A restored terminal pane is marked
   `@devws_role terminal` again, so the next save records it as `terminal`,
   not `extra`.
7. **The guide is right.** The "After a restart" section of
   `docs/guide/agentic.md` says teams come back by themselves, and how to
   bring back one that's still waiting.

## Constraints

- No GNU-only flags, and the same behavior on macOS and Linux.
- Tests use the existing tmux and devagentics fakes in
  `scripts/test_workspace_state.sh`, never the user's tmux, Docker or teams.
- Don't change the state file's existing W/P fields. A new field goes at the
  end, as `task` and `template` did, so older files still read.
- A restore never restarts a busy agent and never kills a pane it didn't
  make. It keeps the restore lock while it runs, so its own hooks don't
  save half-built workspaces.

## Files Involved

| File | Action |
| ---- | ------ |
| `config/tmuxinator/restore_state.sh` | Modify: restore teams (open the workspace detached, then `task resume`), start or wait for Docker, order the panes before `select-layout`, mark the terminal |
| `config/tmuxinator/save_state.sh` | Modify: keep a team row that is waiting to be restored; drop it on `--closing` or when its task is cancelled or archived |
| `config/tmuxinator/agentic.sh` | Read; maybe Modify, if opening a workspace detached needs a flag instead of `env -u TMUX` |
| `scripts/test_workspace_state.sh` | Modify: regression tests for both failures |
| `docs/guide/agentic.md`, `docs/guide/workspaces.md` | Modify: what a restart brings back |
| `docs/LESSONS.md` | Modify: a row per fix |

## Success Criteria

- [ ] Test: a saved team row is opened detached and resumed by the restore;
      a floor row is not opened.
- [ ] Test: with Docker down, the team row survives the next save and the
      restore names it as waiting; a later restore brings it back.
- [ ] Test: closing a team, or cancelling its task, drops its row.
- [ ] Test: a workspace saved as picker, editor, extra-agent, terminal and
      agent at 1 to 5 is restored with each role at its saved index before
      `select-layout`, and the terminal is marked `terminal`.
- [ ] Real check: after a real restart, every team workspace and the Games
      layout come back as they were.
- [ ] `scripts/check.sh` passes.
