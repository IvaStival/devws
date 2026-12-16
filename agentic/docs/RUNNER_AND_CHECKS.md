# Architecture: Runner and Checks

The runner is where a reviewed team's code runs: commands, checks and image
trials, each in a fresh Docker container on a snapshot of the project, with
no network. Checks are named commands per repo whose results become evidence
bound to one order, one commit and one configuration. The runner lives in
`runner.rs`, the checks in `check_profiles.rs`, the images the team builds in
`images.rs`. Two guards protect the machine itself: `host_load.rs` holds new
agents while it is busy, and devws runs every agent program under resource
limits (`config/tmuxinator/agent_limits.sh`).

---

## Overview

```mermaid
flowchart TB
    accTitle: From a runner configuration to trusted evidence
    accDescr: The leader configures the runner. devAgentics checks the Docker daemon is rootless or the user's own Docker Desktop, then runs the isolation preflight in a real container of every image. Before an order the lane catches up and the item's environment preflight runs. The worker gets a snapshot, runs commands in containers that wait for a host slot, checkpoints its edits to the lane, and runs its checks. Evidence is bound to the order, the commit and the configuration. The merge candidate and the milestone run their own checks.

    configure["1. runner_configure<br/>runner::configure: validate the configuration"]
    daemon["2. Trusted daemon<br/>rootless, or your own Docker Desktop on macOS"]
    isolation["3. Isolation preflight<br/>every image, in a real container"]
    order["4. An order<br/>lanes::catch_up, then runner::preflight"]
    snapshot["5. Snapshot<br/>source_paths minus secrets, data, protected paths"]
    execute["6. execute<br/>a fresh container, no network, waits for a host slot"]
    checkpoint["7. checkpoint<br/>allowed files only, protected tests untouched,<br/>committed to the lane"]
    check["8. check<br/>named profiles in containers, DEVAGENTICS_TARGETS"]
    evidence["9. Evidence<br/>order + commit + configuration; stale when any changes"]
    candidate["10. Candidate checks<br/>the merge candidate, the whole suite"]
    milestone["11. Milestone checks<br/>the integrated code, system profiles"]

    configure --> daemon
    daemon --> isolation
    isolation -->|"every rule passed"| order
    isolation -->|"a rule failed: refused,<br/>each rule named with its fix"| configure
    order --> snapshot
    snapshot --> execute
    execute --> checkpoint
    checkpoint --> check
    check --> evidence
    evidence --> candidate
    candidate --> milestone
```

---

## Why this approach?

| Alternative | Problem | What the design does |
| --- | --- | --- |
| Run agents' commands on the host | An agent can read `.env`, keys and databases, or break the live project | Commands run in containers on a snapshot without secrets or data; the live project is never mounted |
| Use whatever Docker daemon answers | A root daemon may run other people's containers, production included | Only a rootless daemon, or on macOS your own Docker Desktop through your own socket; any other is refused |
| Trust an image because it built | An image can carry a Docker socket, SSH keys or a writable root | The isolation preflight runs in a real container of every image before the runner uses it |
| Let a worker write the lane directly | It could change files outside its order, or weaken the tests that judge it | `checkpoint` copies only allowed files back, never protected tests, and commits them itself |
| Trust a check that passed once | The code, the order or the checks change after it ran | Evidence is bound to the order revision, base, head and configuration signature; any change makes it stale |
| Check only what the order touched | Two lanes that pass alone can break together | The merge candidate runs the whole suite, and the milestone runs on the integrated code |
| Start containers until Docker says no | Checks starve each other into timeouts | Host slots: as many containers as the daemon's CPUs and memory hold; the rest wait |
| Start agents whatever the load | A machine past its CPUs or memory slows every agent and check | New agents wait while the machine is busy; agent programs run with lower priority and memory caps |

---

## The Docker endpoint

Every Docker command goes to one endpoint, whatever `DOCKER_HOST` or the
current Docker context say (`runner::docker` sets `DOCKER_HOST` and removes
`DOCKER_CONTEXT`).

| Case | Endpoint | Code |
| --- | --- | --- |
| `docker_host` set in the runner configuration | That socket. It must be `unix://…`. Changing it needs your exact-call approval | `runner::endpoint`, `runner::validate_configuration`, `Server::leaves_project` in `mcp.rs` |
| Linux, no `docker_host` | `unix://$XDG_RUNTIME_DIR/docker.sock`; without the variable, `/run/user/<uid>` when that folder exists | `runner::user_endpoint`, `runner::runtime_dir_from` |
| macOS, no `docker_host` | `unix://$HOME/.docker/run/docker.sock`, Docker Desktop's socket | `runner::user_endpoint` |

