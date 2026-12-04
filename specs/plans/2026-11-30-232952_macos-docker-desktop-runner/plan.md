# Plan: devAgentics runner accepts the user's Docker Desktop on macOS

- **Date:** 30-11-2026
- **Branch:** feat/macos-docker-desktop-runner
- **Status:** Executed
- **Spec:** `specs/plans/2026-11-30-232952_macos-docker-desktop-runner/spec.md`

## Context

On macOS devAgentics refuses Docker Desktop (not rootless) and its image
builds, image listing and default endpoint need `$XDG_RUNTIME_DIR`, which macOS
lacks. The user chose to trust their own Docker Desktop on macOS; Linux keeps
the rootless-only rule. All logic lives in `agentic/src/runner.rs`; callers in
`preview.rs` and `images.rs` already go through runner helpers.

Once approved, this plan is also saved as `plan.md` next to the spec, and work
happens on branch `feat/macos-docker-desktop-runner`.

## Step 1 — Platform-aware default endpoint (tests first)

**Files:** `agentic/src/runner.rs`, `agentic/src/preview.rs`

**Actions:**
- Add a small `Platform { macos: bool, runtime_dir: Option<String>, home: Option<String> }`
  with `Platform::current()` (`cfg!(target_os = "macos")`, existing
  `runtime_dir()`, `$HOME`).
- `user_endpoint(&Platform)`: macOS → `unix://{home}/.docker/run/docker.sock`
  (error if no `$HOME`); otherwise today's runtime-folder logic and message.
- `endpoint(config, &Platform)` replaces the `runtime_dir: Option<&str>`
  parameter; `user_docker_endpoint()` and `configured_endpoint()` use
  `Platform::current()`.
- `runner::images()` (runner.rs:1945) calls `user_docker_endpoint()`.
- `preview.rs:206,254` call `endpoint(&config, &Platform::current())`.
- Update `the_runner_uses_the_pinned_daemon_or_the_users_rootless_one` and add
  a macOS case: default is `$HOME/.docker/run/docker.sock` with no runtime folder.

**Verification:** `cargo test runner::` passes; new test written and failing before the change.

## Step 2 — Trusted-daemon check in `probe` (tests first)

**Files:** `agentic/src/runner.rs`

**Actions:**
- Pure `fn trusted_daemon(platform, endpoint, operating_system, security_options, socket_owner: Option<u32>, uid: u32) -> bool`:
  `rootless(security_options)` on any platform, or on macOS
  `operating_system == "Docker Desktop"` && `endpoint == user_endpoint(platform)`
  && `socket_owner == Some(uid)`.
- `probe`: `docker info --format '{{.OperatingSystem}}\n{{.SecurityOptions}}'`,
  split into the two fields; socket owner from `fs::metadata(path).uid()`
  (`MetadataExt`), uid from `libc::geteuid()` as `runtime_dir()` already does.
- Messages by platform: "not running" → Linux keeps
  `(systemctl --user start docker)`, macOS says `(start Docker Desktop)`;
  refusal on macOS → "…is neither rootless nor your own Docker Desktop…".
- Tests next to `only_a_rootless_daemon_runs_reviewed_work`: rootless accepted
  on both; Docker Desktop accepted on macOS at own socket owned by uid;
  refused on Linux, at a pinned non-home socket, with another owner, or with no
  socket owner.
- Update the container-user comment (~runner.rs:1270) to cover Docker
  Desktop: root in its per-user VM, snapshot writes land as the macOS user.

**Verification:** `cargo test` passes in `agentic/`.

## Step 3 — Docs

**Files:** `agentic/docs/how-it-works.md`

**Actions:** where the runner is described as rootless Docker (lines ~26, ~52),
add that on macOS the user's own Docker Desktop is accepted and why.

**Verification:** read the rendered section.

## Final Verification

1. `cd agentic && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test`.
2. `./scripts/check.sh` from the repo root (the project's full check).
3. Rebuild/install (`./install.sh </dev/null`), then on this Mac with Docker
   Desktop running: the runner probe passes (the leader's `runner_configure`
   with the default/Docker Desktop socket) and `image_build` no longer fails on
   `XDG_RUNTIME_DIR`.
4. Update spec/plan status to Executed, commit via the commit skill.
