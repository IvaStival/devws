mod accounts;
mod agent_args;
mod approvals;
mod archive;
mod background;
mod bench;
mod board;
mod board_plan;
mod board_tui;
mod board_usage;
mod board_view;
mod check_logs;
mod check_profiles;
mod checks;
mod code_access;
mod context_limit;
mod delegation;
mod design;
mod details_view;
mod devws;
mod executable;
mod execution;
mod failures;
mod graph;
mod history;
mod home;
mod host_load;
mod http;
mod idle;
mod images;
mod integration;
mod lanes;
mod leader;
mod log;
mod mcp;
mod memory;
mod milestones;
mod needs_you;
mod notes;
mod opencode;
mod opencode_worker;
mod orders;
mod pairing;
mod panel_view;
mod performance;
mod permission_text;
mod plain_words;
mod plans;
mod preview;
mod previews;
mod providers;
mod prs;
mod questions;
mod recovery;
mod reference_repos;
mod references;
mod review_checkouts;
mod reviews;
mod roles;
mod router;
mod runner;
mod seen;
mod skills;
mod slices;
mod specs;
mod start;
mod state;
mod status;
mod task;
mod team;
mod telegram;
mod telegram_view;
mod telemetry;
mod terminal_image;
mod usage_ledger;
mod watch;
mod web;
mod web_approvals;
mod web_design;
mod web_files;
mod web_needs;
mod web_previews;
mod web_slices;
mod web_team;
mod worker;
mod worker_tools;
mod workflow;

use anyhow::{Context, Result, bail, ensure};
use clap::{Parser, Subcommand, ValueEnum};
use devws::{CommandDevws, Devws};
use home::Home;
use std::io::Read;
use std::path::PathBuf;
use std::time::Duration;
use task::Task;
use team::Team;

