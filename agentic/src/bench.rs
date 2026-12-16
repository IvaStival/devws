//! A team run measured after the fact, so two ways of working (legacy and
//! reviewed) can be compared on the same fixed scope: how much was right the
//! first time, why the rest was corrected, how long things waited, what the
//! user had to do and what it cost. One run proves nothing; compare many.
use crate::devws::Usage;
use crate::log::{Entry, Kind};
use crate::reviews::{Category, Verdict};
use crate::state::{State, StepStatus};
use crate::task::Task;
use anyhow::Result;
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Report {
    pub task: String,
    pub workflow: crate::execution::Workflow,
    /// From the first log entry to the last.
    pub elapsed_seconds: u64,
    pub steps: u64,
    pub accepted: u64,
    /// Accepted with one order and no review asking for changes.
    pub first_pass: u64,
    /// Orders after a step's first.
    pub corrective_orders: u64,
    /// Independent reviews: a light acceptance signed by the leader is not one.
    pub reviews: u64,
    pub reviews_asking_changes: u64,
    /// Reviews that ended without a verdict: their reviewer went quiet, was
    /// lost or was stopped (`reviews::abandon`). Not counted in `reviews`.
    pub reviews_abandoned: u64,
    /// Approvals carried over to a moved base without a reviewer
    /// (`reviews::carry`). Not counted in `reviews`: compare them with
    /// `escaped_defects`.
    pub carried_reviews: u64,
    /// Light items the leader accepted on its reason, without a reviewer.
    pub light_acceptances: u64,
    /// Items by the rigor they are routed at now.
    pub items_by_rigor: BTreeMap<crate::execution::Rigor, u64>,
    /// Blocking review findings by category, plus failed candidate checks as
    /// integration defects.
    pub corrections: BTreeMap<Category, u64>,
    pub candidate_check_failures: u64,
    /// Seconds by timing category, summed over agents (they overlap).
    pub busy_seconds: BTreeMap<String, u64>,
    /// Seconds anything recorded was running: overlapping work counted once.
    pub recorded_elapsed_seconds: u64,
    /// Older tasks lack most intervals: their times are lower bounds.
    pub unknown_historical_timing: bool,
    pub interventions: Interventions,
    pub routing: Routing,
    pub milestones_ready: Vec<String>,
    /// The application has milestones and every one is ready.
    pub integrated: bool,
    /// Submitted reviews per step that had one: how many rounds review took.
    pub review_rounds_per_reviewed_step: Option<f64>,
    /// Work failures recorded on a step after it was first accepted, by step:
    /// defects acceptance let through. A lower bound: a defect found in
    /// another step's check is not traced back to the step that caused it.
    pub escaped_defects: BTreeMap<String, u64>,
    /// Failures by the cause the leader diagnosed (`undiagnosed` without one).
    pub failures_by_cause: BTreeMap<String, u64>,
    /// Diagnosed failures whose cause is not the step's work (other work,
    /// the environment, devAgentics): no attempt is charged for them.
    pub failures_not_the_work: u64,
    pub failures_diagnosed: u64,
    /// Failures the leader traced to devAgentics itself: bugs in the tool.
    pub devagentics_failures: Vec<ToolFailure>,
    /// Questions agents asked the code graph.
    pub graph_queries: u64,
    /// The live panes' usage: what their current conversations used. None
    /// when the team's usage could not be read.
    pub usage: Option<Usage>,
    /// The team's whole use from every log of the leader and the workers
    /// (`devws usage team`, all time). None when devws gave no history.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub logged_usage: Option<LoggedUsage>,
    pub estimated_api_cost: CostCoverage,
    /// The run's cost when it integrated and every agent was priced: one
    /// success, so this is its cost per integrated success. A run that did
    /// not integrate has none; sum its cost into the runs that did.
    pub cost_per_integrated_success: Option<f64>,
    /// Usage summed by role, the leader as `leader`.
    pub usage_by_role: BTreeMap<String, Usage>,
    /// Leader calls (MCP tools and CLI reads) per accepted step, from telemetry: each call
    /// rereads the leader's whole context, so this drives the leader's cost.
    pub leader_calls_per_accepted_step: Option<f64>,
    /// The leader's `leader-read` commands by view, counted in the
    /// transcripts the report was given (`--leader-transcript`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cli_reads_in_transcripts: Option<BTreeMap<String, u64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub payload_telemetry: Option<crate::telemetry::Summary>,
}

/// A failure the leader diagnosed as caused by devAgentics.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct ToolFailure {
    pub step: String,
    pub order: Option<String>,
    pub summary: String,
}

/// What every log of the team used, as devws prices it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct LoggedUsage {
    pub tokens: u64,
    pub cost: f64,
    pub unpriced: bool,
}

/// Coverage of the available pane and archived readings. An agent may have
/// additional sessions that those readings do not cover.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct CostCoverage {
    pub observed_usd: Option<f64>,
    pub observed_agents: usize,
    pub unpriced_agents: usize,
    pub missing_agents: usize,
}

impl CostCoverage {
    fn from_readings(expected_agents: usize, readings: impl IntoIterator<Item = Usage>) -> Self {
        let mut coverage = Self::default();
        for usage in readings {
            coverage.observed_agents += 1;
            coverage.unpriced_agents += usize::from(usage.unpriced);
            if !usage.unpriced || usage.cost > 0.0 {
                *coverage.observed_usd.get_or_insert(0.0) += usage.cost;
            }
        }
        coverage.missing_agents = expected_agents.saturating_sub(coverage.observed_agents);
        coverage
    }

    fn display(&self) -> String {
        match self.observed_usd {
            Some(cost) if self.unpriced_agents == 0 && self.missing_agents == 0 => {
                format!("${cost:.2} observed")
            }
            Some(cost) => format!("${cost:.2} priced subtotal (incomplete coverage)"),
            None => "unknown".into(),
        }
    }
}

/// The leader's wakes, and the moves the router made for it (router.rs).
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Routing {
    /// Times the dispatcher woke the leader to read its inbox: each one
    /// rereads its whole context.
    pub leader_wakes: u64,
    pub reviews_sent: u64,
    pub accepts_started: u64,
}

/// What the run needed from a person.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Interventions {
    pub escalations: u64,
    pub approvals: u64,
    pub permission_requests: u64,
    pub attempt_allowances: u64,
}

impl Report {
    pub fn first_pass_rate(&self) -> Option<f64> {
        (self.accepted > 0).then(|| self.first_pass as f64 / self.accepted as f64)
    }
}

