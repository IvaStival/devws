# Plan: devAgentics pushes and opens the pull request to main as work lands

- **Date:** 14-12-2026
- **Branch:** feat/agentic-publish-to-main
- **Status:** Executed

## Context

This plan carries out `spec.md` in this folder. Today `open_prs` (`prs.rs`) works only at the end of a task, needs approval for every call, and opens a draft against whatever base `gh` picks.

After this change:

- it publishes partial, accepted work, as a draft against the remote's default branch, and marks the pull request ready at the end;
- the per-task `publish` setting takes away the approval;
- a slice's Yes publishes in the background.

Every step is TDD: write the test first, see it fail, then write the code. The tests reuse `pushable_repo` and `stub_gh` from `prs.rs`'s tests (a local bare origin and a fake `gh` through `DEVAGENTICS_GH`).

## Step 1: The `publish` setting

**Files:** `src/state.rs`, `src/start.rs`, `src/main.rs`, `src/workflow.rs` (status).

**Actions:**

- Add `#[serde(default)] pub publish: bool` to `State`. Old tasks read it as false and keep asking.
- `start.rs`: set it to true for a new task, as `validated_slices` is.
- Add `prs::set_publish(task, on)`, modelled on `slices::set_enabled`. It logs `Plan` and tells the leader:
  - on: "Publishing is on: open_prs needs no approval; a slice's Yes publishes by itself";
  - off: the opposite.
- CLI: `TaskAction::Publish { task, switch }`, giving `devagentics task publish <task> on|off`.
- `application_workflow status` and `task_status` show `"publish": state.publish`.

**Verification:** tests that a new task has `publish` on, that a state JSON without the field reads it as off, and that the CLI switch flips it and the leader hears it.

## Step 2: `prs::publish`, partial and to the default branch

**Files:** `src/prs.rs`.

**Actions:**

- Rename `open_prs` to `publish(task, gh) -> Result<Vec<Published>>`, where `Published { repo, url, ready: bool }`. The leader's tool keeps the name `open_prs`.
- **Checks kept:**
  - the unverified runner block;
  - no uncommitted changes in each task worktree.
- **New check:** "nothing to publish yet" when no step is accepted.
- **Checks removed:** "every step accepted" and the reviewed-task "every milestone ready" checks. These become the ready condition (Step 3).
- **Base:** `base(gh, worktree)` runs `gh repo view --json defaultBranchRef -q .defaultBranchRef.name`, falling back to `main` when that is empty.
- **Create:** `gh pr create --draft --base <base> --head <branch> --fill`.
- **Push:** `git push -u origin <branch>`, never `--force`. A rejected push fails with git's stderr and a hint: "the remote moved: tell the user; never force-push".
- **Kept as they are:** the existing pull request reuse, the cross-repo links (added once: skip when the body already has "Part of the task") and the Not verified and Carried over sections.

**Verification:**

- Update the existing `prs` tests to the new name.
- New tests:
  - one accepted step and one open step publish, and the fake `gh` log shows `pr create --draft --base main`;
  - a fake `gh` that answers `develop` for `defaultBranchRef` gives `--base develop`;
  - no accepted step is refused, and `gh` is never called;
  - a second publish calls no second `pr create`, and the links are not duplicated;
  - a push the bare origin rejects fails without `--force` in any call (an origin with a diverged branch).

## Step 3: The status section and ready at the end

**Files:** `src/prs.rs`.

**Actions:**

- `status_section(state) -> String`, between `<!-- devagentics:status -->` and `<!-- /devagentics:status -->`:
  - with slices (`validated_slices` and slices in the application): `- M03 Title: Yes` for each slice, using `slices::status(state, id).label()`, in the map's order;
  - without slices: `- s4: accepted` or `- s5: in progress` for each step.
- `with_status(body, section)` replaces the block between the markers, or appends it when missing. It is a pure function, tested on its own.
- `complete(task, state) -> Result<bool>`:
  - with slices: every visible (non-internal) slice's last verdict is Yes, and every internal slice is accepted;
  - otherwise: today's conditions (every step accepted and, in a reviewed task, every milestone `ready`).