#[derive(Parser)]
#[command(
    name = "devagentics",
    version,
    about = "Agent teams on top of devws: a leader, and the agents it opens"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    WorkerMcp {
        task: String,
        agent: String,
        #[arg(long)]
        identity: PathBuf,
    },
    WorkerPanel {
        task: String,
        agent: String,
        #[arg(long)]
        identity: PathBuf,
        #[arg(long)]
        model: Option<String>,
    },
    /// Inside an image's dialog: the placeholders the terminal draws it in
    #[command(hide = true)]
    ImagePlaceholders {
        columns: u16,
        rows: u16,
        /// The image's note, shown above it
        #[arg(long, default_value = "")]
        caption: String,
    },
    /// A task's preview forwarder: 127.0.0.1 ports to the preview's sockets
    #[command(hide = true)]
    PreviewForward { task: String },
    /// A reviewed leader on OpenCode, started by devws's agent runner
    #[command(hide = true)]
    OpencodeLeader {
        task: String,
        /// The devagentics command its prompt and read rule name
        #[arg(long)]
        command: String,
        #[arg(long)]
        model: Option<String>,
        #[arg(long)]
        leader_cli: bool,
        #[arg(last = true)]
        message: String,
    },
    /// Structured application planning and independent review controls
    Workflow {
        task: String,
        action: String,
        /// JSON arguments (defaults to an empty object)
        #[arg(long, default_value = "{}", conflicts_with = "input_file")]
        input: String,
        /// Read the JSON object from a file instead of a command argument
        #[arg(long)]
        input_file: Option<PathBuf>,
    },
    /// Submit a review from its assigned read-only reviewer pane
    ReviewSubmit {
        task: String,
        review: String,
        #[arg(long)]
        input: String,
    },
    /// A task: one branch, one team
    Task {
        #[command(subcommand)]
        action: TaskAction,
    },
    /// The team's history in the repo (.devagentics/history/<task>/)
    History {
        #[command(subcommand)]
        action: HistoryAction,
    },
    /// Measure a team run: first-pass acceptance, corrections and their
    /// causes, waits, what you had to do and the cost
    Bench {
        #[command(subcommand)]
        action: BenchAction,
    },
    /// Run checks for an exact delivered order
    Check {
        #[command(subcommand)]
        action: CheckAction,
    },
    /// Amend an existing order
    Order {
        #[command(subcommand)]
        action: OrderAction,
    },
    /// The roles agents can have
    Role {
        #[command(subcommand)]
        action: RoleAction,
    },
    /// The skills agents are offered: built in, yours and the repo's
    Skill {
        #[command(subcommand)]
        action: SkillAction,
    },
    /// Team agents on opencode: the switches and the models
    Opencode {
        #[command(subcommand)]
        action: OpencodeAction,
    },
    /// The leader's program
    Leader {
        #[command(subcommand)]
        action: LeaderAction,
    },
    /// The plan of a task
    Plan {
        #[command(subcommand)]
        action: PlanAction,
    },
    /// Design references: the user's images, and the designers' directions
    /// the user approves before a designer plans
    References {
        #[command(subcommand)]
        action: ReferencesAction,
    },
    /// A factory-floor agent asks about its order (in its pane): the senior
    /// who planned it answers, or the leader
    Ask { question: String },
    /// A senior answers a question it was asked (in its pane)
    Answer { question: String, answer: String },
    /// An agent reports on its order (run by the agent itself, in its pane)
    Report {
        #[arg(long)]
        order: String,
        #[arg(value_enum)]
        outcome: ReportOutcome,
        /// What it did, or what stops it
        summary: String,
    },
    /// The leader's tools, as an MCP server on standard input and output
    Mcp {
        task: String,
        #[arg(long, hide = true)]
        leader_cli_catalog: bool,
    },
    /// Read-only CLI for an opted-in leader, from the task worktree root
    LeaderRead {
        task: String,
        #[command(subcommand)]
        view: LeaderReadView,
    },
    /// Your validated slices: list them, and start one
    Slice {
        #[command(subcommand)]
        action: SliceAction,
    },
    /// The team board and the dispatcher (the workspace's team pane)
    Board {
        task: String,
        /// Print the board as text, once, and stop (no dispatcher)
        #[arg(long)]
        once: bool,
        #[arg(long, default_value_t = 100)]
        width: u16,
        /// Rows of the printed board; 0 is as many as it takes
        #[arg(long, default_value_t = 0)]
        height: u16,
        /// Initial board view
        #[arg(long, value_enum, default_value_t = board_view::View::Overview)]
        view: board_view::View,
    },
    /// The devws page (http://127.0.0.1:13100): every team, its images to
    /// approve and its reference images; one for the machine, which a board
    /// starts when it does not run
    Web,
    /// The teams in Telegram, for your phone: what needs you, with buttons,
    /// in each team's topic of your group; your words go to its leader. With
    /// no action, the service itself (a board starts it once paired)
    Telegram {
        #[command(subcommand)]
        action: Option<TelegramAction>,
    },
    /// The dispatcher and the log of a task, as plain lines
    Watch {
        task: String,
        /// One pass, then stop
        #[arg(long)]
        once: bool,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum Switch {
    On,
    Off,
}

#[derive(Subcommand)]
enum LeaderReadView {
    /// Read pending Leader messages without acknowledging them
    Inbox,
    /// Compact task progress
    Progress,
    /// A single order and its check evidence
    Order { id: String },
    /// A part of the leader's role its prompt leaves out (accounts, reviewed, legacy)
    Guide { topic: String },
}

#[derive(Subcommand)]
enum BenchAction {
    /// A task's run
    Report {
        task: String,
        /// As JSON, to collect runs
        #[arg(long)]
        json: bool,
        /// A leader transcript (Codex rollout or Claude session JSONL) to
        /// count its CLI reads in; repeat it for a leader that moved
        #[arg(long = "leader-transcript")]
        leader_transcripts: Vec<PathBuf>,
    },
    /// Two tasks' runs side by side (a legacy and a reviewed one)
    Compare { first: String, second: String },
}

#[derive(Subcommand)]
enum HistoryAction {
    /// Write what the task accepted, its plan and execution plans into the
    /// repo and commit them on the task's branch (each accepted step does it
    /// too)
    Save { task: String },
}

#[derive(Subcommand)]
enum CheckAction {
    Run {
        #[arg(long)]
        order: String,
        #[arg(long)]
        task: Option<String>,
    },
}

#[derive(Subcommand)]
enum OrderAction {
    Amend {
        id: String,
        #[arg(long)]
        task: Option<String>,
        #[arg(long, required = true)]
        allow: Vec<String>,
        #[arg(long)]
        reason: String,
    },
}

#[derive(Subcommand)]
enum SliceAction {
    /// Each slice: its check card, your start choice and verdicts, why it waits
    List { task: String },
    /// Start a slice: be grilled first, add a note, or let the leader go on
    /// its recommendations
    Start {
        task: String,
        milestone: String,
        #[arg(long)]
        grill: bool,
        #[arg(long)]
        note: Option<String>,
        #[arg(long)]
        go: bool,
    },
    /// Your verdict on a slice's check card: yes, change (with --note: what
    /// to change) or no (reverts it)
    Verdict {
        task: String,
        milestone: String,
        verdict: SliceVerdictArg,
        #[arg(long)]
        note: Option<String>,
    },
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum SliceVerdictArg {
    Yes,
    Change,
    No,
}

#[derive(Subcommand)]
enum ReferenceAction {
    /// Add one, read-only
    Add {
        /// A folder with a git repo, owner/repo or a URL
        spec: String,
        /// The branch to read
        #[arg(long)]
        branch: String,
        /// Its name for the tools; the spec's last part by default
        #[arg(long)]
        name: Option<String>,
    },
    /// The task's reference repos and the other teams' repos
    List,
    /// Remove one (a clone the task made goes with it)
    Remove { name: String },
}

#[derive(Subcommand)]
enum TelegramAction {
    /// Checks your bot's token (typed, never shown) and pairs your Telegram
    /// group with `/pair <code>`
    Setup,
    /// Whether it is set up and paired
    Status,
    /// Deletes its settings and token on this machine
    Off,
}

/// A line from the terminal without echoing it (a token); a plain line when
/// stdin is not a terminal.
fn read_hidden_line() -> Result<String> {
    // SAFETY: termios is read, changed and put back on stdin only.
    let mut terminal: libc::termios = unsafe { std::mem::zeroed() };
    let is_terminal = unsafe { libc::tcgetattr(0, &mut terminal) } == 0;
    if is_terminal {
        let mut hidden = terminal;
        hidden.c_lflag &= !libc::ECHO;
        unsafe { libc::tcsetattr(0, libc::TCSANOW, &hidden) };
    }
    let mut line = String::new();
    let read = std::io::stdin().read_line(&mut line);
    if is_terminal {
        unsafe { libc::tcsetattr(0, libc::TCSANOW, &terminal) };
    }
    read.context("reading the token")?;
    Ok(line.trim().to_string())
}

#[derive(Subcommand)]
enum TaskAction {
    /// Make the task for a worktree, or find it; prints its id, the leader's
    /// agent and the leader's arguments file (what `devws agentic` calls)
    Start {
        folder: PathBuf,
        /// Explicitly create a legacy task; existing tasks always keep their workflow
        #[arg(long)]
        legacy: bool,
        /// The devws agent that leads, instead of the leader role's; kept
        /// for the task
        #[arg(long)]
        leader: Option<String>,
    },
    /// The devws agent that leads a worktree's team: its task's leader, or
    /// the leader role's when there is no task yet
    Leader { folder: PathBuf },
    /// You approve the plan: agents that write may start
    Approve { task: String },
    /// Where the team stands
    Status { task: String },
    /// What delegating each step cost: attempts, orders, agents, wall time
    /// and the workers' tokens
    Report {
        task: String,
        /// The report as JSON
        #[arg(long)]
        json: bool,
    },
    /// Stop new deliveries and new agents
    Pause {
        task: String,
        #[arg(long)]
        interrupt: bool,
    },
    /// Take it off pause, and start again the agents whose panels went
    Resume { task: String },
    /// Stop every agent (the worktrees stay)
    Cancel { task: String },
    /// Forget the sources of finished checks and stopped agents, and remove
    /// review checkouts: they slow every state read and fill the disk. A
    /// dispatcher does it too when it starts
    Prune { task: String },
    /// Put a stopped task away: save its history, free its checkouts and
    /// snapshots, and move its folder to the home's archive/. Its id is free
    /// again. Lanes stay unless --delete-lanes, which removes only clean
    /// lanes whose commits the task branch holds (--force removes them all).
    /// Branches are never deleted
    Archive {
        task: String,
        #[arg(long)]
        delete_lanes: bool,
        #[arg(long)]
        force: bool,
    },
    /// You let Codex run this task's read-only code reviewers (on) or not
    /// (off). In its read-only sandbox it cannot write, but its shell can
    /// read host files; writers always run on Claude.
    CodexReviewers { task: String, switch: Switch },
    /// You put this reviewed task's whole team, leader included, on Codex
    /// (on) or not (off). Codex cannot turn its shell off: a worker's writes
    /// stay in its snapshot and nothing has network, but its shell can read
    /// host files. Restart the leader to move it
    CodexTeam { task: String, switch: Switch },
    /// You work this task in validated slices (on): small slices you check
    /// before what builds on them starts; or as milestones as before (off)
    Slices { task: String, switch: Switch },
    /// The leader settles what would wait for you (slice starts and checks,
    /// routine permissions, plan revisions, questions it recommends an
    /// answer for) and lists each for you to check after (on); or asks you
    /// each time (off). Pushes, another Docker daemon and what is hard to
    /// undo always ask
    LeaderApproves { task: String, switch: Switch },
    /// What the leader approved in your place: the list to check, or OK or
    /// Undo one of them
    Approvals {
        task: String,
        /// You agree with it: it leaves the list
        #[arg(long, conflicts_with = "undo")]
        ok: Option<String>,
        /// Reverse it: a slice is reverted with what started on it, a
        /// permission revoked, a decision goes back to the leader
        #[arg(long)]
        undo: Option<String>,
        /// Your words for the leader, with --undo
        #[arg(long, requires = "undo")]
        note: Option<String>,
    },
    /// devAgentics pushes the branch and updates the draft pull request to
    /// main by itself, on each slice's Yes and whenever the leader is asked
    /// (on); or only with your approval each time (off)
    Publish { task: String, switch: Switch },
    /// Prefer direct CLI reads for a reviewed leader on any program
    LeaderCli { task: String, switch: Switch },
    /// Your agents compact their conversation once it fills this share of
    /// the model's context (10-90, like 50), or when their program decides
    /// (off). Claude and Codex take it; managed workers from their next
    /// turn, the leader and panel agents when they start again
    CompactAt { task: String, share: String },
    /// You route this task's items by risk (on, the default) or give every
    /// item the standard process (off): the benchmark's control arm, and the
    /// rollback if light items let defects through
    Routing { task: String, switch: Switch },
    /// You turn the code graph (Graphify, code only and offline) on or off
    /// for this task's leader and workers: built per commit in the task
    /// folder, never in the project
    Graph { task: String, switch: Switch },
    /// Other projects the team reads and never writes: a folder, owner/repo
    /// or a URL, at a branch. The leader reads them with repo=<name>,
    /// workers with reference_read and reference_search
    Reference {
        task: String,
        #[command(subcommand)]
        action: ReferenceAction,
    },
    /// You allow a step more attempts than the task's limit (orders and
    /// reviews asking for changes): `limit` in all; the leader is told. The
    /// leader can raise the limit itself (allow_attempts) only while the
    /// factory floor has the step; the expert's tries are yours to give.
    /// With every try used, you pair with the leader instead. On the board:
    /// `+` on a step gives it one more.
    Attempts {
        task: String,
        step: String,
        limit: u32,
    },
    /// The tasks
    List,
}

#[derive(Subcommand)]
enum SkillAction {
    /// Every skill: its name, where it comes from, what it is for and when
    /// it is offered
    List {
        /// A repo whose own `.devws/skills` count
        #[arg(long)]
        repo: Option<PathBuf>,
    },
    /// A skill's whole text
    Show {
        name: String,
        /// A repo whose own `.devws/skills` count
        #[arg(long)]
        repo: Option<PathBuf>,
    },
}

#[derive(Subcommand)]
enum RoleAction {
    /// The roles, and where each comes from
    List {
        /// A repo whose own `.devws/roles` count
        #[arg(long)]
        repo: Option<PathBuf>,
    },
    /// Change a role's model, effort or approvals in its file; an empty
    /// value removes it, for the program's default. Agents started from now
    /// on use it; running ones keep theirs.
    Set {
        role: String,
        #[arg(long)]
        model: Option<String>,
        #[arg(long)]
        effort: Option<String>,
        #[arg(long)]
        approvals: Option<String>,
        /// A repo whose own `.devws/roles` count
        #[arg(long)]
        repo: Option<PathBuf>,
    },
    /// The values a role's program takes for a setting, one a line (for a
    /// model, the known ones: any other may be typed)
    Choices {
        role: String,
        setting: SettingArg,
        /// A repo whose own `.devws/roles` count
        #[arg(long)]
        repo: Option<PathBuf>,
    },
}

#[derive(Subcommand)]
enum OpencodeAction {
    /// The switches, the groups' models and the account, tab-separated
    Show,
    /// Turn a switch on or off. `global` is mandatory: while it is off,
    /// opencode runs no agent, whatever the groups' switches say
    Switch { switch: SwitchArg, state: OnOff },
    /// The model a group runs on opencode (`provider/model`, as `opencode
    /// models` lists it); an empty one removes it
    Model { group: GroupArg, model: String },
    /// The devws agent that runs opencode (`DEVWS_AGENTS`)
    Account { name: String },
}

#[derive(Clone, Copy, ValueEnum)]
enum SwitchArg {
    Global,
    Floor,
    Senior,
    /// A reviewed task's leader, when Claude and Codex have both run out
    Leader,
}

#[derive(Clone, Copy, ValueEnum)]
enum GroupArg {
    Floor,
    Senior,
    Leader,
}

#[derive(Clone, Copy, PartialEq, ValueEnum)]
enum OnOff {
    On,
    Off,
}

#[derive(Clone, Copy, ValueEnum)]
enum SettingArg {
    Model,
    Effort,
    Approvals,
}

impl From<SettingArg> for roles::Setting {
    fn from(setting: SettingArg) -> Self {
        match setting {
            SettingArg::Model => roles::Setting::Model,
            SettingArg::Effort => roles::Setting::Effort,
            SettingArg::Approvals => roles::Setting::Approvals,
        }
    }
}

#[derive(Subcommand)]
enum LeaderAction {
    /// Move the leader to its other program (its role's or its fallback's)
    /// now, even in the middle of its turn; the board does it
    Switch {
        task: String,
        /// Why, for the log and the new leader
        #[arg(long)]
        reason: Option<String>,
    },
    /// Move the leader to an account you pick, any that can lead, now, even
    /// in the middle of its turn; it starts there from then on
    Use {
        task: String,
        /// The devws account (`leader choices` lists them)
        agent: String,
        /// Why, for the log and the new leader
        #[arg(long)]
        reason: Option<String>,
    },
    /// Start the leader again on its account now, even in the middle of its
    /// turn: it loads its tools and role as installed now
    Restart {
        task: String,
        /// Why, for the log and the new session
        #[arg(long)]
        reason: Option<String>,
    },
    /// The accounts that can lead: name, program and how each stands, tab-separated
    Choices { task: String },
}

#[derive(Subcommand)]
enum PlanAction {
    /// Store a plan, given on standard input: from an agent's pane, the
    /// task's plan until the user approves one, then a senior's execution
    /// plan for the step it was ordered
    Write {
        /// The task's plan of this task, from anywhere
        #[arg(long)]
        task: Option<String>,
    },
    /// Print a step's execution plan
    Show {
        step: String,
        /// The task; by default the one whose agent runs in this pane
        #[arg(long)]
        task: Option<String>,
    },
}

#[derive(Subcommand)]
enum ReferencesAction {
    /// The page where you see and answer them
    Url { task: String },
    /// What waits for your answer, and what you answered
    List { task: String },
    /// Give the designers an image of your own
    Give {
        task: String,
        image: PathBuf,
        /// What to take from it
        #[arg(long, default_value = "")]
        note: String,
    },
    /// Put images the team made on the page for you to answer: file=note
    Show {
        task: String,
        step: String,
        /// Each image as path="what to look at"
        #[arg(required = true)]
        images: Vec<String>,
    },
    /// Take back a step's images waiting for you, when they no longer matter
    Withdraw {
        task: String,
        step: String,
        /// Why, for the designer and the history
        #[arg(long)]
        reason: String,
    },
    /// Draw one image in this terminal (u1, or G9/1/r2 from `list`)
    View { task: String, id: String },
    /// Answer a step's waiting references: each one approved or rejected
    Answer {
        task: String,
        step: String,
        /// References you approve (r1,r3)
        #[arg(long, value_delimiter = ',')]
        approve: Vec<String>,
        /// References you reject (r2)
        #[arg(long, value_delimiter = ',')]
        reject: Vec<String>,
        /// A comment on one reference: r2="less shadow"
        #[arg(long = "comment-on")]
        comment_on: Vec<String>,
        /// A comment on the whole round
        #[arg(long)]
        comment: Option<String>,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum ReportOutcome {
    Done,
    Blocked,
}

fn this_pane() -> Result<String> {
    std::env::var("TMUX_PANE").context("this is run by a team agent, in its pane (no TMUX_PANE)")
}

/// Claude, Codex, opencode or Antigravity: the program of the role's agent (`claude_work` is a
/// Claude account), which decides the values its settings take.
fn role_kind(
    home: &Home,
    repo: Option<&std::path::Path>,
    name: &str,
    devws: &dyn devws::Devws,
) -> Result<providers::Kind> {
    let roles = roles::Roles::load(home, repo)?;
    let role = roles
        .get(name)
        .with_context(|| format!("no role is named {name}"))?;
    devws.agent_kind(&role.agent)
}

/// The task whose agent runs in this pane.
fn task_of_this_pane(home: &Home) -> Result<Task> {
    let pane = this_pane()?;
    for id in home.task_ids()? {
        let task = Task::open(home, &id)?;
        if task.state()?.agent_in_pane(&pane).is_some() {
            return Ok(task);
        }
    }
    bail!("{pane} is not the pane of an agent of any task")
}

fn task_of_control_pane(home: &Home, devws: &dyn devws::Devws) -> Result<Task> {
    let pane = this_pane()?;
    for id in home.task_ids()? {
        let task = Task::open(home, &id)?;
        if task.state()?.agent_in_pane(&pane).is_some()
            || devws
                .pane_with_role(&task.config()?.workspace, "agent")?
                .as_deref()
                == Some(&pane)
        {
            return Ok(task);
        }
    }
    bail!("no task for this pane; pass --task <task>")
}

fn task_list(home: &Home) -> Result<String> {
    let mut lines = Vec::new();
    for id in home.task_ids()? {
        let task = Task::open(home, &id)?;
        let (config, state) = (task.config()?, task.state()?);
        let accepted = state
            .steps
            .iter()
            .filter(|step| step.status == state::StepStatus::Accepted)
            .count();
        let phase = if state.paused {
            "paused"
        } else if state.approved {
            "approved"
        } else {
            "planning"
        };
        lines.push(format!(
            "{id}  {}  {phase}  {} of {} steps accepted  {} agents running",
            config.branch,
            accepted,
            state.steps.len(),
            state.agents.iter().filter(|agent| agent.live).count()
        ));
    }
    Ok(if lines.is_empty() {
        "No tasks yet: `devws agentic` starts one.".to_string()
    } else {
        lines.join("\n")
    })
}

fn run() -> Result<()> {
    let cli = Cli::parse();
    let home = Home::from_env()?;
    let devws = CommandDevws::from_env();
    let open = |id: &str| Task::open(&home, id);

    match cli.command {
        Command::WorkerMcp {
            task,
            agent,
            identity,
        } => worker_tools::mcp(&open(&task)?, &agent, &identity)?,
        Command::ImagePlaceholders {
            columns,
            rows,
            caption,
        } => terminal_image::draw_placeholders(columns, rows, &caption)?,
        Command::PreviewForward { task } => preview::forward(&open(&task)?)?,
        Command::OpencodeLeader {
            task,
            command,
            model,
            leader_cli,
            message,
        } => opencode_worker::run_leader(
            &open(&task)?,
            &command,
            model.as_deref(),
            leader_cli,
            &message,
        )?,
        Command::WorkerPanel {
            task,
            agent,
            identity,
            model,
        } => worker_tools::panel(&open(&task)?, &agent, &identity, model.as_deref())?,
        Command::Workflow {
            task,
            action,
            input,
            input_file,
        } => {
            let task = open(&task)?;
            let input = match input_file {
                Some(path) => std::fs::read_to_string(path)?,
                None => input,
            };
            let input: serde_json::Value = serde_json::from_str(&input)?;
            println!(
                "{}",
                serde_json::to_string_pretty(&workflow::call(&task, &action, &input)?)?
            );
        }
        Command::ReviewSubmit {
            task,
            review,
            input,
        } => {
            let task = open(&task)?;
            let input: serde_json::Value = serde_json::from_str(&input)?;
            reviews::submit(
                &task,
                &this_pane()?,
                &review,
                serde_json::from_value(input["verdict"].clone())?,
                serde_json::from_value(input["findings"].clone())?,
                input["summary"].as_str().context("summary required")?,
            )?;
            println!("Review recorded; only the leader may accept and merge.");
        }
        Command::Task { action } => match action {
            TaskAction::Start {
                folder,
                leader,
                legacy,
            } => {
                let command = executable::own()?.display().to_string();
                let started = if legacy {
                    start::start_task(&home, &devws, &folder, &command, leader.as_deref())?
                } else {
                    start::start_task_with_workflow(
                        &home,
                        &devws,
                        &folder,
                        &command,
                        leader.as_deref(),
                        execution::Workflow::Reviewed,
                    )?
                };
                println!(
                    "{}\n{}\n{}",
                    started.id,
                    started.leader_agent,
                    started.args_file.display()
                );
            }
            TaskAction::Leader { folder } => println!("{}", start::leader_for(&home, &folder)?),
            TaskAction::Approve { task } => {
                Team {
                    task: &open(&task)?,
                    home: &home,
                    devws: &devws,
                }
                .approve()?;
                println!("Plan approved: agents that write may start.");
            }
            TaskAction::Report { task, json } => {
                let report = delegation::report_for(&open(&task)?)?;
                if json {
                    println!("{}", serde_json::to_string_pretty(&report)?);
                } else {
                    println!("{}", delegation::text(&report));
                }
            }
            TaskAction::Status { task } => println!(
                "{}",
                serde_json::to_string_pretty(&status::summary(&open(&task)?, &devws, &home)?)?
            ),
            TaskAction::Pause { task, interrupt } => {
                Team {
                    task: &open(&task)?,
                    home: &home,
                    devws: &devws,
                }
                .pause_mode(interrupt, std::env::var("TMUX_PANE").ok().as_deref())?;
                println!("Paused: nothing new is delivered or started.");
            }
            TaskAction::Resume { task } => {
                let restarted = Team {
                    task: &open(&task)?,
                    home: &home,
                    devws: &devws,
                }
                .resume()?;
                println!(
                    "Resumed.{}",
                    if restarted.is_empty() {
                        String::new()
                    } else {
                        format!(" Started again: {}.", restarted.join(", "))
                    }
                );
            }
            TaskAction::Cancel { task } => {
                Team {
                    task: &open(&task)?,
                    home: &home,
                    devws: &devws,
                }
                .cancel()?;
                println!("Every agent is stopped; the worktrees stay.");
            }
            TaskAction::Archive {
                task,
                delete_lanes,
                force,
            } => {
                let archived = archive::archive(&home, &open(&task)?, delete_lanes, force)?;
                println!("Archived to {}.", archived.moved_to.display());
                for removed in &archived.worktrees_removed {
                    println!("  removed {}", removed.display());
                }
                for (kept, reason) in &archived.worktrees_kept {
                    println!("  kept {}: {reason}", kept.display());
                }
            }
            TaskAction::Prune { task } => {
                let task = open(&task)?;
                let pruned = runner::prune(&task)?;
                let swept = review_checkouts::sweep(&task)?;
                let summary = pruned.summary();
                println!(
                    "{}{}; removed {} review checkouts and {} settled candidate refs.",
                    summary[..1].to_uppercase(),
                    &summary[1..],
                    swept.checkouts_removed,
                    swept.refs_removed
                );
            }
            TaskAction::CodexReviewers { task, switch } => {
                let enabled = matches!(switch, Switch::On);
                open(&task)?.transaction(|tx| {
                    tx.state.codex_reviewers = enabled;
                    tx.log(
                        log::Kind::Review,
                        None,
                        None,
                        if enabled {
                            "the user let Codex run read-only code reviewers"
                        } else {
                            "code reviewers run on Claude"
                        },
                    );
                    Ok(())
                })?;
                println!(
                    "{}",
                    if enabled {
                        "Code reviewers started from now on may run on Codex (read-only)."
                    } else {
                        "Code reviewers started from now on run on Claude."
                    }
                );
            }
            TaskAction::CompactAt { task, share } => {
                let share = context_limit::parse(&share)?;
                open(&task)?.transaction(|tx| {
                    tx.state.compact_at = share;
                    let what = match share {
                        Some(percent) => format!(
                            "the user had the agents compact at {percent}% of their context"
                        ),
                        None => "the user left compacting to each program again".to_string(),
                    };
                    tx.log(log::Kind::Leader, None, None, &what);
                    Ok(())
                })?;
                println!(
                    "{}",
                    match share {
                        Some(percent) => format!(
                            "Claude and Codex agents compact at {percent}% of their context: managed workers from their next turn, the leader after `devagentics leader restart {task}`."
                        ),
                        None => "Each program compacts when it decides again.".to_string(),
                    }
                );
            }
            TaskAction::Slices { task, switch } => {
                let on = matches!(switch, Switch::On);
                slices::set_enabled(&open(&task)?, on)?;
                println!(
                    "{}",
                    if on {
                        "Validated slices are on: the leader plans the remaining work as slices you check."
                    } else {
                        "Validated slices are off: milestones work as before."
                    }
                );
            }
            TaskAction::LeaderApproves { task, switch } => {
                let on = matches!(switch, Switch::On);
                approvals::set_enabled(&open(&task)?, on)?;
                println!(
                    "{}",
                    if on {
                        "Leader approves is on: the leader settles what would wait for you and lists it; check the list with `devagentics task approvals`."
                    } else {
                        "Leader approves is off: the leader asks you again. What it approved stays on your list."
                    }
                );
            }
            TaskAction::Approvals {
                task,
                ok,
                undo,
                note,
            } => {
                let task = open(&task)?;
                if let Some(id) = ok {
                    approvals::ok(&task, &id)?;
                    println!("{id}: OK, off your list.");
                } else if let Some(id) = undo {
                    println!("{id} undone: {}.", approvals::undo(&task, &id, note)?);
                } else {
                    let state = task.state()?;
                    let listed = approvals::to_check(&state);
                    if listed.is_empty() {
                        println!("Nothing the leader approved waits for your check.");
                    }
                    for approval in listed {
                        println!(
                            "{}  {:<10} {}  →  {}{}",
                            approval.id,
                            approval.kind.label(),
                            approval.title,
                            approval.decision,
                            if approval.reason.is_empty() {
                                String::new()
                            } else {
                                format!("\n      {}", approval.reason)
                            }
                        );
                    }
                }
            }
            TaskAction::Publish { task, switch } => {
                let on = matches!(switch, Switch::On);
                prs::set_publish(&open(&task)?, on)?;
                println!(
                    "{}",
                    if on {
                        "Publishing is on: each slice's Yes pushes the branch and updates the draft pull request."
                    } else {
                        "Publishing is off: the leader asks your approval before each push."
                    }
                );
            }
            TaskAction::CodexTeam { task, switch } => {
                let enabled = matches!(switch, Switch::On);
                accounts::set_codex_team(&open(&task)?, enabled)?;
                println!(
                    "{}",
                    if enabled {
                        "The team runs on Codex from now on: agents started from now, and the leader once restarted."
                    } else {
                        "Writers and the leader run on Claude from now on; reviewers stay as codex-reviewers says."
                    }
                );
            }
            TaskAction::LeaderCli { task, switch } => {
                let enabled = matches!(switch, Switch::On);
                open(&task)?.transaction(|tx| {
                    anyhow::ensure!(
                        !enabled || tx.state.workflow == execution::Workflow::Reviewed,
                        "leader CLI requires a reviewed task"
                    );
                    tx.state.leader_cli = enabled;
                    Ok(())
                })?;
                println!(
                    "Leader CLI {}. Reopen the leader to refresh its instructions.",
                    if enabled { "enabled" } else { "disabled" }
                );
            }
            TaskAction::Routing { task, switch } => {
                let task = open(&task)?;
                let mut config = task.config()?;
                config.routing = match switch {
                    Switch::On => execution::RoutingMode::On,
                    Switch::Off => execution::RoutingMode::Off,
                };
                task.write_config(&config)?;
                task.transaction(|tx| {
                    let text = format!("the user turned risk routing {:?}", config.routing);
                    tx.log(log::Kind::Review, None, None, &text.to_lowercase());
                    Ok(())
                })?;
                println!(
                    "{}",
                    match config.routing {
                        execution::RoutingMode::On =>
                            "Risk routing is on: light items need no reviewer.",
                        execution::RoutingMode::Off =>
                            "Risk routing is off: every item gets the standard process.",
                    }
                );
            }
            TaskAction::Graph { task, switch } => {
                let enabled = matches!(switch, Switch::On);
                if enabled {
                    graph::Graphify::from_env()?.available()?;
                }
                open(&task)?.transaction(|tx| {
                    tx.state.graph_enabled = enabled;
                    tx.log(
                        log::Kind::Review,
                        None,
                        None,
                        if enabled {
                            "the user turned the code graph on"
                        } else {
                            "the user turned the code graph off"
                        },
                    );
                    Ok(())
                })?;
                println!(
                    "{}",
                    if enabled {
                        "The code graph is on: the leader and workers can ask it (graph)."
                    } else {
                        "The code graph is off."
                    }
                );
            }
            TaskAction::Reference { task, action } => {
                let task = open(&task)?;
                match action {
                    ReferenceAction::Add { spec, branch, name } => {
                        let added = reference_repos::add(&task, &spec, &branch, name.as_deref())?;
                        println!(
                            "Added {} at {} ({}): the team reads it with repo \"{}\" and never writes it.",
                            added.name,
                            added.branch,
                            added.source.display(),
                            added.name
                        );
                    }
                    ReferenceAction::List => {
                        let names = reference_repos::names(&task)?;
                        if names.is_empty() {
                            println!("No reference repos and no other teams.");
                        }
                        for (name, branch) in names {
                            println!("{name}\t{branch}");
                        }
                    }
                    ReferenceAction::Remove { name } => {
                        reference_repos::remove(&task, &name)?;
                        println!("Removed {name}.");
                    }
                }
            }
            TaskAction::Attempts { task, step, limit } => {
                orders::allow_attempts(&open(&task)?, &step, limit)?;
                println!("Step {step} may have {limit} attempts in all.");
            }
            TaskAction::List => println!("{}", task_list(&home)?),
        },
        Command::Skill {
            action: SkillAction::List { repo },
        } => {
            print!(
                "{}",
                skills::Skills::load(&home, repo.as_deref())?.listing()
            );
        }
        Command::Skill {
            action: SkillAction::Show { name, repo },
        } => {
            print!(
                "{}",
                skills::Skills::load(&home, repo.as_deref())?.show(&name)?
            );
        }
        Command::Role {
            action: RoleAction::List { repo },
        } => {
            for role in roles::Roles::load(&home, repo.as_deref())?.all() {
                println!(
                    "{:<14} {:<7} {:<12} {:<18} {:<7} {:<11} {:<7} {}",
                    role.name,
                    role.group.name(),
                    role.agent,
                    role.model.as_deref().unwrap_or("-"),
                    role.effort.as_deref().unwrap_or("-"),
                    role.approvals.as_deref().unwrap_or("-"),
                    if role.writes { "writes" } else { "reads" },
                    role.source.label()
                );
            }
        }
        Command::Role {
            action:
                RoleAction::Set {
                    role,
                    model,
                    effort,
                    approvals,
                    repo,
                },
        } => {
            let changes: Vec<_> = [
                (roles::Setting::Model, model),
                (roles::Setting::Effort, effort),
                (roles::Setting::Approvals, approvals),
            ]
            .into_iter()
            .filter_map(|(setting, value)| value.map(|value| (setting, value)))
            .collect();
            if changes.is_empty() {
                bail!("say what to change: --model, --effort or --approvals");
            }
            let kind = role_kind(&home, repo.as_deref(), &role, &devws)?;
            let path = roles::set(&home, repo.as_deref(), &role, kind, &changes)?;
            println!(
                "{role} changed in {}. Agents started from now on use it; running ones keep theirs.",
                path.display()
            );
        }
        Command::Role {
            action:
                RoleAction::Choices {
                    role,
                    setting,
                    repo,
                },
        } => {
            let kind = role_kind(&home, repo.as_deref(), &role, &devws)?;
            for choice in roles::Setting::from(setting).choices(kind) {
                println!("{choice}");
            }
        }
        Command::Opencode { action } => {
            let mut settings = opencode::OpencodeSettings::load(&home)?;
            match action {
                OpencodeAction::Show => {
                    println!("{}", settings.describe());
                    return Ok(());
                }
                OpencodeAction::Switch { switch, state } => {
                    let on = state == OnOff::On;
                    match switch {
                        SwitchArg::Global => settings.enabled = on,
                        SwitchArg::Floor => settings.floor.enabled = on,
                        SwitchArg::Senior => settings.senior.enabled = on,
                        SwitchArg::Leader => settings.leader.enabled = on,
                    }
                }
                OpencodeAction::Model { group, model } => {
                    let model = model.trim();
                    if !model.is_empty() && !model.contains('/') {
                        bail!(
                            "name the model as provider/model, as `opencode models` lists it: {model}"
                        );
                    }
                    let settings = match group {
                        GroupArg::Floor => settings.group_mut(roles::Group::Floor)?,
                        GroupArg::Senior => settings.group_mut(roles::Group::Senior)?,
                        GroupArg::Leader => &mut settings.leader,
                    };
                    settings.model = Some(model.to_string()).filter(|model| !model.is_empty());
                }
                OpencodeAction::Account { name } => {
                    devws.agent_kind(&name).ok().filter(|kind| kind.provider().own_switches()).with_context(|| {
                        format!("{name} is not a devws opencode agent: register it in the devws menu")
                    })?;
                    settings.account = name;
                }
            }
            settings.save(&home)?;
            println!(
                "{}\nAgents started from now on follow it; running ones keep theirs.",
                settings.describe()
            );
        }
        Command::Leader {
            action: LeaderAction::Switch { task, reason },
        } => println!(
            "{}",
            leader::right_away(
                &open(&task)?,
                leader::request_switch(&home, &open(&task)?, &devws, reason.as_deref())?
            )?
        ),
        Command::Leader {
            action:
                LeaderAction::Use {
                    task,
                    agent,
                    reason,
                },
        } => println!(
            "{}",
            leader::right_away(
                &open(&task)?,
                leader::request_lead(&home, &open(&task)?, &devws, &agent, reason.as_deref())?
            )?
        ),
        Command::Leader {
            action: LeaderAction::Restart { task, reason },
        } => println!(
            "{}",
            leader::right_away(
                &open(&task)?,
                leader::request_restart(&open(&task)?, reason.as_deref())?
            )?
        ),
        Command::Leader {
            action: LeaderAction::Choices { task },
        } => {
            for line in leader::choices(&open(&task)?, &devws)? {
                println!("{line}");
            }
        }
        Command::Plan {
            action: PlanAction::Write { task },
        } => {
            let mut plan = String::new();
            std::io::stdin()
                .read_to_string(&mut plan)
                .context("reading the plan")?;
            let stored = match task {
                Some(id) => {
                    let task = open(&id)?;
                    Team {
                        task: &task,
                        home: &home,
                        devws: &devws,
                    }
                    .write_plan(&plan)?;
                    plans::Stored::Overall
                }
                None => {
                    let task = task_of_this_pane(&home)?;
                    plans::store(
                        &Team {
                            task: &task,
                            home: &home,
                            devws: &devws,
                        },
                        &this_pane()?,
                        &plan,
                    )?
                }
            };
            match stored {
                plans::Stored::Overall => println!(
                    "Plan stored. The leader goes through it with the user, who approves it."
                ),
                plans::Stored::Execution { step } => println!(
                    "Execution plan of step {step} stored. Report done; the leader accepts it and gives its steps to the factory floor."
                ),
            }
        }
        Command::Plan {
            action: PlanAction::Show { step, task },
        } => {
            let task = match task {
                Some(id) => open(&id)?,
                None => task_of_this_pane(&home)?,
            };
            print!("{}", plans::read(&task, &step)?);
        }
        Command::Ask { question } => {
            let task = task_of_this_pane(&home)?;
            println!("{}", questions::ask(&task, &this_pane()?, &question)?);
        }
        Command::Answer { question, answer } => {
            let task = task_of_this_pane(&home)?;
            let pane = this_pane()?;
            println!(
                "{}",
                questions::answer(&task, questions::Answerer::Pane(&pane), &question, &answer)?
            );
        }
        Command::Bench {
            action:
                BenchAction::Report {
                    task,
                    json,
                    leader_transcripts,
                },
        } => {
            let report = bench::report(&open(&task)?, &devws, &leader_transcripts)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                print!("{}", bench::render(&report));
            }
        }
        Command::Bench {
            action: BenchAction::Compare { first, second },
        } => {
            let first = bench::report(&open(&first)?, &devws, &[])?;
            let second = bench::report(&open(&second)?, &devws, &[])?;
            print!("{}", bench::compare(&first, &second));
        }
        Command::History {
            action: HistoryAction::Save { task },
        } => {
            let task = open(&task)?;
            if history::save(&task, None)? {
                println!(
                    "The team's history is committed on {}.",
                    task.config()?.branch
                );
            } else {
                println!("The team's history in the repo is up to date.");
            }
        }
        Command::Check {
            action: CheckAction::Run { order, task },
        } => {
            let task = match task {
                Some(id) => open(&id)?,
                None => task_of_control_pane(&home, &devws)?,
            };
            let pane = std::env::var("TMUX_PANE").ok();
            let agent_pane = if let Some(pane) = &pane {
                if task.state()?.agent_in_pane(pane).is_some() {
                    Some(pane.as_str())
                } else {
                    use devws::Devws;
                    if devws
                        .pane_with_role(&task.config()?.workspace, "agent")?
                        .as_deref()
                        != Some(pane)
                    {
                        bail!("not this task's leader or agent pane");
                    }
                    None
                }
            } else {
                None
            };
            let evidence = check_profiles::run(&task, &order, agent_pane)?;
            println!("{}", serde_json::to_string_pretty(&evidence.response())?);
            if !evidence.passed() {
                bail!("checks failed; see structured phase results");
            }
        }
        Command::Order {
            action:
                OrderAction::Amend {
                    id,
                    task,
                    allow,
                    reason,
                },
        } => {
            let task = match task {
                Some(id) => open(&id)?,
                None => task_of_control_pane(&home, &devws)?,
            };
            println!("{}", {
                if let Ok(pane) = std::env::var("TMUX_PANE") {
                    if task.state()?.agent_in_pane(&pane).is_some() {
                        bail!("order amendments require the leader or a local operator");
                    }
                }
                orders::amend(&task, &id, allow, &reason, "operator/leader CLI")?
            });
        }
        Command::Report {
            order,
            outcome,
            summary,
        } => {
            let pane = this_pane()?;
            let task = task_of_this_pane(&home)?;
            let (outcome, word) = match outcome {
                ReportOutcome::Done => (orders::Outcome::Done, "done"),
                ReportOutcome::Blocked => (orders::Outcome::Blocked, "blocked"),
            };
            let state = task.state()?;
            let reported = state.orders.iter().find(|each| each.id == order).cloned();
            let author = state
                .agents
                .iter()
                .find(|agent| agent.pane == pane)
                .map(|agent| agent.id.clone());
            println!(
                "{}",
                orders::report(
                    &task,
                    &pane,
                    &order,
                    outcome,
                    &summary,
                    orders::check_timeout()
                )?
            );
            // Every report is kept for the agents after it.
            if let (Some(reported), Some(author)) = (reported, author) {
                notes::record_report(&task, &devws, &author, &reported, word, &summary);
            }
        }
        Command::LeaderRead { task, view } => {
            anyhow::ensure!(
                task::slug(&task) == task,
                "INVALID_TASK: expected a task ID"
            );
            let task = open(&task)?;
            let folder = std::env::current_dir()?.canonicalize()?;
            anyhow::ensure!(
                task.config()?
                    .repos
                    .first()
                    .and_then(|repo| repo.worktree.canonicalize().ok())
                    .as_ref()
                    == Some(&folder),
                "WRONG_WORKTREE: run from the task's primary worktree root"
            );
            let state = task.state()?;
            anyhow::ensure!(
                state.workflow == execution::Workflow::Reviewed && state.leader_cli,
                "CLI_DISABLED: use the Leader MCP tools"
            );
            let started = telemetry::start(&task);
            // The first name is the one telemetry counts; the second picks
            // the same response limit the MCP tool has.
            let (operation, limit, snapshot) = match view {
                LeaderReadView::Progress => ("progress", "task_status", status::progress(&task)),
                LeaderReadView::Order { id } => ("order", "task_status", status::order(&task, &id)),
                LeaderReadView::Inbox => ("inbox", "leader_inbox", workflow::leader_inbox(&task)),
                LeaderReadView::Guide { topic } => (
                    "guide",
                    "application_workflow",
                    workflow::call(&task, "guide", &serde_json::json!({ "topic": topic })),
                ),
            };
            let printed = snapshot
                .and_then(|snapshot| mcp::fitting(limit, serde_json::to_string(&snapshot)?));
            if let Some(started) = started {
                let bytes = printed.as_ref().map_or(0, String::len);
                telemetry::cli(&task, operation, bytes, printed.is_err(), started);
            }
            println!("{}", printed?);
        }
        Command::Mcp {
            task,
            leader_cli_catalog,
        } => {
            let task = open(&task)?;
            mcp::Server {
                task: &task,
                home: &home,
                devws: &devws,
                gh: prs::gh_command(),
                leader_cli_catalog,
            }
            .serve(std::io::stdin().lock(), std::io::stdout().lock())?;
        }
        Command::Slice { action } => match action {
            SliceAction::List { task } => println!(
                "{}",
                serde_json::to_string_pretty(&slices::overview(&open(&task)?.state()?))?
            ),
            SliceAction::Start {
                task,
                milestone,
                grill,
                note,
                go,
            } => {
                let (choice, note) = slices::choice_of(grill, note, go)?;
                slices::start(&open(&task)?, &milestone, choice, note)?;
                println!("Slice {milestone} started: the leader is told.");
            }
            SliceAction::Verdict {
                task,
                milestone,
                verdict,
                note,
            } => {
                let verdict = match verdict {
                    SliceVerdictArg::Yes => slices::Verdict::Yes,
                    SliceVerdictArg::Change => slices::Verdict::Change,
                    SliceVerdictArg::No => slices::Verdict::No,
                };
                slices::verdict(&open(&task)?, &milestone, verdict, note)?;
                println!("Your verdict on slice {milestone} went to the leader.");
            }
        },
        Command::Board {
            task,
            once,
            width,
            height,
            view,
        } => {
            let task = open(&task)?;
            if once {
                println!(
                    "{}",
                    board_tui::once(&task, &devws, &home, width, height, view)?
                );
            } else {
                board_tui::run(&task, &devws, &home, view)?;
            }
        }
        Command::References { action } => references_command(&home, action)?,
        Command::Web => web::run(&home)?,
        Command::Telegram { action } => match action {
            None => telegram::run(&home)?,
            Some(TelegramAction::Setup) => {
                eprint!("The bot's token from @BotFather (it is not shown): ");
                let token = read_hidden_line()?;
                eprintln!();
                telegram::setup(&home, &token)?;
            }
            Some(TelegramAction::Status) => match telegram::Settings::load(&home)? {
                None => println!("Telegram is not set up: `devagentics telegram setup`."),
                Some(settings) if settings.chat_id.is_none() => {
                    println!("Set up, not paired yet: `devagentics telegram setup` again.")
                }
                Some(settings) => println!(
                    "Paired with group {}; {} team topics.",
                    settings.chat_id.unwrap_or_default(),
                    settings.topics.len()
                ),
            },
            Some(TelegramAction::Off) => {
                let path = home.root().join("telegram.toml");
                if path.exists() {
                    std::fs::remove_file(&path)?;
                }
                println!(
                    "Telegram is off: its settings and token are deleted here. Stop a running service with its pane or `pkill -f 'devagentics telegram'`; the bot stays yours in Telegram."
                );
            }
        },
        Command::Watch { task, once } => {
            let task = open(&task)?;
            if !once && let Err(error) = web::start_in_background(&home) {
                eprintln!("devagentics: {error:#}");
            }
            if !once && let Err(error) = telegram::start_in_background(&home) {
                eprintln!("devagentics: {error:#}");
            }
            let mut dispatcher = watch::Dispatcher::new(&task, &devws, &home, watch::STALL_GRACE);
            dispatcher.run(
                &mut std::io::stdout(),
                Duration::from_secs(1),
                once.then_some(1),
            )?;
        }
    }
    Ok(())
}

fn references_command(home: &Home, action: ReferencesAction) -> Result<()> {
    match action {
        ReferencesAction::Url { task } => {
            println!("{}", web::team_url(&Task::open(home, &task)?.config()?.id))
        }
        ReferencesAction::List { task } => {
            let task = Task::open(home, &task)?;
            let state = task.state()?;
            for set in &state.references {
                println!(
                    "{} round {} by {}: {:?}",
                    set.step, set.round, set.agent, set.status
                );
                for item in &set.items {
                    let verdict = item.verdict.map_or("-".to_string(), |verdict| {
                        format!("{verdict:?}").to_lowercase()
                    });
                    println!("  {} [{verdict}] {}", item.id, item.note);
                }
            }
            for item in &state.user_references {
                println!("yours {}: {}", item.id, item.note);
            }
            println!("{}", web::team_url(&task.config()?.id));
        }
        ReferencesAction::Give { task, image, note } => {
            let id = references::give(&Task::open(home, &task)?, &image, &note)?;
            println!("Kept as {id}: every designer reads it before showing directions.");
        }
        ReferencesAction::Show { task, step, images } => {
            let images = images
                .iter()
                .map(|entry| {
                    let (path, note) = entry.split_once('=').with_context(|| {
                        format!("{entry}: write it as path=\"what to look at\"")
                    })?;
                    Ok((PathBuf::from(path), note.trim_matches('"').to_string()))
                })
                .collect::<Result<Vec<_>>>()?;
            let task = Task::open(home, &task)?;
            let round = references::show(&task, &step, &images)?;
            println!(
                "{} images of {step} (round {round}) wait for your answer: {}",
                images.len(),
                web::review_url(&task.config()?.id, &step)
            );
        }
        ReferencesAction::Withdraw { task, step, reason } => {
            let round = references::withdraw(&Task::open(home, &task)?, &step, &reason)?;
            println!("The images of {step} (round {round}) no longer wait for you.");
        }
        ReferencesAction::View { task, id } => {
            let task = Task::open(home, &task)?;
            let (path, note) = references::file_of(&task, &id)?;
            println!("{id}: {note}");
            if std::env::var_os("TMUX").is_some() {
                return terminal_image::show(&path, &format!("{id} · {note}"));
            }
            let (columns, rows) = ratatui::crossterm::terminal::size().unwrap_or((100, 40));
            let status = std::process::Command::new("chafa")
                .arg(format!("--size={}x{}", columns, rows.saturating_sub(3)))
                .arg("--animate=off")
                .arg(&path)
                .status()
                .context("chafa draws images in the terminal: install it (apt install chafa)")?;
            ensure!(status.success(), "chafa could not draw {}", path.display());
        }
        ReferencesAction::Answer {
            task,
            step,
            approve,
            reject,
            comment_on,
            comment,
        } => {
            let mut comments = std::collections::BTreeMap::new();
            for entry in comment_on {
                let (id, text) = entry
                    .split_once('=')
                    .with_context(|| format!("{entry}: write it as r2=\"your comment\""))?;
                comments.insert(id.trim().to_string(), text.trim_matches('"').to_string());
            }
            let mut answers = std::collections::BTreeMap::new();
            for (ids, verdict) in [
                (approve, references::Verdict::Approved),
                (reject, references::Verdict::Rejected),
            ] {
                for id in ids {
                    if answers.contains_key(&id) {
                        bail!("{id} is both approved and rejected");
                    }
                    let comment = comments.get(&id).cloned();
                    answers.insert(
                        id,
                        references::Answer {
                            verdict,
                            comment,
                            example: None,
                        },
                    );
                }
            }
            let status = references::answer(
                &Task::open(home, &task)?,
                &step,
                &answers,
                comment.as_deref(),
            )?;
            println!(
                "{}",
                if status == references::SetStatus::Approved {
                    "Approved: the designer plans from the ones you approved."
                } else {
                    "All rejected: the designer shows a new round."
                }
            );
        }
    }
    Ok(())
}

fn main() {
    executable::remember_start();
    if let Err(error) = run() {
        eprintln!("devagentics: {error:#}");
        std::process::exit(1);
    }
}
