# Reference: Configuration

Every setting devAgentics reads: the task's `task.toml`, the switches kept in
a task's state, role files, `opencode.toml`, and environment variables. The
devws settings that change how agents run are at the end; the rest of devws's
settings are in [`../../docs/guide/configuration.md`](../../docs/guide/configuration.md).

Where each kind of setting lives:

| Setting | File | Changed with |
| --- | --- | --- |
| A task's limits, repos, lanes, checks | `~/.devagentics/tasks/<id>/task.toml` | Editing the file; the leader's tools (`add_lane`, `add_repo`, `configure_checks`); `devagentics task routing` |
| A task's switches | `~/.devagentics/tasks/<id>/state.json` | `devagentics task …` commands, the board |
| Roles | `.devws/roles/<role>.md`, `~/.devagentics/roles/<role>.md`, built in | Editing the file; `devagentics role set` |
| OpenCode switches | `~/.devagentics/opencode.toml` | `devagentics opencode`, the devws menu's OpenCode screen |
| Environment | The shell | `export` |
| devws agent settings | `config/tmuxinator/.env` | Editing the file; the devws menu |

---

## task.toml

`TaskConfig` in `task.rs`. `devagentics task start` writes it; a missing key
takes its default when read. Edit it while no board runs for the task, or
expect the dispatcher to read the new value on its next pass.

| Key | Default | Meaning |
| --- | --- | --- |
| `id` | the branch as a slug (`feat/login` is `feat-login`), made unique (`-2`) | The task's id and folder name |
| `branch` | the worktree's branch | The task branch, where accepted work merges |
| `workspace` | the folder's devws session (`dev-<folder>`) | The devws session of the leader's workspace |
| `max_agents` | `3` in a new task; `6` when the key is missing | Writers running at once, and as many read-only agents, counted apart |
| `max_attempts` | `5` | Orders (and reviews asking for changes) a step gets. When used, devAgentics waits and gives one more; `devagentics task attempts` raises it for one step |
| `max_seats` | `2` | Writers one lane may have at once, each in a seat of its own |
| `idle_close_minutes` | `30` | Minutes an agent may have nothing open before the dispatcher closes it; `0` keeps every agent until the leader stops it |
| `routing` | `on` | `on` routes items by risk (light items need no reviewer); `off` gives every item the standard process. Set with `devagentics task routing` |
| `references_port` | none | Old: read so an old file still loads, never written. The devws page has one port for the machine (`DEVAGENTICS_WEB_PORT`) |

### [host]

`host`: `HostLimits` in `host_load.rs`. When the machine counts as too busy, new
agents wait (`host_load::busy_now`). `DEVAGENTICS_HOST_CHECK=off` turns the
check off.

| Key | Default | Meaning |
| --- | --- | --- |
| `load_per_cpu` | `1.5` | The 1-minute load average per CPU above which new agents wait |
| `memory_free_percent` | `10.0` | The share of memory, in per cent, below which new agents wait |

### [budget]

`budget`: `Budget` in `task.rs`. Nothing is limited by default, and the table is left
out of the file while it is empty. At 80% of a limit the leader is told; at
the limit the task pauses. Raise the limit and run `devagentics task resume`,
or stop.

| Key | Default | Meaning |
| --- | --- | --- |
| `max_tokens` | none | Tokens every model of the team processed (input, output and cache), as the panes report them: an estimate |
| `max_hours` | none | Hours since the task started |

### [[repos]]

`repos`: `Repo` in `task.rs`. The first repo is the one the task was started in; the
leader adds others with `add_repo`.

| Key | Default | Meaning |
| --- | --- | --- |
| `name` | required | The repo's name |
| `worktree` | required | The task branch's worktree of the repo |
| `check` | none | Legacy tasks: the host command that decides a step is done. A repo with named checks may not have one |

### [[lanes]]

`lanes`: `Lane` in `task.rs`. An area of a repo with its own worktree on its own
branch off the task's. The leader adds lanes with `add_lane`
(`lanes::add`).

| Key | Default | Meaning |
| --- | --- | --- |
| `name` | required | The lane's name (`back`, `front`, `docs`) |
| `repo` | required | The repo it belongs to |
| `globs` | required | The lane's files, from the repo's root. Lanes never share files |
| `branch` | required | Its branch (`lanes/<name>`) |
| `worktree` | required | Its worktree |

