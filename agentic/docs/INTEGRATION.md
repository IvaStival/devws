# Architecture: devws and the AI Programs

devAgentics does not open terminals or start AI programs by itself. devws
does: it opens the workspaces, starts each agent in its pane with the right
account, reads the pane's state and types messages into it. devAgentics asks
for all of that through one Rust trait, `Devws`, and decides only the
arguments each program gets. This page covers that bridge, the devws side
(the scripts and the agent modules), the Rust side (the providers) and the
tests that keep the two sides the same.

---

## Overview

```mermaid
flowchart TB
    accTitle: How devAgentics drives devws and the AI programs
    accDescr: devAgentics code calls the Devws trait. CommandDevws runs devws commands and a few tmux commands. devws runs agent_cli.sh, which opens panels and group workspaces. Every pane starts agent_runner.sh, which re-executes itself inside resource limits, sets the account, then either hands the pane to devagentics worker-panel or opencode-leader, or launches the program through its devws module. The arguments come from the providers in agentic/src/providers.

    code["devAgentics code<br/>team.rs, start.rs, watch.rs, board"]
    providers["Providers<br/>providers/: Kind, Provider, ReviewedAdapter"]
    args["Arguments file<br/>agent_args.rs: NUL-separated, mcp.json"]
    trait["Devws trait<br/>devws.rs: the only caller of devws"]
    command["CommandDevws<br/>DEVAGENTICS_DEVWS, DEVAGENTICS_TMUX"]
    cli["devws agent / open / worktree / usage<br/>agent_cli.sh, agentic.sh, worktree.sh"]
    groups["Group workspaces<br/>team_groups.sh: Seniors, Floor"]
    runner["agent_runner.sh<br/>limits, account, pane markers"]
    panel["devagentics worker-panel<br/>a reviewed worker, one turn per message"]
    leader["devagentics opencode-leader<br/>a reviewed leader on OpenCode"]
    module["Agent module<br/>agents/&lt;n&gt;-&lt;kind&gt;/agent.sh launch"]

    code --> providers
    providers --> args
    code --> trait
    trait --> command
    command --> cli
    cli --> groups
    groups --> runner
    cli --> runner
    args --> runner
    runner -->|"--devagentics-worker"| panel
    runner -->|"--devagentics-leader"| leader
    runner -->|"anything else"| module
```

---

## Why this approach?

| Alternative | Problem | What the design does |
| --- | --- | --- |
| devAgentics drives tmux directly | It would duplicate devws's pane roles, states, account folders and hooks, and drift from them | It asks devws through stable `devws agent` commands, whose output and exit codes are documented in `agent_cli.sh` |
| Call `devws` from wherever it is needed | Every module would need a real devws and tmux to test | One trait, `Devws`; the code above takes `&dyn Devws`, and tests use an in-memory fake |
| `match` on the program name across the code | Adding a program means finding every branch | One `Provider` per program; `Kind::provider` is the only `match` on a `Kind`. The shell side has one module per program, asked through `agent_hook` |
| Give each program its own copy of the rules | Programs differ in flags, sandboxes and approval modes | The provider turns one role (model, effort, approvals, writes) into that program's flags |
| Let a reviewed worker run its program's own tools | A native shell is not an isolation boundary | A reviewed task runs a program only through a locked-down adapter (`ReviewedAdapter`); a program without one is not run there |
| Add a program on one side only | devws offers an agent devAgentics cannot start, or the reverse | A Rust test and a shell suite fail when the two sides list different programs |

---

## The Devws trait

`Devws` in `devws.rs` is the only place devAgentics runs `devws`. Everything
that starts, reads or stops an agent takes a `&dyn Devws`. Most tmux calls go
through it too (pane options and pane roles); the board's view requests and
copy, and the image popups in `terminal_image.rs`, call tmux themselves, with
the same `DEVAGENTICS_TMUX`.

### Methods

