//! Independent, revision-bound review records. No verdict substitutes for tests.
use crate::{checks, execution::Workflow, log::Kind, state::StepStatus, task::Task};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Approved,
    ChangesRequested,
    Blocked,
}
/// Why work had to be corrected: what the benchmark counts, so a change to
/// the team can be judged by the corrections it removes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    RequirementAmbiguity,
    StalePlanInterface,
    ScopeOmission,
    EnvironmentMismatch,
    ImplementationDefect,
    IntegrationDefect,
    TestWeakening,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Finding {
    pub file: String,
    pub line: u64,
    pub severity: String,
    pub blocking: bool,
    pub rationale: String,
    pub resolution: Option<String>,
    /// Required for a blocking finding.
    #[serde(default)]
    pub category: Option<Category>,
    /// Its line is outside what the change touched: a problem the base
    /// already had, reported but never blocking.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pre_existing: bool,
    /// The reviewer's word that the change causes it although its line is
    /// outside the change (a caller of a renamed function, a config the
    /// change forgot): such a finding still blocks.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub caused_by_change: bool,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Review {
    pub id: String,
    pub order: String,
    pub author: String,
    pub reviewer: String,
    pub baseline_revision: u64,
    pub order_revision: u64,
    pub base: String,
    pub source: String,
    pub target: String,
    pub evidence: String,
    #[serde(default)]
    pub candidate: crate::integration::Candidate,
    /// Hash of the passing candidate check evidence the review was asked on;
    /// empty when the repo configures no candidate check.
    #[serde(default)]
    pub candidate_evidence: String,
    pub verdict: Option<Verdict>,
    pub findings: Vec<Finding>,
    pub summary: Option<String>,
    /// When it was requested and submitted, in epoch seconds (0 / None for
    /// reviews from before they were kept).
    #[serde(default)]
    pub requested_at: u64,
    #[serde(default)]
    pub submitted_at: Option<u64>,
    /// Weakened tests devAgentics found in the change itself, before any
    /// reviewer read it: an approval must resolve each one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub automatic: Vec<Finding>,
    /// What the reviewer found following the builder's test guide, one per
    /// step, on a step of a slice the user checks (`check_doc`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub guide: Vec<GuideResult>,
}

/// One step of the builder's test guide, as the reviewer found it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GuideResult {
    /// The guide's step, counted from 1.
    pub step: usize,
    pub result: GuideOutcome,
    /// Why it failed or could not run; what was seen when followed.
    #[serde(default)]
    pub reason: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GuideOutcome {
    Followed,
    Failed,
    /// It needs what the review environment lacks: a screen, a device, a
    /// printer. The user's own check must cover it.
    CannotRun,
}
/// Why a review ended without a verdict: its reviewer went quiet or was
/// stopped, and who took it over, if anyone.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Abandon {
    pub reason: String,
    pub at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub moved_to: Option<String>,
}

/// `[reviews]` in task.toml: how long a reviewer may stay quiet on a pending
/// review. 0 turns a limit off.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Minutes without a turn before the reviewer is reminded, once.
    pub nudge_minutes: u64,
    /// Minutes without a turn before the review moves to another reviewer.
    pub reassign_minutes: u64,
    /// An approval stands for a new merge candidate when only the base
    /// moved (`carry`). Off by default: nobody reads the combination again,
    /// only the candidate checks test it.
    pub carry_over: bool,
}

pub const DEFAULT_NUDGE_MINUTES: u64 = 20;
pub const DEFAULT_REASSIGN_MINUTES: u64 = 40;

impl Default for Settings {
    fn default() -> Self {
        Settings {
            nudge_minutes: DEFAULT_NUDGE_MINUTES,
            reassign_minutes: DEFAULT_REASSIGN_MINUTES,
            carry_over: false,
        }
    }
}

impl Settings {
    pub fn is_default(&self) -> bool {
        *self == Settings::default()
    }
}

/// Waiting for its verdict: not submitted, not abandoned.
pub fn is_open(state: &crate::state::State, review: &Review) -> bool {
    review.verdict.is_none() && !state.abandoned_reviews.contains_key(&review.id)
}

/// The review that decides an order: its newest one that was not abandoned.
pub fn deciding<'a>(state: &'a crate::state::State, order_id: &str) -> Option<&'a Review> {
    state
        .reviews
        .iter()
        .rev()
        .filter(|review| !state.abandoned_reviews.contains_key(&review.id))
        .find(|review| review.order == order_id)
}

/// Ends a pending review without a verdict. Its reviewer is free again, and
/// the gate looks past it; it stays in the reviews for the record.
pub fn abandon(state: &mut crate::state::State, review_id: &str, reason: &str) {
    state.reviews_nudged.remove(review_id);
    state.abandoned_reviews.insert(
        review_id.to_string(),
        Abandon {
            reason: reason.to_string(),
            at: crate::log::now(),
            moved_to: None,
        },
    );
}

/// What the dispatcher does about a pending review whose reviewer is quiet.
#[derive(Clone, Debug, PartialEq)]
pub enum Quiet {
    /// Remind its reviewer, once.
    Nudge { review: String, reviewer: String },
    /// Move it to another reviewer, with why.
    Reassign { review: String, why: String },
}

/// The pending reviews whose reviewer has been quiet too long, or is gone.
/// Quiet is counted from the request or the reviewer's last turn, whichever
/// is later (`last_turn`, from its usage ledger), so it survives a restart
/// of the dispatcher; a reviewer in a turn, or waiting for a merge check,
/// is not quiet.
pub fn quiet_reviews(
    state: &crate::state::State,
    settings: &Settings,
    last_turn: impl Fn(&str) -> u64,
    now: u64,
) -> Vec<Quiet> {
    let mut moves = Vec::new();
    for review in state.reviews.iter().filter(|review| is_open(state, review)) {
        let reviewer = &review.reviewer;
        let gone = state
            .agent(reviewer)
            .is_none_or(|agent| !agent.live || agent.lost);
        if gone {
            moves.push(Quiet::Reassign {
                review: review.id.clone(),
                why: format!("its reviewer {reviewer} is gone"),
            });
            continue;
        }
        let busy = state.worker_turns.contains_key(reviewer)
            || state
                .background_runs
                .values()
                .any(|run| run.waits_for.as_deref() == Some(reviewer.as_str()));
        // Reviews from before requests were timed have no clock.
        if busy || review.requested_at == 0 {
            continue;
        }
        let quiet = now.saturating_sub(review.requested_at.max(last_turn(reviewer)));
        let past = |minutes: u64| minutes > 0 && quiet >= minutes * 60;
        if past(settings.reassign_minutes) {
            moves.push(Quiet::Reassign {
                review: review.id.clone(),
                why: format!(
                    "no verdict from {reviewer} in {} minutes",
                    settings.reassign_minutes
                ),
            });
        } else if past(settings.nudge_minutes) && !state.reviews_nudged.contains(&review.id) {
            moves.push(Quiet::Nudge {
                review: review.id.clone(),
                reviewer: reviewer.clone(),
            });
        }
    }
    moves
}

/// A live code-reviewer free to take the review of `order_id`: not its
/// author, with no review pending, no turn running and no merge check
/// waiting for it. The one that reviewed most recently comes first, as it
/// knows the code best.
pub fn idle_reviewer<'a>(state: &'a crate::state::State, order_id: &str) -> Option<&'a str> {
    idle_reviewer_except(state, order_id, None)
}

/// An idle reviewer other than `except`: a review taken from a quiet
/// reviewer goes to someone else.
pub fn idle_reviewer_except<'a>(
    state: &'a crate::state::State,
    order_id: &str,
    except: Option<&str>,
) -> Option<&'a str> {
    let author = state
        .orders
        .iter()
        .find(|order| order.id == order_id)
        .map(|order| order.agent.as_str());
    let last_review = |id: &str| {
        state
            .reviews
            .iter()
            .filter(|review| review.reviewer == id)
            .map(|review| review.requested_at)
            .max()
            .unwrap_or(0)
    };
    state
        .agents
        .iter()
        .filter(|agent| {
            agent.live
                && !agent.lost
                && !agent.writes
                && agent.role == "code-reviewer"
                && Some(agent.id.as_str()) != author
                && Some(agent.id.as_str()) != except
                && pending(state, &agent.id).is_none()
                && !state.worker_turns.contains_key(&agent.id)
                && !state
                    .background_runs
                    .values()
                    .any(|run| run.waits_for.as_deref() == Some(agent.id.as_str()))
        })
        .max_by_key(|agent| last_review(&agent.id))
        .map(|agent| agent.id.as_str())
}

pub fn pending<'a>(state: &'a crate::state::State, reviewer: &str) -> Option<&'a Review> {
    state
        .reviews
        .iter()
        .find(|review| review.reviewer == reviewer && is_open(state, review))
}
/// What the checks found, readable by a reviewer who cannot run them: the
/// author's checks of the order and the candidate check of the exact merge,
/// each profile with its outcome, exit code, time and diagnostic.
pub fn check_results(state: &crate::state::State, review: &Review) -> serde_json::Value {
    let phases = |phases: &[crate::check_profiles::Phase]| {
        phases
            .iter()
            .map(|phase| serde_json::json!({"profile":phase.profile,"outcome":phase.outcome,"exit_code":phase.exit_code,"seconds":phase.seconds,"diagnostic":phase.diagnostic}))
            .collect::<Vec<_>>()
    };
    let order = state.check_evidence.get(&review.order).map(|evidence| {
        serde_json::json!({"head":evidence.head,"passed":evidence.passed(),"phases":phases(&evidence.phases)})
    });
    let candidate = state.candidate_evidence.get(&review.candidate.tree).map(|evidence| {
        serde_json::json!({"tree":evidence.tree,"passed":evidence.passed(),"phases":phases(&evidence.phases)})
    });
    serde_json::json!({"order":order,"candidate":candidate})
}

pub fn resumption(state: &crate::state::State, reviewer: &str) -> Option<String> {
    pending(state, reviewer).map(|review| format!("Resume independent review {} for order {}. Call status with input.view=brief and review_diff, inspect the immutable candidate through execute, then review_submit. Do not modify code.", review.id, review.order))
}
fn evidence(task: &Task, order: &str) -> Result<String> {
    evidence_at(task, order, None)
}

/// The order's check evidence, its hash when it still holds. `integrated`
/// is the commit of a re-check that changed nothing, already on the task
/// branch: the evidence must be of that commit, and there is no work of the
/// order's own in its lane to hold to the order's files.
fn evidence_at(task: &Task, order: &str, integrated: Option<&str>) -> Result<String> {
    let state = task.state()?;
    let evidence = state
        .check_evidence
        .get(order)
        .context("passing authoritative check evidence required")?;
    ensure!(
        evidence.passed() && !evidence.phases.is_empty() && evidence.run.is_file(),
        "passing persisted evidence required"
    );
    let assignment = state
        .orders
        .iter()
        .find(|assignment| assignment.id == order)
        .context("unknown evidence order")?;
    let agent = state
        .agent(&assignment.agent)
        .context("unknown evidence author")?;
    let workplace = crate::lanes::workplace(task, agent)?;
    let head = match integrated {
        Some(commit) => commit.to_string(),
        None => checks::head(&workplace.worktree)?,
    };
    ensure!(
        evidence.order == order
            && evidence.base == assignment.base
            && evidence.revision == state.revision(order)
            && evidence.head == head,
        crate::failures::Stale("check evidence is stale".into())
    );
    if integrated.is_none() {
        let work = checks::inspect(
            &workplace.worktree,
            &assignment.base,
            &assignment.allowed,
            &assignment.forbidden,
        )?;
        ensure!(
            work.uncommitted.is_empty() && work.follows_the_rules(),
            "review source violates file policy"
        );
    }
    crate::check_profiles::validate_configuration(task, &state, assignment, evidence)?;
    let stored: crate::check_profiles::Evidence =
        serde_json::from_slice(&std::fs::read(&evidence.run)?)?;
    ensure!(stored == *evidence, "persisted check artifact changed");
    crate::runner::content_hash(&serde_json::to_vec(evidence)?)
}
/// The reviews that sent a step's work back: each correction round counts
/// against the step's attempts, like another order does.
pub fn changes_requested(state: &crate::state::State, step: &str) -> u32 {
    let rounds = state
        .reviews
        .iter()
        .filter(|review| review.verdict == Some(Verdict::ChangesRequested))
        .filter(|review| {
            state
                .orders
                .iter()
                .any(|order| order.id == review.order && order.step == step)
        })
        .count();
    u32::try_from(rounds).unwrap_or(u32::MAX)
}