### [check_profiles.<repo>]

`check_profiles`: `RepositoryChecks` in `check_profiles.rs`, one table per repo name. Set by
the leader's `configure_checks`, validated by `check_profiles::configure`.
Every key is optional; unknown keys are refused.

| Key | Default | Meaning |
| --- | --- | --- |
| `selected` | `[]` | The profiles an order's checks run, at most 32. Reviewed execution needs at least one |
| `candidate` | `[]` | Profiles run on each merge candidate before its review: a fast build and smoke set |
| `system` | `[]` | Profiles that start the application and test it in one container; every milestone that covers this repo runs them, nothing earlier |
| `environments.<name>.values` | `{}` | Variables set for a check, by name |
| `environments.<name>.sources` | `{}` | Child variable to a parent secret variable, chosen explicitly; a variable may not be in both maps |
| `checks.<profile>` | `{}` | The named checks (below). Names are 1 to 64 letters, digits, `-` or `_` |
| `lanes.<lane>.<profile>` | `{}` | A lane's own command for a profile name: in that lane it replaces the repo's |

A profile (`Profile`):

| Key | Default | Meaning |
| --- | --- | --- |
| `command` | required | The shell command, run in the runner's container |
| `environment` | required | The name of an entry in `environments` |
| `timeout_seconds` | `900` | The longest it may run; must be positive |
| `requires` | `[]` | Preflight commands run before `command`, at most 32 |
| `test_evidence` | `false` | Require the JSON test counts at `DEVAGENTICS_RESULT` |

`DEVAGENTICS_RESULT` is reserved: an environment may not set it.

---

## Task switches

Commands that change one task. Except `routing`, which is in `task.toml`,
they are kept in `state.json` (`State` in `state.rs`).

| Command | State field | Default | What it does |
| --- | --- | --- | --- |
| `devagentics task codex-reviewers <task> on\|off` | `codex_reviewers` | off | Lets Codex run the read-only code reviewers. Its shell can still read host files |
| `devagentics task codex-team <task> on\|off` | `codex_team` | off | Puts the whole reviewed team, leader included, on Codex; turns `codex_reviewers` on too. Restart the leader to move it |
| `devagentics task slices <task> on\|off` | `validated_slices` | on for a new reviewed plan; off for a task carrying on a plan from history, and for legacy tasks | Work in slices you check (on), or in milestones (off) |
| `devagentics task leader-cli <task> on\|off` | `leader_cli` | off | A reviewed leader reads status with `devagentics leader-read` when its program is verified to keep its shell to that command; otherwise it stays on MCP |
| `devagentics task routing <task> on\|off` | `routing` in `task.toml` | on | Risk routing, as above |
| `devagentics task graph <task> on\|off` | `graph_enabled` | off | The code graph (Graphify) for the leader and workers. `on` fails when Graphify does not run |
| `devagentics task compact-at <task> <10-90>\|off` | `compact_at` | off | Claude and Codex agents compact at that share of the model's context: managed workers from their next turn, the leader and panel agents when they start again |
| `devagentics task attempts <task> <step> <limit>` | the step's limit | `max_attempts` | Lets one step have `limit` attempts in all, and waives its diagnosis once |

Other switches you set on the board, kept in `state.json`:

| State field | What it holds |
| --- | --- |
| `disabled_accounts` | Accounts turned off for the whole task |
| `disabled_group_accounts` | Accounts turned off for one group (leader, seniors, floor) |
| `group_models` | The model picked for a group on an account; it replaces the role's |
| `paused` | `devagentics task pause` and `resume` |

---

## Role files

A role is a Markdown file: TOML settings between `+++` lines, then the
agent's instructions (`roles::parse`). A repo's `.devws/roles/` wins over
`~/.devagentics/roles/`, which wins over the built-in roles.

| Key | Default | Meaning |
| --- | --- | --- |
| `agent` | required | The devws account (a `DEVWS_AGENTS` name: `claude`, `codex`, `claude_work`…) |
| `model` | the program's default | The model |
| `effort` | the program's default | The reasoning effort; `devagentics role choices <role> effort` lists the values |
| `writes` | `false` | Whether the role changes the repo |
| `group` | `cto` for `leader`, `floor` if it writes, else `senior` | Where it sits. A senior that writes is refused unless it is `expert`; a floor role must write |
| `sandbox` | the program's | Codex's sandbox (`workspace-write`, `read-only`) |
| `approvals` | the program's | Claude's permission mode, Codex's `-a`, Antigravity's `--mode`; `auto` works without asking you |
| `description` | none | The board's one line for the role |
| `references` | `false` | The role shows you design references and plans only from the ones you approve |
| `[fallback]` | the program's default fallback | Another program for the same role: `agent`, `model`, `effort`, `approvals`, `sandbox` |
| `[[alternatives]]` | none | More programs, tried in order, with the same keys as `[fallback]`. The leader may not have any |

