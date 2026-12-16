//! `devagentics task start <folder>`: what `devws agentic` calls to make the
//! task and get the leader's start-up arguments.

use crate::agent_args::{self, Launch, McpServer};
use crate::devws::Devws;
use crate::home::Home;
use crate::leader;
use crate::log::Kind;
use crate::roles::{Role, Roles};
use crate::task::{Repo, Task, TaskConfig, slug};
use anyhow::{Context, Result, bail};
use std::path::{Path, PathBuf};
use std::process::Command;

/// What `devws agentic` needs: the task, the leader's agent and its arguments.
#[derive(Debug, PartialEq)]
pub struct Started {
    pub id: String,
    pub leader_agent: String,
    pub args_file: PathBuf,
}

fn git(folder: &Path, arguments: &[&str]) -> Result<String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(folder)
        .args(arguments)
        .output()
        .context("running git")?;
    if !output.status.success() {
        bail!(
            "{} is not a git worktree on a branch: {}",
            folder.display(),
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

/// The repo a worktree belongs to: the folder of its checkout, or, for a devws
/// clone (`<owner>/<repo>/.bare`), the repo's own folder.
pub fn repo_name(worktree: &Path) -> Result<String> {
    let common = PathBuf::from(git(
        worktree,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
    )?);
    let root = match common.file_name().and_then(|name| name.to_str()) {
        Some(".bare" | ".git") => common.parent().map(Path::to_path_buf),
        _ => Some(common.clone()),
    };
    root.as_deref()
        .and_then(Path::file_name)
        .map(|name| name.to_string_lossy().into_owned())
        .with_context(|| format!("no repo name for {}", worktree.display()))
}

/// devws names a team's workspace after the folder, with `.` and `:` written
/// as `_`, and `-team`: the folder's own workspace (`dev-<folder>`) can be
/// open beside it.
pub fn team_session_name(folder: &Path) -> String {
    let name = folder
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    format!("dev-{}-team", name.replace(['.', ':'], "_"))
}

/// A task opened before teams had a workspace of their own names the
/// folder's: its leader would be looked for among that workspace's panes, and
/// its agent taken for the leader. It moves to the team's name, unless the
/// team still runs in the old one (moved when it is next opened).
fn move_to_team_workspace(task: &Task, devws: &dyn Devws, folder: &Path) -> Result<()> {
    let mut config = task.config()?;
    let workspace = team_session_name(folder);
    if config.workspace == workspace {
        return Ok(());
    }
    let old = std::mem::replace(&mut config.workspace, workspace.clone());
    if devws.session_template(&old)?.as_deref() == Some("agentic") {
        return task.transaction(|tx| {
            tx.log(
                Kind::Start,
                None,
                None,
                &format!(
                    "the team still runs in {old}: it moves to {workspace} when it is next opened"
                ),
            );
            Ok(())
        });
    }
    task.write_config(&config)?;
    task.transaction(|tx| {
        tx.log(
            Kind::Start,
            None,
            None,
            &format!("the team's workspace is now {workspace}, beside the folder's {old}"),
        );
        Ok(())
    })
}

/// What the leader does first when the team starts.
pub const LEADER_FIRST: &str = "Call task_status. Learn the project first: application_workflow project_overview, then read_file its CLAUDE.md, AGENTS.md and README and the docs they point to, and memory_search the team's knowledge. Then tell the user in one line that you are ready for their goal, and wait.";
/// What the leader does first when the task carries on from the history in
/// its repo (history.rs).
pub const LEADER_CONTINUES: &str = "This task continues from the team history in the repo (.devagentics/history): its accepted steps, approved plan and execution plans are loaded. Call task_status and read the plan. Learn the project first: application_workflow project_overview, then read_file its CLAUDE.md, AGENTS.md and README and the docs they point to, and memory_search the team's knowledge. Then tell the user in one line what is done and what comes next, and wait.";
/// What any other agent does first.
pub const AGENT_FIRST: &str = "Reply with exactly: ready — then wait for your first order.";

/// What an agent is told when it starts: its role, where it is, and what to do
/// first.
pub fn opening(
    role: &Role,
    config: &TaskConfig,
    agent_id: &str,
    repo: &Repo,
    first: &str,
) -> String {
    format!(
        "{}\n\n---\nTask {} on branch {}. You are {agent_id}; your worktree is {}.\n{first}",
        role.instructions,
        config.id,
        config.branch,
        repo.worktree.display()
    )
}

/// Claude Code versions whose permission rules were checked to run only the
/// read command under `dontAsk` (24-11-2026, 2.1.331): `ls`, `;`, `&&`, a
/// newline, `|`, `>`, `2>`, `<`, `$(…)`, backticks and other devagentics
/// commands were refused. Add a version only after that probe passes on it.
const CLAUDE_VERIFIED: &[&str] = &["2.1.331"];
const OPENCODE_VERIFIED: &str = "1.19.6";

/// A `--version` line that passes `confines_leader_reads`, for tests.
#[cfg(test)]
pub fn verified_version(kind: crate::providers::Kind) -> Option<&'static str> {
    match kind {
        crate::providers::Kind::Claude => Some("2.1.331 (Claude Code)"),
        crate::providers::Kind::Codex => Some("codex-cli 0.171.0"),
        crate::providers::Kind::Opencode => Some(OPENCODE_VERIFIED),
        _ => None,
    }
}

/// Whether the leader's program is one whose shell is known to run only the
/// read command; why not, when it is not. Codex runs it in its read-only
/// sandbox. Claude: only a version the probe ran on; an update waits for the
/// probe to run again.
pub fn confines_leader_reads(
    kind: crate::providers::Kind,
    version: Option<&str>,
) -> std::result::Result<(), String> {
    use crate::providers::Kind;
    let shown = version.unwrap_or("none");
    match kind {
        Kind::Codex => Ok(()),
        Kind::Claude => {
            let number = version.and_then(|line| line.split_whitespace().next());
            if number.is_some_and(|number| CLAUDE_VERIFIED.contains(&number)) {
                Ok(())
            } else {
                Err(format!(
                    "claude {shown} is not a version its one-command rule was checked on ({})",
                    CLAUDE_VERIFIED.join(", ")
                ))
            }
        }
        Kind::Opencode if version.map(str::trim) == Some(OPENCODE_VERIFIED) => Ok(()),
        Kind::Opencode => Err(format!(
            "opencode {shown} is not the verified {OPENCODE_VERIFIED}"
        )),
        other => Err(format!(
            "{} leaders have no checked read command",
            other.name()
        )),
    }
}

/// An OpenCode leader's pane: agent_runner.sh hands it to devagentics
/// (`opencode-leader`), which starts OpenCode's TUI in its isolated
/// configuration. `command` is passed on so the allowed read command is the
/// text the prompt shows.
fn opencode_leader_arguments(
    command: &str,
    task_id: &str,
    first_message: &str,
    model: Option<&str>,
    leader_cli: bool,
) -> Vec<String> {
    let mut arguments: Vec<String> = [
        "--devagentics-leader",
        command,
        "opencode-leader",
        task_id,
        "--command",
        command,
    ]
    .map(str::to_string)
    .into();
    if let Some(model) = model {
        arguments.extend(["--model".into(), model.into()]);
    }
    if leader_cli {
        arguments.push("--leader-cli".into());
    }
    arguments.extend(["--".into(), first_message.into()]);
    arguments
}

/// The one command a leader's shell may run when the user turned leader
/// reads on: the binary, bare when it needs no quotes (so the text in the
/// prompt is the text the permission rule allows), and the task.
pub fn leader_read_command(binary: &str, task_id: &str) -> String {
    let plain = !binary.is_empty()
        && binary
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "/._-+".contains(c));
    let binary = if plain {
        binary.to_string()
    } else {
        crate::check_profiles::shell_quote(binary)
    };
    format!("{binary} leader-read {task_id}")
}