`runner::probe_daemon` asks the daemon (`docker info`) and accepts it only
when `runner::trusted_daemon` says so:

| Daemon | Accepted? | Why |
| --- | --- | --- |
| Rootless (`name=rootless` in its security options) | Yes | It runs as you; it reaches no one else's containers |
| macOS Docker Desktop, at your own socket, the socket file owned by your uid | Yes | Its engine runs as root, but in a VM only your socket reaches |
| Any other root daemon | No: "the Docker daemon at … is not rootless" (Linux) or "neither rootless nor your own Docker Desktop" (macOS) | It may run other people's containers |
| Not running | No, with the hint: `systemctl --user start docker` or "start Docker Desktop" | |

`runner::probe` also checks that every configured image exists locally with
that exact ID. The runner never pulls an image (`--pull=never`) and never
changes the daemon.

---

## The runner configuration

`Configuration` in `runner.rs`, stored in `state.json` as `runner`. It is
set by `runner_configure` (`runner::configure`), which the leader decides on
its own unless `docker_host` changes, `scratch_gb` rises, or
`timeout_seconds` rises past 900: those need your exact-call approval.

| Field | Rule | Default |
| --- | --- | --- |
| `image` | A local immutable ID, `sha256:` and 64 hex characters | required |
| `source_paths` | Globs of what enters a snapshot. Not empty, not `*`, `**` or `**/*`: narrow roots | required |
| `protected_paths` | Globs kept out of every snapshot, on top of the built-in rules | none |
| `timeout_seconds` | 1 to 3600, the longest a container runs. Past 900 needs your approval | required |
| `docker_host` | A `unix://` socket | your own (see above) |
| `image_mounts` | `{path, target}`: a folder of the image mounted read-only inside the workspace (`/node_modules` at `web/node_modules`), for dependencies the snapshot lacks. A mount may not hide tracked source | none |
| `memory_mb` | 128 to 4096 MiB per container, swap included | 4096 (`MEMORY_LIMIT_MB`) |
| `cpus` | 1 to 4 per container | 1 |
| `scratch_gb` | 1 to 64: every container gets a writable `/scratch` that can run programs, on this machine's disk, with `TMPDIR=/scratch`. A worker keeps its own across commands (builds stay incremental); a check's goes with its run. A run whose scratch passes this size is stopped, and one is refused when the disk has less free. Raising it needs your approval | none: only read-only workers keep a `/scratch`, unbounded |
| `lanes` | `{lane: {image, image_mounts}}`: a lane's own image | none |

This is a real runner configuration as `state.json` stores it, for a repo
with a back end and a front end, and a `design` lane with its own image
(lists and IDs shortened):

```json
"runner": {
  "image": "sha256:6004be9f…9902",
  "source_paths": ["backend/**", "frontend/**", "docs/**", "CLAUDE.md",
                   "backend/.env.example", "frontend/.env.example"],
  "protected_paths": ["backend/.env", "frontend/.env.local",
                      "backend/storage/app/**", "backend/storage/logs/**"],
  "timeout_seconds": 900,
  "docker_host": null,
  "image_mounts": [],
  "memory_mb": 4096,
  "cpus": 2,
  "lanes": {
    "design": { "image": "sha256:ef2ce5a8…ae36", "image_mounts": [] }
  }
}
```

The two `.env.example` files enter the snapshot because they are named
exactly; `backend/.env` would stay out even without `protected_paths`.

`runner::configure` refuses a lane the task doesn't have, runs the isolation
preflight on the main image and every lane image, and then, in a reviewed
task, refuses while a live worker depends on what changes. A change of lane
images only waits for that lane's workers (`runner::changed_lanes`); any
other change waits for every live worker.

`runner::available` (called through `workflow::block_unverified_runner`)
blocks reviewed work until a runner is configured and its daemon and images
are there.

---

## The isolation preflight and the image rules

`runner::isolation_preflight` runs `ISOLATION_CHECKS` in a disposable
container of the image, with the runner's flags, on an empty workspace under
`runner-probe/`. Every check runs and reports on its own, so one failure
doesn't hide the next.

