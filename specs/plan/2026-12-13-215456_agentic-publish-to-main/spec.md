# Spec: devAgentics pushes and opens the pull request to main as work lands

- **Date:** 13-12-2026
- **Branch:** feat/agentic-publish-to-main
- **Status:** Executed

## Context

Today the only way out of a task is `open_prs`, and only at the very end:

- it refuses until every step is accepted (and, in a reviewed task, every milestone is validated);
- it opens a draft with `--fill` against whatever base `gh` picks;
- it is `external`, so every call waits for a one-time approval in Needs you.

The user wants the work on main's pull request as it lands. Two triggers:

- **The user asks:** the leader pushes and opens (or updates) the pull request whenever the user tells it to.
- **A slice is finished:** when the user says Yes to a slice, the branch is pushed and the pull request opened or updated.

User decisions (13-12-2026):

1. **On Yes, devAgentics publishes by itself.** The Yes click is the approval: there is no prompt and no leader call. The leader is told the link and passes it on.
2. **When asked, no click.** A per-task setting, `publish`, is on by default for new tasks. While it is on, the leader's publish call needs no approval. Off brings back today's one-time approval.
3. **Partial work is pushed.** The task branch holds only accepted merges, and it is pushed as it is. The pull request body lists each slice's state. A later No pushes its revert commits.
4. **Draft until the end.** The pull request is a draft while work remains. It is marked ready for review when every slice has a Yes, or, in a task without slices, when every step is accepted and every milestone validated (today's `open_prs` conditions).

## Requirements

1. **Publish.** `prs::publish` (the reworked `open_prs`), for each repo of the task:
   - refuses when a repo's task worktree has uncommitted changes, when the runner is unverified, or when there are no accepted merges yet ("nothing to publish");
   - pushes the task branch (`git push -u origin <branch>`);
   - opens a **draft** pull request against the remote's default branch (`gh repo view --json defaultBranchRef`, normally main) the first time, and keeps the existing one after that;
   - rewrites a devAgentics-owned **status section** in the body each time, between markers, leaving the rest of the body as it is:
     - with slices: one line per slice and its state (Yes, Change, waiting for your check, in progress, not started, reverted);
     - without slices: the accepted and open steps;
   - keeps today's cross-repo links and the Not verified and Approvals carried over sections, each added once;
   - marks the pull request **ready for review** (`gh pr ready`) once it is complete (decision 4); it never turns a ready one back into a draft;
   - logs `Pr` with each url and returns `(repo, url, draft|ready)`.
2. **The leader's call.** The tool `open_prs` stays (same name, so old prompts and docs still work):
   - its effect is `external` only when the task's `publish` setting is off;
   - with it on, the call runs at once;
   - it no longer requires every step accepted.
3. **On Yes, automatically.** `slices::verdict` with Yes, when `publish` is on, starts the publish in the background (`background::start`, key `publish`), so the board and page never wait on the network:
   - the outcome goes to the leader's inbox, with a sentence to pass on: "Slice M03 is on the pull request: <url> (draft)";
   - on failure (no `gh` login, no network, a rejected push), the reason goes to the leader's inbox and the log; the verdict itself stands;
   - a publish already running is not doubled: the later one is queued once, so the final push includes every Yes.
   - Change and No do not publish. A No's revert reaches the pull request on the next publish.
4. **The setting.**
   - `State.publish: bool`, on for new tasks and off for existing ones (serde default false), so old tasks keep asking.
   - `devagentics task publish <task> on|off`, as `task slices`.
   - `task_status` and `application_workflow status` show it.
   - The leader is told when it changes.
5. **Leader text.** `roles/leader.md`:
   - when the user asks to push or open the pull request, call `open_prs`;
   - after a slice's Yes, devAgentics publishes, so do not call it again;
   - at the end, `open_prs` marks it ready.
   - The permission paragraph names `open_prs` as external only while `publish` is off.

## Constraints

- No force-push, ever. A rejected push (the remote moved) is reported, not overridden.
- Only the task branch is pushed: never a lane or worker branch, and never main.
- No auto-merge.
- `add_repo` stays external.
- Nothing pushes while the setting is off unless the user approves the call as today.
- The pull request body never carries costs, token counts, account names or home paths.
- Tests use a fake `gh` (`DEVAGENTICS_GH`) and a local bare remote. No network.

## Files Involved

| File | Action |
| ---- | ------ |
| `agentic/src/prs.rs` | Modify: `publish`, partial, draft-then-ready, base, status section; tests |
| `agentic/src/mcp.rs` | Modify: `open_prs` effect depends on `publish`; description; tests |
| `agentic/src/slices.rs` | Modify: Yes starts the background publish; tests |
| `agentic/src/workflow.rs` / `background.rs` | Modify: a `publish` background action and its outcome to the inbox; the queued follow-up |
| `agentic/src/state.rs`, `start.rs` | Modify: `publish` field, on for new tasks |
| `agentic/src/main.rs` | Modify: `task publish on|off` |
| `agentic/roles/leader.md` | Modify: when to call it, Yes publishes by itself |
| `agentic/docs/usage.md`, `LEADER.md`, `TASK_FLOW.md`, `VALIDATION.md`, `STATE.md` | Modify |
| `docs/LESSONS.md` | Add a row |

## Success Criteria

- [ ] With `publish` on, `open_prs` with one accepted step pushes and opens a draft against the default branch, with no permission request.
- [ ] With it off, the same call returns a permission request, as today.
- [ ] A slice's Yes starts the background publish. The leader's inbox gets the url, or the failure reason, and the verdict stands either way.
- [ ] A second publish updates the same pull request: one pull request per repo, with the status section rewritten and not duplicated.
- [ ] The pull request is marked ready only when every slice has a Yes (or every step is accepted without slices).
- [ ] A rejected push is reported and never forced.
- [ ] `cargo fmt --check`, `clippy -D warnings`, `cargo test` and `scripts/check.sh` pass.