/// Before a reviewed step's review: its merge candidate passes the repo's
/// candidate profiles. Runs without the control lock (checks take minutes);
/// the review binds the result under it. A failing candidate fails the step,
/// for the leader to order a correction: the lanes break each other.
fn check_candidate_first(
    task: &Task,
    order_id: &str,
) -> Result<Option<crate::integration::CandidateEvidence>> {
    let state = task.state()?;
    if state.workflow != Workflow::Reviewed {
        return Ok(None);
    }
    let Some(order) = state.orders.iter().find(|order| order.id == order_id) else {
        return Ok(None);
    };
    let reported = state
        .steps
        .iter()
        .any(|step| step.id == order.step && step.status == StepStatus::Reported);
    let Some(author) = state.agent(&order.agent) else {
        return Ok(None);
    };
    let Some(lane) = crate::lanes::of_agent(task, author)? else {
        return Ok(None);
    };
    if !reported {
        return Ok(None);
    }
    let candidate = crate::integration::candidate(task, &lane)?;
    let Some(evidence) = crate::integration::check_candidate(
        task,
        &lane.repo,
        Some(&lane.name),
        &candidate,
        !order.targets.is_empty(),
    )?
    else {
        return Ok(None);
    };
    if evidence.passed() {
        return Ok(Some(evidence));
    }
    let failed = failed_phases(&evidence.phases);
    let step = order.step.clone();
    let message = integration_failure(&step, &evidence.phases, !order.targets.is_empty());
    let environment_only = evidence
        .phases
        .iter()
        .filter(|phase| phase.outcome != crate::check_profiles::Outcome::Passed)
        .all(|phase| {
            matches!(
                phase.outcome,
                crate::check_profiles::Outcome::EnvironmentFailure
                    | crate::check_profiles::Outcome::RunnerFailure
            )
        });
    task.transaction(|tx| {
        if let Some(found) = tx.state.step_mut(&step) {
            found.set_status(StepStatus::Failed, crate::log::now());
        }
        crate::failures::record(
            &mut tx.state,
            &step,
            Some(&order.id),
            if environment_only {
                crate::failures::FailureKind::CheckEnvironment
            } else {
                crate::failures::FailureKind::IntegrationFailed
            },
            &failed.join("; "),
            crate::log::now(),
        );
        tx.state.say(crate::state::LEADER, message);
        tx.log(
            Kind::Check,
            None,
            Some(&step),
            &format!("candidate check failed: {}", failed.join("; ")),
        );
        Ok(())
    })?;
    anyhow::bail!(
        "the merge candidate of {step} fails its candidate check: {}",
        failed.join("; ")
    )
}

/// Each failed phase: its profile, outcome and diagnostic.
fn failed_phases(phases: &[crate::check_profiles::Phase]) -> Vec<String> {
    phases
        .iter()
        .filter(|phase| phase.outcome != crate::check_profiles::Outcome::Passed)
        .map(|phase| {
            format!(
                "{} ({:?}): {}",
                phase.profile, phase.outcome, phase.diagnostic
            )
        })
        .collect()
}

/// What the leader is told when a merge candidate fails: which profiles, why
/// they ran (every selected profile when the order's own checks ran only on
/// its targets) and the failing lines of each log, which neither it nor a
/// reviewer can open.
fn integration_failure(step: &str, phases: &[crate::check_profiles::Phase], full: bool) -> String {
    let mut message = format!(
        "INTEGRATION FAILED {step}: its work merged with the task's branch fails the candidate check: {}.",
        failed_phases(phases).join("; ")
    );
    if full {
        message.push_str(
            " Its order's checks ran only on its targets, so the candidate ran every selected profile on the whole repo: a failure may come from other work in the lane or the branch.",
        );
    }
    for phase in phases
        .iter()
        .filter(|phase| phase.outcome != crate::check_profiles::Outcome::Passed)
    {
        let excerpt = crate::check_profiles::failure_excerpt(&phase.log);
        if !excerpt.is_empty() {
            message.push_str(&format!("\n{} log: {excerpt}", phase.profile));
        }
    }
    message.push_str(
        "\nOrder a correction (an integration defect), or escalate when the failure is not this step's. ",
    );
    message.push_str(&crate::failures::guidance(step, None));
    message
}

/// What `request` refuses at once, checked before a background run starts,
/// so the leader hears it in the same call and not minutes later.
fn precheck(state: &crate::state::State, order_id: &str, reviewer: &str) -> Result<()> {
    let order = state
        .orders
        .iter()
        .find(|order| order.id == order_id)
        .context("unknown order")?;
    ensure!(
        state
            .steps
            .iter()
            .any(|step| step.id == order.step && step.status == StepStatus::Reported),
        "implementation must report passing checks first"
    );
    ensure!(
        order.agent != reviewer,
        "reviewer cannot review own implementation"
    );
    let reviewer_agent = state.agent(reviewer).context("unknown reviewer")?;
    ensure!(
        reviewer_agent.live && !reviewer_agent.writes && reviewer_agent.role == "code-reviewer",
        "assigned reviewer must be a live read-only code-reviewer"
    );
    Ok(())
}

/// Whether the order's approval may stand for its merge candidate now:
/// None when it does not apply (carry-over is off, no independent approval,
/// nothing moved), else the approval carried, or why it may not be.
pub fn carry_over_from(
    task: &Task,
    state: &crate::state::State,
    order_id: &str,
) -> Result<Option<std::result::Result<String, String>>> {
    if !task.config()?.reviews.carry_over || state.workflow != Workflow::Reviewed {
        return Ok(None);
    }
    let Some(order) = state.orders.iter().find(|order| order.id == order_id) else {
        return Ok(None);
    };
    let Some(previous) = deciding(state, order_id).filter(|review| {
        review.verdict == Some(Verdict::Approved) && review.reviewer != crate::state::LEADER
    }) else {
        return Ok(None);
    };
    let author = state.agent(&order.agent).context("unknown author")?;
    let Some(lane) = crate::lanes::of_agent(task, author)? else {
        return Ok(None);
    };
    let config = task.config()?;
    let repo = config
        .repos
        .iter()
        .find(|repo| repo.name == lane.repo)
        .context("unknown repo")?;
    let source = checks::head(&lane.worktree)?;
    let target = checks::head(&repo.worktree)?;
    if source == previous.source && target == previous.target {
        return Ok(None);
    }
    let refused = |why: &str| Ok(Some(Err(why.to_string())));
    if state.contract_bindings.get(&order.id) != state.application.items.get(&order.step)
        || state.revision(&order.id) != previous.order_revision
        || order.base != previous.base
    {
        return refused("the order's contract or revision changed");
    }
    if !crate::integration::has_candidate_checks(task, &lane.repo, Some(&lane.name))? {
        return refused("the repo has no candidate checks to test the new combination");
    }
    Ok(Some(
        crate::integration::same_change_on_a_moved_base(
            &repo.worktree,
            crate::integration::Ends {
                target: &previous.target,
                source: &previous.source,
            },
            crate::integration::Ends {
                target: &target,
                source: &source,
            },
        )?
        .map(|()| previous.id.clone()),
    ))
}

/// A review request without a reviewer named: the order's approval carries
/// over when it may (`carry_over_from`), else an idle code-reviewer takes it.
pub fn start_or_carry(
    task: &Task,
    order_id: &str,
    reviewer: Option<&str>,
    command: &str,
) -> Result<serde_json::Value> {
    if let Some(reviewer) = reviewer {
        return start(task, order_id, reviewer, command);
    }
    let state = task.state()?;
    match carry_over_from(task, &state, order_id)? {
        Some(Ok(previous)) => {
            crate::background::start(
                task,
                &format!("review {order_id}"),
                &format!("merge check of {order_id}, then carrying over {previous}'s approval"),
                "review_carry_over",
                serde_json::json!({ "order": order_id }),
                command,
                None,
            )?;
            return Ok(serde_json::json!({
                "started": order_id,
                "carrying_over": previous,
                "next": "only the base moved: the merge check runs again in the background, and the approval carries over if it passes. The result comes to your inbox; do not ask again."
            }));
        }
        Some(Err(why)) => task.transaction(|tx| {
            tx.log(
                Kind::Review,
                None,
                None,
                &format!("the approval of {order_id} does not carry over: {why}"),
            );
            Ok(())
        })?,
        None => {}
    }
    let reviewer = idle_reviewer(&state, order_id)
        .context("no code-reviewer is free for this review: spawn_agent a code-reviewer, then review_request again (without a reviewer, an idle one is reused)")?
        .to_string();
    start(task, order_id, &reviewer, command)
}

/// Carries the order's approval over to its merge candidate now: the
/// candidate checks run on it first, and must pass. The new review is the
/// old one's verdict and findings, bound to the new candidate, and says it
/// is carried (`State.carried_reviews`, its summary, the log).
pub fn carry(task: &Task, order_id: &str) -> Result<Review> {
    let checked = check_candidate_first(task, order_id)?.context(
        "an approval carries over only after the repo's candidate checks pass on the new candidate",
    )?;
    let _control = task.control_lock()?;
    let state = task.state()?;
    let previous_id = match carry_over_from(task, &state, order_id)? {
        Some(Ok(previous)) => previous,
        Some(Err(why)) => anyhow::bail!("the approval does not carry over: {why}"),
        None => anyhow::bail!("there is no approval to carry over"),
    };
    let previous = state
        .reviews
        .iter()
        .find(|review| review.id == previous_id)
        .context("the carried review disappeared")?
        .clone();
    let order = state
        .orders
        .iter()
        .find(|order| order.id == order_id)
        .context("unknown order")?;
    let step = order.step.clone();
    let bound = bind(task, &state, order, Some(&checked))?;
    ensure!(
        bound.review.automatic.is_empty(),
        "the change weakens tests on the new base: it needs a fresh review"
    );
    task.transaction(|tx| {
        tx.state.next_id += 1;
        let now = crate::log::now();
        let review = Review {
            id: format!("r{}", tx.state.next_id),
            reviewer: previous.reviewer.clone(),
            verdict: Some(Verdict::Approved),
            findings: previous.findings.clone(),
            summary: Some(format!(
                "Carried over from {}: only the base moved. {}",
                previous.id,
                previous.summary.as_deref().unwrap_or_default()
            )),
            requested_at: now,
            submitted_at: Some(now),
            ..bound.review.clone()
        };
        tx.state
            .carried_reviews
            .insert(review.id.clone(), previous.id.clone());
        tx.state.reviews.push(review.clone());
        tx.log(
            Kind::Review,
            Some(&previous.reviewer),
            Some(&step),
            &format!(
                "review {} carried over from {}: only the base moved, and the candidate checks passed",
                review.id, previous.id
            ),
        );
        Ok(review)
    })
}

/// The end of a background carry-over: on success its next move is the
/// accept (the router may make it); otherwise the leader decides.
pub fn finish_carry(task: &Task, order_id: &str, outcome: &Result<Review>) -> Result<()> {
    let state = task.state()?;
    let step = state
        .orders
        .iter()
        .find(|order| order.id == order_id)
        .map(|order| order.step.clone())
        .unwrap_or_default();
    let (message, route) = match outcome {
        Ok(review) => (
            format!(
                "Merge check for {order_id} passed on the moved branch; the approval carried over as review {} (carried over from {}): only the base moved. Next: accept_step {step}.",
                review.id,
                state
                    .carried_reviews
                    .get(&review.id)
                    .map(String::as_str)
                    .unwrap_or("an earlier review")
            ),
            crate::state::Route::Accept { step },
        ),
        Err(error) => (
            format!(
                "The approval of {order_id} did not carry over: {error:#}. review_request {order_id} with a reviewer named to have it reviewed again."
            ),
            crate::state::Route::Act,
        ),
    };
    crate::background::finish_routed(task, &format!("review {order_id}"), message, route)
}