/// A complete price is the only one worth dividing: an unpriced or missing
/// agent would make the cost per success look lower than it was.
fn cost_per_integrated_success(integrated: bool, cost: &CostCoverage) -> Option<f64> {
    let complete = cost.unpriced_agents == 0 && cost.missing_agents == 0;
    cost.observed_usd.filter(|_| integrated && complete)
}

/// Leader tool calls; discovery and handshakes are not moves. CLI reads are
/// the larger of the ledger's count and the transcripts': a read-only
/// sandbox (Codex) can refuse the ledger write while the read itself works.
fn leader_calls(telemetry: &crate::telemetry::Summary, transcript_reads: Option<u64>) -> u64 {
    let mut tools = 0;
    let mut ledger_reads = 0;
    for (operation, payloads) in telemetry
        .mcp
        .get(crate::state::LEADER)
        .into_iter()
        .flatten()
    {
        match operation.as_str() {
            "tools/list" | "initialize" | "ping" | "unknown_method" | "invalid_json" => {}
            cli if cli.starts_with("cli:") => ledger_reads += payloads.calls as u64,
            _ => tools += payloads.calls as u64,
        }
    }
    tools + ledger_reads.max(transcript_reads.unwrap_or(0))
}

/// The `leader-read <task> <view>` commands a leader ran, by view, from its
/// transcripts (Codex rollouts, Claude sessions). A call counts only when it
/// is one plain invocation of that command for this task, the way the
/// leader's rule allows it, and its result says it succeeded: Codex's
/// `exit_code` 0, a Claude `tool_result` that is no error. Text that only
/// mentions the command (a prompt, `printf`, a chain) is not a read. Calls
/// are keyed by their id across all the transcripts, so a file given twice,
/// or copied into another, counts once.
pub fn cli_reads_in_transcripts(transcripts: &[String], task: &str) -> BTreeMap<String, u64> {
    let mut commands: BTreeMap<String, String> = BTreeMap::new();
    let mut succeeded = std::collections::BTreeSet::new();
    for line in transcripts.iter().flat_map(|transcript| transcript.lines()) {
        let Ok(event) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };
        let payload = &event["payload"];
        let call = payload["call_id"].as_str().map(str::to_string);
        match payload["type"].as_str() {
            Some("custom_tool_call") => {
                if let (Some(call), Some(command)) = (
                    call,
                    payload["input"].as_str().and_then(codex_script_command),
                ) {
                    commands.insert(call, command);
                }
            }
            Some("function_call") => {
                let arguments: serde_json::Value = payload["arguments"]
                    .as_str()
                    .and_then(|text| serde_json::from_str(text).ok())
                    .unwrap_or_default();
                if let (Some(call), Some(command)) = (call, arguments["cmd"].as_str()) {
                    commands.insert(call, command.to_string());
                }
            }
            Some("custom_tool_call_output" | "function_call_output") => {
                let output = payload["output"].to_string();
                if let Some(call) = call
                    && (output.contains("\\\"exit_code\\\":0,")
                        || output.contains("\\\"exit_code\\\":0}"))
                {
                    succeeded.insert(call);
                }
            }
            _ => {}
        }
        for block in event["message"]["content"].as_array().into_iter().flatten() {
            let id = block["id"].as_str().or(block["tool_use_id"].as_str());
            match (block["type"].as_str(), id) {
                // Only what the leader wrote: Claude Code also logs each
                // request it sent (`api-request-blob`), with a `cd …&&` of
                // its own in front of the command.
                (Some("tool_use"), Some(id))
                    if block["name"] == "Bash" && event["type"] == "assistant" =>
                {
                    if let Some(command) = block["input"]["command"].as_str() {
                        commands
                            .entry(id.to_string())
                            .or_insert_with(|| command.to_string());
                    }
                }
                (Some("tool_result"), Some(id)) if block["is_error"] != true => {
                    succeeded.insert(id.to_string());
                }
                _ => {}
            }
        }
    }
    let mut reads = BTreeMap::new();
    for (call, command) in &commands {
        if succeeded.contains(call)
            && let Some(view) = leader_read_view(command, task)
        {
            *reads.entry(format!("cli:{view}")).or_default() += 1;
        }
    }
    reads
}

/// The `cmd` string of a Codex code-mode `exec_command` call.
fn codex_script_command(script: &str) -> Option<String> {
    let start = script.find("cmd:")? + "cmd:".len();
    let literal = script[start..].trim_start();
    let mut stream = serde_json::Deserializer::from_str(literal).into_iter::<String>();
    stream.next()?.ok()
}

/// The view when `command` is exactly `<devagentics> leader-read <task>
/// <view> …`, with no shell operator that could make it something else.
fn leader_read_view(command: &str, task: &str) -> Option<String> {
    let command = command.trim();
    if command.contains(['\n', ';', '&', '|', '>', '<', '`', '$', '(', ')']) {
        return None;
    }
    let rest = if let Some(quoted) = command.strip_prefix('\'') {
        let (program, rest) = quoted.split_once('\'')?;
        (program.rsplit('/').next()? == "devagentics").then_some(rest)?
    } else {
        let (program, rest) = command.split_once(' ')?;
        (program.rsplit('/').next()? == "devagentics").then_some(rest)?
    };
    let mut words = rest.split_whitespace();
    (words.next()? == "leader-read" && words.next()? == task).then_some(())?;
    let view = words.next()?;
    matches!(view, "progress" | "order" | "inbox" | "guide").then(|| view.to_string())
}

fn escaped_defects(state: &State, log: &[Entry]) -> BTreeMap<String, u64> {
    let mut first_accepted: BTreeMap<&str, u64> = BTreeMap::new();
    for entry in log
        .iter()
        .filter(|entry| entry.kind == Kind::Review && entry.text == "accepted")
    {
        if let Some(step) = &entry.step {
            let at = first_accepted.entry(step).or_insert(entry.at);
            *at = (*at).min(entry.at);
        }
    }
    first_accepted
        .into_iter()
        .filter_map(|(step, accepted_at)| {
            let escaped = state
                .step_failures
                .get(step)
                .into_iter()
                .flatten()
                // Work after a revision reset is new work on a changed
                // contract, not a defect the acceptance let through.
                .take_while(|failure| {
                    failure.at <= accepted_at
                        || failure.kind != crate::failures::FailureKind::RevisionReset
                })
                .filter(|failure| failure.at > accepted_at && crate::failures::counts(failure))
                .count() as u64;
            (escaped > 0).then(|| (step.to_string(), escaped))
        })
        .collect()
}

