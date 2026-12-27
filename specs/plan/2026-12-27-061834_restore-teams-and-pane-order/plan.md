# Plan: Restore team workspaces after a restart, and put panes back in their saved places

- **Date:** 27-12-2026
- **Branch:** fix/restore-teams-and-pane-order
- **Status:** Executed (steps 1-7; step 8, the real restart check, waits for the merge and install)
- **Commits:** `8197c37`

## Context

Implements `spec.md` in this folder. The restore (`restore_state.sh`, called
by `bin/devws` at lines 303 and 395) skips team rows (line 137), and the next
save drops them. Extra panes are split beside the terminal, so the pane order
differs from the saved one, and `select-layout` (line 240) hands each cell to
the wrong pane. Tests live in `scripts/test_workspace_state.sh`, with fake
tmux and tmuxinator. The current team test,
`test_an_agent_team_is_saved_but_left_to_devagentics`, holds the old
behavior and gets rewritten.

## Step 1 — Branch from an up-to-date main

**Actions:**
- `git fetch`, then create `fix/restore-teams-and-pane-order` from
  `origin/main`, which is 7 commits ahead of the local `main`. Leave
  `fix/token-cache-incremental` and the user's uncommitted files alone:
  stash them only if the switch needs it, and say so.
- Run `scripts/test_workspace_state.sh` on the new base: it must pass before
  anything changes (a red baseline is fixed first).

**Verification:**
- The suite passes on the base.

## Step 2 — Failing tests for team restore

**Files:**
- `scripts/test_workspace_state.sh`

**Actions:**
- Add a fake `devagentics` (`task list`, `task resume`, logging its calls),
  a fake `devws agentic` (or `agentic.sh`) that records it ran detached (no
  `TMUX`, no tty), and a fake `docker` (`info` up or down, by a variable).
  Add a fake `open` for macOS's `open -a Docker`.
- Tests:
  - `test_restore_brings_a_team_back`: a saved team row whose task is listed
    → the workspace opens detached, with no switch-client or attach,
    followed by `task resume <task>`.
  - `test_restore_leaves_the_floor_to_devagentics`: a `… · Floor` row is not
    opened.
  - `test_a_team_waiting_for_docker_survives_saves`: Docker stays down → the
    restore says the team waits; a following save still writes its rows;
    then with Docker up, a restore brings it back and the row is live.
  - `test_restore_starts_docker_desktop_on_macos`: Docker down at first →
    `open -a Docker` runs once, and the team comes back once `docker info`
    answers (with a short timeout variable for the test).
  - `test_a_closed_or_ended_team_is_forgotten`: `--closing` on the team, or
    its task missing from `task list`, or cancelled → the row is dropped.
- Rewrite `test_an_agent_team_is_saved_but_left_to_devagentics` to the new
  behavior.

**Verification:**
- The new tests fail for the reason expected, and the others pass.

## Step 3 — Failing tests for pane order

**Files:**
- `scripts/test_workspace_state.sh`

**Actions:**
- `test_restore_puts_panes_at_their_saved_indexes`: saved P rows 1 picker,
  2 editor, 3 extra-agent, 4 terminal, 5 agent. Assert that the fake tmux log
  shows the panes ordered (`swap-pane` or equivalent) so that each role sits
  at its saved index before `select-layout`, and that `select-layout` comes
  after the ordering.
- `test_restore_marks_the_terminal`: the restored terminal pane gets
  `@devws_role terminal`.

**Verification:**
- Both fail on the current code.

## Step 4 — Restore teams

**Files:**
- `config/tmuxinator/restore_state.sh`
- `config/tmuxinator/agentic.sh` (only if it needs a `--no-attach` flag)

**Actions:**
- Replace the skip at line 137:
  - **Floor rows** (`*-floor` / editor field `agent team · Floor`) are skipped
    quietly, because devAgentics opens them.
  - **A task that is gone** (not in `devagentics task list`) or cancelled is
    skipped, and its row dropped.
  - **Docker first:** `docker info`; if it doesn't answer, on macOS run `open
    -a Docker` once per restore. Wait up to `DEVWS_RESTORE_DOCKER_WAIT`
    seconds (default 120) on both systems.
  - **Open the workspace detached:** run `agentic.sh` on the root with
    `TMUX` unset and stdin from `/dev/null` (it then prints the session
    name), or add a `--no-attach` flag if that proves cleaner.
  - **Resume:** `devagentics task resume <task>`.
- A team that fails goes into `~/.devws-state/teams-waiting.tsv` (its W and
  P rows, plus why). A restore retries it, and removes it once it is back.
  Print "devws restore: <session> waits: <why>; run devws restore again" for
  each.

**Verification:**
- The Step 2 tests pass.

## Step 5 — Save keeps waiting teams

**Files:**
- `config/tmuxinator/save_state.sh`

**Actions:**
- After the live sessions, append the rows from `teams-waiting.tsv` whose
  session is not open, not `--closing`, and whose task still exists.
- `--closing <session>` also removes that session from `teams-waiting.tsv`.

**Verification:**
- The waiting, closing and ended-task tests pass, and a save stays
  idempotent (`test_save_is_idempotent`).

## Step 6 — Panes at their saved indexes

**Files:**
- `config/tmuxinator/restore_state.sh`

**Actions:**
- Keep each P row's saved index and role (`pending_extras` and the template
  roles).
- After the extras are added and the database pane is reopened, and before
  `select-layout`: for each saved index in order, find the live pane with
  that role (extras matched in saved order) and `swap-pane -d` it into that
  index. Only when the pane count matches, as today.
- Set `@devws_role terminal` on the terminal pane.

**Verification:**
- The Step 3 tests pass, and the existing layout tests still pass
  (`test_restore_replays_workspaces`, `test_new_panels_are_saved_and_restored`,
  `test_restore_does_not_open_a_second_editor`).

## Step 7 — Docs, lessons, full check

**Files:**
- `docs/guide/agentic.md` ("After a restart"), `docs/guide/workspaces.md`
- `docs/LESSONS.md`

**Actions:**
- Docs: teams come back by themselves after a restart, Docker Desktop is
  started if needed, and a waiting team comes back with `devws restore`.
- The **lessons** skill: one row for "a save that writes only what is open
  forgets what the restore skipped", and one for "a layout string is applied
  by pane order".
- `scripts/check.sh`, then `./install.sh </dev/null`.

**Verification:**
- `scripts/check.sh` passes.

## Step 8 — Real check

**Actions:**
- Reopen the user's team workspaces (feat-merge-gpxs, feat-phone-app, main,
  and others they name) so they are saved again. Have the user rearrange
  Games once.
- Run `devws restore` after closing the tmux server (or wait for the user's
  next restart), and confirm that every team and the Games layout come back.
  Ask before closing the tmux server: it stops every workspace.

**Verification:**
- `sessions.tsv` keeps the team rows across a save after the restore.
- The Games panes are where they were.

## Final Verification

1. `scripts/test_workspace_state.sh` passes, with the new regression tests.
2. `scripts/check.sh` passes.
3. After a restart, the team workspaces and the Games layout come back.
4. The commit is made with the **commit** skill.