/// What every leader program is told about its reads: the same text whichever
/// program leads, so a handover keeps the habit.
pub fn leader_cli_instructions(command: &str) -> String {
    format!(
        "\n\nFrom the task worktree root, use `{command} progress` for routine status, `{command} order ORDER_ID` for one order, and `{command} inbox` when you only need to read pending messages. For inbox handling, follow these instructions in place of the earlier inbox instruction. When acknowledging handled IDs and reading the next batch, use the single MCP application_workflow action=leader_inbox with input.ack. When you only need to acknowledge handled IDs, use action=inbox_ack with input.ids. Use MCP as a fallback if a CLI read fails and for other team operations."
    )
}

/// The leader's start-up arguments, for the program its role says, with its
/// tools (the MCP server): `leader.args` beside the task. `first` is what it
/// does first.
pub fn write_leader_args(
    task: &Task,
    devws: &dyn Devws,
    leader: &Role,
    command: &str,
    first: &str,
) -> Result<PathBuf> {
    let config = task.config()?;
    let kind = devws.agent_kind(&leader.agent)?;
    crate::leader::refuse_non_leader(&leader.agent, kind)?;
    let state = task.state()?;
    // The model the user picked for the leader on this account (the board's
    // LEADER ACCOUNTS), in place of its role's.
    let picked = crate::accounts::group_model(&state, &leader.agent, crate::roles::Group::Cto).map(
        |model| Role {
            model: Some(model.to_string()),
            ..leader.clone()
        },
    );
    let leader = picked.as_ref().unwrap_or(leader);
    let reviewed = state.workflow == crate::execution::Workflow::Reviewed;
    let leader_cli = reviewed && state.leader_cli && {
        let version = devws.program_version(kind)?;
        match confines_leader_reads(kind, version.as_deref()) {
            Ok(()) => true,
            Err(why) => {
                // Fail closed: the leader keeps the whole MCP catalog.
                task.transaction(|tx| {
                    tx.log(
                        crate::log::Kind::Leader,
                        None,
                        None,
                        &format!("leader reads stay on MCP: {why}"),
                    );
                    Ok(())
                })?;
                false
            }
        }
    };
    let mcp = McpServer {
        command: command.to_string(),
        task_id: config.id.clone(),
        config_file: task.dir().join("mcp.json"),
        leader_cli,
    };
    agent_args::write_mcp_config(&mcp)?;
    // Only the task's workflow goes in the prompt; other parts are read with guide.
    let leader = &Role {
        instructions: crate::roles::for_workflow(&leader.instructions, state.workflow),
        ..leader.clone()
    };
    let mut first_message = opening(leader, &config, "the leader", &config.repos[0], first);
    let cli = leader_cli.then(|| leader_read_command(command, &config.id));
    if let Some(cli) = &cli {
        first_message.push_str(&leader_cli_instructions(cli));
    }
    // A reviewed coordinator runs on its program's leader adapter.
    let adapter = kind.provider().reviewed_leader();
    let arguments = if reviewed
        && adapter == Some(crate::providers::ReviewedAdapter::Codex)
        && state.codex_team
    {
        crate::worker_tools::codex_leader_arguments(
            command,
            &config.id,
            &first_message,
            leader.model.as_deref(),
            leader.effort.as_deref(),
            leader_cli,
        )
    } else if reviewed && adapter == Some(crate::providers::ReviewedAdapter::Opencode) {
        opencode_leader_arguments(
            command,
            &config.id,
            &first_message,
            leader.model.as_deref(),
            leader_cli,
        )
    } else if reviewed {
        anyhow::ensure!(
            adapter == Some(crate::providers::ReviewedAdapter::Claude),
            "reviewed coordinator requires the verified Claude MCP-only adapter (or the user's `devagentics task codex-team <task> on`); unsafe provider switching is blocked"
        );
        crate::worker_tools::leader_arguments(
            &mcp.config_file,
            &first_message,
            leader.model.as_deref(),
            leader.effort.as_deref(),
            cli.as_deref(),
        )
    } else {
        anyhow::ensure!(
            kind.provider().can_lead(),
            "{} leads reviewed tasks only: pick a Claude or Codex leader for this task",
            kind.name()
        );
        agent_args::arguments(&Launch {
            role: leader,
            kind,
            first_message: &first_message,
            mcp: Some(&mcp),
            writable: Vec::new(),
        })
    };
    let mut arguments = arguments;
    // The program is the adapter's for a reviewed leader, else the agent's own.
    let program = match (reviewed, adapter) {
        (true, Some(crate::providers::ReviewedAdapter::Codex)) if state.codex_team => {
            crate::providers::Kind::Codex
        }
        (true, Some(crate::providers::ReviewedAdapter::Opencode)) => {
            crate::providers::Kind::Opencode
        }
        (true, _) => crate::providers::Kind::Claude,
        (false, _) => kind,
    };
    let compact =
        crate::context_limit::for_pane(program, state.compact_at, leader.model.as_deref());
    agent_args::add_flags(&mut arguments, program, reviewed, compact);
    let args_file = task.dir().join("leader.args");
    agent_args::write_args_file(&args_file, &arguments)?;
    Ok(args_file)
}

