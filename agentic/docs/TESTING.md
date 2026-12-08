# Architecture: Testing

devAgentics is tested in two layers. The Rust tests in `agentic/` check the
rules themselves: every tool, refusal, state change and screen, against a
devws that lives in memory. The shell suites in `scripts/` check the devws
side that devAgentics drives: agent modules, the runner script, resource
limits, usage. `scripts/check.sh` runs both, and it is the gate for every
merge.

---

## Overview

```mermaid
flowchart TB
    accTitle: How a change to devAgentics is checked
    accDescr: scripts/check.sh first checks the syntax of every shell script and the tmuxinator templates. Without --quick it then runs cargo fmt --check, clippy with warnings as errors and cargo test in agentic and devws-ui. Then it runs every scripts/test_*.sh suite, four at a time, and runs a failed suite again alone. A change merges only when everything passes.

    change["A change"]
    syntax["Syntax and templates<br/>bash -n, zsh -n, executable bits, ERB/YAML of dev.yml, agentic.yml, system.yml, blank.yml, luac"]
    quick{"--quick?"}
    rust["Rust, per crate (agentic, devws-ui)<br/>cargo fmt --check, clippy -D warnings, cargo test"]
    unit["Unit tests in each module<br/>FakeDevws, a temporary home, real git"]
    flow["tests/flow.rs<br/>the real binary, stub devws, tmux and gh"]
    suites["scripts/test_*.sh<br/>4 at a time, each to its own log"]
    quick_suites["The quick suites only<br/>no tmux server, no real timing"]
    retry["A failed suite runs again alone"]
    result["All checks passed<br/>or the failed suite's log"]

    change --> syntax
    syntax --> quick
    quick -->|"no"| rust
    rust --> unit
    rust --> flow
    rust --> suites
    quick -->|"yes"| quick_suites
    suites --> retry
    quick_suites --> retry
    retry --> result
```

---

## Why this approach?

| Problem | What the testing does |
| --- | --- |
| A rule left to the prompt is skipped by an agent | Each rule is enforced in code and has a test that calls the tool and reads the refusal |
| Tests that drive real tmux, real accounts or real Docker are slow, flaky and touch the user's machine | `Devws` is a trait; tests use `FakeDevws`, a temporary `DEVAGENTICS_HOME` and stub programs |
| A refusal that only says "no" leaves the agent guessing | Tests assert the wording: the item, the rule and the fix |
| A program added to one side only (devws or devAgentics) | A pairing test compares devws's agent modules with the Rust providers |
| A red suite on `main` hides the next failure | `scripts/check.sh` must pass before a merge; a suite that fails on `main` is fixed first |
| Code that works on macOS breaks on Linux, or the reverse | Portability rules in `CLAUDE.md`, and suites that run on both |

---

## What `scripts/check.sh` runs

| Stage | What it checks | Skipped by `--quick`? |
| --- | --- | --- |
| Shell syntax | `bash -n` on `install.sh`, `delete.sh`, `scripts/*.sh`, `config/tmux/*.sh`, `config/tmuxinator/*.sh`, the agent modules; `zsh -n` on `shell/devws.zsh` and `bin/devws`; every one is executable | no |
| tmux bindings | No key bound in `tmux.conf` before `default-keys.conf`, which wipes it | no |
| Templates | `dev.yml`, `agentic.yml`, `system.yml` and `blank.yml` render through ERB and YAML with the panes they must have (the leader keeps its arguments file, the board pane runs `board <task>`) | no |
| Lua | `luac -p` on the Neovim config, when `luac` is there | no |
| Rust | In `agentic/` and `devws-ui/`: `cargo fmt --check`, `cargo clippy --all-targets --quiet -- -D warnings`, `cargo test --quiet`. Skipped with a note when `cargo` is not found | yes |
| Suites | Every `scripts/test_*.sh`, `DEVWS_CHECK_JOBS` at a time (4 by default), each to its own log, shown only on failure | `--quick` runs only the suites that need no tmux server or real timing |
| Retry | A suite that failed beside the others runs again alone; passing alone is printed, not hidden | no |

`--quick` runs these suites: `test_clipboard`, `test_picker`, `test_recent`,
`test_shared_files`, `test_worktree`, `test_github_repo`, `test_jungleforge`,
`test_link_scripts`, `test_tidy`, `test_memory`, `test_guide`,
`test_rust_tools`, `test_network`, `test_tmux_remote`.

---

## In CI

`.github/workflows/check.yml` runs on every pull request and every push to
`main`:

| Job | What it runs |
| --- | --- |
| `check` (macOS, Ubuntu) | `scripts/check.sh`, with the tools the suites look for (tmux, zsh, zstd, jq, fzf, neovim; ruby, sqlite3 and lsof on Linux) and Rust with rustfmt and clippy. `DEVAGENTICS_HOST_CHECK=off`: a shared runner is often loaded |
| `isolation` (Ubuntu) | A rootless Docker, an `alpine:3.20` image pulled and named by its exact ID, and `cargo test -- --ignored docker_tests`: the real container isolation `cargo test` skips |

