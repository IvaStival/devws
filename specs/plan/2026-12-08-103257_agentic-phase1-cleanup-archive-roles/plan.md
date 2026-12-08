# Plan: devAgentics phase 1: review checkout cleanup, task archive, roles per workflow

- **Date:** 08-12-2026
- **Branch:** `feat/agentic-cleanup-archive-roles`, stacked on `docs/agentic-v1` (PR #75), because the docs it updates live there
- **Status:** Executed

## Context

Implements [spec.md](spec.md), phase 1 of the devAgentics improvement roadmap.

Two changes from the spec, decided during execution:

- **The review checkout goes right away, not at verdict time.** A reviewer reads a snapshot that `runner::replace_source` copies from the checkout, so the checkout is needed only while that copy is made. That is simpler and safer than tracking when a review ends. A reviewer started again mid-review gets its checkout re-created from the pinned commit.
- **The note about roles that still name legacy commands goes in the task's log, not a board card.** It is written when a reviewed task starts, so it shows in the board's Activity view and the leader reads it. A card would have touched two large view files for a one-time note.

## Step 1: Pin candidates and make review checkouts transient

**Files:**
- `agentic/src/review_checkouts.rs` (new)
- `agentic/src/reviews.rs`
- `agentic/src/team.rs`
- `agentic/src/runner.rs`
- `agentic/src/main.rs`

**Actions:**
- `pin` writes `refs/devagentics/candidates/<task>/<tree>`.
- `with_checkout` adds the worktree, runs the copy, then removes the worktree even on error.
- `sweep` runs under the control lock:
  - pins the candidates of steps that are still open;
  - deletes every `review-candidates/*` folder;
  - runs `git worktree prune`;
  - drops refs whose trees no open step needs.
- `release_all` drops a task's refs.
- `reviews::request` pins the candidate and uses `with_checkout` around `replace_source`. `reviews::checkout` is deleted.
- `Team::launch` rebuilds a pending reviewer's source with `with_checkout`.
- `runner::prune_at_start` and `task prune` sweep.

**Verification:**
- The `review_checkouts::tests` pass:
  - a pinned candidate survives `gc --prune=now`;
  - a checkout is gone after the copy, even when the copy fails;
  - a sweep removes old folders, keeps open candidates and drops settled ones;
  - an empty sweep logs nothing.

## Step 2: `devagentics task archive`

**Files:**
- `agentic/src/archive.rs` (new)
- `agentic/src/main.rs`
- `agentic/tests/flow.rs`

**Actions:**
- Refuse while an agent is live or the dispatcher lock is held.
- Save the history if the plan is approved.
- Sweep checkouts and refs, and forget the snapshots.
- Remove a lane worktree only with `--delete-lanes`, and only if it is clean and merged (`--force` skips that check).
- Move the folder to `<home>/archive/<id>[-n]`, comparing paths by their real form (macOS `/var`).
- Run `git worktree repair` on kept lanes so they still work after the move.

**Verification:**
- The 6 `archive::tests` pass.
- The flow test `an_archived_task_leaves_the_list_and_its_branch_can_start_again` passes.

## Step 3: Roles per workflow

**Files:**
- `agentic/src/roles.rs`
- `agentic/src/orders.rs`
- `agentic/src/team.rs`
- `agentic/src/recovery.rs`
- `agentic/src/worker_tools.rs`
- `agentic/src/start.rs`
- `agentic/src/task.rs`
- `agentic/src/mcp.rs`
- `agentic/roles/samples/executor.md` and `planner.md`
- `agentic/roles/leader.md`

**Actions:**
- Worker prompts go through `roles::for_workflow`, for both managed workers and `Team::launch`.
- `order_message` takes the workflow: a reviewed order names `worker` actions, a legacy one the shell commands.
- The samples get `legacy` and `reviewed` parts.
- `leader.md` and the `switch_leader` description name the real leaders.
- Installed samples are stamped, and an unedited one is refreshed. `task::write_atomically` is now crate-visible.
- `naming_legacy_commands` is logged when a reviewed task starts.

**Verification:**
- These tests pass:
  - `a_reviewed_executor_prompt_names_only_the_worker_tool`
  - `a_legacy_executor_prompt_names_the_shell_commands`
  - `a_role_naming_legacy_commands_in_a_reviewed_task_is_found`
  - `an_unedited_installed_sample_is_refreshed`
  - `an_edited_role_is_never_overwritten`
  - `a_reviewed_order_names_only_the_worker_tool`
- The existing legacy wording tests still pass.

## Step 4: Docs

**Files:**
- `agentic/docs/CLI.md`
- `usage.md`
- `STATE.md`
- `REVIEW_AND_MERGE.md`
- `LEADER.md`
- `docs/LESSONS.md`

**Verification:**
- `scripts/test_agentic_docs.sh` passes.

## Final Verification

1. `cd agentic && cargo test`: 799 unit tests and 14 flow tests pass, 9 ignored.
2. `cargo fmt` and `cargo clippy --all-targets -- -D warnings` are clean.
3. `scripts/check.sh` passes.
4. After installing (`./install.sh`): `devagentics task prune main-2` empties `review-candidates/` and removes the project's stale `review-*` worktrees. This is to be run by the user, since it changes live task data.

## Commits

- `665dace` feat(agentic): clean up review checkouts, archive tasks, roles per workflow
- spec and plan in the commit after it