/// The merge check before a review takes minutes (a full suite): it runs in
/// the background (background.rs), and `request` ends in `finish_background`.
pub fn start(
    task: &Task,
    order_id: &str,
    reviewer: &str,
    command: &str,
) -> Result<serde_json::Value> {
    let state = task.state()?;
    precheck(&state, order_id, reviewer)?;
    crate::background::start(
        task,
        &format!("review {order_id}"),
        &format!("merge check of {order_id}, then review by {reviewer}"),
        "review_request",
        serde_json::json!({"order": order_id, "reviewer": reviewer}),
        command,
        Some(reviewer),
    )?;
    Ok(serde_json::json!({
        "started": order_id,
        "reviewer": reviewer,
        "expected": crate::background::expected(&state, "candidate_checks"),
        "next": "the merge check runs in the background: its result comes to your inbox (the review handed to the reviewer, or why it did not go through). Do not ask again; go on with other work."
    }))
}

/// The end of a background review request: the leader hears what came of it.
pub fn finish_background(task: &Task, order_id: &str, outcome: &Result<Review>) -> Result<()> {
    // A review handed over needs nothing until its verdict comes: it waits
    // for the leader's next wake.
    let (message, route) = match outcome {
        Ok(review) => (
            format!(
                "Merge check for {order_id} passed; review {} handed to {}. Wait for its verdict.",
                review.id, review.reviewer
            ),
            crate::state::Route::Notice,
        ),
        Err(error) => (
            format!("The review request for {order_id} did not go through: {error:#}"),
            crate::state::Route::Act,
        ),
    };
    crate::background::finish_routed(task, &format!("review {order_id}"), message, route)
}

pub fn request(task: &Task, order_id: &str, reviewer: &str) -> Result<Review> {
    let checked = check_candidate_first(task, order_id)?;
    let _control = task.control_lock()?;
    let state = task.state()?;
    let order = state
        .orders
        .iter()
        .find(|order| order.id == order_id)
        .context("unknown order")?;
    ensure!(
        state
            .steps
            .iter()
            .any(|step| step.id == order.step && step.status == StepStatus::Reported),
        "implementation must report passing checks first"
    );
    // The user's pairing with the leader has no attempt limit.
    if !state.agent(&order.agent).is_some_and(|agent| agent.paired) {
        crate::orders::ensure_attempt_left(
            &state,
            crate::failures::work_failures(&state, &order.step),
            &order.step,
            task.config()?.max_attempts,
        )?;
    }
    ensure!(
        order.agent != reviewer,
        "reviewer cannot review own implementation"
    );
    let reviewer_agent = state.agent(reviewer).context("unknown reviewer")?;
    ensure!(
        reviewer_agent.live && !reviewer_agent.writes && reviewer_agent.role == "code-reviewer",
        "assigned reviewer must be a live read-only code-reviewer"
    );
    let bound = bind(task, &state, order, checked.as_ref())?;
    let repo = bound.repo.clone();
    if state.workflow == Workflow::Reviewed {
        ensure!(
            !state
                .reviews
                .iter()
                .any(|review| review.reviewer == reviewer && is_open(&state, review)),
            "reviewer already has an immutable pending assignment"
        );
        ensure!(
            state.runner_identities.contains_key(reviewer),
            "reviewer identity missing"
        );
        ensure!(
            !state.worker_turns.contains_key(reviewer),
            "reviewer is busy with another immutable assignment"
        );
        let candidate = &bound.review.candidate;
        crate::review_checkouts::pin(&repo.worktree, &task.config()?.id, candidate)?;
        let checkout = crate::review_checkouts::path(task, &format!("r{}", state.next_id + 1));
        // The reviewer reads a snapshot copied from the checkout, so the
        // checkout goes as soon as the copy is made.
        crate::review_checkouts::with_checkout(
            &repo.worktree,
            &checkout,
            &candidate.commit,
            |source| crate::runner::replace_source(task, reviewer, source, true),
        )?;
    }
    task.transaction(|tx| {
        tx.state.next_id += 1;
        let review = Review {
            id: format!("r{}", tx.state.next_id),
            reviewer: reviewer.into(),
            requested_at: crate::log::now(),
            ..bound.review
        };
        tx.state.reviews.push(review.clone());
        let automatic = if review.automatic.is_empty() {
            String::new()
        } else {
            format!(
                " devAgentics already found weakened tests in {}: see automatic in review_diff; an approval must resolve each.",
                review.automatic.iter().map(|finding| finding.file.as_str()).collect::<Vec<_>>().join(", ")
            )
        };
        let step = tx.state.orders.iter().find(|order| order.id == review.order).map(|order| order.step.clone()).unwrap_or_default();
        let automatic = match crate::slices::checked_slice(&tx.state.application, &step) {
            Some(slice) => format!(
                "{automatic} The user checks slice {slice} by hand with the builder's test guide {}: follow every step you can in your environment, then give input.guide one result per step (followed, failed with what went wrong, or cannot_run with what your environment lacks: a screen, a device). A step that fails or is too unclear to follow sends the work back.",
                crate::check_doc::guide_path(&slice, &step)
            ),
            None => automatic,
        };
        tx.state.say(reviewer,format!("Independently review {} for order {} using review_diff (a large change comes in pages: read its files, then each by input.path or input.offset), inspect surrounding source through execute, then review_submit. Try to break each acceptance line; report a bug or a regression, not style. Say in your summary the one fact the change is safe because of, and how you know it (a run beats a line you point at, which beats your word). A line the change did not touch is the base's problem: name it in one line, never block on it, unless the change breaks it (a caller, a config it forgot): then set caused_by_change and say how. Request changes only for a blocking finding about the change (a bug, a missed requirement, a test it weakened); what you want proved or explained goes in questions, for the leader, and holds nothing back.{automatic} Source {}, target {}, integration tree {}. Do not modify code.",review.id,review.order,review.source,review.target,review.candidate.tree));
        tx.log(
            Kind::Review,
            Some(reviewer),
            Some(&order.step),
            &format!("review {} requested", review.id),
        );
        Ok(review)
    })
}
/// What a review is bound to, taken once the candidate check passed: the
/// author's source, the task's target, the order's evidence and the exact
/// merge candidate. Shared by an independent review and a light acceptance.
struct Bound {
    repo: crate::task::Repo,
    review: Review,
}

fn bind(
    task: &Task,
    state: &crate::state::State,
    order: &crate::state::Order,
    checked: Option<&crate::integration::CandidateEvidence>,
) -> Result<Bound> {
    let author = state.agent(&order.agent).context("unknown author")?;
    let workplace = crate::lanes::workplace(task, author)?;
    let source = checks::head(&workplace.worktree)?;
    let config = task.config()?;
    let repo = config
        .repos
        .iter()
        .find(|repo| repo.name == author.repo)
        .context("unknown repo")?
        .clone();
    let target = checks::head(&repo.worktree)?;
    let lane = crate::lanes::of_agent(task, author)?
        .context("reviewed implementation requires an isolated lane")?;
    let candidate = crate::integration::candidate(task, &lane)?;
    let candidate_evidence = match checked {
        Some(evidence) => {
            ensure!(
                evidence.matches(&candidate),
                "the branch moved during the candidate check: request the review again"
            );
            evidence.hash()?
        }
        None => String::new(),
    };
    let diff = change_diff(&workplace.worktree, &target, &source)?;
    let review = Review {
        automatic: weakened_tests(&diff),
        id: "the requested review".into(),
        order: order.id.clone(),
        author: order.agent.clone(),
        baseline_revision: state.application.revision,
        order_revision: state.revision(&order.id),
        base: order.base.clone(),
        source,
        target,
        evidence: evidence(task, &order.id)?,
        candidate,
        candidate_evidence,
        ..Review::default()
    };
    crate::integration::require_candidate_evidence(task, &lane.repo, &review)?;
    Ok(Bound { repo, review })
}