| Method | What it does | devws or tmux command |
| --- | --- | --- |
| `memory` | Where the team's notes are kept (ai-memory, or nowhere) | none: `memory::from_env` |
| `agent_kind` | The program an account runs (`claude_work` runs `claude`) | `devws agent kind <agent>` |
| `accounts` | Every account a team may use, and its program, in the registry's order | `devws agent accounts` |
| `ensure_worktree` | The branch's worktree of a repo, made when needed; opens nothing | `devws worktree ensure <repo> <branch>` |
| `open_workspace` | A workspace of its own on a folder, the agent as its main one; returns the session | `devws open --no-attach --task <task> --agent-args <file> <folder> <agent>` |
| `spawn_panel` | A new agent panel in a group of the team (`Seniors`, `Floor`); returns the pane id | `devws agent spawn <session> <agent> --group <group> --folder <dir> --label <text> --agent-args <file>` |
| `restart_agent` | Another agent in an existing agent pane, which keeps its place and role (the leader's handover) | `devws agent run <pane> <agent> --agent-args <file>` |
| `pane_state`, `pane_states` | `working`, `waiting`, `done`, `idle` or `gone` (`PaneState`); several panes in one call, one call each on an older devws | `devws agent state <pane>…` |
| `startup_failure` | A provider's explicit refusal during the opening turn, from the transcript or the startup marker; never from pane text | `tmux display-message` of `@devws_transcript` and `@devws_startup_error` |
| `send` | Types one message; `Delivered`, `Busy(state)` (exit 3) or `Gone` (exit 4) | `devws agent send <pane> -` (text on stdin) |
| `mark` | Sets the agent `waiting` or `done`, as its hooks would | `devws agent mark <pane> <state>` |
| `stop` | Asks the agent to exit, closes the pane if it did not | `devws agent stop <pane>` |
| `interrupt` | Stops one turn without stopping the agent | `devws agent interrupt <pane>` |
| `go` | Shows the agent: its group's workspace, focused on it | `devws agent go <pane>` |
| `peek` | Brings the agent under the board; again sends it back | `devws agent peek <pane>` |
| `limits`, `limits_of` | The per cent of the 5-hour and weekly plan limits an account used (`Limits`); `limits_of` asks several at the same time | `devws agent limits <agent>` |
| `credit` | A prepaid (OpenCode Zen) account's balance and what was spent since (`Credit`) | `devws agent credit <agent>` |
| `account_problem` | Why the account failed devws's check; nothing when it passed or was never checked | `devws agent check-status <agent>` |
| `models` | The models an OpenCode or Antigravity account can run | `devws agent models <agent>` |
| `default_models` | The model each account's program starts with when none is named | `devws agent default-models` |
| `program_version` | What `<program> --version` prints; `DEVAGENTICS_PROGRAM_<NAME>` names another binary | the program itself |
| `usage`, `usages` | What a pane's agent used (`Usage`); informational, never fails the board | `devws agent usage <pane>…` |
| `team_usage` | One team's use from every log, by period, agent and model | `devws usage team <task>` |
| `pane_with_role` | The pane of a workspace with a devws role (`agent`, `team-log`) | `tmux list-panes` of `@devws_role` |
| `set_pane_option` | devAgentics's own markers on a pane (`@devagentics_agent`, `@devws_team`) | `tmux set-option -p` |

These are the commands `CommandDevws` runs to start an executor on the
floor, give it a message and read its state (illustrative: the session,
pane and paths are placeholders):

```text
$ devws agent spawn dev-app-main claude --group Floor --folder ~/.devagentics/tasks/main/lanes/back \
    --label Executor --agent-args ~/.devagentics/tasks/main/agents/executor-7.args
%41
$ printf '%s' "<the order's text>" | devws agent send %41 -
$ echo $?
0                      # 3 and "busy (working)" when it works; 4 when the pane is gone
$ devws agent state %41 %12
working
idle
```

`spawn` prints the new pane id; `state` prints one line per pane, in the
order asked (`CommandDevws::spawn_panel`, `send`, `pane_states`).

A failing `devws open` or `devws agent spawn` that prints a JSON startup
record becomes a typed `StartupFailure` (`CommandDevws::succeed`), so the
dispatcher can move the agent to its next account instead of guessing.

### CommandDevws and the fake

| Type | Where | What it is |
| --- | --- | --- |
| `CommandDevws` | `devws.rs` | The real one. `CommandDevws::from_env` runs `DEVAGENTICS_DEVWS` (default `devws`) and `DEVAGENTICS_TMUX` (default `tmux`), with ai-memory when it is installed. `CommandDevws::new` keeps no notes, so a test never writes to your ai-memory |
| `fake::FakeDevws` | `devws.rs`, test only | A devws in memory: worktrees are folders, panes are counters from `%100`. Builders set kinds, limits, credit, problems, default models, versions, usage and failures (`with_kind`, `with_limits`, `fail_launch`, `fail_startup`…); `calls` and `sent` show what the code asked |

---

## The devws side

### The commands devAgentics uses

`bin/devws` sends `devws agent …` straight to `config/tmuxinator/agent_cli.sh`.
Its header lists every command, its output and its exit codes: they are a
stable interface.

| Command | Script | Used for |
| --- | --- | --- |
| `devws agent spawn`, `run`, `stop`, `interrupt`, `go`, `peek` | `agent_cli.sh`, `team_groups.sh` | Starting, replacing, stopping and showing agent panes |
| `devws agent state`, `send`, `mark` | `agent_cli.sh` | Reading and driving a pane |
| `devws agent kind`, `accounts`, `check-status`, `models`, `default-models` | `agent_cli.sh`, `agents.sh` | The registry and what each account can run |
| `devws agent limits`, `credit`, `usage` | `agent_cli.sh`, the modules | Plan limits, prepaid credit, tokens |
| `devws agent resources` | `agent_cli.sh`, `agent_limits.sh` | What resource limits apply here (not called by devAgentics; for you) |
| `devws open --template agentic` | `bin/devws`, `agentic.yml` | The team's workspace |
| `devws worktree ensure` | `worktree.sh` | A branch's worktree |
| `devws usage team <task>` | `usage_history.sh` | The board's USAGE view |

### devws agentic: the team's workspace

`config/tmuxinator/agentic.sh` is `devws agentic`:

1. With a repo and a branch it runs `devws worktree ensure`; with a folder it
   takes the folder; with nothing it shows the start screen.
1. With more than one account that can lead (the module's `can_lead`), it
   offers them, the one leading now first (`devagentics task leader`).
1. It runs `devagentics task start <folder> [--leader <agent>]`, which prints
   three lines: the task id, the leader's account and the path of its
   arguments file (`start::write_leader_args`).
1. It runs `devws open --no-attach --template agentic --task <task>
   --agent-args <file> --set agentic_command=<program> <folder> <leader>`.
1. It sizes the window to the terminal, adds an editor with `--editor`, and
   switches or attaches to the workspace.

`DEVWS_AGENTIC_COMMAND` replaces `devagentics` (tests). When the program is
missing, `rust_tools.sh install` offers to build it.

`config/tmuxinator/agentic.yml` lays out three panes: the sidebar
(`session_picker.sh`), the leader (`agent_runner.sh <leader> --args-file
<file>`, labelled Leader) and the board (`devagentics board <task>`, pane
role `team-log`, place `anchor`). It sets `@devws_template agentic`, which
the sidebar and restore use to recognize a team.

### Group workspaces

Workers do not share the leader's workspace. `devws agent spawn --group
<name>` goes through `new_panel.sh` to `team_groups.sh open`, which puts the panel in a workspace of
its own for that group (`dev-app-floor`, then `dev-app-floor-2`), four agents
each (`DEVWS_TEAM_GROUP_SIZE`). The group name is `Group::workspace` in
`roles.rs`: `Seniors` or `Floor`.

| Command | What it does |
| --- | --- |
| `team_groups.sh open <session> <group> <folder> [command]` | A new agent panel in the first group workspace with room; prints its pane id |
| `team_groups.sh go <pane>` | Shows the pane in its group's workspace |
| `team_groups.sh peek <pane>` | Brings the pane under the board in the team's workspace; again sends it back |
| `team_groups.sh tidy <session>` | Tiles the agents again, or closes the workspace when none is left (`devws agent stop` runs it) |

A group workspace and its panes carry `@devws_group` and `@devws_team_of`
(the team's workspace), so a pane always finds its way back. devAgentics
marks each agent pane with `@devagentics_agent <id>` and `@devws_team 1`
(`Team::launch` in `team.rs`); the sidebar lists those panes under their
workspace.

### agent_runner.sh: how a pane starts

Every agent pane, the leader's included, runs
`config/tmuxinator/agent_runner.sh <agent> [--extra] [--resume] [--args-file
<file>]`:

| Step | What happens |
| --- | --- |
| 1. Folder | A moved worktree is recovered from `@devws_root`, never guessed |
| 2. Account | `agent_kind` must know the agent; else exit 2 |
| 3. Resource limits | Unless `DEVWS_IN_LIMITS` is set, it sources `agent_limits.sh` and `exec`s itself again inside `agent_limit_wrapper`, with `DEVWS_IN_LIMITS=1`, so it happens once and the pane keeps its process |
| 4. Arguments | It reads the NUL-separated `--args-file` (written by `agent_args::write_args_file`) |
| 5. Account variables | It unsets every module's `account_variables`, then runs the module's `account_env` for the registered folder, and exports `DEVWS_AGENT` |
| 6a. Reviewed worker | First argument `--devagentics-worker`: it marks the pane and `exec`s `<devagentics> worker-panel <task> <agent> --identity <file> [--model <m>]`. No keystrokes ever reach this pane's program |
| 6b. Module prepare | Otherwise the module's `prepare` runs (trust a task folder, install a plugin), the pane role is set (`agent`, or `extra-agent`), and old pane options are cleared (`@devws_model*`, `@devws_transcript`, `@devws_startup_error` and each module's `pane_options`) |
| 6c. Reviewed OpenCode leader | First argument `--devagentics-leader`: it exports `DEVWS_AGENT_MODULE` (the module's folder, for its plugin) and `exec`s `<devagentics> opencode-leader <task> …` |
| 6d. Anything else | The module's `launch` runs the program with devws's editor prompt, hooks and status line, then devAgentics's arguments |
| 7. Failure | A missing program sets `@devws_startup_error` to `provider_unavailable` (exit 127); another failing exit sets `provider_exit` |

`agent_limits.sh` decides the wrapper. On Linux with a systemd user session:
a scope in `devws-agents.slice` with `MemoryHigh` (`DEVWS_AGENT_MEMORY`),
`CPUWeight` (`DEVWS_AGENT_CPU_WEIGHT`), an optional `CPUQuota`
(`DEVWS_AGENT_CPU`) and the slice's `MemoryMax` (`DEVWS_AGENTS_MEMORY`). On
macOS, or Linux without a user session: `nice` (`DEVWS_AGENT_NICE`), plus
`taskpolicy -c utility` on macOS. `DEVWS_AGENT_LIMITS=off` turns it off.
Because the worker panel runs inside these limits, every program its turns
start does too.

This is the chain a pane goes through on macOS, from the first start to the
program (`agent_runner.sh`; the Linux wrapper is `systemd-run --user --scope
--slice=devws-agents.slice -p MemoryHigh=… -p CPUWeight=50 --`):

```text
agent_runner.sh claude --args-file ~/.devagentics/tasks/main/agents/executor-7.args
  # DEVWS_IN_LIMITS unset: re-exec itself inside the wrapper, same pane process
  exec nice -n 10 /usr/sbin/taskpolicy -c utility \
       env DEVWS_IN_LIMITS=1 agent_runner.sh claude --args-file …
    # legacy or panel agent: the module launches the program
    agent_hook claude launch "" agent_editor_prompt.md <arguments from the file>
      claude --settings <devws settings> --append-system-prompt "…" <arguments>
    # reviewed worker (first argument --devagentics-worker) instead:
    exec ~/.cargo/bin/devagentics worker-panel main executor-7 --identity <file>
```

### Agent modules

Each program devws runs is a module: `config/tmuxinator/agents/<n>-<kind>/`.
Its `agent.sh` defines the program's hooks as `<kind>_<hook>` functions and
nothing else at its top level. The number orders the programs (header rows,
the Register agent picker, unregistered programs offered). Files the program
needs sit beside it and find devws's scripts two folders up.

| Module | Program | Its own files |
| --- | --- | --- |
| `10-claude` | `claude` | `limits.sh`, `settings.json` |
| `20-codex` | `codex` | none |
| `30-opencode` | `opencode` | `usage.sh`, `credit.sh`, `menu.sh`, `devws_plugin.js` |
| `40-antigravity` | `agy` | `hook.sh`, `mcp.sh`, `plugin.sh`, `menu.sh` |

`config/tmuxinator/agents.sh` loads every module and answers for them:

| Function | What it does |
| --- | --- |
| `agent_kinds` | The modules' kinds, in folder order |
| `agent_hook <kind> <hook> [args]` | The module's `<kind>_<hook>`, else `default_<hook>` with the kind first; fails when neither exists |
| `agent_defines <kind> <hook>` | Whether the module defines the hook itself |
| `agent_module_dir <kind>` | The module's folder |
| `agent_kind`, `agent_home`, `agent_names`, `agent_entry`, `agent_has_folder` | The registry (below) |
| `agent_task_folder` | The current folder when it is one devAgentics made (under `$DEVAGENTICS_HOME/tasks`) |
| `agent_account_variables` | Every module's account variables, cleared before a launch |

**Required hooks** (`agent_required_hooks`):

| Hook | Answers |
| --- | --- |
| `program` | The command that runs it (`agy` for antigravity) |
| `default_home` | Its account folder when none is registered |
| `launch <resume> <prompt-file> <args…>` | Runs it in the pane with devws's editor prompt, hooks and status line, and devAgentics's arguments |
| `interrupt_keys` | The keys that stop a turn, sent a moment apart (`Escape Escape`) |

These are the four required hooks and two account hooks of the Claude
module, as `agents/10-claude/agent.sh` defines them (the body of `launch`
shortened):

```bash
claude_program() { printf 'claude'; }
claude_default_home() { printf '%s' "$HOME/.claude"; }
claude_account_variables() { printf 'CLAUDE_CONFIG_DIR\n'; }
claude_account_env() { export CLAUDE_CONFIG_DIR="$1"; }
claude_launch() {
  local resume="$1" prompt_file="$2" settings arguments=() extra
  shift 2
  # … merges a --settings argument into devws's settings.json …
  claude ${resume:+--continue} --settings "$settings" \
    --append-system-prompt "$(cat "$prompt_file")" ${arguments[@]+"${arguments[@]}"}
}
claude_interrupt_keys() { printf 'C-c'; }
```

`agent_hook claude program` prints `claude`; `agent_hook claude credit` runs
`default_credit`, because the Claude module doesn't define it.

**Optional hooks** (the defaults in `agents.sh` do nothing or say no):

| Hook | Used by |
| --- | --- |
| `account_variables`, `account_env <home>` | `agent_runner.sh`, `memory.sh`: the variables that point it at an account |
| `prepare <agent>` | `agent_runner.sh`: trust a task folder, install a plugin |
| `pane_options` | `agent_runner.sh`: options it records on its pane, cleared when the pane is reused |
| `default_folders` | `workspace_actions.sh`: the folders offered when registering an account |
| `limits`, `live_limits`, `default_model`, `models`, `credit` | `devws agent limits`, `default-models`, `models`, `credit` |
| `logged_in <agent>`, `probe <agent> <MCP config>` | `register_agent.sh check`: whether the account is logged in, and one short headless turn that counts the tools of `agents/probe_mcp.sh` it sees; 2 when the module cannot tell |
| `status_line_limits`, `status_line_model`, `status_line_extra`, `settings_file` | `agent_statusline.sh` |
| `interrupt_mark`, `interrupt_seen`, `interrupted` | `devws agent interrupt`, `agent_interrupt.sh`: for a program that runs no hook when a turn stops |
| `follow` | `agent_follow_hook.sh`: reads its tool call, prints `<event>`, `<file>`, `<text>` |
| `owns_transcript`, `session`, `usage`, `messages`, `model`, `month`, `log_limits` | `header_tokens.sh`, which they run inside |
| `usage_logs`, or `usage_rows` with `usage_database` | `usage_history.sh` |
| `init_project <project> <template>` | `init_agent.sh` (`agent_init_agents_md` writes AGENTS.md) |
| `memory_client` | `memory.sh`, `register_agent.sh`: its ai-memory client, if any |
| `can_lead` | `agentic.sh`: whether its accounts are offered to lead (OpenCode says no) |
| `team_account` | `devws agent accounts`: whether a team may start agents on it unregistered (OpenCode says no: its own switches decide) |
| `menu_entry`, `screen` | `devws_menu.sh`: its own screen in the Agent tab |
| `commit_command` | `git_actions.sh`: its command for committing |

### The accounts registry

devws's accounts live in `config/tmuxinator/.env`:

| Setting | Meaning |
| --- | --- |
| `DEVWS_AGENTS` | The account names, in order (`claude codex` when unset) |
| `DEVWS_AGENT_<name>` | `"<kind> <folder>"`: the program the account runs and its config folder. A name without an entry that is itself a kind is that kind in its default folder |

`agent_names` lists the `DEVWS_AGENTS` names, then each installed program no
listed name runs, by its bare name. `devws agent accounts` prints `<name>
<kind>` for those a team may use: listed ones, and unlisted ones whose module
allows it (`team_account`). `CommandDevws::accounts` reads that list; roles
name accounts in their `agent` key, and the board's account switches
(`accounts.rs`) turn them on or off per task and group.

---

## The Rust side: providers

`agentic/src/providers/` has one module per program. `Kind` is the stable
id stored in state and roles; `Kind::ALL` lists them; `Kind::provider` is the
only `match` on it; `Kind::parse` and `Kind::name` use the provider's name,
which is also devws's module kind.

### The Provider trait

| Method | Default | What it answers |
| --- | --- | --- |
| `name` | required | Its name: `claude`, `codex`, `opencode`, `antigravity` |
| `arguments(&Launch)` | required | The program's arguments, after devws's own |
| `models`, `efforts`, `approval_modes` | required | The values `devagentics role set` and `role choices` offer; any model may still be typed |
| `floor` | required | The floor's model family and default model on it; `None` keeps the named model |
| `default_fallback` | required | A role's next program when it names none |
| `default_approvals` | required | Its approval mode for a role that names none (board, `task_status`) |
| `sandbox` | `None` | Its sandbox for the role, when devAgentics sets one |
| `can_lead` | `true` | Whether it can lead a legacy task (take the leader's MCP tools on its own command line) |
| `lists_models` | `false` | Whether the board asks devws for the account's models |
| `provider_models` | `false` | Whether its models are named `provider/model` |
| `own_switches` | `false` | Whether `opencode.toml` decides where it runs |
| `prepaid` | `false` | Whether its account is prepaid: none starts once spent |
| `reviewed_worker`, `reviewed_leader` | `None` | The `ReviewedAdapter` a reviewed task runs it with; `None`: a reviewed task does not run it |

`sandbox_label` and `approvals_label` in `providers/mod.rs` give the board's
labels, `provider-managed` or `provider-default` when unknown.

### The four programs

| | Claude (`claude.rs`) | Codex (`codex.rs`) | OpenCode (`opencode.rs`) | Antigravity (`antigravity.rs`) |
| --- | --- | --- | --- | --- |
| First message | First argument | Last argument | `--prompt` | `-i` |
| Model, effort | `--model`, `--effort` | `-m`, `-c model_reasoning_effort=` | `--model`; no effort | `--model`, `--effort` |
| Approvals | `--permission-mode`: the role's, else `auto` for the leader, `acceptEdits` for a writer, `default` | `-a` (default `on-request`); `auto` is `--approve-for-me` | devws's agents `devws-floor` (edits) or `devws-senior` (no edit tools) | `--mode`: the role's, else `accept-edits` for a writer |
| Sandbox | none | `-s workspace-write` or `read-only`, `--add-dir` for the devAgentics home and git data | none | `--add-dir` |
| Own commands | `--allowedTools Bash(devagentics <cmd>:*)` | sandbox and approvals | the devws agent | `--settings` with `command(devagentics <cmd>)` |
| Leader tools | `mcp__devagentics`, `--mcp-config mcp.json` | `-c mcp_servers.devagentics.command/args` | none: cannot lead | `mcp(devws_devagentics/*)`, `--mcp-config` read by devws's plugin |
| Floor model | any Sonnet, else `sonnet` | any Luna, else `gpt-6-luna` | the one picked | any Flash, else `gemini-3.8-flash-medium` |
| Default fallback | Codex Sol, medium, auto | Claude, high, auto | Codex Sol | Codex Sol |
| Reviewed worker | Claude adapter | Codex adapter (needs opt-in) | OpenCode adapter | none |
| Reviewed leader | Claude adapter | Codex adapter (needs `codex-team`) | OpenCode adapter | none |
| Capabilities | | | `lists_models`, `provider_models`, `own_switches`, `prepaid`, `can_lead = false` | `lists_models` |

"Own commands" are `agent_args::OWN_COMMANDS`: `report`, `plan write`, `plan
show`, `ask`, `answer`, which every legacy agent runs without asking.
Codex also gets `-c tui.animations=false`, so a pane in view all day does
not repaint many times a second.

### Launches and arguments

`agent_args.rs` holds what every launch shares:

| Item | What it is |
| --- | --- |
| `Launch` | The role, the program, the first message, the MCP server (leader only) and the writable folders outside the worktree |
| `McpServer` | `<command> mcp <task>`, its JSON file (`mcp.json`) and whether the leader reads with `leader-read` (`--leader-cli-catalog`) |
| `arguments` | The provider's arguments for a `Launch` |
| `add_flags` | Puts extra flags (compaction) where the launch takes them: first for Codex, before the prompt for a reviewed leader, after the prompt for a panel agent |
| `write_args_file` | The file `devws --agent-args` reads: each argument followed by a NUL, so a prompt can hold line breaks |
| `mcp_arguments`, `write_mcp_config` | The leader's MCP server for Claude and Antigravity, with `alwaysLoad` so its tools are there before the first turn |

This is the `mcp.json` a Claude leader gets (`agent_args::write_mcp_config`;
`main` is the task id):

```json
{
  "mcpServers": {
    "devagentics": {
      "alwaysLoad": true,
      "args": ["mcp", "main"],
      "command": "~/.cargo/bin/devagentics"
    }
  }
}
```

Which arguments a pane gets depends on the workflow:

| Pane | Legacy task | Reviewed task |
| --- | --- | --- |
| Leader (`start::write_leader_args`, `leader.args`) | The provider's `arguments` with the MCP server | Claude: `worker_tools::leader_arguments` (MCP tools only). Codex with `codex-team` on: `worker_tools::codex_leader_arguments`. OpenCode: `--devagentics-leader … opencode-leader` |
| Worker (`Team::launch`, `agents/<id>.args`) | The provider's `arguments`; the devAgentics home and git data writable | `--devagentics-worker <devagentics> <task> <id> --identity <file> [--model <m>]`, after `team::reviewed_adapter` allowed the program |

A reviewed Claude leader's `leader.args`, one argument per line here (in
the file each ends with a NUL), the long prompt cut:

```text
--restricted
--tools

--strict-mcp-config
--mcp-config
~/.devagentics/tasks/main/mcp.json
--setting-sources

--no-chrome
--permission-mode
dontAsk
--allowedTools
mcp__devagentics
--model
claude-opus-5-5
--effort
medium
You are the leader of an agent team: its CTO. The user talks to you; …
```

The empty lines are empty arguments: no built-in tools, no setting sources.
A reviewed worker's file (`agents/code-reviewer-1.args`) holds only the
panel's call:

```text
--devagentics-worker
~/.cargo/bin/devagentics
main
code-reviewer-1
--identity
~/.devagentics/tasks/main/workers/code-reviewer-1/identity-<nonce>
```

A reviewed worker's pane runs `devagentics worker-panel`
(`worker_tools::panel`). Each message is one turn of its program, started by
the panel itself: `claude --print` with only the worker MCP server
(`worker_tools::claude_arguments`), `codex exec` for a Codex worker
(`worker_tools::codex_arguments`), or `opencode` in an isolated configuration
(`opencode_worker::configuration`), where every tool but
`devagentics_worker_worker` is denied.

`team::reviewed_adapter` decides which programs a reviewed worker may run:

| Program | Allowed when |
| --- | --- |
| Claude, OpenCode | Always |
| Codex | `devagentics task codex-team <task> on`; or a read-only `code-reviewer` with `codex-reviewers` on (`CodexPolicy::of`) |
| Antigravity | Never: no adapter |

The leader follows `leader::reviewed_leader_allowed`: Claude and OpenCode
always, Codex with `codex-team` on. `leader::refuse_non_leader` refuses a
program that leads no kind of task.

`context_limit::for_pane` adds the compaction flags set by `devagentics task
compact-at`. Claude gets them through `--settings`, merged into devws's own
`settings.json` (a second `--settings` would replace the first); Codex gets
a token limit; OpenCode and Antigravity have no such setting.

### OpenCode switches

OpenCode is switched on by you, for the whole machine, in
`~/.devagentics/opencode.toml` (`OpencodeSettings` in `opencode.rs`), with
`devagentics opencode` or the devws menu's OpenCode screen.

| Function | What it decides |
| --- | --- |
| `OpencodeSettings::load` | No file means everything is off |
| `allows(group)` | The global switch and the group's are both on |
| `candidate(group)` | The account and model a floor or senior agent tries first, when allowed and a model is picked |
| `leader_candidate` | A reviewed leader's last resort, when the global and leader switches are on and a model is picked |
| `describe` | The tab-separated lines `devagentics opencode show` prints; a group on while global is off reads `ignored` |

A reviewed OpenCode leader runs `devagentics opencode-leader`
(`opencode_worker::run_leader`) in an isolated configuration
(`opencode_worker::leader_configuration`) with only the leader's tools, and
the module's `devws_plugin.js` to report the pane's state. The adapter
refuses to start unless it runs on Linux with OpenCode 1.19.6
(`Adapter::verify`). The keys are in [`CONFIGURATION.md`](CONFIGURATION.md).

---

## The pairing tests

| Test | Fails when |
| --- | --- |
| `providers::tests::devws_has_a_module_for_every_provider` | The folders under `config/tmuxinator/agents/` with an `agent.sh` and `Kind::ALL` differ, or are in a different order |
| `providers::tests::every_kind_is_known_by_its_provider_s_name` | `Kind::parse(kind.name())` does not give the kind back |
| `scripts/test_agent_modules.sh` | A module misses a required hook or runs code when loaded; a shared script branches on a program by name; or a new module added alone is not offered, listed, shown in the header, registered and run |
| `scripts/test_antigravity.sh`, `test_opencode_*.sh` | One module's own behavior |
| `scripts/test_agent_cli.sh` | A `devws agent` command's output or exit code changes |
| The compiler | A `Kind` has no provider, or a provider misses a required method |

---

## Practical guides

### How to add an AI program

1. **devws:** add `config/tmuxinator/agents/<n>-<kind>/agent.sh` with the
   four required hooks and the optional ones that apply, plus its own files.
1. **devAgentics:** add `agentic/src/providers/<kind>.rs` implementing
   `Provider`; add a `Kind` variant, its line in `Kind::provider` and its
   place in `Kind::ALL` (the same order as the module numbers).
1. To run it in reviewed tasks, it needs a `ReviewedAdapter` and the panel
   code to drive its turns (`worker_tools.rs`); until then return `None`.
1. Give the module a test like `scripts/test_antigravity.sh`, and run
   `scripts/check.sh`: the pairing tests check the rest.

### How to test code that calls devws

Build a `devws::fake::FakeDevws` with the kinds and readings the test needs,
pass it as `&dyn Devws`, then assert on `calls()` and `sent()`. Never use
`CommandDevws::from_env` in a test: it may reach your ai-memory.

### How to run devAgentics against a test devws

```bash
DEVAGENTICS_DEVWS=/path/to/fake-devws DEVAGENTICS_TMUX=/path/to/fake-tmux \
  DEVAGENTICS_HOME="$(mktemp -d)" devagentics board <task> --once
```

`scripts/test_agentic_cross.sh` does this with stub `devws` and `tmux`
commands.

### How to see why an agent did not start

1. `devws agent check-status <account>`: why the account failed devws's
   check.
1. The pane's `@devws_startup_error` and `@devws_transcript`:
   `tmux show-options -p -t <pane>`.
1. `devws agent resources`: the limits the pane ran in.
1. The task's log: `tail ~/.devagentics/tasks/<task>/log.jsonl`.

---

## References

| File | Responsibility |
| --- | --- |
| [`../src/devws.rs`](../src/devws.rs) | The `Devws` trait, `CommandDevws` and the fake |
| [`../src/providers/mod.rs`](../src/providers/mod.rs) | `Kind`, `Provider`, `ReviewedAdapter`, the pairing test |
| [`../src/providers/claude.rs`](../src/providers/claude.rs) | Claude Code's arguments and settings |
| [`../src/providers/codex.rs`](../src/providers/codex.rs) | Codex's arguments and settings |
| [`../src/providers/opencode.rs`](../src/providers/opencode.rs) | OpenCode's arguments and capabilities |
| [`../src/providers/antigravity.rs`](../src/providers/antigravity.rs) | Antigravity's arguments and settings |
| [`../src/agent_args.rs`](../src/agent_args.rs) | Launches, argument files, the leader's MCP config |
| [`../src/start.rs`](../src/start.rs) | `task start` and the leader's arguments |
| [`../src/team.rs`](../src/team.rs) | Starting agents, `reviewed_adapter`, `CodexPolicy` |
| [`../src/worker_tools.rs`](../src/worker_tools.rs) | The worker panel and each program's turn |
| [`../src/opencode.rs`](../src/opencode.rs) | The OpenCode switches |
| [`../src/opencode_worker.rs`](../src/opencode_worker.rs) | OpenCode's isolated worker and leader |
| [`../src/context_limit.rs`](../src/context_limit.rs) | Compaction flags per program |
| [`../../config/tmuxinator/agents.sh`](../../config/tmuxinator/agents.sh) | Module loading, hooks, defaults, the registry |
| [`../../config/tmuxinator/agent_cli.sh`](../../config/tmuxinator/agent_cli.sh) | The `devws agent` commands |
| [`../../config/tmuxinator/agent_runner.sh`](../../config/tmuxinator/agent_runner.sh) | How every agent pane starts |
| [`../../config/tmuxinator/agent_limits.sh`](../../config/tmuxinator/agent_limits.sh) | Resource limits |
| [`../../config/tmuxinator/agentic.sh`](../../config/tmuxinator/agentic.sh) | `devws agentic` |
| [`../../config/tmuxinator/agentic.yml`](../../config/tmuxinator/agentic.yml) | The team workspace's layout |
| [`../../config/tmuxinator/team_groups.sh`](../../config/tmuxinator/team_groups.sh) | Group workspaces, go and peek |
| [`../../config/tmuxinator/agents/`](../../config/tmuxinator/agents/) | One module per program |
| [`../../scripts/test_agent_modules.sh`](../../scripts/test_agent_modules.sh) | The module rules |
| [`../../docs/guide/configuration.md`](../../docs/guide/configuration.md) | devws's settings |
| [`CONFIGURATION.md`](CONFIGURATION.md) | Every devAgentics setting |