| Rule (`id`) | Test | Fix |
| --- | --- | --- |
| `docker_socket` | No `/var/run/docker.sock` | Don't create or mount it in the image |
| `host_folder` | No `/host` | Remove it in the Dockerfile |
| `root_ssh` | No `/root/.ssh`, even empty | `rm -rf /root/.ssh` at the end of the Dockerfile |
| `read_only_root` | Writing `/etc/.devagentics-probe` fails | Don't declare a `VOLUME` over `/etc` or other system folders |
| `proc_readable` | `/proc/net/route` is readable | Start from an official base image |

| Entry point | Who | What it does |
| --- | --- | --- |
| `runner::configure` | `runner_configure` | Refuses the configuration with each failed rule and its fix: "container isolation preflight failed for …" |
| `runner::image_check` | `image_check`, for the leader and an infra agent | A dry run: the preflight alone, changing nothing. Returns `passed` and each rule. Before the first runner configuration it uses default limits |

This is how `runner_configure` refuses an image that keeps `/root/.ssh` and
declares a `VOLUME` over `/etc` (the format of `runner::configure` and
`runner::refusal`: each broken rule, then its reason and fix):

```text
container isolation preflight failed for sha256:3f9a…c1d2: root_ssh: /root/.ssh
exists: an image must not carry SSH keys or their folder, even empty; remove it at
the end of the Dockerfile (rm -rf /root/.ssh); read_only_root: /etc is writable:
the container's root filesystem must be read-only; do not declare a VOLUME over
/etc or other system folders
```

`image_check` on the same image answers with every rule, passed or not:

```json
{ "image": "sha256:3f9a…c1d2", "passed": false,
  "checks": [
    { "check": "docker_socket", "passed": true },
    { "check": "host_folder", "passed": true },
    { "check": "root_ssh", "passed": false, "reason": "/root/.ssh exists: …" },
    { "check": "read_only_root", "passed": false, "reason": "/etc is writable: …" },
    { "check": "proc_readable", "passed": true } ] }
```

A container that fails before its checks (it couldn't start, or timed out)
is an error with its exit code and output (`runner::isolation_results`), not
a list of failed rules. `IMAGE_RULES` puts the same rules in the leader's and
the workers' tool descriptions. Nothing skips the preflight.

---

## Snapshots

A snapshot is the copy of a repo a container sees: under
`workers/<agent>/source-<nonce>/` in the task folder. `runner::snapshot`
copies each tracked file (`git ls-files`) that `runner::source_path` lets in:
it matches `source_paths` and no exclusion. At most 20,000 files, 16 MiB a
file and 256 MiB in all; symlinks and hard links are refused.

`runner::excluded_by` holds the built-in exclusions, checked before
`source_paths`:

| Rule | What it keeps out |
| --- | --- |
| Folders, anywhere in the path | `.git`, `.ssh`, `.aws`, `.codex`, `.claude`, `.env`, `node_modules`, `vendor`, `storage`, `pgdata`, `mysql`, `mongodb`, `.devagentics`, `.devws`, `.agents` |
| Dotenv files | Any `.env.*` part, except a template named exactly in `source_paths` |
| Extensions | `.sqlite`, `.sqlite3`, `.db`, `.pem`, `.key`, `.p12`, `.sock`, `.dump` |
| `protected_paths` | Whatever the user's globs match |

A dotenv template (`.env.example`, `.env.sample`, `.env.dist`,
`.env.template`) enters only when `source_paths` lists that exact path, never
through a glob (`runner::named_dotenv_template`).

| Function | What it does |
| --- | --- |
| `runner::prepare` | A worker's first snapshot and its identity file (`identity-<nonce>`, mode 0600) |
| `runner::bind_order` | A new snapshot generation for each order, the same identity, an empty `scratch/` |
| `runner::replace_source` | A new source, keeping the identity the worker's panel checks |
| `runner::forget`, `runner::prune` | Drop the snapshots and OpenCode runtimes of workers that can't run again (finished checks, stopped agents), and old code graphs |
| `runner::snapshot_decision` | What the leader's `snapshot_path` tool answers: in or out, and the rule that decided |
| `runner::leader_unreadable` | The leader never reads what a snapshot leaves out; with a runner, only source and Markdown |

With the configuration above, `snapshot_path` answers like this
(`runner::snapshot_decision`):

```text
backend/app/Models/User.php is in the snapshot: it matches the runner's source_paths.
backend/.env is left out: it is under or named .env, which never enters a snapshot (secrets, data or dependencies).
frontend/.env.production is left out: it is a dotenv file, which never enters a snapshot; a template (.env.example, .env.sample, .env.dist, .env.template) does when you name it exactly in source_paths.
backend/database/central.sqlite is left out: its .sqlite extension marks data or a key, which never enters a snapshot.
backend/storage/logs/laravel.log is left out: it is under or named storage, which never enters a snapshot (secrets, data or dependencies).
Makefile is left out: no source_paths entry matches it.
```

A read-only worker (planner, reviewer) gets a writable `/scratch`
(`$DEVAGENTICS_SCRATCH`) that lasts across the commands of one order
(`runner::scratch_for`).

---

## execute and checkpoint

`runner::execute` runs a worker's command in a fresh container on its
snapshot, in its lane's image (`runner::container_lane`; a reviewer uses the
lane of the work it reviews). `runner::execute_compact` (`view=compact`)
also keeps up to 2 MiB of each stream on disk for `result_read`, 32 results
per worker session, in 8 KiB pages.