Unknown keys are refused. `devagentics role set` changes `model`, `effort`
and `approvals` in the file.

---

## opencode.toml

`OpencodeSettings` in `opencode.rs`, at `~/.devagentics/opencode.toml`. No
file means everything is off. Unknown keys are refused.

| Key | Default | Meaning |
| --- | --- | --- |
| `enabled` | `false` | The global switch. While off, OpenCode runs no agent, whatever the groups say |
| `account` | `opencode` | The devws account that runs OpenCode |
| `[floor]` `enabled`, `model` | off, none | The floor's switch and its `provider/model` |
| `[senior]` `enabled`, `model` | off, none | The seniors' switch and model |
| `[leader]` `enabled`, `model` | off, none | A reviewed leader's last resort, when its own program and fallback have both used their limits |

A group never runs on a model nobody picked.

---

## Environment variables

Every `DEVAGENTICS_*` variable in `agentic/src` and `config/`. Internal ones
are set by devAgentics itself, inside the runner's container, or by tests;
you do not set them.

| Variable | Default | Kind | Meaning |
| --- | --- | --- | --- |
| `DEVAGENTICS_HOME` | `~/.devagentics` | user | Where tasks, roles and `opencode.toml` are (`home.rs`). devws's scripts read it too |
| `DEVAGENTICS_DEVWS` | `devws` | user, tests | The devws command (`CommandDevws::from_env`) |
| `DEVAGENTICS_TMUX` | `tmux` | user, tests | The tmux command, for pane markers, board view requests and image popups |
| `DEVAGENTICS_GH` | `gh` | user, tests | The GitHub CLI used to open pull requests (`prs::gh_command`) |
| `DEVAGENTICS_AI_MEMORY` | `ai-memory` | user, tests | The ai-memory command (`memory.rs`) |
| `DEVAGENTICS_GRAPHIFY` | `~/.local/share/devagentics/graphify/bin/graphify` | user | The Graphify program for the code graph (`graph::Graphify::from_env`) |
| `DEVAGENTICS_CHECK_TIMEOUT` | `900` (15 minutes) | user | Seconds a check run may take when started by `devagentics check run`, a legacy `devagentics report` or pairing (`orders::check_timeout`) |
| `DEVAGENTICS_HOST_CHECK` | on | user | `off` stops new agents from waiting on a busy machine (`host_load::busy_now`) |
| `DEVAGENTICS_WEB_PORT` | `13100` | user | The devws page's port (`web::port`) |
| `DEVAGENTICS_PROGRAM_<NAME>` | the program's name | tests | The binary whose `--version` is read for a program, e.g. `DEVAGENTICS_PROGRAM_CLAUDE` (`Devws::program_version`). The code builds the name from the prefix `DEVAGENTICS_PROGRAM_` (`DEVAGENTICS_PROGRAM`) and the program's name |
| `DEVAGENTICS_RESULT` | `/artifacts/result.json` | internal | Set in the check container: where a check with `test_evidence` writes its JSON test counts. Reserved |
| `DEVAGENTICS_TARGETS` | the order's `targets` | internal | Set in the check container: the files and folders the order's checks focus on; empty means everywhere |
| `DEVAGENTICS_SCRATCH` | `/scratch` | internal | Set in the runner's container: a scratch folder mounted there |
| `DEVAGENTICS_TEST_IMAGE` | none | tests | A local Docker image id for the runner's Docker tests (`runner.rs`) |
| `DEVAGENTICS_NONEXISTENT_TEST_SECRET` | none | tests | Prefix of a secret name a test expects to be missing (`DEVAGENTICS_NONEXISTENT_TEST_SECRET_`, as in `DEVAGENTICS_NONEXISTENT_TEST_SECRET_3719`, `check_profiles.rs`); never set it |

Other variables devAgentics sets or reads:

