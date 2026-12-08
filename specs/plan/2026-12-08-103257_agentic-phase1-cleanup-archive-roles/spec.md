# Spec: devAgentics phase 1: review checkout cleanup, task archive, roles per workflow

- **Date:** 08-12-2026
- **Branch:** `feat/agentic-cleanup-archive-roles` (new, from `main`)
- **Status:** Executed

## Context

This is phase 1 of the improvement roadmap that came out of the devAgentics explainer. Three problems were confirmed on this machine:

1. **Review checkouts are never removed.**
   - `reviews::request` (`agentic/src/reviews.rs`, ~437) creates `review-candidates/review-N` with `git worktree add --detach <candidate commit>`, and nothing deletes it.
   - Task `main-2` holds 6.9 GB of them, `main` holds 1.1 GB, and the project repo has 69 stale `review-*` worktrees registered.
   - The candidate commit is dangling (made by `git commit-tree` in `integration::candidate`). Today the worktree HEAD is the only ref that keeps it from `git gc`, so it can't simply be deleted at verdict time.
2. **Finished tasks can't be put away.**
   - There is no archive or delete command.
   - Legacy tasks hold 1.8 GB of lane worktrees.
   - Three never-approved tasks (`feat-teste`, `feat-test-agentic`, `feat-logged-panel`) clutter `task list`.
3. **Worker roles name commands their workflow doesn't have.**
   - `roles/samples/executor.md` and `planner.md` tell agents to run `devagentics plan show|plan write|ask|answer|report`, which are legacy shell commands. A reviewed worker has only the `worker` tool.
   - `roles::for_workflow` (`roles.rs:37`) filters `<!-- part:… -->` sections, but only for the leader.
   - `orders::order_message` mixes both forms.
   - `roles/leader.md` still says Claude is the only verified MCP-only adapter (~255) and lists Antigravity as a possible leader (~384).
   - Installed copies in `~/.devagentics/roles/` are never refreshed, because `provision_specialists` never overwrites.

## Requirements

### Review checkouts

1. When a merge candidate is built, its commit is pinned with `refs/devagentics/candidates/<task>/<tree>` in the repo, idempotently.
2. A pin is removed once the candidate is merged into the task branch, or its step is rejected or closed, or a newer candidate replaces it for that step, and no open review or merge journal still names that tree.
3. A review's checkout worktree is removed (`git worktree remove --force` plus `git worktree prune`) when:
   - its verdict is submitted;
   - a newer review exists for the same order;
   - its reviewer is stopped.
4. `runner::prune`, used by `devagentics task prune` and at dispatcher start, removes every `review-candidates/review-N` folder whose review `rN` has ended or is unknown. Existing tasks reclaim their space this way.
5. A reviewer relaunched while its review is still pending gets its checkout re-created from the pinned ref if the folder is gone.

### Task archive

6. Add `devagentics task archive <task> [--delete-lanes] [--force]`.
7. It refuses while an agent is live or a dispatcher holds `watch.lock`, and says to run `task cancel` first.
8. It saves the history (`history::save`) when the task is reviewed and approved, removes review checkouts and runner snapshots, and moves the folder to `<home>/archive/<id>`. If that name exists, it adds a `-<n>` suffix. The task disappears from `task list`, and its id can be used again.
9. With `--delete-lanes`, it removes each lane and seat worktree only when the worktree is clean and its branch is an ancestor of the task branch. Others are listed and kept, unless `--force`. Branches are never deleted.
10. Without `--delete-lanes`, it still removes the git worktree registrations that would otherwise dangle (`git worktree prune` after the move), but it doesn't delete branches.

### Roles per workflow