`runner::checkpoint` copies the worker's edits from the snapshot into its
lane and commits them. It refuses when:

| Check | Refusal |
| --- | --- |
| The task is paused | "task is paused" |
| The worker is read-only | "reviewers and planners cannot checkpoint code" |
| The order isn't the current, delivered revision bound to this source | "worker assignment is stale or undelivered" |
| The lane moved since the snapshot | "project source changed; refresh before checkpoint" |
| The agent doesn't write, or has no lane | "reviewed source checkpoints require an isolated implementation lane" |
| The lane has uncommitted edits | "project worktree contains edits outside this checkpoint" |
| The order lists no allowed files | "reviewed source requires explicit scope" |
| A changed file isn't source, isn't allowed, or is forbidden | "checkpoint outside approved source scope: <path>" |
| The lane's copy changed since the snapshot, or a new file already exists | "source changed since snapshot" / "source file already exists" |
| No summary, or over 500 characters | "checkpoint summary required" |
| No git author on the host | "no git author for …" |

**Protected tests** reach `checkpoint` as forbidden globs: an order for an
item that doesn't write its tests gets the item's `protected_tests`
(`Contract::forbidden_for_order`) and the plan's
`existing_protected_tests` (`Application::order_forbidden`) in `forbidden`.

Files the repo ignores (build output) are left out. The commit is
`feat: implement <step>`, made with hooks off (`runner::copy_and_commit`).
When the commit fails, the copy is undone, so a retry doesn't meet edits it
didn't make (`runner::write_checkpoint`, `runner::undo_copy`). Before a check
runs, `runner::assert_checkpointed` refuses a snapshot that differs from the
last checkpoint.

---

## Containers, limits and host slots

`runner::docker_arguments` builds every `docker run`; `runner::run_container`
runs it.

| Limit | Value |
| --- | --- |
| Network | `--network=none` |
| Root filesystem | `--read-only`; `/tmp` a 64 MB `noexec` tmpfs; `HOME=/tmp` |
| Privileges | `--cap-drop=ALL`, `no-new-privileges`, user `0:0` (the rootless daemon's root, which is you on the host) |
| Processes | `--pids-limit=128` |
| Memory | `memory_mb`, the same as `--memory-swap`: no swap on top |
| CPUs | `cpus` |
| Workspace | The snapshot at `/workspace`, read-only for a read-only worker |
| Time | `timeout_seconds`; then the container is killed and removed (`docker rm --force`) |
| Output | 64 KiB per stream: the first 8 KiB and the last 56 KiB, the middle marked `[… N bytes left out …]` (`runner::drain`) |
| Command | At most 64 KiB |

This is the argument list `runner::docker_arguments` builds for a writing
worker's command with the configuration above (illustrative; one argument
per line):

```text
docker run --rm --pull=never
  --name <container name>
  --network=none --read-only --cap-drop=ALL --security-opt=no-new-privileges
  --pids-limit=128 --memory=4096m --memory-swap=4096m --cpus=2
  --user 0:0
  --mount type=bind,src=~/.devagentics/tasks/<task>/workers/<agent>/source-<nonce>,dst=/workspace
  --tmpfs=/tmp:rw,noexec,nosuid,size=64m
  --workdir=/workspace --env=HOME=/tmp --entrypoint=/bin/sh
  sha256:6004be9f…9902 -lc 'cd backend && php artisan test'
```

A read-only worker's mount ends in `,readonly`, and each `image_mounts`
entry adds `--mount type=image,source=<image>,target=/workspace/<target>,image-subpath=<path>`.