## The Rust tests

| Kind | Where | What it covers |
| --- | --- | --- |
| Unit tests | A `#[cfg(test)] mod tests` at the end of each module in `agentic/src/` | The module's rules, refusals and state changes |
| Board view tests | `board_view_tests.rs`, included by `board_view.rs` with `#[path]` | Rows, labels, headers and navigation of every board view, from a built `Board` (`board()`), with no terminal |
| Integration tests | `agentic/tests/flow.rs` | A whole task through the real binary: a stub `devws` (panes and states in files), a stub `tmux`, `gh` and `claude`, a real git repo with a real origin |
| Docker tests | `runner.rs` (`docker_tests`), `images.rs` | The real isolation: containers, snapshots, preflight. `#[ignore]` by default |
| Program tests | `opencode_worker.rs`, `graph.rs` | The resolved configuration of an installed OpenCode, the pinned Graphify. `#[ignore]` by default |

### The test doubles

| Double | Where | What it replaces |
| --- | --- | --- |
| `FakeDevws` | `devws.rs`, `mod fake` | The `Devws` trait: panes, states, kinds, limits, usage, worktrees, all in memory. `with_kind`, `with_limits`, `with_problem` and the other `with_*` builders set what devws would answer; its calls and sent text are recorded |
| `Recording` | `memory.rs` | ai-memory: notes kept in memory, off until `turn_on` |
| A temporary home | `Home::at` on a `TempDir` | `~/.devagentics`: tasks, roles, state |
| A real repo | `checks::tests::repo`, `checks::tests::run` | A git repo with a first commit, for worktrees, lanes and merges |
| A started task | `board::tests::started` | A home, a `FakeDevws`, a started task and its repo, in one call |
| Host load | `host_load::busy_now` returns `None` under `cfg!(test)` | The machine's load: tests never depend on how busy it is |
| Stub programs | `tests/flow.rs`: `DEVAGENTICS_DEVWS`, `DEVAGENTICS_TMUX`, `DEVAGENTICS_GH`, `DEVAGENTICS_PROGRAM_CLAUDE`, `DEVAGENTICS_HOME`, `DEVAGENTICS_HOST_CHECK=off` | Every outside program the binary calls |

### Tests on refusal wording

Every refusal names the item, the rule it breaks and what fixes it, so an
agent can act on it. Tests assert the words, not only that the call failed.
Examples:

| Test | Asserts |
| --- | --- |
| `check_profiles::tests::checks_for_a_lane_the_task_does_not_have_are_refused` | The error says `no lane back`, then the same call passes after `lanes::add` |
| `runner::tests::a_refused_image_says_which_check_failed_and_how_to_fix_it` | A refused image names the failed preflight check and its fix |
| `roles::tests::a_senior_never_writes_and_the_floor_always_does` | A senior that writes, or a floor role that doesn't, is refused with the rule |
| `team::tests::a_paused_task_starts_nothing_and_unknown_roles_and_the_leader_are_refused` | Starting agents on a paused task, an unknown role or the leader is refused |
| `mcp::tests::a_tool_that_fails_answers_with_its_reason_not_a_protocol_error` | A failing tool answers with its reason as text, not a JSON-RPC error |

### Tests that keep two sides in step

| Test | Fails when |
| --- | --- |
| `mcp::tests::it_lists_the_leaders_tools_with_their_schemas` | The leader's tool list changes without the test: the list is exact and ordered |
| `roles::tests::the_leader_knows_its_tools_and_the_executor_its_report` | `roles/leader.md` stops naming a core tool |
| `providers::tests::devws_has_a_module_for_every_provider` | `config/tmuxinator/agents/<n>-<kind>/` and `Kind::ALL` list different programs |
| `roles::tests::only_the_leader_is_built_in_and_the_samples_parse` | A sample role no longer parses |
| `task::tests::a_transaction_keeps_the_fields_a_newer_build_wrote` | An older build drops a state field a newer one wrote |

---

## The shell suites that concern agents