- After the body edits: when complete and the pull request is still a draft (`gh pr view --json isDraft -q .isDraft` returns `true`), run `gh pr ready <url>`. A ready pull request is never set back to draft.
- The `Pr` log line notes `draft` or `ready`.

**Verification:**

- `with_status` tests: it appends the block once, replaces it on a second run, and leaves the text around it as it was.
- `status_section` tests: with slices (Yes, waiting for check, not started) and without.
- A publish with every slice Yes calls `pr ready`. One with a slice still waiting does not.
- The section never holds costs, tokens or paths: assert that its lines are only the ids, titles and labels.

## Step 4: The leader's call without approval while `publish` is on

**Files:** `src/mcp.rs`.

**Actions:**

- **Effect:** in `call`, before the general `effect(name)` check, a call to `open_prs` on a task with `publish` on goes straight to `call_inner`. `effect()` stays `External` for `open_prs`, so it is the default.
- **Description:** "Push the task branch and open or update one draft pull request per repo, against the default branch (main), with what is accepted so far; marked ready once everything is done. Call it when the user asks. A slice's Yes publishes by itself. Needs approval only while the task's publish setting is off."
- **Answer:** the `call_inner` answer lists `repo: url (draft|ready)`.

**Verification:**

- `external_calls_require_exact_one_use_authorization` keeps passing with `publish` off.
- New test: with `publish` on, `open_prs` creates no permission and publishes (fake `gh`).
- The description test is updated.

## Step 5: A slice's Yes publishes in the background

**Files:** `src/prs.rs`, `src/slices.rs`, `src/workflow.rs`, `src/state.rs`.

**Actions:**

- `prs::publish_in_background(task, command)`:
  - when `publish` is off, it does nothing;
  - when the `publish` background run is live, it sets `state.publish_again = true` (serde default) instead of starting a second one;
  - otherwise it calls `background::start(task, "publish", "pushing the branch and updating the pull request", "publish", json!({}), command, None)`.
- A `workflow` action `"publish"` (background only) runs `prs::publish`, then `prs::finish_background(task, outcome)`:
  - **Ok:** `Slice work is on the pull request: <repo: url (draft|ready)>. Tell the user in one line.`;
  - **Err:** `Publishing failed: <error>. Tell the user why; never force-push.`;
  - in both cases, it then calls `background::finish(task, "publish", message)`;
  - when `publish_again` is set, it clears it and starts again.
- `slices::verdict`: after the Yes transaction commits, call `prs::publish_in_background(task, &current_exe)`. Any error starting it only goes to the log and the leader. The verdict is already saved.
- The Yes message to the leader adds: "devAgentics is publishing it to the pull request; its link comes to your inbox: do not call open_prs for it."

**Verification:**

- A test with `publish` on: the Yes leaves a `publish` background run (as in the existing `validate_in_background` test).
- With it off: no run.
- A Yes while a run is live sets `publish_again`.
- `finish_background` with Ok and with Err puts the expected messages in the inbox and clears the run.
- A Yes that cannot start the run still records the verdict.

## Step 6: Leader text and docs

**Files:**

- `roles/leader.md`:
  - the end-of-work line (~391): "`open_prs` marks it ready";
  - the permission paragraph: `open_prs` is external only while `publish` is off;
  - the slices part, item 5: a Yes publishes by itself;
  - a line: "When the user asks to push or open the pull request, call `open_prs`".
- `docs/usage.md`, `LEADER.md` (tool table), `TASK_FLOW.md` (step 12), `VALIDATION.md`, `STATE.md` (`publish`, `publish_again`; the example stays free of ids and costs).
- `docs/LESSONS.md`: a row on publishing as work lands instead of at the end.

**Verification:** `grep -rn "every step is accepted" agentic/docs agentic/roles` finds no stale claims about `open_prs`. The leader prompt tests pass.

## Final Verification

1. `cd agentic && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test`.
2. `scripts/check.sh` reports "All checks passed.".
3. Spec and plan set to Executed, with the commit hashes listed here.
4. Only when the user asks: commit (commit skill), push, open the PR and run `./install.sh </dev/null`.
