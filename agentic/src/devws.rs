//! The one place devAgentics talks to devws: its commands (`devws open`,
//! `devws agent …`, `devws worktree ensure`) and, for its own pane markers,
//! tmux. Everything above this takes a `&dyn Devws`, so it can be tested with
//! a fake.

use crate::providers::Kind;
use anyhow::{Context, Result, bail};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

/// An agent's state, as `devws agent state` says it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaneState {
    Working,
    Waiting,
    Done,
    Idle,
    Gone,
}

impl PaneState {
    fn parse(text: &str) -> Result<Self> {
        match text.trim() {
            "working" => Ok(Self::Working),
            "waiting" => Ok(Self::Waiting),
            "done" => Ok(Self::Done),
            "idle" => Ok(Self::Idle),
            "gone" => Ok(Self::Gone),
            other => bail!("devws agent state said '{other}'"),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Delivery {
    Delivered,
    Busy(PaneState),
    Gone,
}

/// How much of an account's plan limits is used, in per cent; `None` when
/// devws does not know.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Limits {
    pub five_hour: Option<u32>,
    pub week: Option<u32>,
}

/// An opencode Zen account's credit, in US$. Zen has no balance API: the
/// balance is the one the user entered, and `used` what the account's
/// conversations cost since.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Credit {
    pub balance: f64,
    pub used: f64,
}

impl Credit {
    pub fn left(&self) -> f64 {
        self.balance - self.used
    }

    /// `"<balance> <used>"`, as `devws agent credit` prints it; an account
    /// whose balance was never entered prints nothing.
    pub fn parse(text: &str) -> Option<Self> {
        let mut fields = text.split_whitespace();
        Some(Self {
            balance: fields.next()?.parse().ok()?,
            used: fields.next()?.parse().ok()?,
        })
    }
}

/// What an agent's conversation used: tokens, and the cost at API prices (a
/// plan is not billed so; it shows what the tokens would cost).
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Usage {
    pub input: u64,
    pub output: u64,
    /// Read from and written to the cache.
    pub cache: u64,
    pub cost: f64,
    /// A model had no price: the cost is at least this.
    pub unpriced: bool,
}

impl Usage {
    pub fn plus(self, other: Usage) -> Usage {
        Usage {
            input: self.input + other.input,
            output: self.output + other.output,
            cache: self.cache + other.cache,
            cost: self.cost + other.cost,
            unpriced: self.unpriced || other.unpriced,
        }
    }

    /// `devws agent usage`'s line: "<input> <output> <cache> <US$> <unpriced>".
    fn parse(text: &str) -> Option<Usage> {
        let mut fields = text.split_whitespace();
        Some(Usage {
            input: fields.next()?.parse().ok()?,
            output: fields.next()?.parse().ok()?,
            cache: fields.next()?.parse().ok()?,
            cost: fields.next()?.parse().ok()?,
            unpriced: fields.next()? == "1",
        })
    }
}

pub trait Devws: Send + Sync {
    /// Where the team's notes are kept (ai-memory, or nowhere).
    fn memory(&self) -> &dyn crate::memory::Memory;
    fn agent_kind(&self, agent: &str) -> Result<Kind>;
    /// Every registered agent account and the program it runs, in the
    /// registry's order (`DEVWS_AGENTS`).
    fn accounts(&self) -> Result<Vec<(String, Kind)>>;
    /// The folder of the branch's worktree of a repo (`owner/repo`, a URL or a
    /// folder), made when needed. Opens nothing.
    fn ensure_worktree(&self, repo: &str, branch: &str) -> Result<PathBuf>;
    /// A workspace of its own on a folder, the agent as its main one. Returns
    /// the session's name.
    fn open_workspace(
        &self,
        folder: &Path,
        agent: &str,
        task: &str,
        args_file: &Path,
    ) -> Result<String>;
    /// A panel in the team area of the leader's workspace. Returns its pane id.
    /// A new agent panel in a group of the team (`Seniors`, `Floor`): a
    /// workspace of its own beside the team's, four agents to a group, the
    /// next ones in `Floor 2`.
    fn spawn_panel(
        &self,
        session: &str,
        agent: &str,
        group: &str,
        folder: &Path,
        label: &str,
        args_file: &Path,
    ) -> Result<String>;
    /// Starts another agent in an agent pane, in place of the one there (the
    /// leader's handover): the pane keeps its place and role.
    fn restart_agent(&self, pane: &str, agent: &str, args_file: &Path) -> Result<()>;
    fn pane_state(&self, pane: &str) -> Result<PaneState>;
    /// Several panes' states, in their order. The board asks for every
    /// agent at once: devws does it in one call.
    fn pane_states(&self, panes: &[String]) -> Result<Vec<PaneState>> {
        panes.iter().map(|pane| self.pane_state(pane)).collect()
    }
    /// Explicit provider rejection during the opening turn, never visible pane text.
    fn startup_failure(&self, pane: &str) -> Result<Option<crate::worker::StartupFailure>>;
    fn send(&self, pane: &str, text: &str) -> Result<Delivery>;
    /// Marks the agent `waiting` ("needs you") or `done`.
    fn mark(&self, pane: &str, state: &str) -> Result<()>;
    fn stop(&self, pane: &str) -> Result<()>;
    fn interrupt(&self, pane: &str) -> Result<()>;
    /// Shows the agent: its group's workspace, focused on it.
    fn go(&self, pane: &str) -> Result<()>;
    /// Brings the agent under the board for a look; again, back to its group.
    fn peek(&self, pane: &str) -> Result<()>;
    fn limits(&self, agent: &str) -> Result<Limits>;
    /// Several accounts' limits, in their order, asked at the same time:
    /// one program's (Codex's logs) can take seconds, and the others need
    /// not wait for it.
    fn limits_of(&self, agents: &[String]) -> Result<Vec<Limits>> {
        std::thread::scope(|scope| {
            let asked: Vec<_> = agents
                .iter()
                .map(|agent| scope.spawn(move || self.limits(agent)))
                .collect();
            asked
                .into_iter()
                .map(|handle| {
                    handle
                        .join()
                        .unwrap_or_else(|_| bail!("reading limits failed"))
                })
                .collect()
        })
    }
    /// The credit of a prepaid account (opencode Zen); `None` when devws does
    /// not know it.
    fn credit(&self, agent: &str) -> Result<Option<Credit>>;
    /// Why the account failed devws's check (register_agent.sh check: its
    /// login, usage, or a test turn that must see a tool server's tools);
    /// `None` when it passed or was never checked.
    fn account_problem(&self, agent: &str) -> Result<Option<String>>;
    /// The models an opencode account can run (`provider/model`), as
    /// `opencode models` lists them with its logins, or an Antigravity one
    /// (`agy models`' ids).
    fn models(&self, agent: &str) -> Result<Vec<String>>;
    /// The model each account's program starts with when none is named:
    /// account → model. None for an account devws does not know one for.
    fn default_models(&self) -> Result<BTreeMap<String, String>>;
    /// What `<program> --version` prints; `None` when it does not run.
    fn program_version(&self, kind: Kind) -> Result<Option<String>>;
    /// What the pane's agent has used; `None` while devws does not know its
    /// conversation yet, or when the pane is gone.
    fn usage(&self, pane: &str) -> Result<Option<Usage>>;
    /// One agent team's use from every log, by period, agent and model
    /// (`devws usage team <task>`): tab-separated lines; None when devws
    /// cannot say.
    fn team_usage(&self, _task: &str) -> Result<Option<String>> {
        Ok(None)
    }
    /// Several panes' usage, in their order: one devws call.
    fn usages(&self, panes: &[String]) -> Result<Vec<Option<Usage>>> {
        panes.iter().map(|pane| self.usage(pane)).collect()
    }
    /// The pane of a workspace with a devws role (`agent`, `team-log`…).
    fn pane_with_role(&self, session: &str, role: &str) -> Result<Option<String>>;
    /// The template a workspace was opened from (`agentic` for a team, empty
    /// for a folder's own); None when there is no such workspace.
    fn session_template(&self, session: &str) -> Result<Option<String>>;
    /// devAgentics's own markers on a pane (`@devagentics_agent`).
    fn set_pane_option(&self, pane: &str, name: &str, value: &str) -> Result<()>;
}

/// Runs the `devws` command (`DEVAGENTICS_DEVWS` names another) and `tmux`
/// (`DEVAGENTICS_TMUX`).
pub struct CommandDevws {
    devws: String,
    tmux: String,
    memory: Box<dyn crate::memory::Memory>,
}

impl CommandDevws {
    /// With ai-memory when it is installed.
    pub fn from_env() -> Self {
        Self {
            memory: crate::memory::from_env(),
            ..Self::new(
                std::env::var("DEVAGENTICS_DEVWS").unwrap_or_else(|_| "devws".to_string()),
                std::env::var("DEVAGENTICS_TMUX").unwrap_or_else(|_| "tmux".to_string()),
            )
        }
    }