/// A light item accepted on the leader's reading of its diff instead of an
/// independent review. It needs the item to be light now and a passing
/// candidate check; it is recorded as an approved review signed by the
/// leader, so the merge and every staleness rule treat it like any other.
pub fn accept_light(task: &Task, step: &str, reason: &str) -> Result<String> {
    ensure!(
        !reason.trim().is_empty(),
        "a light item needs accept_reason: what you read in the diff and why it is right"
    );
    let order_id = {
        let state = task.state()?;
        ensure!(
            state.workflow == Workflow::Reviewed,
            "light acceptance is for reviewed tasks"
        );
        light(task, &state, step)?;
        let order_id = state
            .orders
            .iter()
            .rev()
            .find(|order| order.step == step)
            .map(|order| order.id.clone())
            .context("the step has no order")?;
        // Before the candidate check, which takes minutes.
        no_open_review(&state, &order_id, step)?;
        order_id
    };
    let checked = check_candidate_first(task, &order_id)?.context(
        "a light item skips the review only after a passing candidate check, and this \
         repo has none: request an independent review",
    )?;
    let _control = task.control_lock()?;
    let state = task.state()?;
    light(task, &state, step)?;
    let order = state
        .orders
        .iter()
        .find(|order| order.id == order_id)
        .context("unknown order")?;
    ensure!(
        state
            .steps
            .iter()
            .any(|found| found.id == step && found.status == StepStatus::Reported),
        "implementation must report passing checks first"
    );
    no_open_review(&state, &order_id, step)?;
    let bound = bind(task, &state, order, Some(&checked))?;
    ensure!(
        bound.review.automatic.is_empty(),
        "the change weakens tests ({}): a light item cannot skip its review, request one",
        bound
            .review
            .automatic
            .iter()
            .map(|finding| finding.file.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    );
    task.transaction(|tx| {
        tx.state.next_id += 1;
        let now = crate::log::now();
        let review = Review {
            id: format!("r{}", tx.state.next_id),
            reviewer: crate::state::LEADER.into(),
            verdict: Some(Verdict::Approved),
            summary: Some(reason.trim().into()),
            requested_at: now,
            submitted_at: Some(now),
            ..bound.review
        };
        tx.log(
            Kind::Review,
            None,
            Some(step),
            &format!("light acceptance {}: {}", review.id, reason.trim()),
        );
        let id = review.id.clone();
        tx.state.reviews.push(review);
        Ok(id)
    })
}

/// An independent review of the order that is pending or not approved: a
/// light acceptance can neither overrule nor skip it.
fn no_open_review(state: &crate::state::State, order_id: &str, step: &str) -> Result<()> {
    if let Some(review) = state
        .reviews
        .iter()
        .rev()
        .find(|review| review.order == order_id && review.reviewer != crate::state::LEADER)
    {
        ensure!(
            review.verdict == Some(Verdict::Approved),
            "{step} has an independent review ({}) that is {}: a light acceptance cannot overrule \
             or skip it",
            review.id,
            match review.verdict {
                None => "still pending",
                Some(Verdict::ChangesRequested) => "asking for changes",
                _ => "blocked",
            }
        );
    }
    Ok(())
}

/// The step's item is light now: a rise in rigor since (a failure, a new
/// sensitive path) takes the shortcut away.
pub(crate) fn light(task: &Task, state: &crate::state::State, step: &str) -> Result<()> {
    let routing = state
        .application
        .routing(step, crate::failures::work_failures(state, step))?
        .under(task.config()?.routing);
    ensure!(
        routing.rigor == crate::execution::Rigor::Light,
        "{step} is {:?}, not light: it needs an independent review{}",
        routing.rigor,
        if routing.why.is_empty() {
            String::new()
        } else {
            format!(" ({})", routing.why.join("; "))
        }
    );
    Ok(())
}

/// Lines that assert, in the languages the teams write tests in.
const ASSERTIONS: &[&str] = &["assert", "expect(", ".should", "t.error", "t.fatal"];
/// Ways to switch a test off, matched as written: `iter().skip(1)` in a
/// test is not one.
const SKIPS: &[&str] = &[
    "@skip",
    "unittest.skip",
    "pytest.mark.skip",
    "pytest.skip(",
    "skipTest(",
    "it.skip(",
    "test.skip(",
    "describe.skip(",
    "xit(",
    "xdescribe(",
    "#[ignore",
    "t.Skip(",
];

fn is_test_file(path: &str) -> bool {
    path.split('/').any(|part| {
        let part = part.to_ascii_lowercase();
        part == "tests"
            || part == "test"
            || part == "spec"
            || part == "__tests__"
            || part.starts_with("test_")
            || part.contains("_test.")
            || part.contains(".test.")
            || part.contains(".spec.")
    })
}

/// What a change does to its test files, read from its unified diff: per
/// file, more assertion lines removed than added, or a test switched off.
/// Code finds it, so no reviewer spends tokens on it and none can miss it.
pub fn weakened_tests(diff: &str) -> Vec<Finding> {
    #[derive(Default)]
    struct Count {
        line: u64,
        removed: u64,
        added: u64,
        skips: u64,
    }
    let mut files: BTreeMap<String, Count> = BTreeMap::new();
    let mut file: Option<String> = None;
    let mut line = 0;
    let mut old_file: Option<String> = None;
    for text in diff.lines() {
        if let Some(path) = text.strip_prefix("--- a/") {
            old_file = Some(path.to_string());
            continue;
        }
        if let Some(path) = text.strip_prefix("+++ ") {
            file = path
                .strip_prefix("b/")
                .map(str::to_string)
                .or_else(|| old_file.clone());
            continue;
        }
        if let Some(hunk) = text.strip_prefix("@@ ") {
            line = hunk_start(hunk).map_or(1, |(start, _)| start.max(1));
            continue;
        }
        let Some(path) = file.as_ref().filter(|path| is_test_file(path)) else {
            continue;
        };
        let lowered = text.to_ascii_lowercase();
        let asserts = ASSERTIONS.iter().any(|word| lowered.contains(word));
        let count = files.entry(path.clone()).or_default();
        if count.line == 0 {
            count.line = line;
        }
        if text.starts_with('-') && asserts {
            count.removed += 1;
        } else if text.starts_with('+') {
            count.added += u64::from(asserts);
            count.skips += u64::from(SKIPS.iter().any(|skip| text.contains(skip)));
        }
    }
    files
        .into_iter()
        .filter(|(_, count)| count.removed > count.added || count.skips > 0)
        .map(|(file, count)| Finding {
            file,
            line: count.line.max(1),
            severity: "high".into(),
            blocking: true,
            rationale: format!(
                "found by devAgentics: {} assertion lines removed, {} added, {} tests switched off",
                count.removed, count.added, count.skips
            ),
            category: Some(Category::TestWeakening),
            ..Finding::default()
        })
        .collect()
}

/// The new-file start and length of a hunk header (`-a,b +c,d @@`).
fn hunk_start(header: &str) -> Option<(u64, u64)> {
    let new = header.split(' ').find(|part| part.starts_with('+'))?;
    let mut numbers = new[1..].split(',');
    let start = numbers.next()?.parse().ok()?;
    let length = numbers
        .next()
        .map_or(Some(1), |length| length.parse().ok())?;
    Some((start, length))
}

/// What the reviewed change did, as a zero-context diff from `target` to
/// `source`: the input of the test scanner and the hunks findings are
/// judged against.
fn change_diff(worktree: &std::path::Path, target: &str, source: &str) -> Result<String> {
    checks::git(
        worktree,
        &[
            "diff",
            "-U0",
            "--no-ext-diff",
            "--no-textconv",
            // The scanners read a/ and b/ headers, whatever the user's
            // diff.noprefix or diff.mnemonicPrefix says.
            "--src-prefix=a/",
            "--dst-prefix=b/",
            &format!("{target}...{source}"),
        ],
    )
}

/// A blocking finding far from every changed line is the base's problem,
/// unless the reviewer says the change causes it there.
fn mark_pre_existing(findings: &mut [Finding], changed: &BTreeMap<String, Vec<(u64, u64)>>) {
    for finding in findings {
        if finding.blocking && !finding.caused_by_change && !in_change(changed, finding) {
            finding.blocking = false;
            finding.pre_existing = true;
        }
    }
}

/// The lines a unified diff touches in each new file.
fn touched(diff: &str) -> BTreeMap<String, Vec<(u64, u64)>> {
    let mut touched: BTreeMap<String, Vec<(u64, u64)>> = BTreeMap::new();
    let mut file = None;
    let mut old_file: Option<String> = None;
    for text in diff.lines() {
        if let Some(path) = text.strip_prefix("--- a/") {
            old_file = Some(path.to_string());
        } else if let Some(path) = text.strip_prefix("+++ ") {
            // A deleted file has no new side: its findings are about the old.
            file = path
                .strip_prefix("b/")
                .map(str::to_string)
                .or_else(|| old_file.clone());
        } else if let (Some(path), Some(hunk)) = (&file, text.strip_prefix("@@ "))
            && let Some(range) = hunk_start(hunk)
        {
            touched.entry(path.clone()).or_default().push(range);
        }
    }
    touched
}

/// A finding is about the change when its line is within a few lines of a
/// hunk of its file: a reviewer points at the line it means, or next to it.
fn in_change(touched: &BTreeMap<String, Vec<(u64, u64)>>, finding: &Finding) -> bool {
    const NEAR: u64 = 3;
    touched.get(&finding.file).is_some_and(|ranges| {
        ranges.iter().any(|(start, length)| {
            finding.line + NEAR >= *start && finding.line <= start + length.max(&1) + NEAR
        })
    })
}

/// What may send work back: a blocking finding about the change itself. A
/// weakened test is a changed line of a test file; a wish for more proof is
/// a question for the leader, never a reason to run everything again.
fn holds_back_only_for_the_change(
    verdict: &Verdict,
    findings: &[Finding],
    changed: &BTreeMap<String, Vec<(u64, u64)>>,
    automatic: bool,
) -> Result<()> {
    if let Some(finding) = findings.iter().find(|finding| {
        finding.blocking
            && finding.category == Some(Category::TestWeakening)
            && !(is_test_file(&finding.file) && in_change(changed, finding))
    }) {
        anyhow::bail!(
            "a test_weakening finding must point at the assertion the change removed or relaxed: \
             a changed line of a test file, and {}:{} is not one. Point at that line, or ask the \
             leader in questions (what you want proved) and judge the change on what it does",
            finding.file,
            finding.line
        );
    }
    ensure!(
        *verdict != Verdict::ChangesRequested
            || automatic
            || findings.iter().any(|finding| finding.blocking),
        "changes_requested needs a blocking finding about this change: a bug, a missed \
         requirement or a weakened test. A request for evidence, history or another run is not \
         one: put it in questions, and approve or block on what the change does"
    );
    Ok(())
}

pub fn validate(task: &Task, review: &Review) -> Result<()> {
    let state = task.state()?;
    let order = state
        .orders
        .iter()
        .find(|order| order.id == review.order)
        .context("unknown review order")?;
    ensure!(
        review.author == order.agent && review.author != review.reviewer,
        "invalid review identities"
    );
    if review.reviewer == crate::state::LEADER {
        light(task, &state, &order.step)?;
    } else {
        let reviewer = state.agent(&review.reviewer).context("unknown reviewer")?;
        ensure!(
            !reviewer.writes && reviewer.role == "code-reviewer",
            "reviewer capability changed"
        );
    }
    ensure!(
        state.contract_bindings.get(&order.id) == state.application.items.get(&order.step)
            && state.revision(&order.id) == review.order_revision
            && order.base == review.base,
        "review revision is stale"
    );
    let author = state.agent(&order.agent).context("unknown author")?;
    let config = task.config()?;
    let repo = config
        .repos
        .iter()
        .find(|repo| repo.name == author.repo)
        .context("unknown repo")?;
    // A re-check that changed nothing was reviewed on the task branch's own
    // commit, already in it: what its lane or the branch did since is not
    // this step's, and nothing of it merges.
    let integrated = crate::integration::already_integrated(&repo.worktree, &review.candidate)
        .then_some(review.candidate.commit.as_str());
    if integrated.is_none() {
        let workplace = crate::lanes::workplace(task, author)?;
        ensure!(
            checks::head(&workplace.worktree)? == review.source,
            "review source changed"
        );
        ensure!(
            checks::inspect(
                &workplace.worktree,
                &review.base,
                &order.allowed,
                &order.forbidden
            )?
            .uncommitted
            .is_empty(),
            "review source is dirty"
        );
        ensure!(
            crate::history::only_history_since(&repo.worktree, &review.target)?,
            crate::failures::Stale(
                "review target changed beyond the team's history: request a fresh review".into()
            )
        );
    }
    ensure!(
        review.candidate.source == review.source
            && review.candidate.target == review.target
            && !review.candidate.commit.is_empty(),
        "integration candidate does not match review"
    );
    ensure!(
        checks::git(
            &repo.worktree,
            &[
                "rev-parse",
                &format!("{}^{{tree}}", review.candidate.commit)
            ]
        )?
        .trim()
            == review.candidate.tree,
        "candidate tree changed"
    );
    ensure!(
        evidence_at(task, &order.id, integrated)? == review.evidence,
        crate::failures::Stale("review evidence changed".into())
    );
    crate::integration::require_candidate_evidence(task, &repo.name, review)?;
    Ok(())
}
pub fn submit(
    task: &Task,
    pane: &str,
    id: &str,
    verdict: Verdict,
    findings: Vec<Finding>,
    summary: &str,
) -> Result<()> {
    submit_with_questions(task, pane, id, verdict, findings, summary, &[])
}

/// `submit_with_questions` without guide results: a review of a step that
/// has no test guide.
pub fn submit_with_questions(
    task: &Task,
    pane: &str,
    id: &str,
    verdict: Verdict,
    findings: Vec<Finding>,
    summary: &str,
    questions: &[String],
) -> Result<()> {
    submit_with_guide(
        task,
        pane,
        id,
        verdict,
        findings,
        summary,
        questions,
        Vec::new(),
    )
}

/// The results a review must give for the guide `steps` long: one per step,
/// a reason for each that failed or could not run. Each failed step becomes
/// a blocking finding on the guide, so the work goes back to its builder.
fn guide_findings(
    path: &str,
    steps: usize,
    results: &[GuideResult],
    verdict: &Verdict,
) -> Result<Vec<Finding>> {
    let mut given: Vec<usize> = results.iter().map(|result| result.step).collect();
    given.sort_unstable();
    ensure!(
        given == (1..=steps).collect::<Vec<_>>(),
        "follow the builder's test guide {path} ({steps} steps) and give input.guide one result per \
         step: {{\"step\": 1, \"result\": \"followed\" | \"failed\" | \"cannot_run\", \"reason\": \"...\"}}"
    );
    for result in results {
        ensure!(
            result.result == GuideOutcome::Followed || !result.reason.trim().is_empty(),
            "guide step {} needs a reason: what failed, or what your environment lacks to run it",
            result.step
        );
    }
    let failed: Vec<Finding> = results
        .iter()
        .filter(|result| result.result == GuideOutcome::Failed)
        .map(|result| Finding {
            file: path.to_string(),
            line: 1,
            severity: "high".into(),
            blocking: true,
            rationale: format!(
                "Step {} of the test guide fails or is too unclear to follow: {}",
                result.step, result.reason
            ),
            resolution: None,
            category: Some(Category::ImplementationDefect),
            pre_existing: false,
            caused_by_change: true,
        })
        .collect();
    ensure!(
        failed.is_empty() || *verdict != Verdict::Approved,
        "a step of the test guide failed: request changes, so the builder fixes the work or the guide"
    );
    Ok(failed)
}

/// A review's verdict, its findings, the reviewer's `questions` to the
/// leader (what it wants to know or see proved) and what it found following
/// the builder's test guide. A question never holds the step back; only a
/// blocking finding about the change does.
#[allow(clippy::too_many_arguments)]
pub fn submit_with_guide(
    task: &Task,
    pane: &str,
    id: &str,
    verdict: Verdict,
    findings: Vec<Finding>,
    summary: &str,
    questions: &[String],
    guide: Vec<GuideResult>,
) -> Result<()> {
    let _control = task.control_lock()?;
    let state = task.state()?;
    let agent = state
        .agent_in_pane(pane)
        .context("review submission requires registered reviewer pane")?;
    let review = state
        .reviews
        .iter()
        .find(|review| review.id == id)
        .context("unknown review")?;
    ensure!(
        agent.id == review.reviewer && agent.live && !agent.writes,
        "foreign or inactive reviewer"
    );
    ensure!(
        review.verdict.is_none(),
        "review already submitted; request a fresh review for corrections"
    );
    if let Some(abandoned) = state.abandoned_reviews.get(id) {
        anyhow::bail!(
            "review {id} was taken from you ({}): there is nothing to submit; wait for your next message",
            abandoned.reason
        );
    }
    ensure!(!summary.trim().is_empty(), "review summary required");
    for finding in &findings {
        ensure!(
            finding.line > 0
                && !finding.file.trim().is_empty()
                && !finding.rationale.trim().is_empty(),
            "actionable file/line/rationale required"
        );
        ensure!(
            !finding.blocking || finding.category.is_some(),
            "a blocking finding needs a category (requirement_ambiguity, stale_plan_interface, \
             scope_omission, environment_mismatch, implementation_defect, integration_defect \
             or test_weakening)"
        );
    }
    validate(task, review)?;
    let mut findings = findings;
    let author = state.agent(&review.author).context("unknown author")?;
    let workplace = crate::lanes::workplace(task, author)?;
    let changed = touched(&change_diff(
        &workplace.worktree,
        &review.target,
        &review.source,
    )?);
    mark_pre_existing(&mut findings, &changed);
    let reviewed_step = state
        .orders
        .iter()
        .find(|order| order.id == review.order)
        .map(|order| order.step.clone())
        .context("unknown review order")?;
    let slice = crate::slices::checked_slice(&state.application, &reviewed_step);
    let written_guide = match &slice {
        Some(slice) => {
            crate::check_doc::read(&workplace.worktree, &review.source, slice, &reviewed_step)
                .ok()
                .flatten()
                .map(|written| (crate::check_doc::guide_path(slice, &reviewed_step), written))
        }
        None => None,
    };
    let guide = match &written_guide {
        Some((path, written)) => {
            findings.extend(guide_findings(path, written.steps.len(), &guide, &verdict)?);
            guide
        }
        None => Vec::new(),
    };
    ensure!(
        verdict != Verdict::ChangesRequested
            || !findings.iter().any(|finding| finding.pre_existing)
            || findings.iter().any(|finding| finding.blocking)
            || !review.automatic.is_empty(),
        "every blocking finding is outside this change ({}): the base already had it. \
         Approve and name it in your summary in one line, point at the changed line it is about, \
         or set caused_by_change when the change breaks code it did not edit",
        findings
            .iter()
            .filter(|finding| finding.pre_existing)
            .map(|finding| format!("{}:{}", finding.file, finding.line))
            .collect::<Vec<_>>()
            .join(", ")
    );
    holds_back_only_for_the_change(&verdict, &findings, &changed, !review.automatic.is_empty())?;
    for automatic in &review.automatic {
        let resolved = findings.iter().any(|finding| {
            finding.file == automatic.file
                && finding
                    .resolution
                    .as_ref()
                    .is_some_and(|reason| !reason.trim().is_empty())
        });
        ensure!(
            verdict != Verdict::Approved || resolved,
            "devAgentics found weakened tests in {} ({}): request changes, or add a finding on \
             that file whose resolution says why the change is right",
            automatic.file,
            automatic.rationale
        );
        if !findings
            .iter()
            .any(|finding| finding.file == automatic.file)
        {
            findings.push(automatic.clone());
        }
    }
    ensure!(
        verdict != Verdict::Approved
            || findings.iter().all(|finding| !finding.blocking
                || finding
                    .resolution
                    .as_ref()
                    .is_some_and(|reason| !reason.trim().is_empty())),
        "blocking findings remain"
    );
    let step = state
        .orders
        .iter()
        .find(|order| order.id == review.order)
        .map(|order| order.step.clone())
        .context("unknown review order")?;
    // The leader may have ended its turn waiting for this review: the inbox
    // message is what starts its next one.
    let mut message = submitted_message(id, &agent.id, &step, &verdict, &findings, summary);
    let questions: Vec<&str> = questions
        .iter()
        .map(|question| question.trim())
        .filter(|question| !question.is_empty())
        .collect();
    if !questions.is_empty() {
        message.push_str(&format!(
            "\nThe reviewer also asks (answer from what you know; these do not hold the step back, and need no new run):\n- {}",
            questions.join("\n- ")
        ));
    }
    let second = if verdict == Verdict::Approved {
        second_opinion(&state, &step)?
    } else {
        None
    };
    let route = verdict_route(
        &step,
        &verdict,
        second.is_some(),
        !questions.is_empty(),
        &findings,
    );
    if let Some(why) = second {
        message.push_str(&format!(
            " Before accepting: {why}, so ask a second code-reviewer for a fresh review \
             (review_request), on another program when one is available."
        ));
    }
    let reviewer = agent.id.clone();
    task.transaction(|tx| {
        tx.state.say_routed(message, route);
        let review = tx
            .state
            .reviews
            .iter_mut()
            .find(|review| review.id == id)
            .context("review disappeared")?;
        let now = crate::log::now();
        let failed = match verdict {
            Verdict::ChangesRequested => Some(crate::failures::FailureKind::ChangesRequested),
            Verdict::Blocked => Some(crate::failures::FailureKind::ReviewBlocked),
            Verdict::Approved => None,
        };
        let reviewed = review.order.clone();
        review.verdict = Some(verdict);
        review.findings = findings;
        review.summary = Some(summary.into());
        review.guide = guide;
        review.submitted_at = Some(now);
        let requested = review.requested_at;
        if let Some(kind) = failed {
            crate::failures::record(&mut tx.state, &step, Some(&reviewed), kind, summary, now);
        }
        if requested > 0 {
            tx.state
                .timing
                .record("review_wait", requested, now.max(requested))?;
        }
        tx.log(
            Kind::Review,
            Some(&reviewer),
            Some(&step),
            &format!("review {id} submitted"),
        );
        Ok(())
    })
}

/// An approval with nothing left to answer has one next move, which the
/// router may make (router.rs, task.toml [router] auto_accept); anything
/// else is the leader's.
fn verdict_route(
    step: &str,
    verdict: &Verdict,
    second_opinion: bool,
    questions: bool,
    findings: &[Finding],
) -> crate::state::Route {
    if *verdict == Verdict::Approved
        && !second_opinion
        && !questions
        && findings.iter().all(|finding| !finding.blocking)
    {
        crate::state::Route::Accept { step: step.into() }
    } else {
        crate::state::Route::Act
    }
}

/// What the leader reads when a review comes back: the verdict, the findings'
/// count, the reviewer's summary and the next move.
fn submitted_message(
    id: &str,
    reviewer: &str,
    step: &str,
    verdict: &Verdict,
    findings: &[Finding],
    summary: &str,
) -> String {
    const SUMMARY_CHARS: usize = 600;
    let blocking = findings.iter().filter(|finding| finding.blocking).count();
    let other = findings.len() - blocking;
    let mut summary: String = summary.trim().chars().take(SUMMARY_CHARS).collect();
    if summary.chars().count() == SUMMARY_CHARS {
        summary.push_str("… (the rest: application_workflow status, section reviews)");
    }
    let (outcome, next) = match verdict {
        Verdict::Approved => ("approved", format!("accept_step {step}")),
        Verdict::ChangesRequested => (
            "changes requested",
            "order the correction or answer the reviewer, then request a fresh review".into(),
        ),
        Verdict::Blocked => (
            "blocked",
            "resolve what blocks it or answer the reviewer, then request a fresh review".into(),
        ),
    };
    format!(
        "Reviewer {reviewer} submitted review {id} of step {step}: {outcome} \
         ({blocking} blocking, {other} other findings).\n{summary}\nNext: {next}."
    )
}
/// Why an approved step deserves a second review, if it does: its rigor is
/// critical, or its history shows one reviewer is not enough. Only then: a
/// second reviewer on every step would double the review cost.
fn second_opinion(state: &crate::state::State, step: &str) -> Result<Option<String>> {
    // Asked once: when the step's latest order already has an independent
    // approval, the one being submitted is the second.
    if let Some(order) = state.orders.iter().rev().find(|order| order.step == step)
        && state.reviews.iter().any(|review| {
            review.order == order.id
                && review.reviewer != crate::state::LEADER
                && review.verdict == Some(Verdict::Approved)
        })
    {
        return Ok(None);
    }
    let routing = state
        .application
        .routing(step, crate::failures::work_failures(state, step))?;
    if routing.rigor == crate::execution::Rigor::Critical {
        return Ok(Some("its rigor is critical".into()));
    }
    let integration = state
        .step_failures
        .get(step)
        .into_iter()
        .flatten()
        .any(|failure| failure.kind == crate::failures::FailureKind::IntegrationFailed);
    Ok(integration.then(|| "its merge candidate failed integration".into()))
}

pub fn require_approval(task: &Task, step: &str) -> Result<()> {
    let state = task.state()?;
    if state.workflow == Workflow::Legacy {
        return Ok(());
    }
    let Some(order) = state.orders.iter().rev().find(|order| order.step == step) else {
        return Ok(());
    };
    let author = state.agent(&order.agent).context("unknown author")?;
    if !author.writes {
        return Ok(());
    }
    let review =
        deciding(&state, &order.id).context("independent code review required before merge")?;
    ensure!(
        review.verdict == Some(Verdict::Approved),
        "review is not approved"
    );
    validate(task, review)
}

#[cfg(test)]
mod tests {
    #[test]
    fn quiet_is_counted_from_the_last_turn_and_a_limit_of_zero_is_off() {
        let mut state = crate::state::State::default();
        state.agents.push(
            serde_json::from_value(serde_json::json!({
                "id": "code-reviewer-1", "role": "code-reviewer", "agent": "claude",
                "repo": "app", "session": "", "pane": "%1", "writes": false, "live": true,
                "unavailable": false, "ready": true, "lost": false
            }))
            .unwrap(),
        );
        state.reviews.push(Review {
            id: "r1".into(),
            order: "o1".into(),
            reviewer: "code-reviewer-1".into(),
            requested_at: 1_000,
            ..Review::default()
        });
        let settings = Settings::default();
        let at = |minutes: u64| 1_000 + minutes * 60;
        assert!(quiet_reviews(&state, &settings, |_| 0, at(19)).is_empty());
        assert!(matches!(
            quiet_reviews(&state, &settings, |_| 0, at(20))[..],
            [Quiet::Nudge { .. }]
        ));
        // A turn at 30 minutes starts the clock again.
        assert!(quiet_reviews(&state, &settings, |_| at(30), at(45)).is_empty());
        assert!(matches!(
            quiet_reviews(&state, &settings, |_| at(30), at(70))[..],
            [Quiet::Reassign { .. }]
        ));
        let off = Settings {
            nudge_minutes: 0,
            reassign_minutes: 0,
            carry_over: false,
        };
        assert!(quiet_reviews(&state, &off, |_| 0, at(600)).is_empty());

        // Abandoned: no longer pending, and the gate looks past it.
        abandon(&mut state, "r1", "its reviewer was stopped");
        assert!(quiet_reviews(&state, &settings, |_| 0, at(600)).is_empty());
        assert!(pending(&state, "code-reviewer-1").is_none());
        assert!(deciding(&state, "o1").is_none());
    }

    /// A reviewed task whose executor-1 wrote o5 (step s1) in lane back,
    /// approved by code-reviewer-1 as r1; then another step merged a file
    /// of its own (`moved`) into the task branch.
    fn approved_then_moved(moved: &str) -> (tempfile::TempDir, Task, tempfile::TempDir) {
        let dir = tempfile::TempDir::new().unwrap();
        let (_home, _devws, task, repo) = crate::board::tests::started(&dir);
        let lane = crate::lanes::add(&task, "back", &["back/**".into()], None).unwrap();
        crate::checks::tests::commit_file(&lane.worktree, "back/a.rs", "fn a() {}\n", "the step");
        let source = checks::head(&lane.worktree).unwrap();
        let target = checks::head(repo.path()).unwrap();
        let agent = |id: &str, role: &str, lane: Option<&str>| -> crate::state::Agent {
            serde_json::from_value(serde_json::json!({
                "id": id, "role": role, "agent": "claude", "repo": lane.map_or("x", |_| "x"),
                "session": "", "pane": "%9", "writes": role == "executor", "live": true,
                "unavailable": false, "ready": true, "lost": false, "lane": lane
            }))
            .unwrap()
        };
        let repo_name = task.config().unwrap().repos[0].name.clone();
        task.transaction(|tx| {
            tx.state.workflow = Workflow::Reviewed;
            let mut writer = agent("executor-1", "executor", Some("back"));
            writer.repo = repo_name.clone();
            tx.state.agents.push(writer);
            tx.state
                .agents
                .push(agent("code-reviewer-1", "code-reviewer", None));
            tx.state.orders.push(
                serde_json::from_value(serde_json::json!({
                    "id": "o5", "step": "s1", "agent": "executor-1", "text": "",
                    "allowed": [], "forbidden": [], "check": null, "base": "",
                    "status": "closed", "delivered": true
                }))
                .unwrap(),
            );
            tx.state.reviews.push(Review {
                id: "r1".into(),
                order: "o5".into(),
                author: "executor-1".into(),
                reviewer: "code-reviewer-1".into(),
                order_revision: tx.state.revision("o5"),
                source: source.clone(),
                target: target.clone(),
                verdict: Some(Verdict::Approved),
                ..Review::default()
            });
            Ok(())
        })
        .unwrap();
        crate::checks::tests::commit_file(repo.path(), moved, "other\n", "another step");
        (dir, task, repo)
    }

    fn turn_carry_over_on(task: &Task) {
        let mut config = task.config().unwrap();
        config.reviews.carry_over = true;
        task.write_config(&config).unwrap();
    }

    #[test]
    fn an_approval_carries_over_only_when_turned_on_with_candidate_checks_and_no_overlap() {
        let (_dir, task, _repo) = approved_then_moved("front/b.ts");
        let state = task.state().unwrap();
        assert_eq!(carry_over_from(&task, &state, "o5").unwrap(), None, "off");

        turn_carry_over_on(&task);
        assert_eq!(
            carry_over_from(&task, &state, "o5").unwrap(),
            Some(Err(
                "the repo has no candidate checks to test the new combination".into()
            ))
        );

        let repo_name = task.config().unwrap().repos[0].name.clone();
        crate::integration::tests::with_candidate_profile(&task, &repo_name);
        let state = task.state().unwrap();
        assert_eq!(
            carry_over_from(&task, &state, "o5").unwrap(),
            Some(Ok("r1".into()))
        );
    }

    #[test]
    fn an_approval_never_carries_over_to_a_base_that_changed_the_steps_files() {
        let (_dir, task, _repo) = approved_then_moved("back/a.rs");
        turn_carry_over_on(&task);
        let repo_name = task.config().unwrap().repos[0].name.clone();
        crate::integration::tests::with_candidate_profile(&task, &repo_name);
        let state = task.state().unwrap();
        assert_eq!(
            carry_over_from(&task, &state, "o5").unwrap(),
            Some(Err(
                "the task branch changed files the step changes: back/a.rs".into()
            ))
        );
    }

    #[test]
    fn only_an_approval_with_nothing_left_to_answer_may_be_accepted_by_code() {
        use crate::state::Route;
        let accept = Route::Accept { step: "s1".into() };
        let resolved = Finding {
            blocking: false,
            ..Finding::default()
        };
        let blocking = Finding {
            blocking: true,
            resolution: Some("fixed in place".into()),
            ..Finding::default()
        };
        assert_eq!(
            verdict_route("s1", &Verdict::Approved, false, false, &[resolved]),
            accept
        );
        assert_eq!(
            verdict_route("s1", &Verdict::Approved, true, false, &[]),
            Route::Act,
            "a second opinion is advised"
        );
        assert_eq!(
            verdict_route("s1", &Verdict::Approved, false, true, &[]),
            Route::Act,
            "the reviewer asks something"
        );
        assert_eq!(
            verdict_route("s1", &Verdict::Approved, false, false, &[blocking]),
            Route::Act,
            "a blocking finding the reviewer resolved is still the leader's to read"
        );
        assert_eq!(
            verdict_route("s1", &Verdict::ChangesRequested, false, false, &[]),
            Route::Act
        );
    }

    #[test]
    fn a_second_review_reuses_an_idle_reviewer() {
        let agent = |id: &str, role: &str, live: bool| -> crate::state::Agent {
            serde_json::from_value(serde_json::json!({
                "id": id, "role": role, "agent": "claude", "repo": "app", "session": "",
                "pane": "%1", "writes": role == "executor", "live": live,
                "unavailable": false, "ready": true, "lost": false
            }))
            .unwrap()
        };
        let mut state = crate::state::State {
            agents: vec![
                agent("executor-1", "executor", true),
                agent("code-reviewer-1", "code-reviewer", true),
                agent("code-reviewer-2", "code-reviewer", true),
                agent("code-reviewer-3", "code-reviewer", false),
            ],
            ..crate::state::State::default()
        };
        state.orders.push(
            serde_json::from_value(serde_json::json!({
                "id": "o5", "step": "s1", "agent": "executor-1", "text": "",
                "allowed": [], "forbidden": [], "check": null, "base": "",
                "status": "closed", "delivered": true
            }))
            .unwrap(),
        );
        let review = |id: &str, reviewer: &str, at: u64, verdict: Option<Verdict>| Review {
            id: id.into(),
            reviewer: reviewer.into(),
            requested_at: at,
            verdict,
            ..Review::default()
        };
        state.reviews = vec![
            review("r1", "code-reviewer-1", 10, Some(Verdict::Approved)),
            review("r2", "code-reviewer-2", 20, Some(Verdict::Approved)),
        ];

        assert_eq!(
            idle_reviewer(&state, "o5"),
            Some("code-reviewer-2"),
            "the most recent reviewer knows the code best"
        );

        state
            .reviews
            .push(review("r3", "code-reviewer-2", 30, None));
        assert_eq!(
            idle_reviewer(&state, "o5"),
            Some("code-reviewer-1"),
            "code-reviewer-2 is busy"
        );

        state
            .reviews
            .push(review("r4", "code-reviewer-1", 40, None));
        assert_eq!(
            idle_reviewer(&state, "o5"),
            None,
            "a stopped reviewer is never picked"
        );
    }

    use super::*;

    fn guide_result(step: usize, result: GuideOutcome, reason: &str) -> GuideResult {
        GuideResult {
            step,
            result,
            reason: reason.into(),
        }
    }

    #[test]
    fn a_review_gives_one_result_per_step_of_the_test_guide() {
        let path = "docs/checks/M1/s1.md";
        let error = guide_findings(
            path,
            2,
            &[guide_result(1, GuideOutcome::Followed, "")],
            &Verdict::Approved,
        )
        .unwrap_err()
        .to_string();
        assert!(error.contains(path) && error.contains("2 steps"), "{error}");
        let twice = [
            guide_result(1, GuideOutcome::Followed, ""),
            guide_result(1, GuideOutcome::Followed, ""),
        ];
        assert!(guide_findings(path, 2, &twice, &Verdict::Approved).is_err());
        let error = guide_findings(
            path,
            1,
            &[guide_result(1, GuideOutcome::CannotRun, " ")],
            &Verdict::Approved,
        )
        .unwrap_err()
        .to_string();
        assert!(error.contains("needs a reason"), "{error}");
        let all = [
            guide_result(2, GuideOutcome::CannotRun, "no screen in the runner"),
            guide_result(1, GuideOutcome::Followed, ""),
        ];
        assert_eq!(
            guide_findings(path, 2, &all, &Verdict::Approved).unwrap(),
            Vec::new()
        );
    }

    #[test]
    fn a_failed_guide_step_sends_the_work_back() {
        let path = "docs/checks/M1/s1.md";
        let failed = [guide_result(1, GuideOutcome::Failed, "the command exits 2")];
        let error = guide_findings(path, 1, &failed, &Verdict::Approved)
            .unwrap_err()
            .to_string();
        assert!(error.contains("request changes"), "{error}");
        let findings = guide_findings(path, 1, &failed, &Verdict::ChangesRequested).unwrap();
        assert_eq!(findings.len(), 1);
        assert!(findings[0].blocking && findings[0].file == path);
        assert!(findings[0].rationale.contains("the command exits 2"));
    }

    #[test]
    fn a_review_kept_before_test_guides_still_reads() {
        let mut old = serde_json::to_value(Review::default()).unwrap();
        old.as_object_mut().unwrap().remove("guide");
        let review: Review = serde_json::from_value(old).unwrap();
        assert!(review.guide.is_empty());
    }

    // The leader cannot open the candidate's logs: the message carries why
    // the whole suite ran and which tests failed.
    #[test]
    fn an_integration_failure_says_why_the_suite_ran_and_what_failed() {
        let dir = tempfile::TempDir::new().unwrap();
        let log = dir.path().join("phase-2.log");
        std::fs::write(
            &log,
            "  ✓ fine\n FAIL  src/hooks/useSystemMutations.test.tsx > keeps the mutation\nAssertionError: expected undefined\n",
        )
        .unwrap();
        let phase = |profile: &str, outcome| crate::check_profiles::Phase {
            profile: profile.into(),
            outcome,
            exit_code: Some(1),
            seconds: 1,
            diagnostic: "Isolated test command failed".into(),
            log: log.clone(),
        };
        let phases = [
            phase("lint", crate::check_profiles::Outcome::Passed),
            phase("test", crate::check_profiles::Outcome::TestFailure),
        ];

        let message = integration_failure("B3", &phases, true);
        assert!(message.starts_with("INTEGRATION FAILED B3"), "{message}");
        assert!(
            message.contains("test (TestFailure)") && !message.contains("lint ("),
            "{message}"
        );
        assert!(message.contains("ran only on its targets"), "{message}");
        assert!(
            message.contains("test log: FAIL  src/hooks/useSystemMutations.test.tsx")
                && message.contains("AssertionError"),
            "{message}"
        );
        assert!(
            !integration_failure("B3", &phases, false).contains("targets"),
            "an order checked everywhere ran the candidate's own profiles"
        );
    }

    #[test]
    fn a_submitted_review_tells_the_leader_what_comes_next() {
        let approved = submitted_message(
            "r312",
            "code-reviewer-6",
            "B1-2",
            &Verdict::Approved,
            &[],
            "All six files reviewed.",
        );
        assert!(
            approved.contains("code-reviewer-6 submitted review r312 of step B1-2"),
            "{approved}"
        );
        assert!(approved.contains("approved"), "{approved}");
        assert!(approved.contains("accept_step B1-2"), "{approved}");

        let finding = Finding {
            file: "web/package.json".into(),
            line: 1,
            severity: "high".into(),
            blocking: true,
            rationale: "no build evidence".into(),
            resolution: None,
            category: Some(Category::EnvironmentMismatch),
            pre_existing: false,
            caused_by_change: false,
        };
        let changes = submitted_message(
            "r312",
            "code-reviewer-6",
            "B1-2",
            &Verdict::ChangesRequested,
            &[finding],
            &"x".repeat(2000),
        );
        assert!(changes.contains("changes requested"), "{changes}");
        assert!(changes.contains("1 blocking, 0 other"), "{changes}");
        assert!(changes.contains("fresh review"), "{changes}");
        assert!(!changes.contains("accept_step"), "{changes}");
        assert!(
            changes.len() < 1200,
            "the summary is cut: {}",
            changes.len()
        );
    }
    #[test]
    fn a_reviewer_reads_the_check_results_of_what_it_reviews() {
        use crate::check_profiles::{Evidence, Outcome, Phase};
        let phase = |profile: &str| Phase {
            profile: profile.into(),
            outcome: Outcome::Passed,
            exit_code: Some(0),
            seconds: 170,
            diagnostic: "ok".into(),
            log: "/x/log".into(),
        };
        let mut state = crate::state::State::default();
        let review = Review {
            order: "o161".into(),
            candidate: crate::integration::Candidate {
                tree: "t1".into(),
                ..Default::default()
            },
            ..Review::default()
        };
        state.check_evidence.insert(
            "o161".into(),
            Evidence {
                order: "o161".into(),
                revision: 0,
                base: "b".into(),
                head: "h".into(),
                configuration: "c".into(),
                run: "/x".into(),
                phases: vec![phase("lint"), phase("test")],
            },
        );
        let results = check_results(&state, &review);
        assert_eq!(results["order"]["passed"], true);
        assert_eq!(results["order"]["phases"][1]["profile"], "test");
        assert_eq!(results["order"]["phases"][1]["exit_code"], 0);
        assert!(
            results["order"]["phases"][1].get("log").is_none(),
            "a path it cannot open"
        );
        assert!(results["candidate"].is_null(), "no candidate check yet");
    }

    #[test]
    fn absent_review_blocks_before_acceptance_and_preserves_refs() {
        let root = tempfile::TempDir::new().unwrap();
        let (home, devws, task, repo) = crate::board::tests::started(&root);
        let team = crate::team::Team {
            task: &task,
            home: &home,
            devws: &devws,
        };
        team.write_plan("test plan").unwrap();
        team.approve().unwrap();
        let author = team.spawn_agent("executor", None).unwrap();
        let head = checks::head(repo.path()).unwrap();
        task.transaction(|tx| {
            tx.state.workflow = Workflow::Reviewed;
            tx.state.steps.push(crate::state::Step {
                id: "S01-B01".into(),
                title: "Implementation".into(),
                status: StepStatus::Reported,
                attempts: 1,
                spec: None,
                review_since: None,
            });
            tx.state.orders.push(crate::state::Order {
                read: Vec::new(),
                targets: Vec::new(),
                id: "o-review".into(),
                step: "S01-B01".into(),
                agent: author.id.clone(),
                text: "work".into(),
                allowed: vec![],
                forbidden: vec![],
                check: Some("true".into()),
                base: head.clone(),
                status: crate::state::OrderStatus::Closed,
                delivered: true,
                stalled: false,
                plan: None,
            });
            Ok(())
        })
        .unwrap();
        assert!(
            crate::orders::accept_step(&task, "S01-B01")
                .unwrap_err()
                .to_string()
                .contains("review")
        );
        assert_eq!(checks::head(repo.path()).unwrap(), head);
        assert_eq!(task.state().unwrap().steps[0].status, StepStatus::Reported);
        assert!(request(&task, "o-review", &author.id).is_err());
    }
    fn light_candidate(
        kind: crate::execution::WorkKind,
        allowed: &str,
    ) -> (tempfile::TempDir, Task) {
        let root = tempfile::TempDir::new().unwrap();
        let (_home, _devws, task, repo) = crate::board::tests::started(&root);
        let head = checks::head(repo.path()).unwrap();
        task.transaction(|tx| {
            tx.state.workflow = Workflow::Reviewed;
            let mut application = crate::execution::tests::baseline();
            let item = application.items.get_mut("S01-B01").unwrap();
            item.kind = kind;
            item.allowed = vec![allowed.into()];
            tx.state.application = application;
            tx.state.steps.push(crate::state::Step {
                id: "S01-B01".into(),
                title: "Implementation".into(),
                status: StepStatus::Reported,
                attempts: 1,
                spec: None,
                review_since: None,
            });
            tx.state.orders.push(crate::state::Order {
                read: Vec::new(),
                targets: Vec::new(),
                id: "o1".into(),
                step: "S01-B01".into(),
                agent: "executor-1".into(),
                text: "work".into(),
                allowed: vec![],
                forbidden: vec![],
                check: None,
                base: head,
                status: crate::state::OrderStatus::Closed,
                delivered: true,
                stalled: false,
                plan: None,
            });
            Ok(())
        })
        .unwrap();
        (root, task)
    }

    #[test]
    fn a_light_acceptance_needs_a_reason_a_light_item_and_a_candidate_check() {
        use crate::execution::WorkKind;
        let (_root, task) = light_candidate(WorkKind::Change, "README.md");
        let error = accept_light(&task, "S01-B01", "  ")
            .unwrap_err()
            .to_string();
        assert!(error.contains("accept_reason"), "{error}");

        let error = accept_light(&task, "S01-B01", "one-line port fix, matches the server")
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("only after a passing candidate check"),
            "no candidate check ran: {error}"
        );

        let (_root, task) = light_candidate(WorkKind::Feature, "src/notes.py");
        let error = accept_light(&task, "S01-B01", "looks right")
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("S01-B01 is Standard, not light: it needs an independent review"),
            "{error}"
        );
        let (_root, task) = light_candidate(WorkKind::Change, "api/auth/session.py");
        let error = accept_light(&task, "S01-B01", "looks right")
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("(sensitive path api/auth/session.py)"),
            "{error}"
        );
        assert!(task.state().unwrap().reviews.is_empty(), "nothing recorded");
    }

    #[test]
    fn a_leader_signed_review_goes_stale_once_the_item_is_no_longer_light() {
        let (_root, task) = light_candidate(crate::execution::WorkKind::Change, "README.md");
        task.transaction(|tx| {
            for (at, order) in [(10, "o-first"), (20, "o-second")] {
                crate::failures::record(
                    &mut tx.state,
                    "S01-B01",
                    Some(order),
                    crate::failures::FailureKind::CheckFailed,
                    "tests fail",
                    at,
                );
            }
            Ok(())
        })
        .unwrap();
        let review = Review {
            id: "r1".into(),
            order: "o1".into(),
            author: "executor-1".into(),
            reviewer: crate::state::LEADER.into(),
            verdict: Some(Verdict::Approved),
            ..Review::default()
        };
        let error = validate(&task, &review).unwrap_err().to_string();
        assert!(
            error.contains("is Strict, not light") && error.contains("2 work failures"),
            "{error}"
        );
    }

    const WEAKENING: &str = "diff --git a/tests/test_api.py b/tests/test_api.py
