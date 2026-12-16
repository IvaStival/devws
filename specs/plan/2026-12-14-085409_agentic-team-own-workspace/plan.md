# Plan: an agent team gets a workspace of its own, beside the folder's workspace

- **Date:** 14-12-2026
- **Branch:** fix/agentic-team-own-workspace
- **Status:** Executed

## Context

This plan carries out `spec.md` in this folder. A team and the folder's plain workspace share the session name `dev-<folder>`, so a team opened beside an open workspace lands in it.

The team becomes `dev-<folder>-team`. `devws open --task` refuses to mark a workspace of another template. A reopened task moves to the new name and clears the stray mark.

devAgentics finds the leader with `pane_with_role(config.workspace, "agent")`. The plain `dev-Roboto` also has an `agent` pane, so a task left pointing at it would take the plain workspace's Claude for its leader. The move in Step 3 is what prevents that.

TDD in every step.

## Step 1: The team session name (templates and `bin/devws`)

**Files:** `config/tmuxinator/agentic.yml`, `bin/devws`.

**Actions:**

- `agentic.yml`: `name: dev-<%= File.basename(...) %>-team`.
- `bin/devws` `devws-workspace`: after `session="dev-${project_root:t}"`, add `[[ "$template" == agentic ]] && session="$session-team"`, before the `.`/`:` replacement.
- **The guard,** before `tmuxinator start`, when `--task` is given:
  - when `$session` exists and its `@devws_template` differs from the template being opened (an empty value is `dev`), print `devws: <session> is already open as a <kind> workspace: it was not changed` and return 1;
  - when `$session` exists with the same template, the `@devws_task` set is unchanged, as today.
- **Removing the stray mark:** when the template is `agentic`, a plain `dev-<folder>` whose `@devws_task` is this task loses that option (`tmux set-option -u`). That workspace was marked by the old bug.

**Verification:** a `scripts/test_workspace_*.sh` test (the suite that drives `devws open`, with its own tmux socket):

- a plain `dev-x` is open, `devws open --no-attach --template agentic --task t x` gives `dev-x-team`, and `dev-x` has no `@devws_task` and its panes are unchanged;
- a session named `dev-x-team` made with no template is refused by `--template agentic --task t`, and nothing changes;
- a plain `dev-x` marked `@devws_task t` loses the mark when the team `t` opens.

## Step 2: `start::session_name` for a team

**Files:** `agentic/src/start.rs`, `agentic/src/devws.rs` (the fake), `agentic/src/team.rs` (test).

**Actions:**

- `team_session_name(folder)` returns `format!("{}-team", session_name(folder))`. A new task's `workspace` uses it.
- `session_name` stays for anything that names the folder's plain workspace. If nothing else uses it, fold it into `team_session_name` (no dead code).
- The fake `open_workspace` returns `dev-<folder>-team`.
- `team.rs`'s test expecting `dev-<folder>` expects `-team`.

**Verification:** update the existing `session_name` tests (`dev-app-feat-x-team`, `dev-my_app-team`). A new task records `workspace = "dev-<folder>-team"`.

## Step 3: A reopened task moves to the team name

**Files:** `agentic/src/devws.rs`, `agentic/src/start.rs`.

**Actions:**

- Add a `Devws` trait method, `session_template(&self, session) -> Result<Option<String>>`:
  - real implementation: `tmux show-option -qv -t =<session>: @devws_template`, giving None when the session is missing and `Some("")` for a plain one;
  - the fake records templates set by its tests.
- In `start_task_with_workflow`, when the task exists and `config.workspace != team_session_name(folder)`:
  - when `session_template(old) == Some("agentic")`, the team is alive in its old session: keep it, and log "moves to <new> when it is next opened";
  - otherwise, rewrite `config.workspace` to the new name (`task.update_config` or its equivalent) and log `Start`: "the team's workspace is now <new>".
- The removal of the stray `@devws_task` is done by `bin/devws` in Step 1, so Rust does not touch tmux options.

**Verification:**

- An old task with `workspace = dev-app` and a fake plain `dev-app` is moved to `dev-app-team`.
- An old task whose `dev-app` is alive with template `agentic` keeps `dev-app`.
- A new task is unchanged.

## Step 4: Sidebar, save and restore

**Files:** `config/tmuxinator/session_picker.sh`, `save_state.sh` and `restore_state.sh` (check only, unless a test fails).

**Actions:**

- Check that the picker groups by `@devws_task` and `@devws_team_of`, not by name. A test shows `dev-x` (plain) and `dev-x-team` (task t) as two entries: the folder workspace among the workspaces, the team under its task.
- Check that `save_state.sh` writes `template = agentic` for `dev-x-team`, and that `restore_state.sh` skips it and restores `dev-x`. Add a test that saves both and restores only `dev-x`.

**Verification:** both tests pass in their suites.

## Step 5: Docs and lessons

**Files:**

- `agentic/docs` (wherever a team's workspace is named `dev-<folder>`: grep `dev-<`);
- `docs/` workspace docs;
- `docs/LESSONS.md`: a row on two templates sharing one session name. tmuxinator attaches to an existing session silently, so the team never opened and the plain workspace took the task's mark.

**Verification:** `grep -rn "dev-<folder>\|dev-<repo>" docs agentic/docs` matches only what's still true.

## Final Verification

1. `cd agentic && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test`.
2. `scripts/check.sh` reports "All checks passed.".
3. **Live, after install (only when the user asks):**
   - with `dev-Roboto` open, `devws agentic ~/Projects/Roboto` opens `dev-Roboto-team` with the leader and the board;
   - `dev-Roboto` keeps its panes and loses the `main-2` mark;
   - the task records `workspace = "dev-Roboto-team"`.
4. Spec and plan set to Executed, with the commits listed.

## Execution notes

- **Step 4:** no change was needed. The sidebar groups by `@devws_task`, `@devws_team_of` and `@devws_template`, and nothing in the picker, `team_groups.sh` or the state scripts matches on session names. The existing tests already cover it:
  - `test_the_sidebar_groups_a_tasks_workspaces` (plain workspaces and teams in separate sections);
  - `test_an_agent_team_is_saved_but_left_to_devagentics` (a team saved with its template, only the plain workspace restored).
- **Commits:** 558f7f9 (the fix, tests and docs).