    /// Keeps no notes: a test never writes to the user's ai-memory.
    pub fn new(devws: String, tmux: String) -> Self {
        Self {
            devws,
            tmux,
            memory: Box::new(crate::memory::NoMemory),
        }
    }

    fn run(&self, program: &str, arguments: &[&str], stdin: Option<&str>) -> Result<Output> {
        let mut command = Command::new(program);
        command
            .args(arguments)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        command.stdin(if stdin.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        });
        let mut child = command
            .spawn()
            .with_context(|| format!("running {program}"))?;
        if let (Some(text), Some(mut pipe)) = (stdin, child.stdin.take()) {
            pipe.write_all(text.as_bytes())?;
        }
        child
            .wait_with_output()
            .with_context(|| format!("running {program}"))
    }

    /// The command's output when it succeeded; its own message when it did not.
    fn succeed(&self, program: &str, arguments: &[&str], stdin: Option<&str>) -> Result<String> {
        let output = self.run(program, arguments, stdin)?;
        if !output.status.success() {
            if arguments.first() == Some(&"open") || arguments.starts_with(&["agent", "spawn"]) {
                for bytes in [&output.stderr, &output.stdout] {
                    if let Ok(record) = serde_json::from_slice::<serde_json::Value>(bytes)
                        && let Some(failure) = crate::worker::failure_from_record(&record)
                    {
                        return Err(failure.into());
                    }
                }
            }
            bail!(
                "{program} {} failed: {}",
                arguments.join(" "),
                String::from_utf8_lossy(&output.stderr).trim()
            );
        }
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
    }

    fn devws(&self, arguments: &[&str]) -> Result<String> {
        self.succeed(&self.devws, arguments, None)
    }
}

fn path_text(path: &Path) -> Result<&str> {
    path.to_str()
        .with_context(|| format!("{} is not text", path.display()))
}

impl Devws for CommandDevws {
    fn memory(&self) -> &dyn crate::memory::Memory {
        self.memory.as_ref()
    }

    fn agent_kind(&self, agent: &str) -> Result<Kind> {
        let name = self.devws(&["agent", "kind", agent])?;
        Kind::parse(&name)
            .with_context(|| format!("devAgentics does not run {name} agents yet ({agent})"))
    }

    fn accounts(&self) -> Result<Vec<(String, Kind)>> {
        Ok(self
            .devws(&["agent", "accounts"])?
            .lines()
            .filter_map(|line| {
                let (name, kind) = line.split_once(' ')?;
                Some((name.to_string(), Kind::parse(kind)?))
            })
            .collect())
    }