fn review_rounds_per_reviewed_step(state: &State) -> Option<f64> {
    let mut rounds: BTreeMap<&str, u64> = BTreeMap::new();
    for review in state.reviews.iter().filter(|review| {
        review.verdict.is_some()
            && review.reviewer != crate::state::LEADER
            && !state.carried_reviews.contains_key(&review.id)
    }) {
        if let Some(order) = state.orders.iter().find(|order| order.id == review.order) {
            *rounds.entry(&order.step).or_default() += 1;
        }
    }
    (!rounds.is_empty()).then(|| rounds.values().sum::<u64>() as f64 / rounds.len() as f64)
}

/// The report of a task's state and log; `usage` is the team's total.
pub fn build(
    task: &str,
    state: &State,
    log: &[Entry],
    milestones_ready: Vec<String>,
    usage: Option<Usage>,
) -> Report {
    let accepted: Vec<_> = state
        .steps
        .iter()
        .filter(|step| step.status == StepStatus::Accepted)
        .collect();
    let first_pass = accepted
        .iter()
        .filter(|step| {
            step.attempts == 1 && crate::reviews::changes_requested(state, &step.id) == 0
        })
        .count();
    let mut corrections: BTreeMap<Category, u64> = BTreeMap::new();
    for finding in state
        .reviews
        .iter()
        .filter(|review| review.verdict.is_some())
        .flat_map(|review| &review.findings)
        .filter(|finding| finding.blocking)
    {
        if let Some(category) = finding.category {
            *corrections.entry(category).or_default() += 1;
        }
    }
    let candidate_check_failures = count(log, |entry| {
        entry.kind == Kind::Check && entry.text.starts_with("candidate check failed")
    });
    if candidate_check_failures > 0 {
        *corrections.entry(Category::IntegrationDefect).or_default() += candidate_check_failures;
    }
    let timing = state.timing.summary();
    let first = log.iter().map(|entry| entry.at).min().unwrap_or(0);
    let last = log.iter().map(|entry| entry.at).max().unwrap_or(0);
    Report {
        task: task.into(),
        workflow: state.workflow,
        elapsed_seconds: last - first,
        steps: state.steps.len() as u64,
        accepted: accepted.len() as u64,
        first_pass: first_pass as u64,
        corrective_orders: state
            .steps
            .iter()
            .map(|step| u64::from(step.attempts.saturating_sub(1)))
            .sum(),
        reviews: state
            .reviews
            .iter()
            .filter(|review| {
                review.verdict.is_some()
                    && review.reviewer != crate::state::LEADER
                    && !state.carried_reviews.contains_key(&review.id)
            })
            .count() as u64,
        reviews_abandoned: state.abandoned_reviews.len() as u64,
        carried_reviews: state.carried_reviews.len() as u64,
        light_acceptances: state
            .reviews
            .iter()
            .filter(|review| review.reviewer == crate::state::LEADER)
            .count() as u64,
        items_by_rigor: BTreeMap::new(),
        reviews_asking_changes: state
            .reviews
            .iter()
            .filter(|review| review.verdict == Some(Verdict::ChangesRequested))
            .count() as u64,
        corrections,
        candidate_check_failures,
        busy_seconds: timing.aggregate_seconds,
        recorded_elapsed_seconds: timing.elapsed_union_seconds,
        unknown_historical_timing: timing.unknown_historical_timing,
        interventions: Interventions {
            escalations: count(log, |entry| entry.kind == Kind::Escalate),
            approvals: count(log, |entry| entry.kind == Kind::Approve),
            permission_requests: state.permissions.len() as u64,
            attempt_allowances: state.attempt_limits.len() as u64,
        },
        routing: Routing {
            leader_wakes: count(log, |entry| {
                entry.kind == Kind::Delivered
                    && entry.agent.as_deref() == Some(crate::state::LEADER)
                    && entry.text.starts_with("nudged to read its inbox")
            }),
            reviews_sent: count(log, |entry| {
                entry.kind == Kind::Route && entry.text.starts_with("devAgentics sent ")
            }),
            accepts_started: count(log, |entry| {
                entry.kind == Kind::Route && entry.text.starts_with("devAgentics is accepting ")
            }),
        },
        integrated: !state.application.milestones.is_empty()
            && state
                .application
                .milestones
                .keys()
                .all(|id| milestones_ready.contains(id)),
        milestones_ready,
        review_rounds_per_reviewed_step: review_rounds_per_reviewed_step(state),
        escaped_defects: escaped_defects(state, log),
        failures_by_cause: failures_by_cause(state),
        failures_not_the_work: diagnosed(state).filter(|cause| !cause.is_work()).count() as u64,
        failures_diagnosed: diagnosed(state).count() as u64,
        devagentics_failures: devagentics_failures(state),
        graph_queries: state
            .timing
            .intervals
            .iter()
            .filter(|interval| interval.category == "graph_queries")
            .count() as u64,
        usage,
        logged_usage: None,
        estimated_api_cost: CostCoverage::default(),
        cost_per_integrated_success: None,
        usage_by_role: BTreeMap::new(),
        leader_calls_per_accepted_step: None,
        cli_reads_in_transcripts: None,
        payload_telemetry: None,
    }
}

fn diagnosed(state: &State) -> impl Iterator<Item = crate::failures::Cause> + '_ {
    state
        .step_failures
        .values()
        .flatten()
        .filter_map(|failure| failure.diagnosis.as_ref().map(|diagnosis| diagnosis.cause))
}

fn cause_name(cause: crate::failures::Cause) -> String {
    serde_json::to_value(cause)
        .ok()
        .and_then(|value| value.as_str().map(str::to_string))
        .unwrap_or_else(|| format!("{cause:?}"))
}

fn failures_by_cause(state: &State) -> BTreeMap<String, u64> {
    let mut causes = BTreeMap::new();
    for failure in state.step_failures.values().flatten() {
        let name = failure.diagnosis.as_ref().map_or_else(
            || "undiagnosed".to_string(),
            |diagnosis| cause_name(diagnosis.cause),
        );
        *causes.entry(name).or_default() += 1;
    }
    causes
}

fn devagentics_failures(state: &State) -> Vec<ToolFailure> {
    state
        .step_failures
        .iter()
        .flat_map(|(step, failures)| failures.iter().map(move |failure| (step, failure)))
        .filter(|(_, failure)| {
            failure
                .diagnosis
                .as_ref()
                .is_some_and(|diagnosis| diagnosis.cause == crate::failures::Cause::Devagentics)
        })
        .map(|(step, failure)| ToolFailure {
            step: step.clone(),
            order: failure.order.clone(),
            summary: failure.summary.clone(),
        })
        .collect()
}

