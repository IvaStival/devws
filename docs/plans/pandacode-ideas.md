# Bring PandaCode's best ideas into devws

## Context
We compared devws with PandaCode (github.com/aicodeking/pandacode, a Tauri desktop app that drives coding CLIs). It does several things devws lacks, and some of them hit you this week:
- GlofiEcomm (.NET) can't run per branch without Rider.
- Branches pile up after closing workspaces.
- Deleted worktree folders silently drop out of restore.
- There's no way to see what one agent turn changed.

You chose every idea. They ship as **five independent PRs**, in the order below. Each follows TDD (scripts/test_*.sh) and updates docs/guide.

**Already in devws, so left out:**
- Desktop alerts (`agent_status.sh` + `alert.sh`, `DEVWS_NOTIFY`). Note: `terminal-notifier` is in the Brewfile but **not installed** on this Mac, so alerts aren't clickable; `brew bundle` fixes it.
- Account failover for agent teams (devAgentics leader moves, worker alternatives).
- Checks after agent work (check profiles, merge gates).

**Before starting:** commit the pending base-branch picker, the existing-name refusal and the snacks layout to PR #45. They are uncommitted on `feat/row-menu-run-config`.

---

## PR 1 — Quick wins: run script, merged-branch cleanup, recreate worktree

### 1a. Run script for apps without Docker (PandaCode: `pandacode-run.sh`)
- **Convention:** an executable `.devws-run.sh` in the checkout. It can be tracked in git, or kept in `.shared/` so `shared_files.sh link` puts it in every branch. An optional comment `# preview: http://localhost:5004` names the URL to open.
- **New** `config/tmuxinator/run_script.sh`:
  - `has <folder>` succeeds when the script exists and is executable.
  - `start <session>` opens (or reuses) a panel with `@devws_role run` through `new_panel.sh … terminal --label Run`, and starts the script in it. If a run panel is already alive it sends C-c and runs the script again.
  - `stop <session>` sends C-c.
  - `preview <folder>` polls the URL with `curl -sf` for up to 60 s, then runs `open`, as a background job.
  - `create <folder>` writes `.shared/.devws-run.sh` from a commented template (for a non-managed repo, into the checkout), chmods it, and opens it in the editor (`editor_open.sh`).
- **`devws_menu.sh`:** `row_app_state` gets two new states, `script` and `script-running` (a pane with role `run` running). They apply only when JungleForge isn't configured for the repo, so JungleForge stays first for Docker apps.
- **New `row_actions` rows:** `run-script|▶ Run|run_project_script|script`, `stop-script|■ Stop run|stop_project_script|script-running`, and `create-run|＋ Create run script|create_run_script|unconfigured`. The last one sits beside "Configure to run" (JungleForge).
- **`workspace_actions.sh`:** add thin functions `run_project_script`, `stop_project_script` and `create_run_script` that call run_script.sh with `current_workspace`.
- **GlofiEcomm example** in docs/guide/app.md: `dotnet run --project Glofi.API` (and Admin with `&` + `wait`).

### 1b. Delete merged branches on close (PandaCode: settle cleanup)
- **`worktree.sh`:**
  - **New** `merged <dir>`: true when the branch's PR state is `merged` (`github_repo.sh pr`, which covers squash merges), or when the branch is an ancestor of `origin/<default>` or of `origin/<devws.baseBranch>`.
  - Update the header's "Nothing here deletes a branch" rule.
  - **New** `delete-branch <dir> <branch>`: runs `git branch -D` from the common dir, only when `merged` held at ask time.
- **`workspace_actions.sh ask_to_remove_worktree`:** when the folder is going and the branch is merged, ask `Delete the branch X too? Its PR is merged. [Y/n]`. If it isn't merged, the message says "kept: not merged". The deletion is appended to the existing `remove_worktree` command string in `close_workspace_named` and runs after the folder removal succeeds. The remote branch is never touched.

### 1c. Recreate a missing worktree (PandaCode: "Worktree missing")
- Git keeps a deleted worktree's entry (path + branch, marked `prunable`) until `git worktree prune`, and nothing in devws prunes. So the branch can be recovered with no new state.
- **`worktree.sh`:**
  - **New** `missing <bare>` prints `<branch>\t<folder>` for prunable entries.
  - **New** `recreate <bare> <folder>` runs `git worktree prune`, then `ensure` on the stored branch at the same path, then `shared_files.sh link`.
- **`recent.sh rows`:** after the managed worktrees, list the missing ones of each managed repo as `✗ <repo> ⎇ <branch> · folder missing`.
- **`github_workspace.sh start_screen`:** a missing row offers **Recreate** / **Forget** (Forget = `git worktree prune` for that entry only, via `git worktree remove --force` on the stale entry).
- **`restore_state.sh`:** the "folder is gone" skip message adds "— recreate it from the devws start screen". Restore never recreates on its own, because the folder may have been deleted on purpose.

**Tests:**
- scripts/test_worktree.sh: missing + recreate; merged by ancestor and by PR state; delete-branch refuses an unmerged branch.
- scripts/test_devws_menu.sh: row items for script / script-running; close deletes a merged branch, keeps an unmerged one.
- scripts/test_github_repo.sh: a missing row is recreated.
- New scripts/test_run_script.sh: start reuses its panel; preview opens the URL once it answers (stub `curl` and `open`); create writes an executable script.

---