| Variable | Kind | Meaning |
| --- | --- | --- |
| `DEVWS_AGENT_MODULE` | internal | Set by `agent_runner.sh` for a reviewed OpenCode leader: the module's folder, where its plugin is |
| `DEVWS_OPENCODE_DB` | internal | Set for an OpenCode leader: its isolated database, for devws's plugin |
| `TMUX_PANE` | read | The pane an agent command (`report`, `ask`, `answer`, `plan`) runs in, which names its task |

---

## devws settings that affect agents

In `config/tmuxinator/.env`. [`../../docs/guide/configuration.md`](../../docs/guide/configuration.md)
lists every devws setting.

| Setting | Default | Meaning for a team |
| --- | --- | --- |
| `DEVWS_AGENTS` | `claude codex` | The accounts devws offers, in order. A role's `agent` names one of them |
| `DEVWS_AGENT_<name>` | none | `"<kind> <folder>"`: the program the account runs and its config folder, e.g. `DEVWS_AGENT_work="claude ~/.claude-work"` |
| `DEVWS_DEFAULT_AGENT` | the first agent | The agent of a plain workspace when none is chosen; a team's leader comes from its role or `--leader` |
| `DEVWS_AGENT_LIMITS` | `on` | Every agent pane runs inside resource limits; `off` runs them as any program |
| `DEVWS_AGENT_MEMORY` | a quarter of the RAM | Linux: each agent's `MemoryHigh` |
| `DEVWS_AGENTS_MEMORY` | three quarters of the RAM | Linux: all agents together, `MemoryMax` of `devws-agents.slice` |
| `DEVWS_AGENT_CPU_WEIGHT` | `50` | Linux: each agent's `CPUWeight` |
| `DEVWS_AGENT_CPU` | none | Linux: a hard CPU cap per agent (`200%`), `CPUQuota` |
| `DEVWS_AGENT_NICE` | `10` | macOS, and Linux without a systemd user session: the agents' lower priority |
| `DEVWS_AGENTIC_COMMAND` | `devagentics` | The program `devws agentic` runs |
| `DEVWS_TEAM_GROUP_SIZE` | `4` | Agents in one group workspace before the next opens |

`DEVWS_IN_LIMITS` and `DEVWS_AGENT` are internal: `agent_runner.sh` sets
them.

---

## Practical guides

### How to let a task run more agents

Raise `max_agents` in `~/.devagentics/tasks/<task>/task.toml`. A busy
machine still holds new agents back: raise `[host]` `load_per_cpu`, lower
`memory_free_percent`, or set `DEVAGENTICS_HOST_CHECK=off`.

### How to cap what a team spends

```toml
[budget]
max_hours = 8.0
```

`max_tokens` caps the team's tokens the same way. At the limit the task
pauses; raise it and run `devagentics task resume <task>`.

### How to put the floor on OpenCode

```bash
devagentics opencode switch global on
devagentics opencode switch floor on
devagentics opencode model floor opencode/<model>   # from `opencode models`
devagentics opencode show
```

### How to change a role's model

```bash
devagentics role choices executor model
devagentics role set executor --model claude-sonnet-5-5
```

Agents started from then on use it; running ones keep theirs.

---

## References

| File | Responsibility |
| --- | --- |
| [`../src/task.rs`](../src/task.rs) | `TaskConfig`, `Budget`, `Lane`, `Repo` |
| [`../src/host_load.rs`](../src/host_load.rs) | `[host]` and the busy check |
| [`../src/check_profiles.rs`](../src/check_profiles.rs) | `[check_profiles]` and their validation |
| [`../src/state.rs`](../src/state.rs) | The switches kept in the task state |
| [`../src/main.rs`](../src/main.rs) | The `task` switch commands |
| [`../src/roles.rs`](../src/roles.rs) | Role files and their keys |
| [`../src/opencode.rs`](../src/opencode.rs) | `opencode.toml` |
| [`../src/home.rs`](../src/home.rs) | `DEVAGENTICS_HOME` |
| [`../../config/tmuxinator/agent_limits.sh`](../../config/tmuxinator/agent_limits.sh) | The agents' resource limits |
| [`../../docs/guide/configuration.md`](../../docs/guide/configuration.md) | Every devws setting |
| [`CLI.md`](CLI.md) | Every command |
| [`INTEGRATION.md`](INTEGRATION.md) | How the settings reach devws and the programs |
