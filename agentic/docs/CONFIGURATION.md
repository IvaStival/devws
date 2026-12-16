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
| `workspace` | the team's devws session (`dev-<folder>-team`, beside the folder's own `dev-<folder>`) | The devws session of the leader's workspace; a task that names the folder's workspace moves to the team's when it is next opened |
| `max_agents` | `3` | Writers running at once, and as many read-only agents, counted apart |
| `max_attempts` | `5` | Orders (and reviews asking for changes) a step gets. When used, devAgentics waits and gives one more; `devagentics task attempts` raises it for one step |
| `max_seats` | `2` | Writers one lane may have at once, each in a seat of its own |
| `idle_close_minutes` | `30` | Minutes an agent may have nothing open before the dispatcher closes it; `0` keeps every agent until the leader stops it |
| `router` | see [router] | What code settles before the leader is woken |
| `reviews` | see [reviews] | How long a reviewer may stay quiet on a pending review |
| `routing` | `on` | `on` routes items by risk (light items need no reviewer); `off` gives every item the standard process. Set with `devagentics task routing` |
| `references_port` | none | Old: read so an old file still loads, never written. The devws page has one port for the machine (`DEVAGENTICS_WEB_PORT`) |

Here is a complete `task.toml` for a task over two repos, `app-api` and
`app-web`, built from a real one with the names replaced, in the order
devAgentics writes it. Its first half holds the task's limits and the checks
of one repo (`app-web` has a `[check_profiles.app-web]` table like it):

```toml
id = "main"                     # the folder ~/.devagentics/tasks/main
branch = "main"                 # accepted work merges here
workspace = "dev-app-api-main-team"  # the leader's devws session
max_agents = 3                  # writers at once (and as many readers)
max_attempts = 5                # orders a step gets before you are asked
max_seats = 2                   # writers per lane at once
idle_close_minutes = 30         # close an agent idle this long
routing = "on"                  # light items need no reviewer

[host]                          # new agents wait past these
load_per_cpu = 1.5
memory_free_percent = 10.0

[check_profiles.app-api]
selected = ["test"]             # every order runs these
candidate = ["test"]            # each merge candidate runs these
[check_profiles.app-api.environments.default.values]
[check_profiles.app-api.environments.default.sources]
[check_profiles.app-api.checks.test]
command = 'php artisan test'
environment = "default"
timeout_seconds = 600
```

Its second half holds the repos, a lane in each, and the budget:

```toml
[[repos]]
name = "app-api"                # the repo the task started in
worktree = "~/.devws/you/app-api/app-api-main"
[[repos]]
name = "app-web"                # added by the leader with add_repo
worktree = "~/.devws/you/app-web/app-web-main"

[[lanes]]
name = "back"
repo = "app-api"
globs = ["app/**", "routes/**", "tests/**", "composer.json"]
branch = "main--back"
worktree = "~/.devagentics/tasks/main/lanes/back"
[[lanes]]
name = "front"
repo = "app-web"
globs = ["src/**", "test/**", "package.json"]
branch = "main--front"
worktree = "~/.devagentics/tasks/main/lanes/front"

[budget]                        # pause the task at either limit
max_hours = 8.0
```

A lane's own command for a profile goes under
`[check_profiles.<repo>.lanes.<lane>.<profile>]`; see
[`RUNNER_AND_CHECKS.md`](RUNNER_AND_CHECKS.md) for one.

### [host]

`host`: `HostLimits` in `host_load.rs`. When the machine counts as too busy, new
agents wait (`host_load::busy_now`). `DEVAGENTICS_HOST_CHECK=off` turns the
check off.

| Key | Default | Meaning |
| --- | --- | --- |
| `load_per_cpu` | `1.5` | The 1-minute load average per CPU above which new agents wait |
| `memory_free_percent` | `10.0` | The share of memory, in per cent, below which new agents wait |

### [router]