**Host slots.** A container first takes a slot: an exclusive lock on one of
the files `~/.devagentics/runner-slots/slot-<n>` (`runner::take_slot`). The
system releases a lock when its holder dies, so no counter can go wrong.
Without a free slot it waits; its timeout starts once it runs.
`runner::host_slots` sets the count: the daemon's CPUs divided by `cpus`,
and three quarters of its total memory divided by `memory_mb`, whichever is
smaller, at least one. The figures come from `docker info` once per process
(`runner::daemon_capacity`): on macOS that is Docker Desktop's VM, not the
Mac. When the daemon can't say, the host's CPUs and `/proc/meminfo` are used
(`runner::own_capacity`).

---

## Check profiles

`RepositoryChecks` in `check_profiles.rs`, one per repo, in `task.toml`
under `check_profiles.<repo>`. Set by `configure_checks`
(`check_profiles::configure`). Once the baseline is approved, the
configuration must equal the one the baseline pins
(`application.check_configuration`); a change is a proposal first.

| Field | What it holds | Limit |
| --- | --- | --- |
| `environments` | Named environments: `values` (exported in the container) and `sources` (host variables) | |
| `checks` | Named `Profile`s: `command`, `environment`, `timeout_seconds` (default 900), `requires` (prerequisite commands), `test_evidence` | Names 1-64 letters, digits, `-`, `_` |
| `selected` | The profiles an order runs by default | 32 |
| `candidate` | The profiles run on each merge candidate before its review | 32 |
| `system` | Profiles that start the application and test it end to end; every milestone of the repo runs them | 8 |
| `lanes` | `{lane: {profile: Profile}}`: a lane's own command for a profile name | |

This check configuration, adapted from a real `task.toml`, runs `lint` and
`test` on every order and `test` on each merge candidate; in the `front`
lane, `test` runs vitest instead of the repo's command:

```toml
[check_profiles.app]
selected = ["lint", "test"]
candidate = ["test"]

[check_profiles.app.environments.default.values]

[check_profiles.app.environments.default.sources]

[check_profiles.app.checks.lint]
command = 'cd backend && php vendor/bin/pint --test'
environment = "default"
timeout_seconds = 300

[check_profiles.app.checks.test]
command = 'cd backend && php artisan test'
environment = "default"
timeout_seconds = 600

[check_profiles.app.lanes.front.test]
command = 'cd frontend && ./node_modules/.bin/vitest run $DEVAGENTICS_TARGETS'
environment = "default"
timeout_seconds = 600
```

`RepositoryChecks::for_lane` gives a lane the repo's checks with its own
profiles in place of those with the same name. An order may select other
profiles (`state.order_profiles`). A repo with a legacy `check` command
can't select named profiles, and one order can't mix the two.

**Environments in a container.** A reviewed check gets `HOME=/tmp`, the
image's own variables, its environment's `values`, `DEVAGENTICS_RESULT` and
`DEVAGENTICS_TARGETS`. An environment with `sources` fails at once with
`environment_failure`: host secrets never enter a reviewed container
(`check_profiles::run_container_profile`).

**Targets.** An order's `targets` (paths) reach the command as
`DEVAGENTICS_TARGETS`, space-separated and quoted; empty means everywhere
(`check_profiles::container_script`). A command that uses it checks only
those files. Targets are part of the evidence signature: a pass on targets
never stands in for a full one.

**Test evidence.** With `test_evidence: true`, the command must write
`{"tests": N, "failures": 0, "required_skipped": 0}` to
`$DEVAGENTICS_RESULT` (`/artifacts/result.json`), with `tests` above zero,
or the phase is `required_tests_skipped`.

**Timeout.** A reviewed check's container runs for the smaller of the
runner's `timeout_seconds` and the profile's `timeout_seconds`.

### Outcomes

`Outcome` in `check_profiles.rs`:

| Outcome | When |
| --- | --- |
| `passed` | Every prerequisite and the command exited 0 (and the test counts hold) |
| `test_failure` | The command failed |
| `required_tests_skipped` | The test-count contract is missing, has no tests, or failures or skipped tests |
| `environment_failure` | A prerequisite (`requires`) failed, or the environment has `sources` |
| `file_policy_failure` | The work isn't committed, or a changed file is outside the order's allowed files, inside its forbidden ones, or outside its lane. No command runs |
| `timeout` | The container ran past its timeout |
| `runner_failure` | A legacy command couldn't start |

---

## Evidence and staleness

`check_profiles::execute` runs an order's checks, for `check` and for
`report` alike, under a per-order lock (`operations/<order>.lock`,
`check_profiles::operation`). Each run has its own folder
`checks/<order>-<nonce>-<pid>/` with `phase-<n>.log` and `evidence.json`.