/// Every agent's reading from the team's history, all time, the leader's
/// under `leader`: a stopped or lost worker has no live pane to read, but
/// devws still has its logs. False when the history names no agent.
fn apply_history(
    report: &mut Report,
    history: &crate::board_usage::TeamHistory,
    state: &State,
) -> bool {
    if history.names("agent").is_empty() {
        return false;
    }
    let reading = |name: &str| {
        history.get("agent", name, "all").map(|row| Usage {
            cost: row.cost,
            unpriced: row.unpriced,
            ..Usage::default()
        })
    };
    let mut readings = Vec::new();
    let mut by_role: BTreeMap<String, Usage> = BTreeMap::new();
    let leader = std::iter::once((crate::state::LEADER, crate::state::LEADER));
    let workers = state
        .agents
        .iter()
        .map(|agent| (agent.id.as_str(), agent.role.as_str()));
    for (name, role) in leader.chain(workers) {
        if let Some(usage) = reading(name) {
            readings.push(usage);
            let sum = by_role.entry(role.to_string()).or_default();
            *sum = sum.plus(usage);
        }
    }
    report.estimated_api_cost = CostCoverage::from_readings(state.agents.len() + 1, readings);
    report.usage_by_role = by_role;
    report.logged_usage = history.get("total", "team", "all").map(|row| LoggedUsage {
        tokens: row.tokens,
        cost: row.cost,
        unpriced: row.unpriced,
    });
    true
}

fn count(log: &[Entry], matches: impl Fn(&Entry) -> bool) -> u64 {
    log.iter().filter(|entry| matches(entry)).count() as u64
}

/// The report of a task, with its team's usage when devws can tell it.
/// `transcripts`: the leader's provider transcripts, read for its CLI reads.
pub fn report(
    task: &Task,
    devws: &dyn crate::devws::Devws,
    transcripts: &[std::path::PathBuf],
) -> Result<Report> {
    let state = task.state()?;
    let log: Vec<Entry> = task
        .log_lines()?
        .iter()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect();
    let ready = crate::milestones::ready_ones(task, &state)?;
    let milestones_ready: Vec<String> = state
        .application
        .milestones
        .keys()
        .filter(|id| ready.contains(*id))
        .cloned()
        .collect();
    let team_usage = crate::board_usage::UsageReader::new(std::time::Duration::ZERO)
        .of_team(task, devws)
        .ok();
    let usage = team_usage
        .as_ref()
        .filter(|team| !team.by_agent.is_empty())
        .map(|team| crate::board_usage::total(&team.by_role));
    let config = task.config()?;
    let mut report = build(&config.id, &state, &log, milestones_ready, usage);
    for id in state.application.items.keys() {
        let routing = state
            .application
            .routing(id, crate::failures::work_failures(&state, id))?
            .under(config.routing);
        *report.items_by_rigor.entry(routing.rigor).or_default() += 1;
    }
    let from_history = team_usage
        .as_ref()
        .and_then(|team| team.history.as_ref())
        .is_some_and(|history| apply_history(&mut report, history, &state));
    if !from_history {
        report.estimated_api_cost = CostCoverage::from_readings(
            state.agents.len() + 1,
            team_usage
                .iter()
                .flat_map(|team| team.by_agent.values().copied()),
        );
        for (role, usage) in team_usage.iter().flat_map(|team| &team.by_role) {
            let sum = report.usage_by_role.entry(role.clone()).or_default();
            *sum = sum.plus(*usage);
        }
    }
    report.cost_per_integrated_success =
        cost_per_integrated_success(report.integrated, &report.estimated_api_cost);
    report.payload_telemetry = crate::telemetry::summary(task)?;
    if !transcripts.is_empty() {
        let mut seen = std::collections::BTreeSet::new();
        let mut texts = Vec::new();
        for path in transcripts {
            let read = |error: std::io::Error| {
                anyhow::anyhow!("reading the transcript {}: {error}", path.display())
            };
            if seen.insert(path.canonicalize().map_err(read)?) {
                texts.push(std::fs::read_to_string(path).map_err(read)?);
            }
        }
        report.cli_reads_in_transcripts = Some(cli_reads_in_transcripts(&texts, &config.id));
    }
    let transcript_reads = report
        .cli_reads_in_transcripts
        .as_ref()
        .map(|reads| reads.values().sum());
    report.leader_calls_per_accepted_step = report
        .payload_telemetry
        .as_ref()
        .filter(|_| report.accepted > 0)
        .map(|telemetry| leader_calls(telemetry, transcript_reads) as f64 / report.accepted as f64);
    Ok(report)
}