    fn ensure_worktree(&self, repo: &str, branch: &str) -> Result<PathBuf> {
        Ok(self.devws(&["worktree", "ensure", repo, branch])?.into())
    }

    fn open_workspace(
        &self,
        folder: &Path,
        agent: &str,
        task: &str,
        args_file: &Path,
    ) -> Result<String> {
        self.devws(&[
            "open",
            "--no-attach",
            "--task",
            task,
            "--agent-args",
            path_text(args_file)?,
            path_text(folder)?,
            agent,
        ])
    }

    fn spawn_panel(
        &self,
        session: &str,
        agent: &str,
        group: &str,
        folder: &Path,
        label: &str,
        args_file: &Path,
    ) -> Result<String> {
        self.devws(&[
            "agent",
            "spawn",
            session,
            agent,
            "--group",
            group,
            "--folder",
            path_text(folder)?,
            "--label",
            label,
            "--agent-args",
            path_text(args_file)?,
        ])
    }

    fn restart_agent(&self, pane: &str, agent: &str, args_file: &Path) -> Result<()> {
        self.devws(&[
            "agent",
            "run",
            pane,
            agent,
            "--agent-args",
            path_text(args_file)?,
        ])
        .map(drop)
    }

    fn pane_state(&self, pane: &str) -> Result<PaneState> {
        PaneState::parse(&self.devws(&["agent", "state", pane])?)
    }

    fn pane_states(&self, panes: &[String]) -> Result<Vec<PaneState>> {
        if panes.is_empty() {
            return Ok(Vec::new());
        }
        let mut arguments = vec!["agent", "state"];
        arguments.extend(panes.iter().map(String::as_str));
        // A devws from before several panes refuses them: one call each then.
        let batch = self.devws(&arguments).ok().and_then(|text| {
            text.lines()
                .map(PaneState::parse)
                .collect::<Result<Vec<_>>>()
                .ok()
                .filter(|states| states.len() == panes.len())
        });
        match batch {
            Some(states) => Ok(states),
            None => panes.iter().map(|pane| self.pane_state(pane)).collect(),
        }
    }

    fn startup_failure(&self, pane: &str) -> Result<Option<crate::worker::StartupFailure>> {
        let output = self.run(
            &self.tmux,
            &[
                "display-message",
                "-p",
                "-t",
                pane,
                "#{@devws_transcript}\n#{@devws_startup_error}",
            ],
            None,
        )?;
        if !output.status.success() {
            bail!("could not read worker startup metadata for {pane}");
        }
        let metadata = String::from_utf8(output.stdout)?;
        let metadata = metadata.trim_end_matches('\n');
        let (path, marker) = metadata.split_once('\n').unwrap_or((metadata, ""));
        if !path.is_empty()
            && let Some(failure) = crate::worker::transcript_failure(Path::new(path))
                .context("reading worker startup evidence")?
        {
            return Ok(Some(failure));
        }
        if marker.is_empty() {
            return Ok(None);
        }
        let record = serde_json::from_str::<serde_json::Value>(marker)
            .context("parsing worker startup error marker")?;
        Ok(crate::worker::failure_from_record(&record))
    }

    fn send(&self, pane: &str, text: &str) -> Result<Delivery> {
        let output = self.run(&self.devws, &["agent", "send", pane, "-"], Some(text))?;
        match output.status.code() {
            Some(0) => Ok(Delivery::Delivered),
            // devws says "busy (working)": the state is asked again, so a
            // change since is not missed.
            Some(3) => Ok(Delivery::Busy(self.pane_state(pane)?)),
            Some(4) => Ok(Delivery::Gone),
            _ => bail!(
                "devws agent send failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            ),
        }
    }

    fn mark(&self, pane: &str, state: &str) -> Result<()> {
        self.devws(&["agent", "mark", pane, state]).map(drop)
    }

    fn interrupt(&self, pane: &str) -> Result<()> {
        self.devws(&["agent", "interrupt", pane]).map(drop)
    }

    fn stop(&self, pane: &str) -> Result<()> {
        self.devws(&["agent", "stop", pane]).map(drop)
    }

    fn go(&self, pane: &str) -> Result<()> {
        self.devws(&["agent", "go", pane]).map(drop)
    }

    fn peek(&self, pane: &str) -> Result<()> {
        self.devws(&["agent", "peek", pane]).map(drop)
    }

    fn limits(&self, agent: &str) -> Result<Limits> {
        let text = self.devws(&["agent", "limits", agent])?;
        let mut fields = text
            .split_whitespace()
            .map(|field| field.parse::<u32>().ok());
        Ok(Limits {
            five_hour: fields.next().flatten(),
            week: fields.next().flatten(),
        })
    }

    fn credit(&self, agent: &str) -> Result<Option<Credit>> {
        Ok(Credit::parse(&self.devws(&["agent", "credit", agent])?))
    }

    fn account_problem(&self, agent: &str) -> Result<Option<String>> {
        // A devws from before the check answers nothing here: its accounts
        // are taken as working, as devws takes the ones it never checked.
        Ok(self
            .devws(&["agent", "check-status", agent])
            .ok()
            .map(|said| said.trim().to_string())
            .filter(|said| !said.is_empty()))
    }

    fn models(&self, agent: &str) -> Result<Vec<String>> {
        Ok(self
            .devws(&["agent", "models", agent])?
            .lines()
            .map(str::trim)
            // A model is one word; a line of prose (a warning) is not one.
            .filter(|line| !line.is_empty() && !line.contains(char::is_whitespace))
            .map(str::to_string)
            .collect())
    }

    /// `DEVAGENTICS_PROGRAM_<NAME>` names another binary (tests).
    fn program_version(&self, kind: Kind) -> Result<Option<String>> {
        let program = std::env::var(format!(
            "DEVAGENTICS_PROGRAM_{}",
            kind.name().to_ascii_uppercase()
        ))
        .unwrap_or_else(|_| kind.name().to_string());
        Ok(Command::new(program)
            .arg("--version")
            .stdin(std::process::Stdio::null())
            .output()
            .ok()
            .filter(|output| output.status.success())
            .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_string()))
    }