`Evidence` binds a result to:

| Field | What it is |
| --- | --- |
| `order`, `revision` | The order and its revision (an amendment raises it) |
| `base`, `head` | The order's base commit and the lane's head when the checks ran |
| `configuration` | The signature: the selected profiles as the lane sees them, the legacy command, the runner configuration and the targets (`check_profiles::signature`) |
| `phases` | Each profile's outcome, exit code, seconds, diagnostic and log |

A check run's folder holds one log per phase (its one line of output shown
beside it here), the evidence, and the folder the container's `/artifacts`
was mounted from:

```text
~/.devagentics/tasks/main/checks/o431-1796330140436565000-17728/
  evidence.json
  phase-0.log      docs-check: 59 files, 0 broken links
  results-0/
```

Its `evidence.json`, with the signature shortened:

```json
{
  "order": "o431",
  "revision": 0,
  "base": "37447f9b16851de72e86b385a3b0e0d1ad6f04e9",
  "head": "a08befe3da0435e26fda5b7c6a2afa4659c7b865",
  "configuration": "[{\"environments\":{\"default\":{\"values\":{},\"sources\":{}}},…",
  "run": "~/.devagentics/tasks/main/checks/o431-…-17728/evidence.json",
  "phases": [
    { "profile": "docs-check", "outcome": "passed", "exit_code": 0, "seconds": 12,
      "diagnostic": "Named check passed in source-only, non-networked container",
      "log": "~/.devagentics/tasks/main/checks/o431-…-17728/phase-0.log" }
  ]
}
```

| Rule | Where |
| --- | --- |
| Passing evidence is reused only for the same revision, base, head and signature, a clean file policy, and a log still on disk | `check_profiles::execute` |
| If the head, the profiles or the files changed while the checks ran, the result is stale and isn't recorded | `check_profiles::execute` |
| Evidence is stale when the configuration no longer matches; a reviewed task leaves the host's `PATH` and temp folders out of the comparison | `check_profiles::validate_configuration`, `check_profiles::same_configuration` |
| A reviewed task's checks must still equal the approved baseline's | `check_profiles::configuration` |

### Environment preflight

Before an order for a baseline item, `runner::preflight` runs the item's
profiles with their command replaced by `true`, so only the `requires`
prerequisites run, in a snapshot of their own (`preflight-<fingerprint>`),
logs under `preflight-checks/`. The result is kept by a fingerprint of the
item, its checks, the runner and the lane's head. An unchanged failure blocks
the order without running again, until the leader calls `preflight_retry`.

Each preflight keeps its logs in a folder named by that fingerprint:

```text
~/.devagentics/tasks/main/preflight-checks/
  01716884134cf93e4293cb848c7d06c77f394700dc782e45742c45f680d7810b/
    phase-0.log
    results-0/
  05dbeafc855c6fc57e42b5d5ef4a422162546f929adc12a76d18836e53d008bc/
  …
```

### Candidate and milestone checks

| Check | What runs | Where | Code |
| --- | --- | --- | --- |
| Order check | The order's selected profiles, on its targets | `checks/` | `check_profiles::execute` |
| Candidate check | The repo's `candidate` profiles on the merge candidate; when the order ran on targets, `selected` and `candidate` in full | `candidate-checks/<tree>-<time>/` | `integration::check_candidate`, `integration::require_candidate_evidence` |
| Milestone check | Each item's profiles, the interfaces' checks and the repo's `system` profiles, on the integrated code | `milestone-checks/<milestone>-<time>/` | `milestones::validate`, `milestones::placements` |

A candidate check runs on a detached checkout in a snapshot of its own
(`candidate-<tree>`), outside the control lock. Its evidence is keyed by the
candidate's tree and reused for the same tree and configuration. A milestone
runs each check in the image of every lane that defines it, and a check no
lane defines in the repo's image.

### Test-first items and catching up

| Rule | What it means | Code |
| --- | --- | --- |
| Test-first | An item with `writes_tests` writes the tests that judge the items depending on it. Its tests fail alone, so once its own checks passed, the implementation can start on top of it in the same lane before it is accepted; the two merge together | `Application::tests_to_build_on` in `execution.rs` |
| Protected tests | The implementation may read them but not change them | `Contract::forbidden_for_order` |
| Catching up | Before an order, a lane with no open order takes the task branch: fast-forward, or a merge when the branch and the lane changed different files. Both changing a file is refused: git would combine code nobody reviewed | `lanes::catch_up`, `lanes::catch_up_reviewed` |