/// The report as lines of `name  value`.
fn lines(report: &Report) -> Vec<(String, String)> {
    let rate = report
        .first_pass_rate()
        .map_or("-".to_string(), |rate| format!("{:.0}%", rate * 100.0));
    let mut lines = vec![
        (
            "workflow".into(),
            format!("{:?}", report.workflow).to_lowercase(),
        ),
        ("elapsed".into(), duration(report.elapsed_seconds)),
        (
            "accepted steps".into(),
            format!("{} of {}", report.accepted, report.steps),
        ),
        (
            "first pass".into(),
            format!("{} ({rate})", report.first_pass),
        ),
        (
            "corrective orders".into(),
            report.corrective_orders.to_string(),
        ),
        (
            "reviews (asking changes)".into(),
            format!("{} ({})", report.reviews, report.reviews_asking_changes),
        ),
        (
            "reviews abandoned (quiet or gone reviewer)".into(),
            report.reviews_abandoned.to_string(),
        ),
        (
            "approvals carried over (base moved)".into(),
            report.carried_reviews.to_string(),
        ),
        (
            "light acceptances (no reviewer)".into(),
            report.light_acceptances.to_string(),
        ),
        (
            "items by rigor".into(),
            if report.items_by_rigor.is_empty() {
                "-".into()
            } else {
                report
                    .items_by_rigor
                    .iter()
                    .map(|(rigor, number)| format!("{rigor:?} {number}").to_lowercase())
                    .collect::<Vec<_>>()
                    .join(", ")
            },
        ),
        (
            "candidate check failures".into(),
            report.candidate_check_failures.to_string(),
        ),
    ];
    for (category, number) in &report.corrections {
        lines.push((format!("  correction: {category:?}"), number.to_string()));
    }
    for (category, seconds) in &report.busy_seconds {
        lines.push((format!("busy: {category}"), duration(*seconds)));
    }
    lines.push((
        "recorded elapsed (overlap once)".into(),
        duration(report.recorded_elapsed_seconds)
            + if report.unknown_historical_timing {
                " (lower bound: older history has no times)"
            } else {
                ""
            },
    ));
    let people = &report.interventions;
    lines.push((
        "user: escalations / approvals".into(),
        format!("{} / {}", people.escalations, people.approvals),
    ));
    lines.push((
        "user: permissions / more attempts".into(),
        format!(
            "{} / {}",
            people.permission_requests, people.attempt_allowances
        ),
    ));
    let routing = &report.routing;
    lines.push((
        "leader wakes / routed reviews / accepts".into(),
        format!(
            "{} / {} / {}",
            routing.leader_wakes, routing.reviews_sent, routing.accepts_started
        ),
    ));
    lines.push(("graph queries".into(), report.graph_queries.to_string()));
    lines.push((
        "milestones ready".into(),
        if report.milestones_ready.is_empty() {
            "none".into()
        } else {
            report.milestones_ready.join(", ")
        },
    ));
    lines.push((
        "integrated".into(),
        if report.integrated { "yes" } else { "no" }.into(),
    ));
    lines.push((
        "review rounds per reviewed step".into(),
        report
            .review_rounds_per_reviewed_step
            .map_or("-".into(), |rounds| format!("{rounds:.1}")),
    ));
    lines.push((
        "escaped defects (lower bound)".into(),
        if report.escaped_defects.is_empty() {
            "0".into()
        } else {
            let steps: Vec<String> = report
                .escaped_defects
                .iter()
                .map(|(step, number)| format!("{step} {number}"))
                .collect();
            format!(
                "{} ({})",
                report.escaped_defects.values().sum::<u64>(),
                steps.join(", ")
            )
        },
    ));
    if !report.failures_by_cause.is_empty() {
        let mut causes: Vec<(&String, &u64)> = report.failures_by_cause.iter().collect();
        causes.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
        lines.push((
            "failures by cause".into(),
            causes
                .iter()
                .map(|(cause, number)| format!("{cause} {number}"))
                .collect::<Vec<_>>()
                .join(", "),
        ));
        lines.push((
            "  not the work's fault".into(),
            format!(
                "{} of {} diagnosed (no attempt charged)",
                report.failures_not_the_work, report.failures_diagnosed
            ),
        ));
    }
    for failure in &report.devagentics_failures {
        let summary: String = failure.summary.chars().take(90).collect();
        lines.push((
            "  caused by devagentics".into(),
            format!(
                "{} {}: {summary}",
                failure.step,
                failure.order.as_deref().unwrap_or("-")
            ),
        ));
    }
    if let Some(reads) = &report.cli_reads_in_transcripts {
        let ledger: u64 = report
            .payload_telemetry
            .iter()
            .flat_map(|telemetry| telemetry.mcp.get(crate::state::LEADER))
            .flatten()
            .filter(|(operation, _)| operation.starts_with("cli:"))
            .map(|(_, payloads)| payloads.calls as u64)
            .sum();
        lines.push((
            "leader CLI reads (ledger / transcripts)".into(),
            format!("{ledger} / {}", reads.values().sum::<u64>()),
        ));
    }
    lines.push((
        "leader calls per accepted step".into(),
        report
            .leader_calls_per_accepted_step
            .map_or("unknown (telemetry off)".into(), |calls| {
                format!("{calls:.1}")
            }),
    ));
    lines.push((
        "tokens in / out / cache (live panes)".into(),
        report.usage.map_or("unknown".into(), |usage| {
            format!("{} / {} / {}", usage.input, usage.output, usage.cache)
        }),
    ));
    if let Some(logged) = report.logged_usage {
        lines.push((
            "tokens and cost, every log".into(),
            format!(
                "{} tokens, ${:.2}{}",
                logged.tokens,
                logged.cost,
                if logged.unpriced {
                    " (some unpriced)"
                } else {
                    ""
                }
            ),
        ));
    }
    lines.push((
        "cost at API prices".into(),
        report.estimated_api_cost.display(),
    ));
    lines.push((
        "cost per integrated success".into(),
        report.cost_per_integrated_success.map_or_else(
            || {
                if report.integrated {
                    "unknown (incomplete pricing)".into()
                } else {
                    "- (not integrated)".into()
                }
            },
            |cost| format!("${cost:.2}"),
        ),
    ));
    let total: f64 = report.usage_by_role.values().map(|usage| usage.cost).sum();
    for (role, usage) in &report.usage_by_role {
        let share = if total > 0.0 {
            format!(" ({:.0}%)", usage.cost / total * 100.0)
        } else {
            String::new()
        };
        let unpriced = if usage.unpriced {
            ", unpriced usage"
        } else {
            ""
        };
        lines.push((
            format!("  cost: {role}"),
            format!("${:.2}{share}{unpriced}", usage.cost),
        ));
    }
    lines.push((
        "agent price coverage".into(),
        format!(
            "{} observed, {} with unpriced usage, {} missing",
            report.estimated_api_cost.observed_agents,
            report.estimated_api_cost.unpriced_agents,
            report.estimated_api_cost.missing_agents,
        ),
    ));
    lines
}

pub fn render(report: &Report) -> String {
    let lines = lines(report);
    let width = lines.iter().map(|(name, _)| name.len()).max().unwrap_or(0);
    let mut text = format!("{}\n", report.task);
    for (name, value) in lines {
        text.push_str(&format!("  {name:<width$}  {value}\n"));
    }
    text
}

/// Two runs side by side, a line per measure.
pub fn compare(first: &Report, second: &Report) -> String {
    let (left, right) = (lines(first), lines(second));
    let width = left.iter().map(|(name, _)| name.len()).max().unwrap_or(0);
    let column = left
        .iter()
        .map(|(_, value)| value.len())
        .chain([first.task.len()])
        .max()
        .unwrap_or(0);
    let mut text = format!(
        "  {:<width$}  {:<column$}  {}\n",
        "", first.task, second.task
    );
    let mut names: Vec<&String> = left.iter().map(|(name, _)| name).collect();
    for (name, _) in &right {
        if !names.contains(&name) {
            names.push(name);
        }
    }
    let value = |lines: &[(String, String)], name: &str| {
        lines
            .iter()
            .find(|(found, _)| found == name)
            .map_or("-".to_string(), |(_, value)| value.clone())
    };
    for name in names {
        text.push_str(&format!(
            "  {name:<width$}  {:<column$}  {}\n",
            value(&left, name),
            value(&right, name)
        ));
    }
    text
}