    fn default_models(&self) -> Result<BTreeMap<String, String>> {
        Ok(self
            .devws(&["agent", "default-models"])?
            .lines()
            .filter_map(|line| {
                let (name, model) = line.split_once(' ')?;
                Some((name.to_string(), model.trim().to_string()))
            })
            .collect())
    }

    fn team_usage(&self, task: &str) -> Result<Option<String>> {
        // Informational, as usage: an older devws or an unreadable log never
        // stops the board.
        Ok(self
            .devws(&["usage", "team", task])
            .ok()
            .filter(|text| !text.trim().is_empty()))
    }

    fn usage(&self, pane: &str) -> Result<Option<Usage>> {
        // Informational: a pane that went or a log that cannot be read is no
        // reason to stop the board.
        Ok(self
            .devws(&["agent", "usage", pane])
            .ok()
            .and_then(|text| Usage::parse(&text)))
    }

    fn usages(&self, panes: &[String]) -> Result<Vec<Option<Usage>>> {
        if panes.is_empty() {
            return Ok(Vec::new());
        }
        let mut arguments = vec!["agent", "usage"];
        arguments.extend(panes.iter().map(String::as_str));
        let lines: Vec<Option<Usage>> = self
            .devws(&arguments)
            .map(|text| text.lines().map(Usage::parse).collect())
            .unwrap_or_default();
        // A devws from before several panes refuses them: one call each then.
        if lines.len() == panes.len() {
            return Ok(lines);
        }
        panes.iter().map(|pane| self.usage(pane)).collect()
    }

    fn pane_with_role(&self, session: &str, role: &str) -> Result<Option<String>> {
        let target = format!("={session}");
        let listing = self.succeed(
            &self.tmux,
            &[
                "list-panes",
                "-s",
                "-t",
                &target,
                "-F",
                "#{pane_id} #{@devws_role}",
            ],
            None,
        )?;
        Ok(listing.lines().find_map(|line| {
            let (pane, pane_role) = line.split_once(' ')?;
            (pane_role == role).then(|| pane.to_string())
        }))
    }

    fn session_template(&self, session: &str) -> Result<Option<String>> {
        let target = format!("={session}:");
        let open = Command::new(&self.tmux)
            .args(["has-session", "-t", &target])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .with_context(|| format!("running {}", self.tmux))?
            .success();
        if !open {
            return Ok(None);
        }
        let template = self.succeed(
            &self.tmux,
            &["show-option", "-qv", "-t", &target, "@devws_template"],
            None,
        )?;
        Ok(Some(template.trim().to_string()))
    }

    fn set_pane_option(&self, pane: &str, name: &str, value: &str) -> Result<()> {
        self.succeed(
            &self.tmux,
            &["set-option", "-p", "-t", pane, name, value],
            None,
        )
        .map(drop)
    }
}

#[cfg(test)]
pub mod fake {
    //! A devws that lives in memory, for testing what is built on the trait.
    use super::*;
    use std::collections::HashMap;
    use std::sync::Mutex;

    #[derive(Default)]
    struct Inner {
        calls: Vec<String>,
        states: HashMap<String, PaneState>,
        kinds: HashMap<String, Kind>,
        /// Agents devws runs but does not list among its accounts (opencode).
        unlisted: std::collections::HashSet<String>,
        limits: HashMap<String, Limits>,
        credits: HashMap<String, Credit>,
        problems: HashMap<String, String>,
        default_models: BTreeMap<String, String>,
        versions: HashMap<Kind, Option<String>>,
        usages: HashMap<String, Usage>,
        team_usage: Option<String>,
        roles: HashMap<(String, String), String>,
        templates: HashMap<String, String>,
        options: HashMap<(String, String), String>,
        sent: Vec<(String, String)>,
        interrupt_failure: Option<String>,
        stop_failure: Option<String>,
        startup_failures: HashMap<String, crate::worker::StartupFailure>,
        launch_failures: HashMap<String, crate::worker::StartupFailure>,
        next_pane: u32,
        worktrees: PathBuf,
    }

    pub struct FakeDevws {
        inner: Mutex<Inner>,
        memory: crate::memory::Recording,
    }

    impl FakeDevws {
        /// Worktrees are made as folders under `worktrees`.
        pub fn new(worktrees: &Path) -> Self {
            let inner = Inner {
                worktrees: worktrees.to_path_buf(),
                next_pane: 100,
                ..Inner::default()
            };
            Self {
                inner: Mutex::new(inner),
                memory: crate::memory::Recording::default(),
            }
        }

        pub fn with_kind(self, agent: &str, kind: Kind) -> Self {
            self.inner
                .lock()
                .unwrap()
                .kinds
                .insert(agent.to_string(), kind);
            self
        }

        pub fn with_unlisted_kind(self, agent: &str, kind: Kind) -> Self {
            self.inner
                .lock()
                .unwrap()
                .unlisted
                .insert(agent.to_string());
            self.with_kind(agent, kind)
        }

        pub fn with_default_model(self, agent: &str, model: &str) -> Self {
            self.inner
                .lock()
                .unwrap()
                .default_models
                .insert(agent.to_string(), model.to_string());
            self
        }

        pub fn with_limits(self, agent: &str, limits: Limits) -> Self {
            self.inner
                .lock()
                .unwrap()
                .limits
                .insert(agent.to_string(), limits);
            self
        }

