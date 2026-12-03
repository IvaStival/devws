# Spec: The image isolation preflight explains itself

- **Date:** 03-12-2026
- **Branch:** feat/explained-image-preflight
- **Status:** Executed

## Context

`runner::configure` runs an isolation preflight in a real container of every
runner image before enabling it: one `&&` chain of five `test` commands
(no Docker socket, no `/host`, no `/root/.ssh`, `/etc` not writable,
`/proc/net/route` readable). A failing `test` prints nothing, so a refused
image reports `container isolation preflight failed: ` with an empty reason.

On PortfolioBook this blocked the team for hours: three WebKit images were
refused because the build left an empty `/root/.ssh`. The leader and the infra
agent could not see which rule failed, the rules are written nowhere they can
read, and the only way to test an image against them was `runner_configure`
itself. The infra agent had `image_try` and could have checked each rule in one
step had it known them.

The fix is insight, not power: the team keeps no way to skip or loosen a check.

## Requirements

1. **Named failures.** The preflight runs every check (not stopping at the
   first) and a refusal lists each failed check with what it guards and how to
   fix it, e.g. `/root/.ssh exists: an image must not carry SSH keys or their
   folder; remove it in the Dockerfile (rm -rf /root/.ssh)`.
2. **Unexplained failures stay visible.** When the container itself fails
   (cannot start, times out, killed), the error says so and includes the exit
   code and output instead of an empty string.
3. **`image_check` dry run.** A new action runs the same preflight on a given
   image (and its `image_mounts`) without changing the runner, and returns
   `passed` and one entry per check (`check`, `passed`, `reason` when failed).
   - Leader: `application_workflow` action `image_check`.
   - Infra agent: worker action `image_check`, like `image_build`/`image_try`.
   - It uses the task's runner limits when a runner is configured, and
     devAgentics' defaults otherwise, so it works before the first
     `runner_configure`.
4. **The rules are written where agents read them.** The leader's
   `runner_configure` / `image_check` tool text and the infra agent's tool
   text list the image rules and point to `image_check`; the infra role sample
   tells it to run `image_check` before reporting an image.
5. **Docs.** `agentic/docs/how-it-works.md` lists the image rules and
   `image_check`.

## Constraints

- The checks themselves do not change: same five rules, same container flags.
- No action can bypass the preflight or enable an image that fails it.
- Role files already installed in `~/.devagentics/roles/` are never
  overwritten by devAgentics (`create_new`); so the rules must also live in
  the compiled tool text, which every agent gets.
- One source of truth for the checks: configure and `image_check` share it.

## Files Involved

| File | Action |
| ---- | ------ |
| `agentic/src/runner.rs` | Modify — checks as data, preflight script reporting each failure, parsed results, `image_check` |
| `agentic/src/workflow.rs` | Modify — leader action `image_check` |
| `agentic/src/worker_tools.rs` | Modify — infra worker action `image_check`, tool text |
| `agentic/src/mcp.rs` | Modify — leader tool text: rules and `image_check` |
| `agentic/roles/samples/infra.md` | Modify — run `image_check` before reporting |
| `agentic/docs/how-it-works.md` | Modify — image rules and `image_check` |

## Success Criteria

- [ ] Unit tests: the preflight script reports every failed check by name; parsing turns its output into per-check results; an output with no check lines yields an error with exit code and output.
- [ ] Tests: `image_check` is allowed for the leader and an infra agent, refused for other workers.
- [ ] Docker-backed check on this Mac: the WebKit image with `/root/.ssh` fails `image_check` naming that rule; `runner-nginx-nonroot` passes all five.
- [ ] `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` (apart from the existing `idle.rs` lint) and `cargo test` pass.
