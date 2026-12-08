# Spec: services for checks (a database or a cache beside a check, still sealed)

- **Date:** 08-12-2026
- **Branch:** `feat/agentic-check-services`, from `feat/agentic-ci`
- **Status:** Specified; waiting for the user's review (security-sensitive)

## Context

A reviewed check runs in a container with `--network=none`, on a snapshot with no secrets. An environment that copies host variables (`sources`) fails at once.

So a project whose tests need a service (Postgres, MySQL, Redis) cannot run those tests in a reviewed task. The integration suite is left out of the checks, and a defect it would catch is found only at the milestone, or by the user. `KNOWN_LIMITS.md` lists "no sanctioned alternative".

The goal is a service the check can reach, while keeping the sealed model:

- no host network;
- no host secrets;
- no internet;
- no image pulled by the runner;
- nothing that outlives the check.

## Requirements

1. **Declaring a service.** A repo's check profiles may declare `services.<name>` with:
   - `image`: a local `sha256:` image ID, never a tag and never pulled;
   - `env`: literal values only, which must not name a variable of the host;
   - `command`: optional arguments;
   - `tmpfs`: writable paths the service needs, such as `/var/lib/postgresql/data`, each a tmpfs;
   - `ready`: a shell probe the check runs until it passes, for up to `ready_seconds` (default 60).
2. **Using one.** A profile names the services it needs: `services = ["db"]`.
3. **For each phase that needs services, devAgentics:**
   1. creates a network `devagentics-<run>` with `--internal`, so it has no route out;
   2. starts each service on it, with these limits:
      - `--network-alias <name>`, `--read-only` plus its `tmpfs` paths;
      - `--cap-drop=ALL`, `no-new-privileges`, `--pids-limit`;
      - the runner's memory and CPU caps, and no mounts at all;
   3. runs the check container on that network instead of `--network=none`;
   4. runs `ready`, then the check's command;
   5. removes every service and the network on every exit path: pass, fail, timeout, error or a crash on the next start (named `devagentics-<run>`, so a sweep finds leftovers).
4. **Slots.** Each service takes a host slot like a check container, so a busy machine waits instead of overcommitting.
5. **Evidence.** The services' definitions are part of the check configuration signature, so a changed service image makes old evidence stale.
6. **Preflight.** A service image runs the isolation preflight as runner images do (`runner::configure`), with the rules that apply to a service: no Docker socket, no `/host`, no `/root/.ssh`.
7. **Status and docs.** `application_workflow status` and the docs (`RUNNER_AND_CHECKS.md`, `CONFIGURATION.md`, `KNOWN_LIMITS.md`) describe services. The "no sanctioned alternative" limit is lifted.

## Constraints

- No pulling, no host network, no host variables, no published ports, no volumes, no Docker socket.
- A service is not a way to run an application for the user. That stays `preview_start`.
- Only checks use services, not a worker's `execute`. That keeps the change small; it can follow later if the floor needs it.
- No new task.toml setting beyond the check profiles' `services` keys.

## Decisions for the user

1. **Who may add a service.** Today the leader may add checks to an approved baseline itself. A service changes what a check can reach: other containers on an internal network. Options:
   - **(a)** The user approves the revision that adds or changes a service. This is what I'd recommend.
   - **(b)** The leader decides, as with other checks.
2. **Images that refuse `--cap-drop=ALL` or `--read-only`.** Official Postgres images need `CHOWN`, `SETUID`, `SETGID` and `DAC_OVERRIDE` at start. Options:
   - **(a)** Allow a short, fixed list of capabilities per service (`caps = ["CHOWN", …]`), shown in the status. This is what I'd recommend.
   - **(b)** Require images that run unprivileged.

## Files Involved

| File | Action |
| ---- | ------ |
| `agentic/src/check_profiles.rs` | `Service` type, validation, profile `services`, the signature |
| `agentic/src/runner.rs` | network and service lifecycle, check container on the network, the sweep |
| `agentic/src/runner.rs` (`docker_tests`) | ignored Docker test |
| `agentic/src/execution.rs` | who approves a service change (decision 1) |
| `agentic/docs/*` | RUNNER_AND_CHECKS, CONFIGURATION, KNOWN_LIMITS |

## Success Criteria

- [ ] Validation tests:
  - `a_service_without_an_image_id_is_refused`
  - `a_service_env_may_not_name_a_host_variable`
  - `a_profile_naming_an_unknown_service_is_refused`
- [ ] `service_arguments_are_sealed`: the exact `docker run` arguments (internal network, alias, read-only, caps, limits, no mounts).
- [ ] `services_and_network_are_removed_on_every_exit` (fake docker): pass, fail, timeout, error.
- [ ] Ignored Docker test `a_check_reaches_its_service_but_not_the_internet`, run by the CI `isolation` job.
- [ ] `scripts/check.sh` exits 0.