--- a/tests/test_api.py
+++ b/tests/test_api.py
@@ -30,2 +30,0 @@ def test_delete_missing(self):
-        self.assertEqual(response.status, 404)
-        self.assertEqual(body, {'error': 'not_found'})
@@ -44,0 +43,1 @@ class TestNotes:
+    @unittest.skip('flaky')
diff --git a/api/notes_api.py b/api/notes_api.py
--- a/api/notes_api.py
+++ b/api/notes_api.py
@@ -10,1 +10,1 @@
-        assert note_id > 0
+        return 200
diff --git a/web/list.test.ts b/web/list.test.ts
--- a/web/list.test.ts
+++ b/web/list.test.ts
@@ -5,1 +5,1 @@
-  expect(items).toHaveLength(2)
+  expect(items).toHaveLength(3)
";

    #[test]
    fn the_change_diff_has_a_and_b_prefixes_whatever_the_users_config() {
        let repo = crate::checks::tests::repo();
        crate::checks::tests::run(repo.path(), &["config", "diff.noprefix", "true"]);
        let before = checks::head(repo.path()).unwrap();
        crate::checks::tests::commit_file(
            repo.path(),
            "tests/test_x.py",
            "def test_x():\n    pass\n",
            "add",
        );
        let after = checks::head(repo.path()).unwrap();
        let diff = change_diff(repo.path(), &before, &after).unwrap();
        assert!(diff.contains("+++ b/tests/test_x.py"), "{diff}");
        assert!(touched(&diff).contains_key("tests/test_x.py"));
    }

    #[test]
    fn a_finding_on_a_deleted_file_is_about_the_change() {
        let diff = "--- a/src/validators.py\n+++ /dev/null\n@@ -1,3 +0,0 @@\n-def check():\n-    pass\n-\n";
        let changed = touched(diff);
        let finding = Finding {
            file: "src/validators.py".into(),
            line: 1,
            ..Finding::default()
        };
        assert!(in_change(&changed, &finding));
    }

    #[test]
    fn a_reviewer_can_block_on_a_line_the_change_breaks_but_did_not_edit() {
        let changed = touched(WEAKENING);
        let caller = Finding {
            file: "src/cli.rs".into(),
            line: 88,
            blocking: true,
            ..Finding::default()
        };
        let mut findings = vec![
            caller.clone(),
            Finding {
                caused_by_change: true,
                rationale: "calls parse(), which the change renamed".into(),
                ..caller
            },
        ];
        mark_pre_existing(&mut findings, &changed);
        assert!(
            findings[0].pre_existing && !findings[0].blocking,
            "the base's problem"
        );
        assert!(
            !findings[1].pre_existing && findings[1].blocking,
            "the change breaks it"
        );
    }

    #[test]
    fn an_iterator_skip_in_a_test_is_not_a_switched_off_test() {
        let diff = "--- a/tests/test_list.py\n+++ b/tests/test_list.py\n@@ -3,0 +3,1 @@\n+    rest = list(iter(items).skip(1))\n";
        assert!(weakened_tests(diff).is_empty());
        let skipped = "--- a/web/a.test.ts\n+++ b/web/a.test.ts\n@@ -3,0 +3,1 @@\n+it.skip('lists', () => {})\n";
        assert_eq!(weakened_tests(skipped).len(), 1);
    }

    #[test]
    fn a_light_acceptance_cannot_overrule_or_skip_an_independent_review() {
        for verdict in [None, Some(Verdict::ChangesRequested)] {
            let (_root, task) = light_candidate(crate::execution::WorkKind::Change, "README.md");
            task.transaction(|tx| {
                tx.state.reviews.push(Review {
                    id: "r1".into(),
                    order: "o1".into(),
                    reviewer: "reviewer-1".into(),
                    verdict: verdict.clone(),
                    ..Review::default()
                });
                Ok(())
            })
            .unwrap();
            let error = accept_light(&task, "S01-B01", "looks right")
                .unwrap_err()
                .to_string();
            assert!(
                error.contains("has an independent review (r1)")
                    && error.contains("a light acceptance cannot overrule or skip it"),
                "{error}"
            );
        }
    }

    #[test]
    fn a_second_review_is_asked_once() {
        let (_root, task) = light_candidate(crate::execution::WorkKind::Feature, "src/notes.py");
        let mut state = task.state().unwrap();
        state.application.items.get_mut("S01-B01").unwrap().rigor =
            Some(crate::execution::Rigor::Critical);
        assert!(second_opinion(&state, "S01-B01").unwrap().is_some());
        state.reviews.push(Review {
            id: "r1".into(),
            order: "o1".into(),
            reviewer: "reviewer-1".into(),
            verdict: Some(Verdict::Approved),
            ..Review::default()
        });
        assert_eq!(
            second_opinion(&state, "S01-B01").unwrap(),
            None,
            "the approval being submitted is the second"
        );
    }

    #[test]
    fn a_second_review_is_asked_only_on_a_signal() {
        let (_root, task) = light_candidate(crate::execution::WorkKind::Feature, "src/notes.py");
        let state = task.state().unwrap();
        assert_eq!(
            second_opinion(&state, "S01-B01").unwrap(),
            None,
            "a plain standard item"
        );

        let mut critical = state.clone();
        critical.application.items.get_mut("S01-B01").unwrap().rigor =
            Some(crate::execution::Rigor::Critical);
        assert_eq!(
            second_opinion(&critical, "S01-B01").unwrap().as_deref(),
            Some("its rigor is critical")
        );

        let mut integration = state.clone();
        crate::failures::record(
            &mut integration,
            "S01-B01",
            Some("o1"),
            crate::failures::FailureKind::IntegrationFailed,
            "lanes break each other",
            5,
        );
        assert_eq!(
            second_opinion(&integration, "S01-B01").unwrap().as_deref(),
            Some("its merge candidate failed integration")
        );

        let mut rounds = state;
        for number in 0..2 {
            rounds.reviews.push(Review {
                id: format!("r{number}"),
                order: "o1".into(),
                verdict: Some(Verdict::ChangesRequested),
                ..Review::default()
            });
        }
        // Rounds of changes alone no longer ask for a second reviewer: a step
        // that keeps failing goes to an expert instead.
        assert_eq!(second_opinion(&rounds, "S01-B01").unwrap(), None);
    }

    #[test]
    fn code_finds_removed_assertions_and_switched_off_tests() {
        let found = weakened_tests(WEAKENING);
        assert_eq!(found.len(), 1, "{found:?}");
        let finding = &found[0];
        assert_eq!(
            (finding.file.as_str(), finding.line),
            ("tests/test_api.py", 30)
        );
        assert!(finding.blocking);
        assert_eq!(finding.category, Some(Category::TestWeakening));
        assert_eq!(
            finding.rationale,
            "found by devAgentics: 2 assertion lines removed, 0 added, 1 tests switched off"
        );
        assert!(
            found
                .iter()
                .all(|finding| finding.file != "api/notes_api.py"),
            "an assert in product code is not a test"
        );
        assert!(
            found
                .iter()
                .all(|finding| finding.file != "web/list.test.ts"),
            "a changed assertion is not a weaker one"
        );
        assert!(weakened_tests("").is_empty());
    }

    #[test]
    fn a_deleted_test_file_counts_its_assertions() {
        let diff = "--- a/tests/test_old.py
+++ /dev/null
@@ -1,2 +0,0 @@
-def test_old():
-    assert old() == 1
";
        let found = weakened_tests(diff);
        assert_eq!(found[0].file, "tests/test_old.py");
    }

    #[test]
    fn a_finding_far_from_every_changed_line_is_the_bases() {
        let changed = touched(WEAKENING);
        let at = |file: &str, line| Finding {
            file: file.into(),
            line,
            ..Finding::default()
        };
        assert!(in_change(&changed, &at("api/notes_api.py", 10)));
        assert!(
            in_change(&changed, &at("api/notes_api.py", 13)),
            "near the hunk"
        );
        assert!(!in_change(&changed, &at("api/notes_api.py", 80)));
        assert!(
            !in_change(&changed, &at("api/other.py", 10)),
            "a file the change left alone"
        );
        assert!(
            in_change(&changed, &at("tests/test_api.py", 30)),
            "a deletion's place"
        );
    }

    #[test]
    fn review_rounds_asking_for_changes_count_against_the_steps_attempts() {
        let root = tempfile::TempDir::new().unwrap();
        let (_home, _devws, task, repo) = crate::board::tests::started(&root);
        let head = checks::head(repo.path()).unwrap();
        task.transaction(|tx| {
            tx.state.workflow = Workflow::Reviewed;
            tx.state.steps.push(crate::state::Step {
                id: "S01-B01".into(),
                title: "Implementation".into(),
                status: StepStatus::Reported,
                attempts: 1,
                spec: None,
                review_since: None,
            });
            tx.state.orders.push(crate::state::Order {
                read: Vec::new(),
                targets: Vec::new(),
                id: "o1".into(),
                step: "S01-B01".into(),
                agent: "executor-1".into(),
                text: "work".into(),
                allowed: vec![],
                forbidden: vec![],
                check: None,
                base: head.clone(),
                status: crate::state::OrderStatus::Closed,
                delivered: true,
                stalled: false,
                plan: None,
            });
            for (number, verdict) in [
                Verdict::ChangesRequested,
                Verdict::ChangesRequested,
                Verdict::Blocked,
                Verdict::ChangesRequested,
            ]
            .into_iter()
            .enumerate()
            {
                tx.state.reviews.push(Review {
                    id: format!("r{number}"),
                    order: "o1".into(),
                    verdict: Some(verdict.clone()),
                    ..Review::default()
                });
                // Each round of changes ended an order of its own.
                if verdict == Verdict::ChangesRequested {
                    crate::failures::record(
                        &mut tx.state,
                        "S01-B01",
                        Some(&format!("o-round-{number}")),
                        crate::failures::FailureKind::ChangesRequested,
                        "changes requested",
                        number as u64,
                    );
                }
            }
            Ok(())
        })
        .unwrap();
        assert_eq!(changes_requested(&task.state().unwrap(), "S01-B01"), 3);
        assert_eq!(changes_requested(&task.state().unwrap(), "other"), 0);

        // Three rounds of changes use up a limit of 3, whatever the default.
        task.transaction(|tx| {
            tx.state.attempt_limits.insert("S01-B01".into(), 3);
            Ok(())
        })
        .unwrap();
        let error = request(&task, "o1", "reviewer-1").unwrap_err().to_string();
        assert!(error.contains("3 attempts"), "{error}");

        crate::orders::allow_attempts(&task, "S01-B01", 4).unwrap();
        let error = request(&task, "o1", "reviewer-1").unwrap_err().to_string();
        assert!(
            !error.contains("attempts"),
            "the user's limit lets the next review through: {error}"
        );
    }

    #[test]
    fn findings_from_before_categories_load_and_blocking_ones_need_one() {
        let old: Finding = serde_json::from_value(serde_json::json!({
            "file": "a.rs", "line": 1, "severity": "high", "blocking": false,
            "rationale": "why", "resolution": null
        }))
        .unwrap();
        assert_eq!(old.category, None);
        let categorized: Finding = serde_json::from_value(serde_json::json!({
            "file": "a.rs", "line": 1, "severity": "high", "blocking": true,
            "rationale": "why", "resolution": null, "category": "test_weakening"
        }))
        .unwrap();
        assert_eq!(categorized.category, Some(Category::TestWeakening));
        let review: Review = serde_json::from_value(serde_json::json!({
            "id": "r1", "order": "o1", "author": "a", "reviewer": "b",
            "baseline_revision": 1, "order_revision": 0, "base": "x", "source": "y",
            "target": "z", "evidence": "e", "verdict": null, "findings": [], "summary": null
        }))
        .unwrap();
        assert_eq!((review.requested_at, review.submitted_at), (0, None));
    }

    #[test]
    fn a_blocking_finding_without_a_category_is_refused() {
        let root = tempfile::TempDir::new().unwrap();
        let (home, devws, task, _repo) = crate::board::tests::started(&root);
        let team = crate::team::Team {
            task: &task,
            home: &home,
            devws: &devws,
        };
        let reviewer = team.spawn_agent("planner", None).unwrap();
        task.transaction(|tx| {
            tx.state.reviews.push(Review {
                id: "r1".into(),
                reviewer: reviewer.id.clone(),
                ..Review::default()
            });
            Ok(())
        })
        .unwrap();
        let finding = Finding {
            file: "a.rs".into(),
            line: 3,
            severity: "high".into(),
            blocking: true,
            rationale: "the assertion was removed".into(),
            resolution: None,
            category: None,
            pre_existing: false,
            caused_by_change: false,
        };
        let error = submit(
            &task,
            &reviewer.pane,
            "r1",
            Verdict::ChangesRequested,
            vec![finding],
            "weakened test",
        )
        .unwrap_err()
        .to_string();
        assert!(error.contains("needs a category"), "{error}");
    }

    #[test]
    fn foreign_reviewer_cannot_submit_or_forge_an_approval() {
        let root = tempfile::TempDir::new().unwrap();
        let (_home, _devws, task, _repo) = crate::board::tests::started(&root);
        assert!(
            submit(
                &task,
                "%not-registered",
                "r1",
                Verdict::Approved,
                vec![],
                "looks good"
            )
            .is_err()
        );
        assert!(task.state().unwrap().reviews.is_empty());
    }

    #[test]
    fn a_review_request_answers_at_once_and_its_merge_check_reports_to_the_inbox() {
        let root = tempfile::TempDir::new().unwrap();
        let (_home, _devws, task, repo) = crate::board::tests::started(&root);
        let head = checks::head(repo.path()).unwrap();
        task.transaction(|tx| {
            tx.state.workflow = Workflow::Reviewed;
            tx.state.steps.push(
                serde_json::from_value(serde_json::json!({
                    "id": "S01-B01", "title": "t", "status": "reported", "attempts": 1
                }))
                .unwrap(),
            );
            tx.state.orders.push(crate::state::Order {
                read: Vec::new(),
                targets: Vec::new(),
                id: "o1".into(),
                step: "S01-B01".into(),
                agent: "executor-1".into(),
                text: "work".into(),
                allowed: vec![],
                forbidden: vec![],
                check: None,
                base: head.clone(),
                status: crate::state::OrderStatus::Closed,
                delivered: true,
                stalled: false,
                plan: None,
            });
            tx.state.agents.push(
                serde_json::from_value(serde_json::json!({
                    "id": "reviewer-1", "role": "code-reviewer", "agent": "codex",
                    "repo": "r", "session": "s", "pane": "%1", "writes": false,
                    "live": true, "ready": true
                }))
                .unwrap(),
            );
            Ok(())
        })
        .unwrap();
        let leader_messages = |task: &Task| -> Vec<String> {
            task.state()
                .unwrap()
                .queue
                .iter()
                .filter(|message| message.to == crate::state::LEADER)
                .map(|message| message.text.clone())
                .collect()
        };

        // A reviewer that cannot review is refused in the same call.
        let error = start(&task, "o1", "executor-1", "true")
            .unwrap_err()
            .to_string();
        assert!(error.contains("own implementation"), "{error}");

        let started = start(&task, "o1", "reviewer-1", "true").unwrap();
        assert_eq!(started["started"], "o1");
        assert!(started["next"].as_str().unwrap().contains("inbox"));
        assert!(
            task.state()
                .unwrap()
                .background_runs
                .contains_key("review o1")
        );
        let again = start(&task, "o1", "reviewer-1", "true")
            .unwrap_err()
            .to_string();
        assert!(again.contains("already running"), "{again}");

        // Its process went without a word: the leader may ask again.
        crate::background::forget_lost(&task, |_| false).unwrap();
        assert!(task.state().unwrap().background_runs.is_empty());
        assert!(
            leader_messages(&task)
                .iter()
                .any(|text| text.contains("stopped without a result")),
            "{:?}",
            leader_messages(&task)
        );

        // A finished run tells the leader what came of it.
        start(&task, "o1", "reviewer-1", "true").unwrap();
        finish_background(
            &task,
            "o1",
            &Err(anyhow::anyhow!("the merge candidate fails")),
        )
        .unwrap();
        assert!(task.state().unwrap().background_runs.is_empty());
        assert!(
            leader_messages(&task)
                .iter()
                .any(|text| text.contains("did not go through: the merge candidate fails"))
        );
    }

    #[test]
    fn only_a_blocking_finding_about_the_change_sends_work_back() {
        let changed = touched(
            "--- a/tests/test_api.py\n+++ b/tests/test_api.py\n@@ -28,3 +28,2 @@\n-    assert a\n \n--- a/src/api.rs\n+++ b/src/api.rs\n@@ -10,1 +10,2 @@\n+fn f() {}\n",
        );
        let finding = |file: &str, line: u64, category: Category| Finding {
            file: file.into(),
            line,
            severity: "high".into(),
            blocking: true,
            rationale: "why".into(),
            category: Some(category),
            ..Finding::default()
        };
        let changes = Verdict::ChangesRequested;
        // A weakened test the change did not touch is a wish for proof.
        let error = holds_back_only_for_the_change(
            &changes,
            &[finding("src/api.rs", 10, Category::TestWeakening)],
            &changed,
            false,
        )
        .unwrap_err()
        .to_string();
        assert!(error.contains("src/api.rs:10 is not one"), "{error}");
        assert!(
            holds_back_only_for_the_change(
                &changes,
                &[finding("tests/test_api.py", 28, Category::TestWeakening)],
                &changed,
                false,
            )
            .is_ok()
        );
        // Changes need a blocking finding; a bug in the change is one.
        let error = holds_back_only_for_the_change(&changes, &[], &changed, false)
            .unwrap_err()
            .to_string();
        assert!(error.contains("put it in questions"), "{error}");
        assert!(
            holds_back_only_for_the_change(
                &changes,
                &[finding("src/api.rs", 10, Category::ImplementationDefect)],
                &changed,
                false,
            )
            .is_ok()
        );
        // What devAgentics found itself, and an approval, need nothing more.
        assert!(holds_back_only_for_the_change(&changes, &[], &changed, true).is_ok());
        assert!(holds_back_only_for_the_change(&Verdict::Approved, &[], &changed, false).is_ok());
    }
}
