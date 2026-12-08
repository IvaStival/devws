# Spec: CI for the merge gate and devAgentics's container isolation

- **Date:** 08-12-2026
- **Branch:** `feat/agentic-ci`, stacked on `feat/agentic-architecture`
- **Status:** Executed; green on GitHub

## Context

`CLAUDE.md` makes `scripts/check.sh` the merge gate on macOS and Linux, but the repo had no CI, so the gate ran only where someone ran it. Two of today's failures show the cost:

- The gate was once read as passing when it wasn't.
- A suite failed only inside an agent pane.

devAgentics's real container-isolation tests (`runner.rs`, `docker_tests`) are `#[ignore]`, so nothing ever ran them.

## Requirements

1. A workflow runs on every pull request and on pushes to `main`.
2. Job `check`, on macOS and Ubuntu, installs the tools the suites look for and runs `scripts/check.sh`. The busy-machine wait is off, because runners are shared.
3. Job `isolation`, on Ubuntu:
   - starts a rootless Docker;
   - pulls `alpine:3.20` and passes its exact image ID as `DEVAGENTICS_TEST_IMAGE`;
   - runs `cargo test -- --ignored docker_tests`.
4. The workflow has read-only permissions and uses no secrets.
5. The docs (`TESTING.md`, `KNOWN_LIMITS.md`) say what CI runs, and what it does not.

## Constraints

- **No secrets.** The workflow publishes nothing.
- **`images.rs`'s ignored tests stay manual.** They build images with network.
- **Not verified yet:** whether the GitHub runners already have every tool the suites look for, and whether rootless Docker's socket is where the runner looks (`$XDG_RUNTIME_DIR/docker.sock`). Workflows can't run locally; the first pushed run decides, and fixes follow from its log.

## Files Involved

| File | Action |
| ---- | ------ |
| `.github/workflows/check.yml` | Create |
| `agentic/docs/TESTING.md`, `KNOWN_LIMITS.md` | Document |

## Success Criteria

- [x] The workflow is valid YAML with jobs `check` and `isolation`.
- [x] Green on macOS and Ubuntu (run 48142949104), after the fixes the first runs asked for.
- [x] The `isolation` job passes `docker_tests` (rootless Docker with the cgroupfs driver).