        /// The account failed devws's check, for `why`.
        pub fn with_problem(self, agent: &str, why: &str) -> Self {
            self.inner
                .lock()
                .unwrap()
                .problems
                .insert(agent.to_string(), why.to_string());
            self
        }

        pub fn with_credit(self, agent: &str, credit: Credit) -> Self {
            self.inner
                .lock()
                .unwrap()
                .credits
                .insert(agent.to_string(), credit);
            self
        }

        pub fn fail_startup(&self, pane: &str, scope: crate::worker::FailureScope) {
            self.inner.lock().unwrap().startup_failures.insert(
                pane.into(),
                crate::worker::StartupFailure {
                    scope,
                    reason: "fixture provider unavailable".into(),
                },
            );
        }

        /// As if ai-memory were installed: notes are kept.
        pub fn with_memory(self) -> Self {
            self.memory.turn_on();
            self
        }

        pub fn memory_on(&self) {
            self.memory.turn_on();
        }

        /// Every note saved: project, path and note.
        pub fn notes(&self) -> Vec<(String, String, crate::memory::Note)> {
            self.memory.saved()
        }

        pub fn fail_launch(&self, agent: &str, scope: crate::worker::FailureScope) {
            self.inner.lock().unwrap().launch_failures.insert(
                agent.into(),
                crate::worker::StartupFailure {
                    scope,
                    reason: "fixture launch rejected".into(),
                },
            );
        }

        pub fn fail_stop(&self, pane: &str) {
            self.inner.lock().unwrap().stop_failure = Some(pane.into());
        }

        pub fn fail_interrupt(&self, pane: &str) {
            self.inner.lock().unwrap().interrupt_failure = Some(pane.into());
        }

        pub fn set_team_usage(&self, text: &str) {
            self.inner.lock().unwrap().team_usage = Some(text.to_string());
        }

        pub fn set_usage(&self, pane: &str, usage: Usage) {
            self.inner
                .lock()
                .unwrap()
                .usages
                .insert(pane.to_string(), usage);
        }

        pub fn set_state(&self, pane: &str, state: PaneState) {
            self.inner
                .lock()
                .unwrap()
                .states
                .insert(pane.to_string(), state);
        }

        /// A program's `--version`; unset, the one leader reads were checked on.
        pub fn set_version(&self, kind: Kind, version: Option<&str>) {
            self.inner
                .lock()
                .unwrap()
                .versions
                .insert(kind, version.map(str::to_string));
        }

        pub fn set_limits(&self, agent: &str, limits: Limits) {
            self.inner
                .lock()
                .unwrap()
                .limits
                .insert(agent.to_string(), limits);
        }

        pub fn set_role(&self, session: &str, role: &str, pane: &str) {
            self.inner
                .lock()
                .unwrap()
                .roles
                .insert((session.to_string(), role.to_string()), pane.to_string());
        }

        /// A workspace that is open, from `template` (empty: a folder's own).
        pub fn set_template(&self, session: &str, template: &str) {
            self.inner
                .lock()
                .unwrap()
                .templates
                .insert(session.to_string(), template.to_string());
        }

        pub fn calls(&self) -> Vec<String> {
            self.inner.lock().unwrap().calls.clone()
        }

        /// What was typed into each pane: (pane, text).
        pub fn sent(&self) -> Vec<(String, String)> {
            self.inner.lock().unwrap().sent.clone()
        }

        pub fn option(&self, pane: &str, name: &str) -> Option<String> {
            self.inner
                .lock()
                .unwrap()
                .options
                .get(&(pane.to_string(), name.to_string()))
                .cloned()
        }

        fn record(&self, call: String) -> std::sync::MutexGuard<'_, Inner> {
            let mut inner = self.inner.lock().unwrap();
            inner.calls.push(call);
            inner
        }