11. Worker prompts, for both managed and legacy panes, pass the role text through the same workflow filter as the leader: `roles::prompt_for(text, workflow)`.
12. `executor.md` and `planner.md` keep their shell commands in a `<!-- part:legacy -->` section and describe the `worker` actions (`plan_read`, `plan_write`, `ask`, `answer`, `report`) in a `<!-- part:reviewed -->` section.
13. `orders::order_message` writes only the reviewed form for reviewed tasks and only the shell form for legacy ones.
14. `roles/leader.md` names the adapters that really lead reviewed tasks (Claude; Codex with `codex-team`; OpenCode on Linux 1.19.6) and no longer lists Antigravity as a reviewed leader.
15. Each shipped sample is installed with a `<!-- devagentics-sample: <hash> -->` stamp.
    - An installed file whose body still equals a shipped version (its stamp matches its content) is replaced by the new sample.
    - An edited file is never touched.
    - The board shows one note naming installed roles that are used in reviewed tasks and still mention legacy-only commands.

## Constraints

- Never delete a candidate commit that a pending review, a merge journal or an unaccepted step still needs.
- Never delete a branch, and never delete a lane with uncommitted or unmerged work unless `--force` is given.
- Don't overwrite a role file the user edited, including the user's custom `hammer-*` and `ui-designer`.
- Don't change review, merge or verdict semantics. Only the storage of checkouts and refs changes.
- Portable to macOS and Linux. Use git porcelain only, with no GNU-only flags.
- No new task.toml settings.
- The phases 2–5 items (usage, reviewers, dispatcher, state split, CI, sidecars) are out of scope.

## Files Involved

| File | Action |
| ---- | ------ |
| `agentic/src/integration.rs` | Modify: `pin_candidate`, `unpin_candidate`; pin where the candidate is built |
| `agentic/src/reviews.rs` | Modify: `release_checkout`; call after submit and when superseded; recreate the checkout from the ref |
| `agentic/src/orders.rs` | Modify: unpin on accept, reject and close; split `order_message` by workflow |
| `agentic/src/team.rs` | Modify: release a stopped reviewer's checkout; relaunch recreates the checkout |
| `agentic/src/runner.rs` | Modify: `prune` sweeps ended review checkouts |
| `agentic/src/archive.rs` | Create: `task archive` |
| `agentic/src/lanes.rs` | Modify: list lane and seat worktrees; remove one if clean and merged |
| `agentic/src/main.rs` | Modify: `TaskAction::Archive` |
| `agentic/src/roles.rs` | Modify: `prompt_for`, sample stamps and refresh, legacy-command note |
| `agentic/src/start.rs`, `agentic/src/worker_tools.rs` | Modify: use `prompt_for` for worker prompts |
| `agentic/src/board*.rs` | Modify: the stale-role note |
| `agentic/roles/samples/executor.md`, `planner.md` | Modify: legacy and reviewed parts |
| `agentic/roles/leader.md` | Modify: adapter and Antigravity lines |
| `agentic/tests/flow.rs` | Modify: archive tests |
| `agentic/docs/CLI.md`, `usage.md`, `STATE.md`, `REVIEW_AND_MERGE.md`, `EXTENDING.md` | Modify: document archive, refs, checkout lifecycle, role parts |
| `docs/LESSONS.md` | Modify: rows for each fix |

## Success Criteria

- [ ] `a_submitted_review_removes_its_checkout_and_keeps_the_candidate_reachable` passes, and the candidate survives `git gc --prune=now`.
- [ ] `a_superseded_review_checkout_is_pruned`, `an_accepted_step_drops_its_candidate_ref` and `prune_removes_ended_review_checkouts_left_by_older_builds` pass.
- [ ] After the build is installed, `devagentics task prune main-2` brings `review-candidates/` near 0, and `git worktree list` in the project shows no `review-*`.
- [ ] The `archive_*` flow tests pass, and `devagentics task archive feat-teste` removes it from `task list`.
- [ ] `a_reviewed_executor_prompt_names_only_the_worker_tool`, `a_legacy_executor_prompt_names_the_shell_commands`, `an_unedited_installed_sample_is_refreshed` and `an_edited_role_is_never_overwritten` pass.
- [ ] `cd agentic && cargo test`, `cargo fmt --check`, `cargo clippy -- -D warnings` and `scripts/check.sh` all pass.
- [ ] Docs and `docs/LESSONS.md` are updated in the same change.