`router`: `Settings` in `router.rs`. The table is left out of the file while
it holds the defaults. See [`DISPATCHER.md`](DISPATCHER.md#the-router-which-messages-wake-it-and-when).
`DEVAGENTICS_ROUTER=off` turns it off on the machine.

| Key | Default | Meaning |
| --- | --- | --- |
| `enabled` | `true` | `false`: every message wakes the leader at once, and nothing is routed |
| `settle_seconds` | `30` | How long the newest message waits for others before the leader is woken (never more than 120 seconds for the oldest) |
| `auto_review` | `true` | A writer's report whose checks passed goes to an idle code-reviewer without the leader |
| `auto_accept` | `false` | An approval with no blocking finding, no second opinion advised and no question from the reviewer is accepted without the leader |

### [reviews]

`reviews`: `Settings` in `reviews.rs`. The table is left out of the file
while it holds the defaults. See
[`REVIEW_AND_MERGE.md`](REVIEW_AND_MERGE.md#quiet-reviewers-and-abandoned-reviews).

| Key | Default | Meaning |
| --- | --- | --- |
| `nudge_minutes` | `20` | Minutes without a turn before a reviewer is reminded of its pending review, once; `0` is off |
| `reassign_minutes` | `40` | Minutes without a turn before the review moves to another idle reviewer; `0` is off. A lost or stopped reviewer's review moves at once whatever this says |
| `carry_over` | `false` | `true`: an approval stands for a new merge candidate when only the base moved: the same change, no file in common with what the branch changed, and the candidate checks pass. Needs candidate check profiles. See [`REVIEW_AND_MERGE.md`](REVIEW_AND_MERGE.md#approval-carry-over-on-a-moved-base) |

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

### [[reference_repos]]

`reference_repos`: `ReferenceRepo` in `reference_repos.rs`. Other projects the
team reads and never writes, added with `devagentics task reference <task>
add` or the leader's `add_reference_repo`. Only committed objects are read,
under the built-in rules (never secrets, data or protected paths).

| Key | Default | Meaning |
| --- | --- | --- |
| `name` | required | What the read tools take as `repo` |
| `source` | required | The git directory read: the folder's own, or a bare clone in the task's `reference-repos/` |
| `branch` | required | The branch read, at its latest commit |
| `url` | none | Where a clone comes from; it is fetched again when read and over 5 minutes old |

Nothing is configured for the other teams: every task of the same
devAgentics home is one (`reference_repos::teams`). Their leaders message
each other (`message_team`) and read each other's repos as `<team>/<repo>`
at the task branch.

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

Each command prints one line saying what changed (the texts in `main.rs`,
`TaskAction`):

```text
$ devagentics task codex-reviewers main on
Code reviewers started from now on may run on Codex (read-only).
$ devagentics task codex-team main off
Writers and the leader run on Claude from now on; reviewers stay as codex-reviewers says.
$ devagentics task slices main on
Validated slices are on: the leader plans the remaining work as slices you check.
$ devagentics task leader-cli main on
Leader CLI enabled. Reopen the leader to refresh its instructions.
$ devagentics task routing main off
Risk routing is off: every item gets the standard process.
$ devagentics task graph main on
The code graph is on: the leader and workers can ask it (graph).
$ devagentics task compact-at main 70
Claude and Codex agents compact at 70% of their context: managed workers from their next turn, the leader after `devagentics leader restart main`.
$ devagentics task attempts main back-auth 8
Step back-auth may have 8 attempts in all.
```

The other way round: `codex-reviewers … off` prints "Code reviewers started
from now on run on Claude.", `codex-team … on` "The team runs on Codex from
now on: agents started from now, and the leader once restarted.", `slices …
off` "Validated slices are off: milestones work as before.", `routing … on`
"Risk routing is on: light items need no reviewer.", `graph … off` "The code
graph is off.", and `compact-at … off` "Each program compacts when it decides
again." `leader-cli … on` fails on a legacy task: "leader CLI requires a
reviewed task".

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

This is the front matter of a real senior role,
`~/.devagentics/roles/ui-designer.md`, with a `[fallback]` added to show
where it goes; the instructions follow the second `+++`:

```text
+++
description = "Senior: designs the interface and plans its front-end build for hammer-codex"
agent = "codex"
model = "gpt-6.1-sol"
effort = "medium"
group = "senior"
approvals = "never"

[fallback]
agent = "claude"
model = "claude-opus-5-5"
effort = "high"
+++
You are the interface designer on an agent team, a senior. …
```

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

An `opencode.toml` that puts the floor on OpenCode and keeps the seniors and
the leader off (illustrative; the model is a placeholder):

```toml
enabled = true
account = "opencode"

[floor]
enabled = true
model = "opencode/<model>"

[senior]
enabled = false

[leader]
enabled = false
```

`devagentics opencode show` then prints one tab-separated line per switch
(`OpencodeSettings::describe`); with no file at all it prints:

```text
global	off
floor	off	-
senior	off	-
leader	off	-
account	opencode
```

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
| `DEVAGENTICS_ROUTER` | on | user | `off` turns the leader router off on this machine: every message wakes the leader at once (`router::Settings::is_on`) |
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