        fn new_pane(inner: &mut Inner) -> String {
            inner.next_pane += 1;
            let pane = format!("%{}", inner.next_pane);
            inner.states.insert(pane.clone(), PaneState::Idle);
            pane
        }
    }

    impl Devws for FakeDevws {
        fn memory(&self) -> &dyn crate::memory::Memory {
            &self.memory
        }

        fn accounts(&self) -> Result<Vec<(String, Kind)>> {
            let inner = self.record("accounts".into());
            let mut accounts: Vec<_> = inner
                .kinds
                .iter()
                .filter(|(name, _)| !inner.unlisted.contains(*name))
                .map(|(name, kind)| (name.clone(), *kind))
                .collect();
            accounts.sort_by(|left, right| left.0.cmp(&right.0));
            Ok(accounts)
        }

        fn agent_kind(&self, agent: &str) -> Result<Kind> {
            let inner = self.record(format!("kind {agent}"));
            inner
                .kinds
                .get(agent)
                .copied()
                .with_context(|| format!("unknown agent {agent}"))
        }

        fn ensure_worktree(&self, repo: &str, branch: &str) -> Result<PathBuf> {
            let inner = self.record(format!("worktree {repo} {branch}"));
            let name = repo.rsplit('/').next().unwrap_or(repo);
            let folder = inner
                .worktrees
                .join(format!("{name}-{}", branch.replace('/', "-")));
            std::fs::create_dir_all(&folder)?;
            if !folder.join(".git").exists() {
                for arguments in [
                    &["init", "-q", "-b", branch][..],
                    &[
                        "-c",
                        "user.name=t",
                        "-c",
                        "user.email=t@t",
                        "commit",
                        "-q",
                        "--allow-empty",
                        "-m",
                        "first",
                    ],
                ] {
                    let status = std::process::Command::new("git")
                        .arg("-C")
                        .arg(&folder)
                        .args(arguments)
                        .status()?;
                    anyhow::ensure!(status.success(), "git {arguments:?} failed");
                }
            }
            Ok(folder)
        }

        fn open_workspace(
            &self,
            folder: &Path,
            agent: &str,
            task: &str,
            args_file: &Path,
        ) -> Result<String> {
            let mut inner = self.record(format!(
                "open {} {agent} {task} {}",
                folder.display(),
                args_file.display()
            ));
            let session = format!("dev-{}-team", folder.file_name().unwrap().to_string_lossy());
            let pane = Self::new_pane(&mut inner);
            inner
                .roles
                .insert((session.clone(), "agent".to_string()), pane);
            Ok(session)
        }

        fn spawn_panel(
            &self,
            session: &str,
            agent: &str,
            group: &str,
            folder: &Path,
            label: &str,
            args_file: &Path,
        ) -> Result<String> {
            let mut inner = self.record(format!(
                "spawn {session} {agent} {group} {label} {} in {}",
                args_file.display(),
                folder.display()
            ));
            if let Some(failure) = inner.launch_failures.get(agent) {
                return Err(failure.clone().into());
            }
            Ok(Self::new_pane(&mut inner))
        }

        fn restart_agent(&self, pane: &str, agent: &str, args_file: &Path) -> Result<()> {
            let mut inner = self.record(format!("run {pane} {agent} {}", args_file.display()));
            inner.states.insert(pane.to_string(), PaneState::Idle);
            Ok(())
        }

        fn pane_state(&self, pane: &str) -> Result<PaneState> {
            // Like `devws agent state`, which refuses a pane that is not one.
            anyhow::ensure!(pane.starts_with('%'), "not a pane id: {pane} (like %12)");
            let inner = self.record(format!("state {pane}"));
            Ok(inner.states.get(pane).copied().unwrap_or(PaneState::Gone))
        }

        fn startup_failure(&self, pane: &str) -> Result<Option<crate::worker::StartupFailure>> {
            Ok(self
                .inner
                .lock()
                .unwrap()
                .startup_failures
                .get(pane)
                .cloned())
        }

        fn send(&self, pane: &str, text: &str) -> Result<Delivery> {
            let mut inner = self.record(format!("send {pane}"));
            match inner.states.get(pane).copied().unwrap_or(PaneState::Gone) {
                PaneState::Gone => Ok(Delivery::Gone),
                state @ (PaneState::Working | PaneState::Waiting) => Ok(Delivery::Busy(state)),
                PaneState::Done | PaneState::Idle => {
                    inner.sent.push((pane.to_string(), text.to_string()));
                    // The agent starts on it.
                    inner.states.insert(pane.to_string(), PaneState::Working);
                    Ok(Delivery::Delivered)
                }
            }
        }

        fn mark(&self, pane: &str, state: &str) -> Result<()> {
            let mut inner = self.record(format!("mark {pane} {state}"));
            inner.states.insert(
                pane.to_string(),
                if state == "waiting" {
                    PaneState::Waiting
                } else {
                    PaneState::Done
                },
            );
            Ok(())
        }

        fn interrupt(&self, pane: &str) -> Result<()> {
            let mut inner = self.record(format!("interrupt {pane}"));
            if inner.interrupt_failure.as_deref() == Some(pane) {
                bail!("fixture interruption failure");
            }
            inner.states.insert(pane.into(), PaneState::Done);
            Ok(())
        }

        fn stop(&self, pane: &str) -> Result<()> {
            let mut inner = self.record(format!("stop {pane}"));
            if inner.stop_failure.as_deref() == Some(pane) {
                bail!("fixture stop failure");
            }
            inner.states.insert(pane.to_string(), PaneState::Gone);
            Ok(())
        }

        fn go(&self, pane: &str) -> Result<()> {
            drop(self.record(format!("go {pane}")));
            Ok(())
        }

        fn peek(&self, pane: &str) -> Result<()> {
            drop(self.record(format!("peek {pane}")));
            Ok(())
        }

        fn limits(&self, agent: &str) -> Result<Limits> {
            let inner = self.record(format!("limits {agent}"));
            Ok(inner.limits.get(agent).copied().unwrap_or_default())
        }

        fn credit(&self, agent: &str) -> Result<Option<Credit>> {
            let inner = self.record(format!("credit {agent}"));
            Ok(inner.credits.get(agent).copied())
        }

        fn account_problem(&self, agent: &str) -> Result<Option<String>> {
            Ok(self.inner.lock().unwrap().problems.get(agent).cloned())
        }

        fn models(&self, agent: &str) -> Result<Vec<String>> {
            drop(self.record(format!("models {agent}")));
            Ok(Vec::new())
        }

        fn program_version(&self, kind: Kind) -> Result<Option<String>> {
            let inner = self.inner.lock().unwrap();
            Ok(inner
                .versions
                .get(&kind)
                .cloned()
                .unwrap_or_else(|| crate::start::verified_version(kind).map(str::to_string)))
        }

        fn default_models(&self) -> Result<BTreeMap<String, String>> {
            let inner = self.record("default-models".into());
            Ok(inner.default_models.clone())
        }

        fn team_usage(&self, _task: &str) -> Result<Option<String>> {
            Ok(self.inner.lock().unwrap().team_usage.clone())
        }

        fn usage(&self, pane: &str) -> Result<Option<Usage>> {
            let inner = self.record(format!("usage {pane}"));
            Ok(inner.usages.get(pane).copied())
        }

        fn session_template(&self, session: &str) -> Result<Option<String>> {
            let inner = self.record(format!("template {session}"));
            Ok(inner.templates.get(session).cloned())
        }

        fn pane_with_role(&self, session: &str, role: &str) -> Result<Option<String>> {
            let inner = self.record(format!("role {session} {role}"));
            Ok(inner
                .roles
                .get(&(session.to_string(), role.to_string()))
                .cloned())
        }

        fn set_pane_option(&self, pane: &str, name: &str, value: &str) -> Result<()> {
            let mut inner = self.record(format!("option {pane} {name} {value}"));
            inner
                .options
                .insert((pane.to_string(), name.to_string()), value.to_string());
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::tests::write_script;
    use std::fs;
    use tempfile::TempDir;

    /// A `devws` and a `tmux` that record how they were called and answer from
    /// the first word of their arguments.
    fn command_devws(dir: &TempDir) -> (CommandDevws, PathBuf) {
        let log = dir.path().join("calls");
        let devws = dir.path().join("devws");
        write_script(
            &devws,
            &format!(
                r#"#!/bin/sh
echo "devws $*" >> "{log}"
case "$1 $2" in
  "agent kind") case "$3" in claude|work) echo claude ;; codex) echo codex ;; opencode) echo opencode ;; openrouter) echo openrouter ;; *) echo "unknown agent" >&2; exit 1 ;; esac ;;
  "worktree ensure") echo "/work/$3-$4" ;;
  "open --no-attach") echo "dev-$8" ;;
  "agent spawn") echo "%7" ;;
  "agent state") shift 2; for pane in "$@"; do case "$pane" in %1) echo working ;; %2) echo gone ;; *) echo done ;; esac; done ;;
  "agent usage") shift 2; for pane in "$@"; do case "$pane" in %7) echo "1200 300 4000 0.5 0" ;; *) echo - ;; esac; done ;;
  "agent send") cat >> "{log}.sent"; case "$3" in %1) echo "busy (working)" >&2; exit 3 ;; %2) exit 4 ;; esac ;;
  "agent limits") case "$3" in claude) echo "42 63" ;; *) echo "- -" ;; esac ;;
  "agent credit") case "$3" in opencode) echo "20.00 7.5" ;; esac ;;
  "agent default-models") printf 'claude opus\ncodex gpt-6.2-sol\n' ;;
  "agent models") case "$3" in opencode) printf 'Warning: cached list\nopencode/a\ndeepseek/b\n' ;; gemini) printf 'gemini-4-carbon-high\n\ngemini-3.8-flash-medium\n' ;; esac ;;
  "agent mark"|"agent stop") ;;
  *) echo "unexpected: $*" >&2; exit 2 ;;