---

## Lane images

An `infra` senior builds the images a lane needs. Only that role may call
`image_build`, `image_try` and `image_check` (`worker_tools.rs`); the leader
has `image_build` and `image_check` through `application_workflow`. The
leader's `image_build` answers at once (`images::build_in_background`): the
build runs in a process of its own and its outcome comes to the leader's inbox
(`images::finish_background`).

| Function | What it does |
| --- | --- |
| `images::build` | Builds a Dockerfile from tracked repo files the request names (at most 256), tagged `devws-runner/<repo>:<name>`, labelled with the task. It has network for package downloads, and is capped at 4096 MiB (swap included), 2 CPUs and 30 minutes, with the classic builder (BuildKit ignores the caps). No host folder is mounted. It runs on your own daemon, not a pinned `docker_host` |
| `images::try_image` | Runs a command in the image on the agent's read-only snapshot, under the runner's limits, no network |
| `images::check` | The isolation preflight on the image, changing nothing (`runner::image_check`) |

The leader then puts the image ID in the runner's `lanes` and the lane's
commands in the checks' `lanes`.

---

## Legacy host checks

A legacy task has no runner. Its repo's `check` command runs on the host in
the worktree (`checks::run_check`): `sh -c` in its own process group, killed
as a group after `DEVAGENTICS_CHECK_TIMEOUT` seconds (default 900,
`orders::check_timeout`). Named profiles in a legacy task also run on the
host (`check_profiles::run_profile`), with only `PATH` and the temp folders,
their `values`, and their `sources` read from the host. `checks::inspect`
gives both workflows the file policy: uncommitted, changed, outside and
forbidden files.

---

## The machine: host load and agent limits

### New agents wait while the machine is busy

`Team::spawn_agent` refuses a new agent while `host_load::busy_now` finds the
machine past `HostLimits` (`task.toml` `[host]`):

| Setting | Default | Measured by |
| --- | --- | --- |
| `load_per_cpu` | 1.5 | The 1-minute load average per CPU (`getloadavg`) |
| `memory_free_percent` | 10 | Linux: `MemAvailable` of `/proc/meminfo`. macOS: free, inactive and speculative pages of `vm_stat` against `hw.memsize` |

A figure that can't be read never blocks. The refusal names the figures and
what to do: reuse an idle agent, stop one, or wait.
`DEVAGENTICS_HOST_CHECK=off` turns the check off.

### Agent programs run under resource limits

devws starts every agent pane, and every program a worker panel starts,
through `agent_runner.sh`, which re-runs itself once inside
`agent_limit_wrapper` (`config/tmuxinator/agent_limits.sh`).

| Platform | Limit |
| --- | --- |
| Linux with a systemd user session | Each agent in its own scope in `devws-agents.slice`: `MemoryHigh` (past it the kernel slows it, never kills it), `CPUWeight`, optional `CPUQuota`; all agents together under the slice's `MemoryMax` |
| Linux without a user session | `nice` only |
| macOS | `nice` and `taskpolicy -c utility` (the utility QoS clamp). No memory cap: the host load gate holds new agents instead |

| Variable | Default | Effect |
| --- | --- | --- |
| `DEVWS_AGENT_LIMITS` | `on` | `off` runs agents without limits |
| `DEVWS_AGENT_MEMORY` | a quarter of the RAM | Linux: `MemoryHigh` per agent |
| `DEVWS_AGENTS_MEMORY` | three quarters of the RAM | Linux: `MemoryMax` of the slice |
| `DEVWS_AGENT_CPU_WEIGHT` | 50 | Linux: `CPUWeight` (your programs weigh 100) |
| `DEVWS_AGENT_CPU` | none | Linux: `CPUQuota`, `200%` for two cores |
| `DEVWS_AGENT_NICE` | 10 | macOS, and Linux without a user session |

A value that doesn't read falls back to its default with a note. A missing
command limits less but never keeps an agent from starting. `devws agent
resources` (`agent_limits_describe`) shows what applies on this machine.

On macOS it prints one line (real output):

```text
$ devws agent resources
Agent limits: macOS, lower priority (nice 10, utility QoS); macOS has no memory cap: new agents wait while memory is short
```

On Linux with a systemd user session it prints the slice, each agent's
limits, the slice's cap and its use now (illustrative, a 16 GB machine):

```text
$ devws agent resources
Agent limits: Linux, systemd slice devws-agents.slice
  each agent:  --unit=devws-agent-describe-<pid> MemoryHigh=4000M CPUWeight=50
  all agents:  MemoryMax=12582912000
  now:         memory 2147483648, CPU time 93812000000 ns
```

