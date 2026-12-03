# Spec: devAgentics runner accepts the user's Docker Desktop on macOS

- **Date:** 30-11-2026
- **Branch:** feat/macos-docker-desktop-runner
- **Status:** Executed

## Context

devAgentics runs reviewed work only on the user's own rootless Docker daemon,
found at `$XDG_RUNTIME_DIR/docker.sock` (else `/run/user/<uid>`). That works on
Linux, but on macOS a task cannot start at all:

- `runner::probe` refuses Docker Desktop: its `docker info` security options
  are `[name=seccomp,profile=builtin name=cgroupns]`, without `name=rootless`.
- Image builds (`images.rs`), image discovery (`runner::images`) and the
  default runner endpoint need `$XDG_RUNTIME_DIR`, which macOS does not set and
  `/run/user/<uid>` does not exist, so they fail with "no XDG_RUNTIME_DIR" even
  with a pinned `docker_host`.

The rootless rule keeps reviewed source off a root daemon that may run other
people's or production containers. Docker Desktop's engine runs as root, but
inside a VM that belongs to one macOS user, behind a socket in that user's
home. That meets the rule's intent, so the user chose to accept it on macOS
instead of installing a second VM (Lima, Podman).

## Requirements

1. On macOS, the user's default Docker endpoint is
   `unix://$HOME/.docker/run/docker.sock` (Docker Desktop's per-user socket).
   Image builds, image discovery, preview and the runner use it when no
   `docker_host` is pinned; none of them need `$XDG_RUNTIME_DIR` on macOS.
2. On macOS, `probe` accepts a daemon when either it is rootless, or all of:
   - `docker info` reports `OperatingSystem` = `Docker Desktop`;
   - the endpoint is the user's own `unix://$HOME/.docker/run/docker.sock`;
   - that socket is owned by the current user.
3. On Linux, behavior is unchanged: only a rootless daemon passes, the
   endpoint still comes from `$XDG_RUNTIME_DIR` or `/run/user/<uid>`.
4. Refusal and "not running" messages name what is wrong for the platform:
   Linux keeps `systemctl --user start docker`; macOS says to start Docker
   Desktop, and a refused macOS daemon says a rootless or the user's own
   Docker Desktop daemon is required.
5. Containers keep every existing restriction (`--network=none`,
   `--read-only`, `--cap-drop=ALL`, `no-new-privileges`, pid/memory/CPU caps,
   user `0:0`). On Docker Desktop, files written to the bind-mounted snapshot
   come out owned by the macOS user, so writable runs still work.
6. Docs describe the macOS rule (`agentic/docs/how-it-works.md`).

## Constraints

- No change to Linux trust: Docker Desktop on Linux, a root daemon, or a
  shared/pinned non-home socket on macOS are still refused.
- No new dependencies; platform choice through `cfg!(target_os = "macos")`
  around small pure functions that tests cover on any platform.
- Do not touch container flags, the images' build caps or the MCP tool
  wording beyond what the error text needs.
- Docker Desktop is the only macOS daemon accepted besides rootless ones
  (no Colima/OrbStack special-casing).

## Files Involved

| File | Action |
| ---- | ------ |
| `agentic/src/runner.rs` | Modify — platform default endpoint, trusted-daemon check in `probe`, platform messages, container-user comment |
| `agentic/src/images.rs` | Modify — only if it needs more than `user_docker_endpoint` (expected: no change) |
| `agentic/src/preview.rs` | Modify — only if it bypasses the new default (expected: no change) |
| `agentic/docs/how-it-works.md` | Modify — document the macOS Docker Desktop rule |

## Success Criteria

- [ ] Unit tests: the macOS default endpoint is `$HOME/.docker/run/docker.sock`; Linux still uses the runtime folder.
- [ ] Unit tests: the trust check accepts rootless on both platforms, accepts Docker Desktop only on macOS at the user's own socket owned by them, and refuses Docker Desktop on Linux, a foreign socket path, or a socket owned by someone else.
- [ ] `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` and `cargo test` pass in `agentic/`.
- [ ] On this Mac, with Docker Desktop running, the installed `devagentics` runner probe passes and an image build no longer fails on `XDG_RUNTIME_DIR`.
