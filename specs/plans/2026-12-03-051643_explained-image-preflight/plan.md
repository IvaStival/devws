# Plan: The image isolation preflight explains itself

- **Date:** 03-12-2026
- **Branch:** feat/explained-image-preflight
- **Status:** Executed

## Context

Implements `spec.md` in this folder: the isolation preflight names each failed
check, an `image_check` dry run for the leader and the infra agent, and the
image rules written into the tool text, the infra role and the docs.

## Step 1 — Checks as data, a reporting script and parsed results (tests first)

**Files:** `agentic/src/runner.rs`

**Actions:**
- `const ISOLATION_CHECKS: &[IsolationCheck]` with `id`, `test` (the shell
  test, unchanged from today's chain) and `reason` (what it guards, how to fix).
- `fn isolation_script() -> String`: runs every test; for a failed one prints
  `devagentics-check-failed <id>` to stderr; exits 1 when any failed.
- `pub struct CheckResult { check, passed, reason: Option<String> }` and
  `fn isolation_results(output: &Output) -> Result<Vec<CheckResult>>`: one
  result per check from the failure lines; when the container failed with no
  check line (cannot start, timed out), an error with exit code, `timed_out`
  and stdout/stderr tails.
- Tests: the script mentions every check and keeps today's tests; parsing a
  stderr naming `root_ssh` fails only that check with its reason; a failed
  output without lines → error carrying the output; success → all passed.

**Verification:** new tests fail first, then `cargo test runner::` passes.

## Step 2 — `configure` and `image_check` share the preflight

**Files:** `agentic/src/runner.rs`

**Actions:**
- `fn isolation_preflight(config, root) -> Result<Vec<CheckResult>>`:
  `mount_points` + `run_container(…, isolation_script())` + `isolation_results`.
- `configure` uses it; on any failure bails with
  `container isolation preflight failed: <check>: <reason>; …`.
- `pub fn image_check(task, image, image_mounts) -> Result<Value>`: validates
  image and mounts, takes the runner's main config (or a default
  `Configuration` with that image when none), runs the preflight in
  `runner-probe/check`, returns `{"passed", "checks": [...]}`. Never writes
  runner state.

**Verification:** `cargo test`; Docker-backed manual check in Final Verification.

## Step 3 — Expose `image_check` and write the rules into tool text

**Files:** `agentic/src/workflow.rs`, `agentic/src/worker_tools.rs`, `agentic/src/mcp.rs`

**Actions:**
- Leader action `image_check` in `workflow.rs` next to `image_build`.
- Worker action `image_check` in the catalog match and the infra-only branch
  next to `image_build`/`image_try`; extend the existing infra-only test.
- One `pub const IMAGE_RULES: &str` in `runner.rs` built for tool text; append
  it plus `image_check` to the leader's tool description (`mcp.rs`) and the
  infra part of the worker tool description (`worker_tools.rs`).
- Tests: leader dispatch reaches `image_check`; a non-infra worker is refused.

**Verification:** `cargo test`.

## Step 4 — Role and docs

**Files:** `agentic/roles/samples/infra.md`, `agentic/docs/how-it-works.md`

**Actions:**
- Infra role: after `image_try`, run `image_check` and fix any failed rule
  before reporting the image.
- Docs: list the five image rules and `image_check` in the tools table.

**Verification:** read both sections.

## Final Verification

1. `cd agentic && cargo fmt --check && cargo clippy --all-targets -- -D warnings`
   (only the known `idle.rs` lint may remain) and
   `GIT_CONFIG_GLOBAL=/dev/null cargo test`.
2. Install (`./install.sh </dev/null`); on this Mac, run the preflight script
   with the runner's flags: `runner-webkit-nosystemd` names `root_ssh`,
   `runner-nginx-nonroot` passes all five.
3. Mark spec and plan Executed, commit via the commit skill, then push/PR when asked.