| Suite | What it checks |
| --- | --- |
| `test_agentic.sh` | `devws agentic`: the team's workspace, the leader and the board panes, and what it needs from the rest of devws |
| `test_agentic_cross.sh` | The real devws and the real `devagentics` together on an isolated tmux server, with stub agents. Skipped without cargo |
| `test_agent_cli.sh` | The agent commands devAgentics drives (`agent_cli.sh`) and the runner's `--args-file` |
| `test_agent_cli_interrupt.sh` | `devws agent interrupt` with a stub terminal |
| `test_agent_interrupt.sh` | A turn the user interrupted leaves "working" |
| `test_agent_modules.sh` | Each AI program is a module with the hooks it must have; no shared script branches on a program by name; a new module alone is enough |
| `test_agent_limits.sh` | Resource limits: a systemd user slice on Linux, a lower priority on macOS, nothing when off; the runner wraps itself once. System commands are stubs |
| `test_agent_status.sh`, `test_agent_follow.sh`, `test_jump_agent.sh` | Agent states, editor follow and jumping to an agent, on an isolated tmux server with stub agents |
| `test_agent_model.sh` (`test_agent_model.py`) | Launch aliases, transcripts published before done, provider exits recorded |
| `test_agent_runner_directory.sh` | A deleted working directory recovers only to the workspace's root |
| `test_register_agent.sh` | Registering and checking an account, with stub programs |
| `test_usage_history.sh` | `devws usage`: every account's logs by workspace, team and account, per period |
| `test_token_cache.sh` (`test_token_cache.py`) | The header's token cache |
| `test_opencode_menu.sh`, `test_opencode_plugin.sh`, `test_opencode_usage.sh` | OpenCode's menu screen, plugin events and usage |
| `test_antigravity.sh` | Antigravity's hooks, installer, MCP server and quota |
| `test_team_alert.sh` | One alert when a whole team has stopped |
| `test_bench.sh` | `scripts/bench_team.sh`: a run starts from a fresh, committed copy of its fixture |
| `test_rust_tools.sh` | devws builds `devagentics` from `agentic/` (stub programs, nothing built) |
| `test_memory.sh` | The ai-memory integration |
| `test_guide.sh` | The user guide names every menu item, `devws` subcommand, prefix key and setting |

Each suite isolates itself: its own `TMPDIR` folder, its own tmux socket,
`HOME` and git config of its own (`GIT_CONFIG_GLOBAL=/dev/null`), and stub
programs. Tests never depend on the user's git, shell or tmux config.

---

## Portability rules

devws runs on macOS and Linux. The first three rules are from `CLAUDE.md`;
the last is one `check.sh` follows itself:

| Rule | Why |
| --- | --- |
| No GNU-only flags (`sed -i`, `date -d` without a BSD fallback) | macOS ships BSD tools |
| No `/proc` or `XDG_*` without a macOS path | macOS has neither |
| Compare paths by their real form (`pwd -P`) | macOS `/var` is a link to `/private/var`, and `$TMPDIR` ends in `/` |
| Only what macOS's bash 3.2 has | `check.sh` runs suites in batches because bash 3.2 has no `wait -n` |

---

## Practical guides

### How to run everything before a merge

```bash
scripts/check.sh            # everything: a few minutes
scripts/check.sh --quick    # syntax and the fast suites
DEVWS_CHECK_JOBS=2 scripts/check.sh   # fewer suites at once on a loaded machine
```

It must print `All checks passed.` A suite that fails on `main` is fixed
before anything else merges: a red baseline hides new failures.

### How to run one test

```bash
cd agentic
cargo test the_leader_knows_its_tools          # every test whose name contains this
cargo test board_view::tests::                  # one module's tests
cargo test --test flow                          # only the integration tests
cargo fmt --check && cargo clippy --all-targets -- -D warnings
scripts/test_agent_limits.sh                    # one shell suite, from the repo root
```

### How to run the Docker tests

They need a local image and rootless Docker, so they are `#[ignore]`:

```bash
cd agentic
DEVAGENTICS_TEST_IMAGE=sha256:<id> cargo test -- --ignored reviewed_source
```

### How to test a new refusal

1. Build the state that breaks the rule with `board::tests::started` or the
   module's own `fixture()`.
1. Call the tool and take `unwrap_err().to_string()`.
1. Assert the words that name the item and the fix, not the whole message.
1. Make the state valid and call again: it must pass.

### How to test a board screen

Build a `Board` with `board()` in `board_view_tests.rs`, change the fields
the case needs, and assert on `entries(&board, View::…, …)` or on the text of
`header(…)`. No terminal is needed.

---

## References

| File | Responsibility |
| --- | --- |
| [`../../scripts/check.sh`](../../scripts/check.sh) | The merge gate: syntax, Rust, every suite |
| [`../Cargo.toml`](../Cargo.toml) | The crate, its Rust version and its test dependency (`tempfile`) |
| [`../src/devws.rs`](../src/devws.rs) | The `Devws` trait and `FakeDevws` |
| [`../src/memory.rs`](../src/memory.rs) | `Recording`, the in-memory notes |
| [`../src/board_view_tests.rs`](../src/board_view_tests.rs) | The board view tests |
| [`../tests/flow.rs`](../tests/flow.rs) | A whole task through the real binary |
| [`../src/providers/mod.rs`](../src/providers/mod.rs) | The pairing test with devws's modules |
| [`../../CLAUDE.md`](../../CLAUDE.md) | The project's rules: TDD, portability, the merge gate |
| [`KNOWN_LIMITS.md`](KNOWN_LIMITS.md) | What the tests do not cover |