/// The task already started for a worktree, if one is.
fn task_for(home: &Home, folder: &Path) -> Result<Option<Task>> {
    for id in home.task_ids()? {
        let task = Task::open(home, &id)?;
        if task
            .config()?
            .repos
            .first()
            .is_some_and(|first| first.worktree == folder)
        {
            return Ok(Some(task));
        }
    }
    Ok(None)
}

/// The agent that leads a worktree's team: its task's leader now, or, with
/// no task yet, the leader role's agent. What `devws agentic` offers first.
pub fn leader_for(home: &Home, folder: &Path) -> Result<String> {
    let folder = folder
        .canonicalize()
        .with_context(|| format!("{} is not a folder", folder.display()))?;
    if let Some(agent) = task_for(home, &folder)?.and_then(|task| task.state().ok()?.leader_agent) {
        return Ok(agent);
    }
    let roles = Roles::load(home, Some(&folder))?;
    Ok(roles
        .get("leader")
        .context("there is no leader role")?
        .agent
        .clone())
}

/// Starts the task for a worktree, or finds the one already started for it.
/// The leader's start-up arguments are written next to the task. Opens nothing:
/// devws opens the workspace. `leader` is the agent the user picked to lead:
/// it is kept for the task and starts whatever its account has used; with
/// none, the task's earlier pick, else the role's program (or its fallback's
/// when that account has run out).
pub fn start_task(
    home: &Home,
    devws: &dyn Devws,
    folder: &Path,
    command: &str,
    leader: Option<&str>,
) -> Result<Started> {
    start_task_with_workflow(
        home,
        devws,
        folder,
        command,
        leader,
        crate::execution::Workflow::Legacy,
    )
}