fn duration(seconds: u64) -> String {
    match seconds {
        0..60 => format!("{seconds}s"),
        60..3600 => format!("{}m{:02}s", seconds / 60, seconds % 60),
        _ => format!("{}h{:02}m", seconds / 3600, seconds % 3600 / 60),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reviews::{Finding, Review};
    use crate::state::{Order, OrderStatus, Step};

    fn step(id: &str, status: StepStatus, attempts: u32) -> Step {
        Step {
            id: id.into(),
            title: id.into(),
            status,
            attempts,
            spec: None,
            review_since: None,
        }
    }

    fn order(id: &str, step: &str) -> Order {
        Order {
            read: Vec::new(),
            targets: Vec::new(),
            id: id.into(),
            step: step.into(),
            agent: "a".into(),
            text: String::new(),
            allowed: vec![],
            forbidden: vec![],
            check: None,
            base: String::new(),
            status: OrderStatus::Closed,
            delivered: true,
            stalled: false,
            plan: None,
        }
    }

    fn finding(category: Option<Category>, blocking: bool) -> Finding {
        Finding {
            file: "a.rs".into(),
            line: 1,
            severity: "high".into(),
            blocking,
            rationale: "why".into(),
            resolution: None,
            category,
            pre_existing: false,
            caused_by_change: false,
        }
    }

    fn accepted(at: u64, step: &str) -> Entry {
        Entry {
            step: Some(step.into()),
            ..entry(at, Kind::Review, "accepted")
        }
    }

    fn failure(at: u64, kind: crate::failures::FailureKind) -> crate::failures::Failure {
        crate::failures::Failure {
            at,
            order: Some("o9".into()),
            kind,
            summary: "failed".into(),
            diagnosis: None,
            resolved_by: None,
        }
    }

    fn entry(at: u64, kind: Kind, text: &str) -> Entry {
        Entry {
            at,
            kind,
            agent: None,
            step: None,
            text: text.into(),
        }
    }

    fn run() -> State {
        let mut state = State {
            steps: vec![
                step("S01-B01", StepStatus::Accepted, 1),
                step("S01-F01", StepStatus::Accepted, 1),
                step("S01-B02", StepStatus::Accepted, 3),
                step("S01-D01", StepStatus::Ordered, 1),
            ],
            orders: vec![order("o1", "S01-B01"), order("o2", "S01-F01")],
            reviews: vec![
                Review {
                    id: "r1".into(),
                    order: "o2".into(),
                    verdict: Some(Verdict::ChangesRequested),
                    findings: vec![
                        finding(Some(Category::TestWeakening), true),
                        finding(Some(Category::ImplementationDefect), false),
                    ],
                    ..Review::default()
                },
                Review {
                    id: "r2".into(),
                    order: "o2".into(),
                    verdict: Some(Verdict::Approved),
                    ..Review::default()
                },
                Review {
                    id: "r3".into(),
                    order: "o1".into(),
                    verdict: None,
                    findings: vec![finding(Some(Category::ScopeOmission), true)],
                    ..Review::default()
                },
            ],
            ..State::default()
        };
        state.timing.record("worker_turn", 100, 200).unwrap();
        state.timing.record("worker_turn", 150, 250).unwrap();
        state.timing.record("review_wait", 300, 330).unwrap();
        state.timing.record("graph_queries", 340, 341).unwrap();
        state.timing.record("graph_queries", 342, 342).unwrap();
        state
    }

    #[test]
    fn first_pass_means_one_order_and_no_review_asking_changes() {
        let log = [
            entry(1_000, Kind::Start, "task started"),
            entry(1_100, Kind::Check, "candidate check failed: smoke"),
            entry(1_200, Kind::Escalate, "which tenant?"),
            entry(1_300, Kind::Approve, "plan approved"),
            Entry {
                agent: Some("leader".into()),
                ..entry(1_400, Kind::Delivered, "nudged to read its inbox: 1 act")
            },
            entry(
                1_410,
                Kind::Route,
                "devAgentics sent o2 to review by code-reviewer-1: …",
            ),
            entry(
                1_420,
                Kind::Route,
                "devAgentics did not send o3 to review: …",
            ),
            entry(4_600, Kind::Review, "accepted"),
        ];
        let report = build("bench-1", &run(), &log, vec!["M01".into()], None);
        assert_eq!(report.elapsed_seconds, 3_600);
        assert_eq!((report.steps, report.accepted), (4, 3));
        assert_eq!(
            report.first_pass, 1,
            "S01-F01 needed a correction round, S01-B02 three orders"
        );
        assert_eq!(report.first_pass_rate(), Some(1.0 / 3.0));
        assert_eq!(report.corrective_orders, 2);
        assert_eq!((report.reviews, report.reviews_asking_changes), (2, 1));
        assert_eq!(report.graph_queries, 2);
        assert_eq!(
            report.corrections,
            BTreeMap::from([
                (Category::IntegrationDefect, 1),
                (Category::TestWeakening, 1),
            ]),
            "blocking findings of submitted reviews, and failed candidate checks"
        );
        assert_eq!(
            report.interventions,
            Interventions {
                escalations: 1,
                approvals: 1,
                ..Interventions::default()
            }
        );
        assert_eq!(
            report.routing,
            Routing {
                leader_wakes: 1,
                reviews_sent: 1,
                accepts_started: 0,
            }
        );
    }

    #[test]
    fn overlapping_work_is_counted_once_and_old_history_stays_a_lower_bound() {
        let mut state = run();
        let report = build("bench-1", &state, &[], vec![], None);
        assert_eq!(report.busy_seconds["worker_turn"], 200);
        assert_eq!(
            report.recorded_elapsed_seconds, 181,
            "100–250, 300–330 and a 1 s graph query: overlapping turns once"
        );
        assert!(!report.unknown_historical_timing);
        assert!(render(&report).contains("first pass"));

        state.timing.unknown_historical_timing = true;
        let report = build("bench-1", &state, &[], vec![], None);
        assert!(render(&report).contains("lower bound"));
        assert!(render(&report).contains("unknown"), "no usage known");
    }

    #[test]
    fn observed_cost_distinguishes_unknown_from_zero_and_partial_pricing() {
        let unknown = Usage {
            unpriced: true,
            ..Usage::default()
        };
        let zero = Usage::default();
        let paid = Usage {
            cost: 0.42,
            ..Usage::default()
        };

        let coverage = CostCoverage::from_readings(2, [unknown]);
        assert_eq!(coverage.observed_usd, None);
        assert_eq!(coverage.unpriced_agents, 1);
        assert_eq!(coverage.missing_agents, 1);
        assert_eq!(coverage.display(), "unknown");
        assert!(serde_json::to_value(&coverage).unwrap()["observed_usd"].is_null());

        let coverage = CostCoverage::from_readings(1, [zero]);
        assert_eq!(coverage.display(), "$0.00 observed");

        let coverage = CostCoverage::from_readings(3, [unknown, paid]);
        assert_eq!(
            coverage.display(),
            "$0.42 priced subtotal (incomplete coverage)"
        );
        assert_eq!(coverage.observed_agents, 2);
        assert_eq!(coverage.missing_agents, 1);

        let partially_priced = Usage {
            unpriced: true,
            ..paid
        };
        let coverage = CostCoverage::from_readings(1, [partially_priced]);
        assert_eq!(coverage.observed_usd, Some(0.42));
        assert_eq!(coverage.unpriced_agents, 1);
    }

    #[test]
    fn two_runs_compare_line_by_line() {
        let legacy = build("legacy-1", &State::default(), &[], vec![], None);
        let usage = Usage {
            input: 10,
            output: 5,
            cost: 1.5,
            ..Usage::default()
        };
        let mut reviewed = build("reviewed-1", &run(), &[], vec!["M01".into()], Some(usage));
        reviewed.estimated_api_cost = CostCoverage::from_readings(1, [usage]);
        let table = compare(&legacy, &reviewed);
        let first_pass = table
            .lines()
            .find(|line| line.trim_start().starts_with("first pass"))
            .unwrap();
        assert!(
            first_pass.contains("0 (-)") && first_pass.contains("1 (33%)"),
            "{first_pass}"
        );
        assert!(table.lines().next().unwrap().contains("legacy-1"));
        assert!(table.contains("$1.50"));
        assert!(
            table.contains("correction: TestWeakening"),
            "a measure only one run has still shows"
        );
    }

    #[test]
    fn a_run_integrates_only_with_every_milestone_ready() {
        let mut state = run();
        assert!(
            !build("bench-1", &state, &[], vec![], None).integrated,
            "no milestones"
        );
        state.application.milestones = BTreeMap::from([
            ("M01".into(), crate::execution::Milestone::default()),
            ("M02".into(), crate::execution::Milestone::default()),
        ]);
        assert!(!build("bench-1", &state, &[], vec!["M01".into()], None).integrated);
        let report = build(
            "bench-1",
            &state,
            &[],
            vec!["M01".into(), "M02".into()],
            None,
        );
        assert!(report.integrated);
        assert!(
            render(&report)
                .lines()
                .any(|line| line.trim_start().starts_with("integrated") && line.ends_with("yes"))
        );
    }

    #[test]
    fn cost_per_success_needs_an_integrated_run_and_complete_pricing() {
        let priced = CostCoverage::from_readings(
            2,
            [
                Usage {
                    cost: 2.76,
                    ..Usage::default()
                },
                Usage {
                    cost: 1.80,
                    ..Usage::default()
                },
            ],
        );
        let success = cost_per_integrated_success(true, &priced).unwrap();
        assert!((success - 4.56).abs() < 1e-9);
        assert_eq!(cost_per_integrated_success(false, &priced), None);
        let missing = CostCoverage::from_readings(3, [Usage::default()]);
        assert_eq!(
            cost_per_integrated_success(true, &missing),
            None,
            "a missing agent would make it look cheaper than it was"
        );
    }

    #[test]
    fn a_work_failure_after_acceptance_is_an_escaped_defect() {
        use crate::failures::FailureKind;
        let mut state = run();
        state.step_failures = BTreeMap::from([(
            "S01-B01".into(),
            vec![
                failure(900, FailureKind::CheckFailed),
                failure(1_500, FailureKind::CheckFailed),
                failure(1_600, FailureKind::RevisionReset),
            ],
        )]);
        state
            .step_failures
            .get_mut("S01-B01")
            .unwrap()
            .push(failure(1_650, FailureKind::CheckFailed));
        let log = [accepted(1_000, "S01-B01"), accepted(1_700, "S01-B01")];
        let report = build("bench-1", &state, &log, vec![], None);
        assert_eq!(
            report.escaped_defects,
            BTreeMap::from([("S01-B01".into(), 1)]),
            "the failure before acceptance was caught; a revision reset and the new work after it are no defect"
        );
        assert!(render(&report).contains("1 (S01-B01 1)"));
    }

    #[test]
    fn bench_shows_failures_caused_by_devagentics() {
        use crate::failures::{Cause, Diagnosis, FailureKind};
        let diagnosed = |at, cause| {
            let mut found = failure(at, FailureKind::LeaderRejected);
            found.order = Some(format!("o{at}"));
            found.summary = "evidence went stale".into();
            found.diagnosis = Some(Diagnosis {
                cause,
                evidence: "e".repeat(20),
                change: "c".repeat(10),
                premise: None,
            });
            found
        };
        let mut state = run();
        state.step_failures = BTreeMap::from([(
            "S01-B01".into(),
            vec![
                diagnosed(1, Cause::Devagentics),
                diagnosed(2, Cause::ImplementationDefect),
                failure(3, FailureKind::CheckFailed),
            ],
        )]);

        let report = build("bench-1", &state, &[], vec![], None);

        assert_eq!(
            report.failures_by_cause,
            BTreeMap::from([
                ("devagentics".into(), 1),
                ("implementation_defect".into(), 1),
                ("undiagnosed".into(), 1),
            ])
        );
        assert_eq!(
            (report.failures_not_the_work, report.failures_diagnosed),
            (1, 2)
        );
        assert_eq!(report.devagentics_failures[0].order.as_deref(), Some("o1"));
        let text = render(&report);
        assert!(text.contains("1 of 2 diagnosed"), "{text}");
        assert!(text.contains("S01-B01 o1: evidence went stale"), "{text}");
    }

    #[test]
    fn bench_reads_every_agent_from_the_team_history() {
        let mut state = run();
        state.agents = ["executor-1", "code-reviewer-1", "executor-2"]
            .iter()
            .map(|id| {
                serde_json::from_value(serde_json::json!({
                    "id": id, "role": id.rsplit_once('-').unwrap().0, "agent": "claude",
                    "repo": "app", "session": "s", "pane": "%1", "writes": true,
                    "live": false, "unavailable": false, "ready": true, "lost": true
                }))
                .unwrap()
            })
            .collect();
        let history = crate::board_usage::TeamHistory::parse(
            "agent\tleader\tall\t900\t9.00\t0\n\
             agent\texecutor-1\tall\t300\t2.50\t0\n\
             agent\tcode-reviewer-1\tall\t100\t1.00\t1\n\
             total\tteam\tall\t1300\t12.50\t1\n",
        );
        let mut report = build("bench-1", &state, &[], vec![], None);

        assert!(apply_history(&mut report, &history, &state));

        let coverage = &report.estimated_api_cost;
        assert_eq!(
            (
                coverage.observed_agents,
                coverage.unpriced_agents,
                coverage.missing_agents
            ),
            (3, 1, 1),
            "executor-2 left no log"
        );
        assert_eq!(report.usage_by_role["leader"].cost, 9.0);
        assert_eq!(report.usage_by_role["executor"].cost, 2.5);
        assert_eq!(
            report.logged_usage,
            Some(LoggedUsage {
                tokens: 1300,
                cost: 12.5,
                unpriced: true
            })
        );
        assert!(render(&report).contains("1300 tokens, $12.50 (some unpriced)"));
        assert!(!apply_history(
            &mut report,
            &crate::board_usage::TeamHistory::default(),
            &state
        ));
    }

    #[test]
    fn a_light_acceptance_is_counted_apart_from_independent_reviews() {
        let mut state = run();
        state.reviews.push(Review {
            id: "r4".into(),
            order: "o1".into(),
            reviewer: crate::state::LEADER.into(),
            verdict: Some(Verdict::Approved),
            ..Review::default()
        });
        let report = build("bench-1", &state, &[], vec![], None);
        assert_eq!((report.reviews, report.light_acceptances), (2, 1));
        assert_eq!(
            report.review_rounds_per_reviewed_step,
            Some(2.0),
            "S01-B01's light acceptance is no review round"
        );
    }

    #[test]
    fn review_rounds_count_submitted_reviews_per_reviewed_step() {
        let report = build("bench-1", &run(), &[], vec![], None);
        assert_eq!(
            report.review_rounds_per_reviewed_step,
            Some(2.0),
            "S01-F01 had two submitted reviews; the open one on S01-B01 is no round"
        );
        let empty = build("bench-1", &State::default(), &[], vec![], None);
        assert_eq!(empty.review_rounds_per_reviewed_step, None);
    }

    #[test]
    fn leader_calls_leave_out_discovery_and_other_agents() {
        let calls = |number| crate::telemetry::Payloads {
            calls: number,
            ..crate::telemetry::Payloads::default()
        };
        let telemetry = crate::telemetry::Summary {
            mcp: BTreeMap::from([
                (
                    crate::state::LEADER.to_string(),
                    BTreeMap::from([
                        ("tools/list".into(), calls(3)),
                        ("initialize".into(), calls(1)),
                        ("task_status.progress".into(), calls(4)),
                        ("send_order".into(), calls(2)),
                        ("cli:progress".into(), calls(5)),
                    ]),
                ),
                (
                    "worker-1".into(),
                    BTreeMap::from([("worker".into(), calls(9))]),
                ),
            ]),
            ..crate::telemetry::Summary::default()
        };
        assert_eq!(
            leader_calls(&telemetry, None),
            11,
            "CLI reads are leader calls too"
        );
        assert_eq!(
            leader_calls(&telemetry, Some(8)),
            14,
            "the sandbox kept 3 reads out of the ledger"
        );
        assert_eq!(leader_calls(&telemetry, Some(2)), 11);
    }

    #[test]
    fn only_cli_reads_that_ran_for_the_task_are_counted() {
        let codex_call = |id: &str, cmd: &str| {
            serde_json::json!({"type":"response_item","payload":{"type":"custom_tool_call","call_id":id,"name":"exec",
                "input":format!("text(await tools.exec_command({{cmd:{},max_output_tokens:2000}}));", serde_json::json!(cmd))}})
        };
        let codex_output = |id: &str, exit: u8| {
            let inner = serde_json::json!({"exit_code": exit, "output": "{}"}).to_string();
            serde_json::json!({"type":"response_item","payload":{"type":"custom_tool_call_output","call_id":id,
                "output":[{"type":"input_text","text":"Script completed"},{"type":"input_text","text":inner}]}})
        };
        let claude = |id: &str, command: &str, error: bool| {
            [
                serde_json::json!({"type":"assistant","message":{"content":[
                    {"type":"tool_use","id":id,"name":"Bash","input":{"command":command}}]}}),
                serde_json::json!({"type":"user","message":{"content":[
                    {"type":"tool_result","tool_use_id":id,"is_error":error,"content":"{}"}]}}),
            ]
        };
        let mut events = vec![
            codex_call("c1", "'/bin/devagentics' leader-read feat-x progress"),
            codex_output("c1", 0),
            codex_call("c2", "printf '%s' 'devagentics leader-read feat-x inbox'"),
            codex_output("c2", 0),
            codex_call("c3", "/bin/devagentics leader-read feat-x inbox"),
            codex_output("c3", 1),
            codex_call("c4", "/bin/devagentics leader-read feat-x progress; ls"),
            codex_output("c4", 0),
            codex_call("c5", "/bin/devagentics leader-read feat-y inbox"),
            codex_output("c5", 0),
            codex_call("c6", "/bin/devagentics leader-read feat-x inbox"),
            serde_json::json!({"type":"response_item","payload":{"type":"message",
                "content":[{"text":"use `devagentics leader-read feat-x progress`"}]}}),
        ];
        events.extend(claude(
            "t1",
            "/bin/devagentics leader-read feat-x order o1",
            false,
        ));
        events.push(serde_json::json!({"type":"api-request-blob","message":{"role":"assistant","content":[
            {"type":"tool_use","id":"t1","name":"Bash","input":{"command":"cd /w && /bin/devagentics leader-read feat-x order o1"}}]}}));
        events.extend(claude(
            "t2",
            "/bin/devagentics leader-read feat-x order o2",
            true,
        ));
        events.extend(claude(
            "t3",
            "echo /bin/devagentics leader-read feat-x order o3",
            false,
        ));
        let transcript = events
            .iter()
            .map(|event| event.to_string())
            .collect::<Vec<_>>()
            .join("\n");
        let once = BTreeMap::from([("cli:order".into(), 1), ("cli:progress".into(), 1)]);
        assert_eq!(
            cli_reads_in_transcripts(std::slice::from_ref(&transcript), "feat-x"),
            once,
            "printf, a failed read, a chain, another task, a call with no result and an echo are not reads"
        );
        assert_eq!(
            cli_reads_in_transcripts(&[transcript.clone(), transcript], "feat-x"),
            once,
            "a transcript given twice counts its calls once"
        );
    }

    #[test]
    fn cost_by_role_shows_each_role_and_its_share() {
        let mut report = build("bench-1", &run(), &[], vec![], None);
        for (role, cost) in [("leader", 3.0), ("code-reviewer", 1.0)] {
            report.usage_by_role.insert(
                role.into(),
                Usage {
                    cost,
                    ..Usage::default()
                },
            );
        }
        let text = render(&report);
        assert!(
            text.contains("cost: leader") && text.contains("$3.00 (75%)"),
            "{text}"
        );
        assert!(text.contains("$1.00 (25%)"), "{text}");
        assert!(text.contains("unknown (telemetry off)"));
    }
}
