# Configuration

devws reads its settings from `config/tmuxinator/.env` in the checkout
(linked as `~/.tmuxinator/.env`). Edit it, then start a new workspace or
run `devws reload`; the menu's **Register agent** and **Remove agent** edit
the agent lines for you.

## Settings

| Setting | Default | What it does |
| ------- | ------- | ------------ |
| `DEVWS_AGENTS` | `claude codex` | The agents devws offers, in the header's order. Each name is a program in a folder ([Agents](agents.md)) |
| `DEVWS_AGENT_<name>` | — | `"<claude, codex, opencode or antigravity> <folder>"` for an agent that is not plain `claude` or `codex`, e.g. `DEVWS_AGENT_work="claude ~/.claude-work"` |
| `DEVWS_DEFAULT_AGENT` | the first agent | The agent when none is chosen |
| `DEVWS_AGENT_LIMITS` | `on` | Every agent (and every program an agent team's worker panel starts) runs inside resource limits; `off` runs them as any program. `devws agent resources` shows what applies |
| `DEVWS_AGENT_MEMORY` | a quarter of the RAM | Linux: the memory each agent is held at (`MemoryHigh` of its scope in `devws-agents.slice`): past it the kernel reclaims and slows it, never kills it. `2G`, `1500M` |
| `DEVWS_AGENTS_MEMORY` | three quarters of the RAM | Linux: all agents together, a hard cap (`MemoryMax` of `devws-agents.slice`) |
| `DEVWS_AGENT_CPU_WEIGHT` | `50` | Linux: each agent's CPU weight (`CPUWeight`; your own programs weigh 100), so the editor and terminal win when the machine is busy |
| `DEVWS_AGENT_CPU` | none | Linux: a hard CPU cap per agent, `200%` for two cores (`CPUQuota`) |
| `DEVWS_AGENT_NICE` | `10` | macOS (and Linux without a systemd user session): agents run at this lower priority; macOS adds the utility QoS clamp. macOS has no memory cap: new agents of a team wait while memory is short |
| `DEVWS_PROBE_SECONDS` | `180` | The longest a new account's test turn may take when it is checked ([Agents](agents.md)) |
| `DEVWS_EDITORS` | `nvim vim code zed` | The editors devws offers |
| `DEVWS_DEFAULT_EDITOR` | the first editor | The editor when none is chosen |
| `DEVWS_HOME` | `~/.devws` | Where GitHub workspaces live: a hidden clone per repo and a folder per branch ([Workspaces](workspaces.md)) |
| `DEVWS_PROJECTS` | `~/Projects` | Where your own checkouts are: a repo's first GitHub workspace offers to import their untracked files (`.env`…) |
| `DEVWS_CLONE_BASE` | GitHub, as gh is set up | The address repos are cloned from, for GitHub Enterprise |
| `DEVWS_JUNGLEFORGE` | `~/.devws/jungleforge`, else `~/Projects/jungleforge` | The checkout the JungleForge tab uses to run branches. Defaults to the first of those paths that exists. See [JungleForge](app.md) |
| `DEVWS_AGENTIC_COMMAND` | `devagentics` | The program that runs an [agent team](agentic.md): `devws agentic` asks it for the task and its log |
| `DEVWS_TEAM_GROUP_SIZE` | `4` | How many agents an [agent team](agentic.md)'s group workspace holds before the next one opens (`Floor 2`) |
| `DEVWS_JUNGLEFORGE_REPO` | `https://github.com/IvaStival/jungleForge.git` | The repo **Set up JungleForge** clones. Set it to use your own fork |
| `DEVWS_AUTO_RESTORE` | `1` | `0`: the first `devws` after a restart does not reopen the saved workspaces (`devws restore` still does) |
| `DEVWS_RESTORE_DOCKER_WAIT` | `300` | Seconds the restore's background retry waits for Docker for the [agent teams](agentic.md#after-a-restart) that wait on it; `0` turns the retry off |
| `DEVWS_SUSPEND_AFTER` | `15` | Minutes a workspace stays unseen, its agent idle or done, before it is paused; `0` never pauses |
| `DEVWS_SEND_SECONDS` | `10` | Seconds a message typed into an agent (a devAgentics delivery or nudge) may take before devws gives up and the sender tries again |
| `DEVWS_NOTIFY` | `1` | macOS notifications: `1` all (an agent team's once when it stops, not after each order), `waiting` only agents that need you, `0` none (agents and jobs) |
| `DEVWS_NTFY_TOPIC` | (none) | Every devws alert also goes to this [ntfy](https://ntfy.sh) topic, for your phone (Linux too). Pick a long, hard-to-guess name: anyone who knows it can read the alerts |
| `DEVWS_NTFY_SERVER` | `https://ntfy.sh` | The ntfy server, for one you run yourself |
| `DEVWS_JOB_NOTIFY_AFTER` | `30` | Seconds a job must run before its success is notified (a failure always is) |
| `DEVWS_JOB_PANEL_AFTER` | `3` | Seconds a job runs before its log panel opens |
| `DEVWS_JOB_PANEL_LINGER` | `5` | Seconds the log panel stays after a success (a failure stays until `q`) |
| `DEVWS_WEATHER_LOCATION` | your IP's | The header's weather place, e.g. `"Lisbon"` |
| `DEVWS_HEADER_PET` | `1` | `0` hides the header's ghost (and saves its CPU) |

These are read from the environment only (the installer, the checks and the pickers), not from `.env`:

| Variable | Default | What it does |
| -------- | ------- | ------------ |
| `DEVWS_DEVDB_SOURCE` | `~/Projects/devdb` if present, otherwise GitHub | Explicit local devdb checkout for installation; a missing explicit path fails rather than choosing another source |
| `DEVWS_CHECK_JOBS` | `4` | How many test suites `scripts/check.sh` runs at once |
| `DEVWS_UI` | `~/.cargo/bin/devws-ui` | The program that draws the menu and the pickers; when it is not there, fzf asks instead |
| `DEVWS_CLAUDE_USAGE_URL` | `https://api.anthropic.com/api/oauth/usage` | Where an [agent team](agentic.md) reads a Claude account's plan limits before it starts an agent (the endpoint Claude Code's `/usage` asks); without an answer it falls back on the status line's reading |

## Where devws keeps things

| Path | What |
| ---- | ---- |
| `~/.devws/` | GitHub workspaces (`DEVWS_HOME`): `<owner>/<repo>/.bare`, a folder per branch, `.shared/`; `jungleforge/` when devws set it up |
| `~/.devws-state/sessions.tsv` | The open workspaces, to restore after a restart |
| `~/.devws-state/recent.tsv` | Folders opened before, with their agent and editor (the start screen) |
| `~/.devws-state/jobs/` | Background jobs and their logs, kept 7 days |
| `~/.devws-backups/` | What the installer replaced, to put back on uninstall |
| `~/.tmuxinator/` | Links to the scripts in `config/tmuxinator/`, made on every `devws` run |
| `~/.local/bin/devws` | The `devws` command, a link to `bin/devws` |

## Where the code is

| Part | Files |
| ---- | ----- |
| The command | `bin/devws`; prompt and `EDITOR` in `shell/devws.zsh` |
| Workspace layout | `config/tmuxinator/dev.yml` |
| Menu | `devws_menu.sh` (tabs and items), `workspace_actions.sh` (what they do), `picker.sh` (the list look) |
| Sidebar | `session_picker.sh` |
| Header | `header_ticker.sh`, `header_layout.sh`, `header_*.sh` |
| GitHub workspaces | `github_workspace.sh`, `github_repo.sh`, `worktree.sh`, `shared_files.sh`, `recent.sh`, `tidy.sh`, `closed_folders.sh` |
| Commit and push | `git_actions.sh` |
| jungleforge | `jungleforge.sh` |
| Background jobs | `job.sh`, `job_panel.sh` |
| Agents | `agent_runner.sh`, `agents.sh`, `register_agent.sh`, `agent_state.sh`, `agent_status.sh`, `jump_agent.sh` |
| Editor link | `editor_open.sh`, `agent_follow_hook.sh`, `follow_mode.sh`, `config/nvim/lua/devws/follow.lua` |
| ai-memory | `memory.sh` |
| Database pane | `open_database.sh`, `database_runner.sh`, `database_url.sh` |
| Restore | `save_state.sh`, `restore_state.sh`; pausing: `suspend_workspace.sh` |
| Keys and pane headers | the end of `config/tmux/tmux.conf` |

The `config/tmuxinator/` files are in the checkout; each is linked into
`~/.tmuxinator`.