Without a user session the line is `Agent limits: Linux without a systemd
user session, lower priority only (nice 10)`.

---

## Practical guides

### How to see why the runner refuses an image

1. Ask the leader for `image_check` with the image ID (or, as the infra
   agent, call it yourself). Each rule comes back passed, or with its fix.
1. Fix the Dockerfile as the rule says, rebuild, and check again.
1. A container that fails before its checks shows its exit code and output:
   the image can't start a shell (`/bin/sh -lc`) or timed out.

### How to find out why a file isn't in a container

Ask the leader to call `snapshot_path` with the path. It answers in or out,
and the rule: a built-in exclusion, `protected_paths`, or no `source_paths`
entry. For a dotenv template, list its exact path in `source_paths`.

### How to make a check fast on one change and full at merge

1. Write the profile's command to use `$DEVAGENTICS_TARGETS`, for example
   `cd web && npx vitest run $DEVAGENTICS_TARGETS`.
1. The leader names `targets` in the order. The order's check runs on them.
1. The merge candidate runs `selected` and `candidate` in full before the
   step can be accepted.

### How to give one lane another toolchain

1. An infra agent builds the image (`image_build`), tries each command
   (`image_try`) and runs `image_check`.
1. Put it under the runner configuration's `lanes` and call
   `runner_configure`. Only that lane's workers must be stopped.
1. Put the lane's commands under the check configuration's `lanes` and call
   `configure_checks`.

### How to read a check run

```bash
ls ~/.devagentics/tasks/<task>/checks/            # order checks
ls ~/.devagentics/tasks/<task>/candidate-checks/  # merge candidates
ls ~/.devagentics/tasks/<task>/milestone-checks/  # milestones
cat ~/.devagentics/tasks/<task>/checks/<run>/evidence.json
```

Each phase's `log` is the full output of that profile.

### How to see the limits agents run under

```bash
devws agent resources
```

The host load gate runs in the leader's tool server when it starts an agent.
To turn it off, set `DEVAGENTICS_HOST_CHECK=off` in the environment the
leader's session starts from.

### How to change a runner rule

1. Change the rule in `runner.rs` (`ISOLATION_CHECKS`, `excluded_by`,
   `docker_arguments`) and its refusal text together.
1. Update `IMAGE_RULES` when an image rule changes: agents read it.
1. Add or change the test beside it in `runner.rs`, then run
   `cd agentic && cargo test`.
1. A change to the configuration's fields changes evidence signatures: older
   evidence becomes stale, which is intended.

---

## References

| File | Responsibility |
| --- | --- |
| [`../src/runner.rs`](../src/runner.rs) | The Docker endpoint, the configuration, the isolation preflight, snapshots, `execute`, `checkpoint`, containers and host slots, the environment preflight |
| [`../src/check_profiles.rs`](../src/check_profiles.rs) | Named checks, environments, targets, evidence and staleness |
| [`../src/checks.rs`](../src/checks.rs) | Globs, the file policy (`inspect`), legacy host checks |
| [`../src/images.rs`](../src/images.rs) | Building, trying and checking lane images |
| [`../src/integration.rs`](../src/integration.rs) | Candidate checks and their evidence |
| [`../src/milestones.rs`](../src/milestones.rs) | Milestone checks on the integrated code |
| [`../src/lanes.rs`](../src/lanes.rs) | Catching a lane up with the task branch |
| [`../src/execution.rs`](../src/execution.rs) | Protected tests and test-first items in the contract |
| [`../src/host_load.rs`](../src/host_load.rs) | The host load gate for new agents |
| [`../src/orders.rs`](../src/orders.rs) | Where an order runs the catch-up and the environment preflight; `DEVAGENTICS_CHECK_TIMEOUT` |
| [`../../config/tmuxinator/agent_limits.sh`](../../config/tmuxinator/agent_limits.sh) | Resource limits for agent programs |
| [`../../config/tmuxinator/agent_runner.sh`](../../config/tmuxinator/agent_runner.sh) | Starts each agent inside its limits |
| [`../../docs/guide/configuration.md`](../../docs/guide/configuration.md) | The `DEVWS_AGENT_*` settings |
| [`TASK_FLOW.md`](TASK_FLOW.md) | Where the runner and checks sit in a task |
| [`GLOSSARY.md`](GLOSSARY.md) | Runner, snapshot, preflight, evidence, targets |