## PR 2 — Review what each agent turn changed (PandaCode: turn changes)
- **Snapshots without touching the work:** on `UserPromptSubmit` and `Stop`, `agent_state.sh` calls a **new** `turn_snapshot.sh <pane> start|end` in the background, so the hook stays instant. Claude and Codex send the same events.
  - It builds a tree of the whole worktree, untracked files included (gitignored ones left out), using a temporary index: `GIT_INDEX_FILE=$tmp git add -A && git write-tree`, then `git commit-tree`.
  - It stores the result as `refs/devws/turns/<branch-slug>/<n>-start|end`. The prompt's first line comes from the hook payload's `.prompt`.
  - The newest 30 turns per branch are kept, and `worktree.sh remove` deletes that branch's refs.
- **New** `turn_snapshot.sh list <folder>` prints `n · when · prompt · files changed`, and `show <folder> <n>` prints `git diff --stat` and then the diff from start to end.
- **Menu:**
  - Agent tab and Space menu: **≡ Last turn's changes** opens a popup with `show` piped to `less -R`.
  - **≡ Turn history…** picks a turn first.
- **Tests:** new scripts/test_turn_snapshot.sh.
  - Snapshots include untracked files and leave the index and working tree unchanged.
  - The diff covers only the turn's edits.
  - Old turns are pruned.
  - Hook timing stays under 50 ms (the background job).

## PR 3 — Agent conversations: switch account and keep the chat, `/btw`
- **⇄ Switch agent, keeping the conversation** (same kind only, e.g. claude → claude_work).
  - **New** optional module hook `<kind>_carry_session <from-home> <to-home> <transcript>`, documented in docs/architecture/agent-modules.md.
  - For claude, it copies the `projects/<slug>/<id>.jsonl` transcript (path from the pane's `@devws_transcript`) into the other `CLAUDE_CONFIG_DIR`.
  - Then `start_workspace_agent … --resume`: claude's `--continue` picks the newest conversation in the folder, which is the copied one.
  - `switch_agent` asks "Keep the conversation? [Y/n]" when the kinds match and the hook exists. Other kinds start fresh, as today.
- **/btw side question:** a new Agent-tab action **? Ask on the side** opens `new_panel.sh <session> right agent <same agent> --label "By the way" --args-file` with `--resume <session-id> --fork-session`. The id is the transcript's basename. The main agent keeps working, and closing the panel discards the fork.
- **Tests:** scripts/test_devws_menu.sh (a stub claude records its arguments and the copied transcript); scripts/test_agent_cli.sh where hooks are listed.

## PR 4 — Tools tab: agent CLI updates and skills overview
- **New** optional module hooks `<kind>_version` and `<kind>_update_command`:
  - claude: `claude --version` / `claude update`
  - codex: `codex --version` / `npm i -g @openai/codex` (or brew when installed by brew)
  - opencode: `opencode upgrade`
- **⇡ Agent updates** (Tools tab) lists each installed program with its version. The latest version is checked through `npm view <pkg> version`, `brew info --json` for casks, and GitHub releases. Enter runs that program's update as a job (the header shows it).
- **☰ Skills** (Tools tab) is read-only. It lists every skill per account and program: `~/.claude*/skills`, plugin skills, the project's `.claude/skills` and `.agents/skills`, and codex/opencode folders. Each row shows name, location and description (SKILL.md frontmatter). Enter opens the SKILL.md in the editor. No switches, because the CLIs have no reliable per-project off switch.
- **Tests:** stub programs for version/update; skills listed from fixture folders.

## PR 5 — Schedules (PandaCode: schedules)
- **New** `config/tmuxinator/schedule.sh`, stored in `~/.devws-state/schedules.tsv` as `id\tworkspace\twhen\tprompt\tlast-run`.
  - `when` is one of `at HH:MM`, `daily HH:MM`, `weekdays HH:MM`, `every Nm`, or `after <workspace>` (that workspace's agent becomes `done`).
  - Commands: `add`, `list`, `remove`, `tick`.
- **Clock:** `header_ticker.sh` calls `schedule.sh tick` once a minute; it's the existing single background loop, so no launchd.
  - `tick` sends the prompt to the workspace's agent pane with `tmux send-keys` (literal, then Enter), only when that agent is idle or done. Otherwise it waits for the next minute.
  - A missing workspace is skipped, with a job-log line.
- **"after" trigger:** `agent_status.sh` calls `schedule.sh after <session>` on `done`.
- **Menu:** Agent tab → **◷ Schedules…** lists, adds (workspace, when, prompt) and removes.
- **Tests:** new scripts/test_schedule.sh, using a fake clock (`DEVWS_NOW`) and a stub tmux recording send-keys.
  - daily runs once per day.
  - It waits while the agent is working.
  - `after` fires on done.

---

## Verification
- **Each PR:** run the touched suites with `</dev/null`, then all `scripts/test_*.sh`.
  - Expect the 4 suites that already fail on main to keep failing the same way: test_agent_cli, test_system_workspace, test_workspace_template, and the templates test in test_devws_menu.
  - No new failures.
  - shellcheck when installed.
- **Manual, after `devws reload`:**
  1. GlofiEcomm branch: Space › ＋ Create run script, then type `dotnet run --project Glofi.API`, then Space › ▶ Run. A Run panel starts, and the browser opens :5004 once it answers.
  2. Close a workspace whose PR is merged: it offers to delete the branch, and `git branch` no longer lists it.
  3. `rm -rf` a worktree folder: the start screen shows it missing, and Recreate brings it back on its branch with `.env` linked.
  4. Ask an agent for an edit, then Space › ≡ Last turn's changes shows only that edit.
  5. Switch claude → claude_work keeping the conversation: the agent remembers the chat. `? Ask on the side` answers without stopping the main agent.
  6. Tools › Agent updates shows versions; Tools › Skills lists your skills.
  7. Add `every 2m` "say hi" on a test workspace: the prompt arrives only while the agent is idle.
- **Workflow:** after approval, run the vault update (branch name) before implementing, and again after each PR.