pub fn start_task_with_workflow(
    home: &Home,
    devws: &dyn Devws,
    folder: &Path,
    command: &str,
    leader: Option<&str>,
    workflow: crate::execution::Workflow,
) -> Result<Started> {
    let folder = folder
        .canonicalize()
        .with_context(|| format!("{} is not a folder", folder.display()))?;
    let branch = git(&folder, &["symbolic-ref", "--short", "HEAD"])?;
    let repo = Repo {
        name: repo_name(&folder)?,
        worktree: folder.clone(),
        check: None,
    };

    let base = slug(&branch);
    let mut id = base.clone();
    let mut copy = 1;
    let task = loop {
        match Task::open(home, &id) {
            Ok(existing)
                if existing
                    .config()?
                    .repos
                    .first()
                    .is_some_and(|first| first.worktree == folder) =>
            {
                break existing;
            }
            Ok(_) => {
                copy += 1;
                id = format!("{base}-{copy}");
            }
            Err(_) => {
                let config = TaskConfig {
                    id: id.clone(),
                    branch: branch.clone(),
                    workspace: team_session_name(&folder),
                    max_agents: crate::task::DEFAULT_MAX_AGENTS,
                    max_attempts: crate::task::DEFAULT_MAX_ATTEMPTS,
                    max_seats: crate::task::DEFAULT_MAX_SEATS,
                    idle_close_minutes: crate::task::DEFAULT_IDLE_CLOSE_MINUTES,
                    host: Default::default(),
                    references_port: None,
                    check_profiles: Default::default(),
                    repos: vec![repo.clone()],
                    lanes: Vec::new(),
                    routing: Default::default(),
                    budget: Default::default(),
                    router: Default::default(),
                    reviews: Default::default(),
                    reference_repos: Vec::new(),
                };
                let task = Task::create(home, &config)?;
                task.transaction(|tx| {
                    // A new task publishes its accepted work as it lands.
                    tx.state.publish = true;
                    tx.log(
                        Kind::Start,
                        None,
                        None,
                        &format!("task started on {branch} in {}", folder.display()),
                    );
                    Ok(())
                })?;
                crate::history::load(&task, &folder)?;
                if workflow == crate::execution::Workflow::Reviewed {
                    crate::roles::provision_specialists(home)?;
                    task.transaction(|tx| {
                        tx.state.workflow=workflow;
                        // A new plan is worked in validated slices; a task
                        // carrying on a plan from history keeps its milestones.
                        tx.state.validated_slices = tx.state.application.revision == 0;
                        tx.state.approved=tx.state.application.approved();
                        tx.log(Kind::Plan,None,None,"Reviewed workflow: interview and baseline approval required; unsupported runner capabilities remain blocked");
                        Ok(())
                    })?;
                }
                break task;
            }
        }
    };
    move_to_team_workspace(&task, devws, &folder)?;

    let roles = Roles::load(home, Some(&folder))?;
    if task.state()?.workflow == crate::execution::Workflow::Reviewed {
        let stale = crate::roles::naming_legacy_commands(&roles);
        if !stale.is_empty() {
            task.transaction(|tx| {
                tx.log(
                    Kind::Start,
                    None,
                    None,
                    &format!(
                        "roles {} name shell commands a reviewed worker does not have (devagentics report, plan show, ask…): put them in a <!-- part:legacy --> section and describe the worker tool's actions in a <!-- part:reviewed --> one, as agentic/roles/samples/executor.md does",
                        stale.join(", ")
                    ),
                );
                Ok(())
            })?;
        }
    }
    let role = roles.get("leader").context("there is no leader role")?;
    let pick = match leader {
        Some(agent) => Some(agent.to_string()),
        None => task.state()?.leader_pick,
    };
    let (mut leader, mut why) = match (&pick, leader) {
        (Some(agent), Some(_)) => (leader::led_by(role, agent, devws)?, None),
        // Its account may have run out: then its fallback leads (leader.rs).
        (Some(agent), None) => {
            leader::choose(&leader::led_by(role, agent, devws)?, devws, &task.state()?)?
        }
        (None, _) => leader::choose(role, devws, &task.state()?)?,
    };
    let codex_team = task.state()?.codex_team;
    if task.state()?.workflow == crate::execution::Workflow::Reviewed
        && !codex_team
        && pick.is_none()
        && !leader::reviewed_leader_allowed(devws.agent_kind(&leader.agent)?, codex_team)
        && leader::reviewed_leader_allowed(devws.agent_kind(&role.agent)?, codex_team)
    {
        leader = role.clone();
        why=Some("unsupported automatic coordinator fallback blocked; retained the supported MCP-only adapter".into());
    }
    // Carrying on: the steps it has came from the repo's history, or from
    // earlier in this home; either way the leader catches up first.
    let first = if task.state()?.workflow == crate::execution::Workflow::Reviewed {
        "This task uses reviewed planning. Call application_workflow with action=status. Learn the project first: application_workflow project_overview, then read_file its CLAUDE.md, AGENTS.md and README and the docs they point to, and memory_search the team's knowledge. Interview the user and prepare an application baseline; use stable scope/step IDs and milestone release versions. Confirm shared understanding, then record explicit approval for the exact baseline revision. Configure and verify a local source-only container image through the exact-call external permission flow before starting specialists. Read your inbox with application_workflow action=leader_inbox (an action of that tool, not a tool of its own), and acknowledge what you handled with input.ack [ids] on your next read, never by terminal capture. Do not bypass missing capabilities with direct shell, task-state edits or a legacy restart."
    } else if task.state()?.steps.is_empty() {
        LEADER_FIRST
    } else {
        LEADER_CONTINUES
    };
    let first = with_memory(&task, devws, first)?;
    let args_file = write_leader_args(&task, devws, &leader, command, &first)?;
    task.transaction(|tx| {
        tx.state.leader_agent = Some(leader.agent.clone());
        tx.state.leader_pick = pick.clone();
        if let Some(why) = &why {
            tx.log(Kind::Leader, None, None, why);
        }
        Ok(())
    })?;

    Ok(Started {
        id,
        leader_agent: leader.agent.clone(),
        args_file,
    })
}