esac
"#,
                log = log.display()
            ),
        );
        let tmux = dir.path().join("tmux");
        write_script(
            &tmux,
            &format!(
                r#"#!/bin/sh
echo "tmux $*" >> "{log}"
case "$1" in
  list-panes) printf '%%1 editor\n%%2 agent\n%%3 team-log\n' ;;
esac
"#,
                log = log.display()
            ),
        );
        (
            CommandDevws::new(devws.display().to_string(), tmux.display().to_string()),
            log,
        )
    }

    fn calls(log: &Path) -> Vec<String> {
        fs::read_to_string(log)
            .unwrap_or_default()
            .lines()
            .map(str::to_string)
            .collect()
    }

    // The board asks for every agent at once: one devws call each, as a
    // devws start costs more than its answer.
    #[test]
    fn every_panes_state_and_usage_come_in_one_call() {
        let dir = TempDir::new().unwrap();
        let (devws, log) = command_devws(&dir);
        let panes = |list: &[&str]| list.iter().map(|pane| pane.to_string()).collect::<Vec<_>>();
        assert_eq!(
            devws.pane_states(&panes(&["%1", "%2", "%3"])).unwrap(),
            [PaneState::Working, PaneState::Gone, PaneState::Done]
        );
        let usages = devws.usages(&panes(&["%7", "%8"])).unwrap();
        assert_eq!(usages[0].map(|usage| usage.input), Some(1200));
        assert_eq!(usages[1], None);
        assert_eq!(
            calls(&log),
            ["devws agent state %1 %2 %3", "devws agent usage %7 %8"]
        );
        assert!(devws.pane_states(&[]).unwrap().is_empty());
        assert!(devws.usages(&[]).unwrap().is_empty());
        assert_eq!(calls(&log).len(), 2, "nothing to ask, no call");

        let limits = devws
            .limits_of(&["claude".to_string(), "codex".to_string()])
            .unwrap();
        assert_eq!((limits[0].five_hour, limits[0].week), (Some(42), Some(63)));
        assert_eq!((limits[1].five_hour, limits[1].week), (None, None));

        // A devws that knows one pane only: one call each.
        write_script(
            &dir.path().join("devws"),
            &format!(
                "#!/bin/sh\necho \"devws $*\" >> \"{}\"\n[ \"$#\" -eq 3 ] || exit 2\ncase \"$3\" in %1) echo working ;; *) echo idle ;; esac\n",
                log.display()
            ),
        );
        assert_eq!(
            devws.pane_states(&panes(&["%1", "%5"])).unwrap(),
            [PaneState::Working, PaneState::Idle]
        );
        assert_eq!(
            &calls(&log)[4..],
            [
                "devws agent state %1 %5",
                "devws agent state %1",
                "devws agent state %5"
            ]
        );
    }

    #[test]
    fn default_models_are_read_per_account() {
        let dir = TempDir::new().unwrap();
        let (devws, _) = command_devws(&dir);
        let models = devws.default_models().unwrap();
        assert_eq!(models["claude"], "opus");
        assert_eq!(models["codex"], "gpt-6.2-sol");
    }

    #[test]
    fn models_are_the_one_word_lines_opencode_and_antigravity_list() {
        let dir = TempDir::new().unwrap();
        let (devws, _) = command_devws(&dir);
        assert_eq!(
            devws.models("opencode").unwrap(),
            ["opencode/a", "deepseek/b"]
        );
        assert_eq!(
            devws.models("gemini").unwrap(),
            ["gemini-4-carbon-high", "gemini-3.8-flash-medium"]
        );
    }

    #[test]
    fn startup_bridge_reads_structured_evidence_and_marker_without_transcript() {
        let dir = TempDir::new().unwrap();
        let (devws, _) = command_devws(&dir);
        let tmux = dir.path().join("tmux");
        // Keep the leading empty transcript field: a missing binary has no transcript.
        write_script(
            &tmux,
            "#!/bin/sh\nprintf '\\n%s\\n' '{\"type\":\"error\",\"error\":{\"code\":\"provider_unavailable\"}}'\n",
        );
        assert_eq!(
            devws.startup_failure("%7").unwrap().unwrap().scope,
            crate::worker::FailureScope::Account
        );
        let transcript = dir.path().join("startup.jsonl");
        fs::write(
            &transcript,
            "{\"type\":\"assistant\",\"isApiErrorMessage\":true,\"error\":\"model_not_found\"}\n",
        )
        .unwrap();
        write_script(
            &tmux,
            &format!(
                "#!/bin/sh\nprintf '%s\\n%s\\n' '{}' '{{\"type\":\"error\",\"error\":{{\"code\":\"provider_exit\"}}}}'\n",
                transcript.display()
            ),
        );
        assert_eq!(
            devws.startup_failure("%7").unwrap().unwrap().scope,
            crate::worker::FailureScope::Model
        );
    }

    #[test]
    fn it_runs_the_devws_commands_with_the_arguments_devws_documents() {
        let dir = TempDir::new().unwrap();
        let (devws, log) = command_devws(&dir);

        assert_eq!(devws.agent_kind("work").unwrap(), Kind::Claude);
        assert!(devws.agent_kind("nobody").is_err());
        assert_eq!(devws.agent_kind("opencode").unwrap(), Kind::Opencode);
        assert!(
            devws.agent_kind("openrouter").is_err(),
            "an agent kind devAgentics does not run is refused"
        );
        assert_eq!(
            devws.ensure_worktree("acme/app", "feat/x").unwrap(),
            PathBuf::from("/work/acme/app-feat/x")
        );
        assert_eq!(
            devws
                .open_workspace(Path::new("/work/app"), "claude", "t1", Path::new("/t/args"))
                .unwrap(),
            "dev-claude"
        );
        assert_eq!(
            devws
                .spawn_panel(
                    "dev-app",
                    "codex",
                    "Floor",
                    Path::new("/w/app"),
                    "Backend",
                    Path::new("/t/args")
                )
                .unwrap(),
            "%7"
        );
        devws.mark("%7", "waiting").unwrap();
        devws.stop("%7").unwrap();

        let calls = calls(&log);
        assert!(calls.contains(&"devws worktree ensure acme/app feat/x".to_string()));
        assert!(calls.contains(
            &"devws open --no-attach --task t1 --agent-args /t/args /work/app claude".to_string()
        ));
        assert!(
            calls.contains(
                &"devws agent spawn dev-app codex --group Floor --folder /w/app --label Backend --agent-args /t/args"
                    .to_string()
            )
        );
        assert!(calls.contains(&"devws agent mark %7 waiting".to_string()));
        assert!(calls.contains(&"devws agent stop %7".to_string()));
    }

    #[test]
    fn it_reads_a_prepaid_accounts_credit_and_knows_none_for_the_others() {
        let dir = TempDir::new().unwrap();
        let (devws, _log) = command_devws(&dir);
        let credit = devws.credit("opencode").unwrap().unwrap();
        assert_eq!(
            credit,
            Credit {
                balance: 20.0,
                used: 7.5
            }
        );
        assert_eq!(credit.left(), 12.5);
        assert_eq!(devws.credit("claude").unwrap(), None);
    }

    #[test]
    fn it_reads_states_limits_and_panes() {
        let dir = TempDir::new().unwrap();
        let (devws, log) = command_devws(&dir);

        assert_eq!(devws.pane_state("%1").unwrap(), PaneState::Working);
        assert_eq!(devws.pane_state("%2").unwrap(), PaneState::Gone);
        assert_eq!(devws.pane_state("%3").unwrap(), PaneState::Done);
        assert_eq!(
            devws.limits("claude").unwrap(),
            Limits {
                five_hour: Some(42),
                week: Some(63)
            }
        );
        assert_eq!(
            devws.limits("codex").unwrap(),
            Limits {
                five_hour: None,
                week: None
            }
        );
        assert_eq!(
            devws.pane_with_role("dev-app", "agent").unwrap().as_deref(),
            Some("%2")
        );
        assert_eq!(
            devws
                .pane_with_role("dev-app", "team-log")
                .unwrap()
                .as_deref(),
            Some("%3")
        );
        assert_eq!(devws.pane_with_role("dev-app", "database").unwrap(), None);
        devws
            .set_pane_option("%7", "@devagentics_agent", "backend-1")
            .unwrap();

        let calls = calls(&log);
        assert!(
            calls.contains(
                &"tmux list-panes -s -t =dev-app -F #{pane_id} #{@devws_role}".to_string()
            )
        );
        assert!(
            calls.contains(&"tmux set-option -p -t %7 @devagentics_agent backend-1".to_string())
        );
    }

    #[test]
    fn it_tells_a_busy_agent_from_a_gone_one() {
        let dir = TempDir::new().unwrap();
        let (devws, log) = command_devws(&dir);

        assert_eq!(
            devws.send("%3", "line one\nline two").unwrap(),
            Delivery::Delivered
        );
        assert_eq!(
            devws.send("%1", "later").unwrap(),
            Delivery::Busy(PaneState::Working)
        );
        assert_eq!(devws.send("%2", "nobody").unwrap(), Delivery::Gone);
        // The text goes in on standard input, whole.
        assert_eq!(
            fs::read_to_string(format!("{}.sent", log.display())).unwrap(),
            "line one\nline twolaternobody"
        );
    }
}