/// A leader that carries a task on opens with where it stands and the last
/// leaders' handoffs; a new task has neither.
fn with_memory(task: &Task, devws: &dyn Devws, first: &str) -> Result<String> {
    let mut text = first.to_string();
    if !task.state()?.steps.is_empty() {
        let digest = crate::notes::digest(task, "The team was opened again.")?;
        text.push_str(&format!(
            "\n\nWhere the task stands (devAgentics, from its state):\n{digest}"
        ));
    }
    // A memory that fails costs the handoffs, never the start.
    let handoffs =
        crate::notes::newest(task, devws, crate::memory::NoteKind::Handoff, 2).unwrap_or_default();
    let block = crate::notes::fenced("The last leaders' handoffs", &handoffs);
    if !block.is_empty() {
        text.push_str(&format!("\n\n{block}"));
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::tests::repo;
    use crate::devws::fake::FakeDevws;
    use crate::providers::Kind as Program;
    use std::fs;
    use tempfile::TempDir;

    fn branch_repo(branch: &str) -> TempDir {
        let repo = repo();
        crate::checks::tests::run(repo.path(), &["checkout", "-q", "-b", branch]);
        repo
    }

    #[test]
    fn a_teams_session_is_named_as_devws_names_it() {
        assert_eq!(
            team_session_name(Path::new("/w/app-feat-x")),
            "dev-app-feat-x-team"
        );
        assert_eq!(team_session_name(Path::new("/w/my.app")), "dev-my_app-team");
    }

    /// A task from before teams had a workspace of their own names the
    /// folder's; reopened, it takes the team's, unless the team runs there.
    #[test]
    fn a_reopened_task_moves_to_the_teams_own_workspace() {
        let home_dir = TempDir::new().unwrap();
        let home = Home::at(home_dir.path().to_path_buf());
        let devws = FakeDevws::new(home_dir.path()).with_kind("claude", Program::Claude);
        let repo = branch_repo("feat/old");
        let folder = repo.path().canonicalize().unwrap();
        let plain = format!("dev-{}", folder.file_name().unwrap().to_string_lossy());
        let started = start_task(&home, &devws, repo.path(), "d", None).unwrap();
        let task = Task::open(&home, &started.id).unwrap();
        let mut config = task.config().unwrap();
        config.workspace = plain.clone();
        task.write_config(&config).unwrap();

        devws.set_template(&plain, "agentic");
        start_task(&home, &devws, repo.path(), "d", None).unwrap();
        assert_eq!(
            task.config().unwrap().workspace,
            plain,
            "the team runs there"
        );

        devws.set_template(&plain, "");
        start_task(&home, &devws, repo.path(), "d", None).unwrap();
        assert_eq!(task.config().unwrap().workspace, team_session_name(&folder));
        assert!(
            task.log_lines()
                .unwrap()
                .iter()
                .any(|line| line.contains("the team's workspace is now"))
        );
    }

    #[test]
    fn leader_reads_fail_closed_on_an_unchecked_program_version() {
        use crate::providers::Kind;
        assert_eq!(
            confines_leader_reads(Kind::Claude, Some("2.1.331 (Claude Code)")),
            Ok(())
        );
        for line in [
            Some("2.1.332 (Claude Code)"),
            Some("2.1.330 (Claude Code)"),
            Some("2.2.0 (Claude Code)"),
            Some("garbage"),
            None,
        ] {
            assert!(
                confines_leader_reads(Kind::Claude, line).is_err(),
                "{line:?}"
            );
        }
        assert_eq!(confines_leader_reads(Kind::Codex, None), Ok(()));
        assert_eq!(
            confines_leader_reads(Kind::Opencode, Some("1.19.6")),
            Ok(())
        );
        assert!(confines_leader_reads(Kind::Opencode, Some("1.20.0")).is_err());
        assert!(confines_leader_reads(Kind::Antigravity, Some("1")).is_err());
    }

    #[test]
    fn the_leader_read_command_is_bare_unless_the_path_needs_quotes() {
        assert_eq!(
            leader_read_command("/home/u/.cargo/bin/devagentics", "feat-x"),
            "/home/u/.cargo/bin/devagentics leader-read feat-x"
        );
        assert_eq!(
            leader_read_command("/home/my user/devagentics", "feat-x"),
            "'/home/my user/devagentics' leader-read feat-x"
        );
    }

    #[test]
    fn starting_a_task_makes_it_and_the_leaders_arguments() {
        let home_dir = TempDir::new().unwrap();
        let home = Home::at(home_dir.path().to_path_buf());
        let repo = branch_repo("feat/login");
        let devws = FakeDevws::new(home_dir.path()).with_kind("claude", Program::Claude);

        let started = start_task(&home, &devws, repo.path(), "/bin/devagentics", None).unwrap();
        assert_eq!(started.id, "feat-login");
        assert_eq!(started.leader_agent, "claude");

        let task = Task::open(&home, "feat-login").unwrap();
        let config = task.config().unwrap();
        assert_eq!(config.branch, "feat/login");
        assert_eq!(
            config.workspace,
            team_session_name(&repo.path().canonicalize().unwrap())
        );
        assert_eq!(
            config.repos[0].worktree,
            repo.path().canonicalize().unwrap()
        );
        assert!(task.log_lines().unwrap()[0].contains("task started"));

        let args = fs::read(&started.args_file).unwrap();
        let args: Vec<_> = args
            .split(|byte| *byte == 0)
            .map(|bytes| String::from_utf8_lossy(bytes).into_owned())
            .collect();
        assert!(
            args[0].contains("You are the leader") || args[0].contains("leader of an agent team"),
            "{}",
            args[0]
        );
        assert!(args[0].contains("Task feat-login on branch feat/login"));
        assert!(args.contains(&"--mcp-config".to_string()));
        let mcp: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(task.dir().join("mcp.json")).unwrap())
                .unwrap();
        assert_eq!(
            mcp["mcpServers"]["devagentics"]["args"],
            serde_json::json!(["mcp", "feat-login"])
        );
    }

    #[test]
    fn a_leader_that_carries_on_opens_with_the_digest_and_the_last_handoff() {
        let home_dir = TempDir::new().unwrap();
        let home = Home::at(home_dir.path().to_path_buf());
        let devws = FakeDevws::new(home_dir.path())
            .with_kind("claude", Program::Claude)
            .with_memory();
        let repo = branch_repo("feat/login");
        let first = start_task(&home, &devws, repo.path(), "d", None).unwrap();
        let opening = std::fs::read_to_string(&first.args_file).unwrap();
        assert!(
            !opening.contains("Where the task stands"),
            "a new task has no digest"
        );

        let task = Task::open(&home, &first.id).unwrap();
        task.transaction(|tx| {
            tx.state.steps.push(crate::state::Step {
                id: "A1".into(),
                title: "Login form".into(),
                status: crate::state::StepStatus::Accepted,
                attempts: 1,
                spec: None,
                review_since: None,
            });
            Ok(())
        })
        .unwrap();
        crate::notes::save(
            &task,
            &devws,
            &crate::memory::Note {
                area: None,
                kind: crate::memory::NoteKind::Handoff,
                title: "End of day".into(),
                body: "A2 waits for the user's answer on SSO.".into(),
                author: crate::state::LEADER.into(),
                step: None,
            },
        )
        .unwrap();
        let again = start_task(&home, &devws, repo.path(), "d", None).unwrap();
        let opening = std::fs::read_to_string(&again.args_file).unwrap();
        assert!(
            opening.contains("The team was opened again.\n\n## Accepted (1 of 1)\nA1"),
            "{opening}"
        );
        assert!(
            opening.contains("A2 waits for the user's answer on SSO."),
            "{opening}"
        );
    }

    #[test]
    fn starting_again_for_the_same_folder_finds_the_same_task_and_another_folder_gets_its_own() {
        let home_dir = TempDir::new().unwrap();
        let home = Home::at(home_dir.path().to_path_buf());
        let devws = FakeDevws::new(home_dir.path()).with_kind("claude", Program::Claude);
        let one = branch_repo("feat/login");
        let two = branch_repo("feat/login");

        let first = start_task(&home, &devws, one.path(), "d", None).unwrap();
        let again = start_task(&home, &devws, one.path(), "d", None).unwrap();
        let other = start_task(&home, &devws, two.path(), "d", None).unwrap();
        assert_eq!(first.id, again.id);
        assert_eq!(other.id, "feat-login-2");
        assert_eq!(home.task_ids().unwrap(), ["feat-login", "feat-login-2"]);
    }

    #[test]
    fn a_folder_that_is_not_on_a_branch_is_refused() {
        let home_dir = TempDir::new().unwrap();
        let home = Home::at(home_dir.path().to_path_buf());
        let devws = FakeDevws::new(home_dir.path()).with_kind("claude", Program::Claude);
        let plain = TempDir::new().unwrap();
        assert!(start_task(&home, &devws, plain.path(), "d", None).is_err());
        let detached = repo();
        crate::checks::tests::run(detached.path(), &["checkout", "-q", "--detach"]);
        assert!(start_task(&home, &devws, detached.path(), "d", None).is_err());
        assert!(home.task_ids().unwrap().is_empty());
    }

    #[test]
    fn a_leader_whose_agent_devws_does_not_know_stops_the_start() {
        let home_dir = TempDir::new().unwrap();
        let home = Home::at(home_dir.path().to_path_buf());
        let repo = branch_repo("feat/x");
        let devws = FakeDevws::new(home_dir.path());
        assert!(start_task(&home, &devws, repo.path(), "d", None).is_err());
    }

    #[test]
    fn a_picked_leader_is_kept_for_the_task_and_named_as_its_leader() {
        let home_dir = TempDir::new().unwrap();
        let home = Home::at(home_dir.path().to_path_buf());
        let repo = branch_repo("feat/x");
        let devws = FakeDevws::new(home_dir.path())
            .with_kind("claude", Program::Claude)
            .with_kind("codex", Program::Codex);

        assert_eq!(
            leader_for(&home, repo.path()).unwrap(),
            "claude",
            "no task: the role's agent"
        );
        let started = start_task(&home, &devws, repo.path(), "d", Some("codex")).unwrap();
        assert_eq!(started.leader_agent, "codex");
        assert_eq!(leader_for(&home, repo.path()).unwrap(), "codex");

        let again = start_task(&home, &devws, repo.path(), "d", None).unwrap();
        assert_eq!(again.leader_agent, "codex", "the pick stays with the task");
    }

    #[test]
    fn an_opencode_leader_leads_a_reviewed_task_isolated_and_never_a_legacy_one() {
        let home_dir = TempDir::new().unwrap();
        let home = Home::at(home_dir.path().to_path_buf());
        let repo = branch_repo("feat/x");
        let devws = FakeDevws::new(home_dir.path())
            .with_kind("claude", Program::Claude)
            .with_kind("zen", Program::Opencode);
        let legacy = start_task(&home, &devws, repo.path(), "d", Some("zen"));
        assert!(
            legacy
                .unwrap_err()
                .to_string()
                .contains("opencode leads reviewed tasks only"),
            "its devws agents may run any command"
        );

        let reviewed = branch_repo("feat/y");
        let started = start_task_with_workflow(
            &home,
            &devws,
            reviewed.path(),
            "d",
            Some("zen"),
            crate::execution::Workflow::Reviewed,
        )
        .unwrap();
        let task = Task::open(&home, "feat-y").unwrap();
        task.transaction(|tx| {
            tx.state.leader_cli = true;
            Ok(())
        })
        .unwrap();
        let read = |path: &Path| std::fs::read_to_string(path).unwrap();
        let first: Vec<String> = read(&started.args_file)
            .split('\0')
            .map(str::to_string)
            .collect();
        assert_eq!(
            first[..6],
            [
                "--devagentics-leader",
                "d",
                "opencode-leader",
                "feat-y",
                "--command",
                "d"
            ]
        );
        assert!(
            !first.contains(&"--leader-cli".to_string()),
            "reads were off"
        );

        let again = start_task(&home, &devws, reviewed.path(), "d", None).unwrap();
        let args = read(&again.args_file);
        assert!(args.contains("\0--leader-cli\0--\0"), "{args}");
        assert!(args.contains("`d leader-read feat-y progress`"));
    }

    #[test]
    fn a_new_reviewed_task_works_in_validated_slices() {
        let home_dir = TempDir::new().unwrap();
        let home = Home::at(home_dir.path().to_path_buf());
        let devws = FakeDevws::new(home_dir.path()).with_kind("claude", Program::Claude);
        let reviewed = branch_repo("feat/sliced");
        start_task_with_workflow(
            &home,
            &devws,
            reviewed.path(),
            "d",
            None,
            crate::execution::Workflow::Reviewed,
        )
        .unwrap();
        assert!(
            Task::open(&home, "feat-sliced")
                .unwrap()
                .state()
                .unwrap()
                .validated_slices
        );
        let legacy = branch_repo("feat/plain");
        start_task_with_workflow(
            &home,
            &devws,
            legacy.path(),
            "d",
            None,
            crate::execution::Workflow::Legacy,
        )
        .unwrap();
        assert!(
            !Task::open(&home, "feat-plain")
                .unwrap()
                .state()
                .unwrap()
                .validated_slices,
            "a legacy task has no slices"
        );
    }

    #[test]
    fn a_new_task_publishes_and_an_older_one_reads_it_as_off() {
        let home_dir = TempDir::new().unwrap();
        let home = Home::at(home_dir.path().to_path_buf());
        let devws = FakeDevws::new(home_dir.path()).with_kind("claude", Program::Claude);
        let repo = branch_repo("feat/published");
        start_task(&home, &devws, repo.path(), "d", None).unwrap();
        let task = Task::open(&home, "feat-published").unwrap();
        assert!(task.state().unwrap().publish);
        let older: crate::state::State = serde_json::from_str("{}").unwrap();
        assert!(!older.publish, "a task from before keeps asking");
    }

    #[test]
    fn a_picked_leader_devws_does_not_know_stops_the_start() {
        let home_dir = TempDir::new().unwrap();
        let home = Home::at(home_dir.path().to_path_buf());
        let repo = branch_repo("feat/x");
        let devws = FakeDevws::new(home_dir.path()).with_kind("claude", Program::Claude);
        assert!(start_task(&home, &devws, repo.path(), "d", Some("ghost")).is_err());
    }
}
