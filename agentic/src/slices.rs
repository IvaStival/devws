//! Validated slices: the plan is worked in small slices the user checks
//! (wrong small, wrong cheap). The plan side is `execution::Slice` on a
//! milestone; this module keeps each slice's run in `State.slices`: how the
//! user chose to start it, the leader's questions and the user's answers, and
//! the user's verdicts. Kept out of the plan, so an answer never needs a
//! revision and a verdict never makes milestone evidence stale.
use crate::execution::{Application, Milestone};
use crate::log::Kind;
use crate::state::{LEADER, State};
use crate::task::Task;
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Visible slices waiting for the user's check at once, at most.
pub const IN_FLIGHT: usize = 2;
/// Questions the leader asks before a slice, at most.
pub const GRILL_QUESTIONS: usize = 7;

/// How the user starts a slice.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Choice {
    /// The leader asks its questions first.
    Grill,
    /// The user's note is enough.
    Note,
    /// The leader goes on its recommendations, shown on the check card.
    Go,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Start {
    pub choice: Choice,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    pub at: u64,
}

/// One of the leader's questions about a slice, with its recommendation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Question {
    pub id: String,
    pub question: String,
    pub recommendation: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Yes,
    Change,
    No,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VerdictRecord {
    pub verdict: Verdict,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    pub at: u64,
    pub round: u32,
    /// Seconds the check card waited for this verdict.
    #[serde(default)]
    pub waited: u64,
    /// The merge commits a No reverted.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reverted: Vec<String>,
    /// The leader gave it in the user's place ("leader approves"): the
    /// user's own verdict may still follow in the same round.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub by_leader: bool,
}

/// One slice's run. A No starts a new round: its start and questions again.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Record {
    pub round: u32,
    pub start: Option<Start>,
    pub questions: Vec<Question>,
    /// When the last question of this round was answered.
    pub grilled_at: Option<u64>,
    pub first_order_at: Option<u64>,
    /// When its check card went to the user.
    pub card_at: Option<u64>,
    pub verdicts: Vec<VerdictRecord>,
}

/// The slice `item` belongs to, if any.
pub fn slice_of<'a>(app: &'a Application, item: &str) -> Option<(&'a String, &'a Milestone)> {
    app.milestones.iter().find(|(_, milestone)| {
        milestone.slice.is_some() && milestone.required.iter().any(|required| required == item)
    })
}

/// The slice the user checks that `item` belongs to: None for a step of no
/// slice, or of an internal one.
pub fn checked_slice(app: &Application, item: &str) -> Option<String> {
    slice_of(app, item)
        .filter(|(_, milestone)| visible(milestone))
        .map(|(id, _)| id.clone())
}

fn visible(milestone: &Milestone) -> bool {
    milestone
        .slice
        .as_ref()
        .is_some_and(|slice| !slice.internal)
}

/// The user said Yes or Change to the slice in its current round.
pub fn validated(state: &State, id: &str) -> bool {
    state.slices.get(id).is_some_and(|record| {
        record.verdicts.last().is_some_and(|last| {
            last.round == record.round && matches!(last.verdict, Verdict::Yes | Verdict::Change)
        })
    })
}

/// Visible slices with work ordered and no Yes or Change yet.
pub fn in_flight(state: &State, app: &Application) -> Vec<String> {
    app.milestones
        .iter()
        .filter(|(id, milestone)| {
            visible(milestone)
                && state
                    .slices
                    .get(*id)
                    .is_some_and(|record| record.first_order_at.is_some())
                && !validated(state, id)
        })
        .map(|(id, _)| id.clone())
        .collect()
}

/// Why `item` may not be ordered yet because of its slice; None when it may.
/// A slice does not wait for the check of the slices it builds on: the team
/// works ahead, and a No on one undoes the slices built on it too
/// (`built_on`). A visible one waits for the user's start choice, their
/// answers when they chose to be grilled, and a free place among the slices
/// waiting for their check, so it is never far ahead of the user.
pub fn hold(state: &State, app: &Application, item: &str) -> Option<String> {
    let (id, milestone) = slice_of(app, item)?;
    let slice = milestone.slice.as_ref()?;
    for ancestor in app.milestone_ancestors(id) {
        let started = state
            .slices
            .get(&ancestor)
            .is_some_and(|record| record.start.is_some());
        if let Some(earlier) = app.milestones.get(&ancestor)
            && visible(earlier)
            && !started
            && !validated(state, &ancestor)
        {
            return Some(format!(
                "{item} waits for slice {ancestor} ({}), which slice {id} builds on, to start",
                earlier.title
            ));
        }
    }
    if slice.internal {
        return None;
    }
    let record = state.slices.get(id);
    if record.and_then(|record| record.first_order_at).is_none() {
        let waiting = in_flight(state, app);
        if waiting.len() >= IN_FLIGHT {
            return Some(format!(
                "slice {id} waits: {} slices already wait for the user's check ({}), at most {IN_FLIGHT} at once",
                waiting.len(),
                waiting.join(", ")
            ));
        }
    }
    let Some(start) = record.and_then(|record| record.start.as_ref()) else {
        return Some(format!(
            "slice {id} ({}) waits for the user to start it: Grill me, Add a note or Go (the board, the devws page or `devagentics slice start`)",
            milestone.title
        ));
    };
    if start.choice != Choice::Grill {
        return None;
    }
    let questions = &record.expect("a start has its record").questions;
    if questions.is_empty() {
        return Some(format!(
            "slice {id}: the user asked to be grilled: ask your questions in your pane (at most {GRILL_QUESTIONS}, each with your recommendation) and record them with slice_grill"
        ));
    }
    let open = questions
        .iter()
        .filter(|question| question.answer.is_none())
        .count();
    (open > 0).then(|| {
        format!(
            "slice {id} waits for the user's answers to {open} of your questions (slice_answer)"
        )
    })
}

fn visible_slice<'a>(app: &'a Application, id: &str) -> Result<&'a Milestone> {
    let milestone = app.milestones.get(id).with_context(|| {
        format!("unknown slice {id}: application_workflow milestones lists them")
    })?;
    ensure!(
        milestone.slice.is_some(),
        "{id} is a milestone, not a slice"
    );
    ensure!(
        visible(milestone),
        "{id} is an internal slice: it starts without the user"
    );
    Ok(milestone)
}

/// The user's start choice for slice `id` in its current round.
pub fn record_start(
    state: &mut State,
    id: &str,
    choice: Choice,
    note: Option<String>,
    now: u64,
) -> Result<()> {
    visible_slice(&state.application, id)?;
    let note = note
        .map(|note| note.trim().to_string())
        .filter(|note| !note.is_empty());
    ensure!(
        choice != Choice::Note || note.is_some(),
        "Add a note needs the note"
    );
    let record = state.slices.entry(id.to_string()).or_default();
    ensure!(
        record.start.is_none(),
        "slice {id} is started already this round"
    );
    record.start = Some(Start {
        choice,
        note,
        at: now,
    });
    Ok(())
}

/// The leader's questions for slice `id`, when the user asked to be grilled:
/// they replace any recorded earlier this round, until work is ordered.
pub fn record_questions(state: &mut State, id: &str, questions: Vec<Question>) -> Result<()> {
    visible_slice(&state.application, id)?;
    let record = state.slices.entry(id.to_string()).or_default();
    // Grill me: the questions to ask; Go: the recommendations the leader
    // goes on, shown on the check card as assumptions.
    ensure!(
        record
            .start
            .as_ref()
            .is_some_and(|start| start.choice != Choice::Note),
        "slice {id} was started with a note: there are no questions to record"
    );
    ensure!(
        record.first_order_at.is_none(),
        "slice {id} has work ordered: its questions are settled"
    );
    ensure!(
        !questions.is_empty() && questions.len() <= GRILL_QUESTIONS,
        "ask 1 to {GRILL_QUESTIONS} questions, one decision each"
    );
    let mut ids = BTreeSet::new();
    for question in &questions {
        ensure!(
            ids.insert(question.id.as_str()),
            "question {} is twice",
            question.id
        );
        ensure!(
            !question.question.trim().is_empty() && !question.recommendation.trim().is_empty(),
            "question {} needs its text and your recommendation",
            question.id
        );
    }
    record.questions = questions;
    record.grilled_at = None;
    Ok(())
}

/// The user's answer to question `question` of slice `id`.
pub fn record_answer(
    state: &mut State,
    id: &str,
    question: &str,
    answer: &str,
    now: u64,
) -> Result<()> {
    ensure!(!answer.trim().is_empty(), "the answer is empty");
    let record = state
        .slices
        .get_mut(id)
        .with_context(|| format!("slice {id} has no questions"))?;
    let found = record
        .questions
        .iter_mut()
        .find(|candidate| candidate.id == question)
        .with_context(|| format!("slice {id} has no question {question}"))?;
    found.answer = Some(answer.trim().to_string());
    if record
        .questions
        .iter()
        .all(|question| question.answer.is_some())
    {
        record.grilled_at = Some(now);
    }
    Ok(())
}

/// Marks the slice of `item` ordered, the first time.
pub fn stamp_first_order(state: &mut State, item: &str, now: u64) {
    let Some((id, milestone)) = slice_of(&state.application, item) else {
        return;
    };
    if !visible(milestone) {
        return;
    }
    let id = id.clone();
    let record = state.slices.entry(id).or_default();
    record.first_order_at.get_or_insert(now);
}

/// What the user said for `item`'s slice, for its writer's order: their note
/// and their answers, so the guidance reaches the agent doing the work.
pub fn guidance(state: &State, item: &str) -> Option<String> {
    let (id, _) = slice_of(&state.application, item)?;
    let record = state.slices.get(id)?;
    let mut lines = Vec::new();
    if let Some(note) = record.start.as_ref().and_then(|start| start.note.as_ref()) {
        lines.push(format!("- Note: {note}"));
    }
    for question in &record.questions {
        if let Some(answer) = &question.answer {
            lines.push(format!("- {} → {answer}", question.question));
        }
    }
    (!lines.is_empty()).then(|| {
        format!(
            "\n\nSlice {id}: what the user said (it decides over your own reading):\n{}",
            lines.join("\n")
        )
    })
}

/// The user starts slice `id` (board, devws page, CLI); the leader is told.
pub fn start(task: &Task, id: &str, choice: Choice, note: Option<String>) -> Result<()> {
    task.transaction(|tx| {
        record_start(&mut tx.state, id, choice, note.clone(), crate::log::now())?;
        let told = match choice {
            Choice::Grill => format!(
                "The user wants to be grilled before slice {id}: ask at most {GRILL_QUESTIONS} questions in your pane, one decision each with your recommendation, record them with application_workflow slice_grill and each answer with slice_answer. The slice starts once all are answered."
            ),
            Choice::Note => format!(
                "The user started slice {id} with a note: {}. It goes into the slice's orders; start it.",
                note.as_deref().unwrap_or_default()
            ),
            Choice::Go => format!(
                "The user started slice {id} on your recommendations (Go): record them with slice_grill as answered assumptions if you have any, so they show on the check card; start it."
            ),
        };
        tx.state.say_routed(told, crate::state::Route::Urgent);
        tx.log(Kind::Answer, None, None, &format!("the user started slice {id}: {choice:?}"));
        Ok(())
    })
}

/// The leader records its questions for slice `id`.
pub fn grill(task: &Task, id: &str, questions: Vec<Question>) -> Result<()> {
    task.transaction(|tx| {
        let count = questions.len();
        record_questions(&mut tx.state, id, questions)?;
        tx.log(
            Kind::Question,
            None,
            None,
            &format!("{count} questions for slice {id}"),
        );
        Ok(())
    })
}

/// The leader records the user's answer to one question of slice `id`.
pub fn answer(task: &Task, id: &str, question: &str, text: &str) -> Result<()> {
    task.transaction(|tx| {
        record_answer(&mut tx.state, id, question, text, crate::log::now())?;
        tx.log(
            Kind::Answer,
            None,
            None,
            &format!("the user answered {question} of slice {id}"),
        );
        Ok(())
    })
}

/// Each slice's run and why it waits, for the leader and `slice list`.
pub fn overview(state: &State) -> serde_json::Value {
    let app = &state.application;
    let rows: Vec<serde_json::Value> = app
        .milestones
        .iter()
        .filter_map(|(id, milestone)| {
            let slice = milestone.slice.as_ref()?;
            let record = state.slices.get(id).cloned().unwrap_or_default();
            let waits = milestone
                .required
                .iter()
                .find_map(|item| hold(state, app, item));
            Some(serde_json::json!({
                "id": id, "title": milestone.title, "internal": slice.internal,
                "check": slice.check, "round": record.round, "start": record.start,
                "questions": record.questions, "ordered": record.first_order_at.is_some(),
                "card_shown": record.card_at.is_some(), "verdicts": record.verdicts,
                "validated": validated(state, id), "waits": waits,
            }))
        })
        .collect();
    serde_json::json!(rows)
}

/// Where a slice stands, for the board: one status, worked out from the
/// plan and the slice's record, nothing stored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    /// Nothing the user sees: checks and reviewers validate it.
    Internal { done: usize, total: usize },
    /// The user said Yes this round.
    Yes,
    /// The user said Change; its follow-up slice, once planned.
    Change { follow_up: Option<String> },
    /// Its check card waits for the user's verdict.
    WaitsForCheck,
    /// Every item is accepted; the leader still validates it, then the card
    /// goes to the user.
    BeingChecked,
    /// The user chose Grill me: this many questions open (0 while the leader
    /// has not asked them yet).
    Grilling { open: usize },
    /// Its work is ordered: items done of all.
    InProgress { done: usize, total: usize },
    /// It is next: the user starts it.
    WaitsForStart,
    /// It waits for a slice it builds on, or for a free place.
    Queued { why: String },
    /// The user said No: reverted, it waits for a new start in this round.
    StartsAgain { round: u32 },
}

impl Status {
    /// A few words for a board row.
    pub fn label(&self) -> String {
        match self {
            Status::Internal { done, total } => format!("internal · {done}/{total} done"),
            Status::Yes => "Yes: checked".into(),
            Status::Change {
                follow_up: Some(follow_up),
            } => format!("Change: follow-up {follow_up}"),
            Status::Change { follow_up: None } => "Change: follow-up to plan".into(),
            Status::WaitsForCheck => "waits for your check".into(),
            Status::BeingChecked => "work done, being checked".into(),
            Status::Grilling { open: 0 } => "grill me: questions coming".into(),
            Status::Grilling { open } => format!("grill me: {open} questions open"),
            Status::InProgress { done, total } => format!("in progress · {done}/{total} done"),
            Status::WaitsForStart => "waits for you to start it".into(),
            Status::Queued { .. } => "queued".into(),
            Status::StartsAgain { round } => format!("No: starts again (round {round})"),
        }
    }

    /// One character: needs you, under way, waiting or done.
    pub fn mark(&self) -> &'static str {
        match self {
            Status::Yes | Status::Change { .. } => "✓",
            Status::Internal { done, total } if done == total => "✓",
            Status::WaitsForCheck | Status::WaitsForStart | Status::Grilling { .. } => "●",
            Status::StartsAgain { .. } => "↺",
            Status::Queued { .. } => "○",
            Status::Internal { .. } | Status::BeingChecked | Status::InProgress { .. } => "◐",
        }
    }

    /// The user checked it, or, internal, its work is done.
    pub fn is_checked(&self) -> bool {
        match self {
            Status::Yes | Status::Change { .. } => true,
            Status::Internal { done, total } => done == total,
            _ => false,
        }
    }
}

/// Slice `id`'s status; None when `id` is not a slice.
pub fn status(state: &State, id: &str) -> Option<Status> {
    let app = &state.application;
    let milestone = app.milestones.get(id)?;
    let slice = milestone.slice.as_ref()?;
    let total = milestone.required.len();
    let done = milestone
        .required
        .iter()
        .filter(|item| {
            state.steps.iter().any(|step| {
                &step.id == *item
                    && matches!(
                        step.status,
                        crate::state::StepStatus::Accepted | crate::state::StepStatus::Closed
                    )
            })
        })
        .count();
    if slice.internal {
        return Some(Status::Internal { done, total });
    }
    let record = state.slices.get(id).cloned().unwrap_or_default();
    if let Some(last) = record
        .verdicts
        .last()
        .filter(|last| last.round == record.round)
    {
        match last.verdict {
            Verdict::Yes => return Some(Status::Yes),
            Verdict::Change => {
                let follow_up = app
                    .milestones
                    .iter()
                    .find(|(_, other)| {
                        other
                            .slice
                            .as_ref()
                            .and_then(|other| other.follows_change.as_deref())
                            == Some(id)
                    })
                    .map(|(other, _)| other.clone());
                return Some(Status::Change { follow_up });
            }
            Verdict::No => {}
        }
    }
    if record.card_at.is_some() && !answered(&record) {
        return Some(Status::WaitsForCheck);
    }
    if total > 0 && done == total {
        return Some(Status::BeingChecked);
    }
    let said_no = record
        .verdicts
        .last()
        .is_some_and(|last| last.verdict == Verdict::No);
    if said_no && record.start.is_none() {
        return Some(Status::StartsAgain {
            round: record.round,
        });
    }
    if let Some(start) = &record.start
        && start.choice == Choice::Grill
    {
        let open = record
            .questions
            .iter()
            .filter(|question| question.answer.is_none())
            .count();
        if record.questions.is_empty() || open > 0 {
            return Some(Status::Grilling { open });
        }
    }
    if record.first_order_at.is_some() {
        return Some(Status::InProgress { done, total });
    }
    match milestone
        .required
        .iter()
        .find_map(|item| hold(state, app, item))
    {
        Some(why) if why.contains("waits for the user to start it") => Some(Status::WaitsForStart),
        Some(why) => Some(Status::Queued { why }),
        None if record.start.is_none() => Some(Status::WaitsForStart),
        None => Some(Status::InProgress { done, total }),
    }
}

/// `devagentics slice start`'s choice from its flags.
pub fn choice_of(grill: bool, note: Option<String>, go: bool) -> Result<(Choice, Option<String>)> {
    match (grill, note, go) {
        (true, None, false) => Ok((Choice::Grill, None)),
        (false, Some(note), false) => Ok((Choice::Note, Some(note))),
        (false, None, true) => Ok((Choice::Go, None)),
        _ => bail!("choose one: --grill, --note \"…\" or --go"),
    }
}

/// Why slice `id`'s work cannot be reverted now: an order still open or a
/// merge still in progress on one of its items.
fn revert_blocker(state: &State, items: &BTreeSet<String>) -> Option<String> {
    if let Some(order) = state.orders.iter().find(|order| {
        items.contains(&order.step) && order.status != crate::state::OrderStatus::Closed
    }) {
        return Some(format!(
            "order {} on {} is still open: wait until it is reported, or close it",
            order.id, order.step
        ));
    }
    state
        .integrations
        .iter()
        .find(|(step, journal)| items.contains(*step) && !journal.accepted)
        .map(|(step, _)| format!("{step} is being merged: wait until it is done"))
}

/// The merge commits of `items`, per repo, newest first: the merge records,
/// or for a step merged before they were kept, its last accepted merge.
fn slice_merges(state: &State, items: &BTreeSet<String>) -> Vec<(String, Vec<String>)> {
    let mut by_repo: Vec<(String, Vec<String>)> = Vec::new();
    let mut add = |repo: &str, commit: &str| match by_repo.iter_mut().find(|(name, _)| name == repo)
    {
        Some((_, commits)) if !commits.iter().any(|known| known == commit) => {
            commits.push(commit.to_string())
        }
        Some(_) => {}
        None => by_repo.push((repo.to_string(), vec![commit.to_string()])),
    };
    let recorded: BTreeSet<&str> = state
        .merges
        .iter()
        .filter(|merge| items.contains(&merge.step))
        .map(|merge| merge.step.as_str())
        .collect();
    for merge in state
        .merges
        .iter()
        .rev()
        .filter(|merge| items.contains(&merge.step))
    {
        add(&merge.repo, &merge.commit);
    }
    for (step, journal) in &state.integrations {
        if items.contains(step)
            && !recorded.contains(step.as_str())
            && journal.accepted
            && journal.candidate.source != journal.candidate.target
        {
            add(&journal.repo, &journal.candidate.commit);
        }
    }
    by_repo
}

/// The state after the user's No and the revert: the verdict kept with what
/// it reverted, the slice's steps reset (no attempt used), its evidence
/// dropped, and a new round that waits for the user's start again.
pub fn record_no(
    state: &mut State,
    id: &str,
    note: Option<String>,
    reverted: Vec<String>,
    now: u64,
) -> Result<()> {
    record_verdict(state, id, Verdict::No, note, now)?;
    let items: BTreeSet<String> = state.application.milestones[id]
        .required
        .iter()
        .cloned()
        .collect();
    crate::execution::reset_steps(
        state,
        &items,
        &BTreeSet::new(),
        crate::failures::FailureKind::SliceRejected,
        &format!("the user said No to slice {id}: its work was reverted"),
        now,
    );
    state.milestone_evidence.remove(id);
    let record = state
        .slices
        .get_mut(id)
        .expect("the verdict made its record");
    if let Some(last) = record.verdicts.last_mut() {
        last.reverted = reverted;
    }
    record.round += 1;
    record.start = None;
    record.questions.clear();
    record.grilled_at = None;
    record.first_order_at = None;
    record.card_at = None;
    Ok(())
}

/// The user's No on slice `id`: its merges are reverted on the task branch
/// (all or nothing), then it starts again from the user's start choice.
fn no(task: &Task, id: &str, note: Option<String>) -> Result<()> {
    let _control = task.control_lock()?;
    let state = task.state()?;
    let config = task.config()?;
    let milestone = visible_slice(&state.application, id)?.clone();
    // Refused before anything is reverted: no card yet, or answered already.
    record_verdict(
        &mut state.clone(),
        id,
        Verdict::No,
        note.clone(),
        crate::log::now(),
    )?;
    let items: BTreeSet<String> = milestone.required.iter().cloned().collect();
    if let Some(why) = revert_blocker(&state, &items) {
        bail!("slice {id} cannot be reverted yet: {why}");
    }
    // What started on it goes too: its open orders close with the reset.
    let ahead = built_on(&state, id);
    let ahead_items: BTreeSet<String> = ahead
        .iter()
        .flat_map(|other| state.application.milestones[other].required.iter().cloned())
        .collect();
    if let Some((step, _)) = state
        .integrations
        .iter()
        .find(|(step, journal)| ahead_items.contains(*step) && !journal.accepted)
    {
        bail!(
            "slice {id} cannot be reverted yet: {step}, of a slice built on it, is being merged: wait until it is done"
        );
    }
    let all: BTreeSet<String> = items.union(&ahead_items).cloned().collect();
    let mut repos = Vec::new();
    for (name, commits) in slice_merges(&state, &all) {
        let repo = config
            .repos
            .iter()
            .find(|repo| repo.name == name)
            .with_context(|| {
                format!("slice {id} merged into {name}, which the task does not have")
            })?;
        repos.push((repo.worktree.clone(), commits));
    }
    let reverted = crate::integration::revert_merges(
        &repos,
        &config.branch,
        &format!("Revert slice {id} ({}): the user said No", milestone.title),
    )?;
    task.transaction(|tx| {
        let now = crate::log::now();
        record_no(&mut tx.state, id, note.clone(), reverted.clone(), now)?;
        for other in &ahead {
            undo_built_on(&mut tx.state, other, id, now);
        }
        let with = if ahead.is_empty() {
            String::new()
        } else {
            format!(
                " The slices that started on it are undone with it: {} (steps reset, no attempt used); they start again once {id} is redone.",
                ahead.join(", ")
            )
        };
        tx.state.say_routed(format!(
                "The user said No to slice {id}{}. Its {} merge(s) are reverted on the task branch, its steps reset (no attempt used). Wait for the user's new start choice (Grill me, Add a note or Go) before you order it again: it was wrong, so look at the requirements again.{with}",
                note.as_deref().map(|note| format!(": {note}")).unwrap_or_default(),
                reverted.len()
            ), crate::state::Route::Urgent);
        tx.log(
            Kind::Review,
            None,
            None,
            &format!("the user said No to slice {id}: {} merge(s) reverted", reverted.len()),
        );
        Ok(())
    })
}

/// The slices that started on slice `id` (it is among what they build on):
/// a No on `id` undoes them too. What the No's confirmation names.
pub fn built_on(state: &State, id: &str) -> Vec<String> {
    let app = &state.application;
    app.milestones
        .keys()
        .filter(|other| {
            app.milestone_ancestors(other)
                .into_iter()
                .any(|ancestor| ancestor == id)
                && state
                    .slices
                    .get(*other)
                    .is_some_and(|record| record.first_order_at.is_some())
        })
        .cloned()
        .collect()
}

/// Slice `other` started on `cause`, which got a No: its steps reset, its
/// evidence dropped, and it waits to be ordered again, its start kept.
fn undo_built_on(state: &mut State, other: &str, cause: &str, now: u64) {
    let items: BTreeSet<String> = state.application.milestones[other]
        .required
        .iter()
        .cloned()
        .collect();
    crate::execution::reset_steps(
        state,
        &items,
        &BTreeSet::new(),
        crate::failures::FailureKind::SliceRejected,
        &format!("slice {cause}, which {other} builds on, got a No: its work was reverted"),
        now,
    );
    state.milestone_evidence.remove(other);
    if let Some(record) = state.slices.get_mut(other) {
        record.round += 1;
        record.first_order_at = None;
        record.card_at = None;
    }
}

/// What the board and the devws page show the user for a slice.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Card {
    pub id: String,
    pub title: String,
    pub kind: CardKind,
    pub open: Vec<String>,
    pub steps: Vec<String>,
    pub expect: Vec<String>,
    /// The leader's recommendations it went on (Go): what to look at.
    pub assumed: Vec<String>,
    /// What its checks did not verify (`milestones::set_unverified`).
    pub unverified: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CardKind {
    /// It is next: the user picks Grill me, Add a note or Go.
    Start,
    /// The leader is grilling the user in its pane: this many wait.
    Questions(usize),
    /// Its work is in and checked: Yes, Change or No.
    Check,
}

/// The slices waiting for the user now, in plan order.
pub fn cards(state: &State) -> Vec<Card> {
    let app = &state.application;
    app.milestones
        .iter()
        .filter(|(_, milestone)| visible(milestone))
        .filter_map(|(id, milestone)| {
            let record = state.slices.get(id).cloned().unwrap_or_default();
            let open_questions = record
                .questions
                .iter()
                .filter(|question| question.answer.is_none())
                .count();
            let grilled = record
                .start
                .as_ref()
                .is_some_and(|start| start.choice == Choice::Grill);
            let kind = if record.card_at.is_some() && !answered(&record) {
                CardKind::Check
            } else if grilled && open_questions > 0 {
                CardKind::Questions(open_questions)
            } else if record.start.is_none()
                && milestone.required.iter().all(|item| {
                    hold(state, app, item)
                        .is_some_and(|why| why.contains("waits for the user to start it"))
                })
            {
                CardKind::Start
            } else {
                return None;
            };
            let check = &milestone.slice.as_ref()?.check;
            let went_on_recommendations = record
                .start
                .as_ref()
                .is_some_and(|start| start.choice == Choice::Go);
            let assumed = if went_on_recommendations {
                record
                    .questions
                    .iter()
                    .map(|question| format!("{} → {}", question.question, question.recommendation))
                    .collect()
            } else {
                Vec::new()
            };
            Some(Card {
                id: id.clone(),
                title: milestone.title.clone(),
                kind,
                open: check.open.clone(),
                steps: check.steps.clone(),
                expect: check.expect.clone(),
                assumed,
                unverified: state
                    .milestone_unverified
                    .get(id)
                    .cloned()
                    .unwrap_or_default(),
            })
        })
        .collect()
}

/// The user gave a verdict on the card shown this round.
fn answered(record: &Record) -> bool {
    record
        .verdicts
        .last()
        .is_some_and(|last| last.round == record.round && Some(last.at) >= record.card_at)
}

/// Milestone validation passed: a visible slice's check card goes to the
/// user, once a round. Returns whether it did.
pub fn card_ready(state: &mut State, id: &str, now: u64) -> bool {
    if !state.application.milestones.get(id).is_some_and(visible) {
        return false;
    }
    let record = state.slices.entry(id.to_string()).or_default();
    if record.card_at.is_some() {
        return false;
    }
    record.card_at = Some(now);
    true
}

/// The user's verdict on slice `id`'s check card, in its current round.
pub fn record_verdict(
    state: &mut State,
    id: &str,
    verdict: Verdict,
    note: Option<String>,
    now: u64,
) -> Result<()> {
    record_verdict_as(state, id, verdict, note, now, false)
}

/// `record_verdict`, the leader's in the user's place when `by_leader`.
fn record_verdict_as(
    state: &mut State,
    id: &str,
    verdict: Verdict,
    note: Option<String>,
    now: u64,
    by_leader: bool,
) -> Result<()> {
    visible_slice(&state.application, id)?;
    let note = note
        .map(|note| note.trim().to_string())
        .filter(|note| !note.is_empty());
    ensure!(
        verdict != Verdict::Change || note.is_some(),
        "Change needs your note: what to change"
    );
    let record = state.slices.entry(id.to_string()).or_default();
    let shown = record.card_at.with_context(|| {
        format!("slice {id} is not ready for your check yet: its work and checks come first")
    })?;
    // The leader answers once a round; the user may still answer after it.
    let taken = if by_leader {
        answered(record)
    } else {
        answered(record) && !record.verdicts.last().is_some_and(|last| last.by_leader)
    };
    ensure!(!taken, "slice {id} has your verdict already this round");
    let round = record.round;
    record.verdicts.push(VerdictRecord {
        verdict,
        note,
        at: now,
        round,
        waited: now.saturating_sub(shown),
        reverted: Vec::new(),
        by_leader,
    });
    Ok(())
}

/// Slices the user answered Change on whose follow-up is not planned yet:
/// adding it is the leader's (`execution::user_approval_needed_given`).
pub fn asked_changes(state: &State) -> BTreeSet<String> {
    let planned = |id: &String| {
        state.application.milestones.values().any(|milestone| {
            milestone
                .slice
                .as_ref()
                .and_then(|slice| slice.follows_change.as_ref())
                == Some(id)
        })
    };
    state
        .slices
        .iter()
        .filter(|(_, record)| {
            record
                .verdicts
                .last()
                .is_some_and(|last| last.verdict == Verdict::Change)
        })
        .map(|(id, _)| id.clone())
        .filter(|id| !planned(id))
        .collect()
}

/// The user's verdict on slice `id` (board, devws page, CLI); the leader is
/// told what follows.
pub fn verdict(task: &Task, id: &str, verdict: Verdict, note: Option<String>) -> Result<()> {
    verdict_publishing(task, id, verdict, note, false, crate::executable::own)
}

/// The leader's Yes or Change on slice `id` in the user's place ("leader
/// approves"), with what it looked at; it goes on the user's list.
pub fn leader_verdict(
    task: &Task,
    id: &str,
    verdict: Verdict,
    note: Option<String>,
    evidence: Vec<String>,
) -> Result<String> {
    crate::approvals::ensure_on(&task.state()?, "a slice's check")?;
    ensure!(
        verdict != Verdict::No,
        "a slice that does not pass your check goes back to work (reject_step): No is the user's"
    );
    let title = visible_slice(&task.state()?.application, id)?.title.clone();
    verdict_publishing(
        task,
        id,
        verdict,
        note.clone(),
        true,
        crate::executable::own,
    )?;
    let approval = task.transaction(|tx| {
        Ok(crate::approvals::record(
            &mut tx.state,
            crate::approvals::Kind::Slice,
            crate::approvals::Decision {
                subject: id.to_string(),
                title: format!("{id} · {title}"),
                decision: format!("{verdict:?}"),
                reason: note.clone().unwrap_or_default(),
                evidence: evidence.clone(),
                before: None,
            },
            crate::log::now(),
        ))
    })?;
    Ok(crate::approvals::told(&approval))
}

/// The leader starts slice `id` on its recommendations (Go) in the user's
/// place ("leader approves"); it goes on the user's list.
pub fn leader_start(task: &Task, id: &str) -> Result<String> {
    crate::approvals::ensure_on(&task.state()?, "a slice's start")?;
    let approval = task.transaction(|tx| {
        let title = visible_slice(&tx.state.application, id)?.title.clone();
        record_start(&mut tx.state, id, Choice::Go, None, crate::log::now())?;
        tx.log(
            Kind::Answer,
            Some(crate::state::LEADER),
            None,
            &format!("the leader started slice {id} in the user's place: Go"),
        );
        Ok(crate::approvals::record(
            &mut tx.state,
            crate::approvals::Kind::SliceStart,
            crate::approvals::Decision {
                subject: id.to_string(),
                title: format!("{id} · {title}"),
                decision: "Go".into(),
                reason: "started on your recommendations".into(),
                evidence: Vec::new(),
                before: None,
            },
            crate::log::now(),
        ))
    })?;
    Ok(format!(
        "Slice {id} is started (Go): record your recommendations with slice_grill as answered assumptions if you have any, then order it. {}",
        crate::approvals::told(&approval)
    ))
}

/// `verdict`, with the program a Yes publishes through (`command`, asked
/// only when the task publishes).
fn verdict_publishing(
    task: &Task,
    id: &str,
    verdict: Verdict,
    note: Option<String>,
    by_leader: bool,
    command: impl FnOnce() -> Result<std::path::PathBuf>,
) -> Result<()> {
    if verdict == Verdict::No {
        return no(task, id, note);
    }
    let who = if by_leader {
        "You (leader approves) said"
    } else {
        "The user said"
    };
    let publishes = task.transaction(|tx| {
        record_verdict_as(&mut tx.state, id, verdict, note.clone(), crate::log::now(), by_leader)?;
        let publishes = verdict == Verdict::Yes && tx.state.publish;
        let told = match verdict {
            Verdict::Yes if publishes => format!("{who} Yes to slice {id}: what builds on it may start. devAgentics is publishing it to the pull request; its link comes to your inbox: do not call open_prs for it."),
            Verdict::Yes => format!("{who} Yes to slice {id}: what builds on it may start."),
            _ => format!(
                "{who} Change to slice {id}: {}. Add one small follow-up slice for it right after {id} (amend: a milestone with slice.follows_change {id} that depends on {id}); it is yours to approve, and nothing done is reset.",
                note.as_deref().unwrap_or_default()
            ),
        };
        tx.state.say_routed(
            told,
            if by_leader {
                crate::state::Route::Notice
            } else {
                crate::state::Route::Urgent
            },
        );
        tx.log(
            Kind::Review,
            by_leader.then_some(crate::state::LEADER),
            None,
            &format!(
                "{} said {verdict:?} to slice {id}",
                if by_leader { "the leader, in the user's place," } else { "the user" }
            ),
        );
        Ok(publishes)
    })?;
    if publishes {
        // The verdict is saved: a publish that cannot start is only told.
        let started = command().and_then(|command| {
            crate::prs::publish_in_background(task, &command.display().to_string())
        });
        if let Err(error) = started {
            task.transaction(|tx| {
                let why =
                    format!("publishing after the Yes to slice {id} could not start: {error:#}");
                tx.state.say(
                    LEADER,
                    format!("{why}. Tell the user; open_prs publishes when they ask."),
                );
                tx.log(Kind::Pr, None, None, &why);
                Ok(())
            })?;
        }
    }
    Ok(())
}

/// The user turns validated slices on or off for this task. On, every
/// milestone with work to do must be a slice (`execution::unsliced`), so an
/// existing task opts in by planning its remaining work as slices.
pub fn set_enabled(task: &Task, on: bool) -> Result<()> {
    task.transaction(|tx| {
        tx.state.validated_slices = on;
        let what = if on {
            "the user works this task in validated slices"
        } else {
            "the user turned validated slices off for this task"
        };
        tx.state.say(
            LEADER,
            if on {
                "Validated slices are on: plan the remaining work as slices (guide topic slices): at most 3 items each, ending in a check card the user does in five minutes, or internal. The next plan revision must give every open milestone its slice.".to_string()
            } else {
                "Validated slices are off: milestones work as before.".to_string()
            },
        );
        tx.log(Kind::Plan, None, None, what);
        Ok(())
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::execution::{CheckCard, Milestone, Slice};

    /// Four visible slices, one item each: M02 builds on M01; M03 and M04
    /// stand alone.
    pub(crate) fn state() -> State {
        let mut app = crate::execution::tests::baseline();
        let item = app.items["S01-B01"].clone();
        app.milestones.clear();
        for (number, depends) in [(1, None), (2, Some(1)), (3, None), (4, None)] {
            let id = format!("S01-B0{number}");
            let mut contract = item.clone();
            if let Some(on) = depends {
                contract.dependencies = vec![format!("S01-B0{on}")];
            }
            app.items.insert(id.clone(), contract);
            app.milestones.insert(
                format!("M0{number}"),
                Milestone {
                    version: format!("1.{number}.0"),
                    title: format!("Slice {number}"),
                    required: vec![id],
                    dependencies: depends
                        .map(|on| vec![format!("M0{on}")])
                        .unwrap_or_default(),
                    slice: Some(Slice {
                        check: CheckCard {
                            expect: vec!["it works".into()],
                            ..Default::default()
                        },
                        ..Default::default()
                    }),
                    ..Default::default()
                },
            );
        }
        app.validate().unwrap();
        State {
            application: app,
            validated_slices: true,
            ..Default::default()
        }
    }

    fn hold_of(state: &State, item: &str) -> Option<String> {
        hold(state, &state.application, item)
    }

    pub(crate) fn say(state: &mut State, id: &str, verdict: Verdict) {
        let record = state.slices.entry(id.into()).or_default();
        let round = record.round;
        record.verdicts.push(VerdictRecord {
            verdict,
            note: None,
            at: 1,
            round,
            waited: 0,
            reverted: vec![],
            by_leader: false,
        });
    }

    #[test]
    fn a_slice_waits_for_the_users_start_and_a_note_or_go_starts_it() {
        let mut state = state();
        let why = hold_of(&state, "S01-B01").unwrap();
        assert!(why.contains("waits for the user to start it"), "{why}");
        assert!(record_start(&mut state, "M01", Choice::Note, Some("  ".into()), 1).is_err());
        record_start(
            &mut state,
            "M01",
            Choice::Note,
            Some("battery in %".into()),
            1,
        )
        .unwrap();
        assert_eq!(hold_of(&state, "S01-B01"), None);
        assert!(
            record_start(&mut state, "M01", Choice::Go, None, 2).is_err(),
            "once a round"
        );
        record_start(&mut state, "M03", Choice::Go, None, 1).unwrap();
        assert_eq!(hold_of(&state, "S01-B03"), None);
        let guidance = guidance(&state, "S01-B01").unwrap();
        assert!(guidance.contains("- Note: battery in %"), "{guidance}");
    }

    #[test]
    fn grill_me_holds_the_slice_until_every_question_is_answered() {
        let mut state = state();
        record_start(&mut state, "M01", Choice::Grill, None, 1).unwrap();
        assert!(
            hold_of(&state, "S01-B01")
                .unwrap()
                .contains("record them with slice_grill")
        );
        let question = |id: &str| Question {
            id: id.into(),
            question: format!("{id}?"),
            recommendation: "yes".into(),
            answer: None,
        };
        let too_many = (1..=8)
            .map(|number| question(&format!("q{number}")))
            .collect();
        assert!(record_questions(&mut state, "M01", too_many).is_err());
        let mut unsure = question("q1");
        unsure.recommendation = " ".into();
        assert!(record_questions(&mut state, "M01", vec![unsure]).is_err());
        record_questions(&mut state, "M01", vec![question("q1"), question("q2")]).unwrap();
        assert!(
            hold_of(&state, "S01-B01")
                .unwrap()
                .contains("answers to 2 of your questions")
        );
        record_answer(&mut state, "M01", "q1", "mA·h", 5).unwrap();
        record_answer(&mut state, "M01", "q2", "no", 6).unwrap();
        assert_eq!(hold_of(&state, "S01-B01"), None);
        assert_eq!(state.slices["M01"].grilled_at, Some(6));
        assert!(
            guidance(&state, "S01-B01")
                .unwrap()
                .contains("- q1? → mA·h")
        );
        record_start(&mut state, "M03", Choice::Note, Some("x".into()), 1).unwrap();
        assert!(
            record_questions(&mut state, "M03", vec![question("q1")]).is_err(),
            "a note has no questions"
        );
    }

    #[test]
    fn work_built_on_a_slice_starts_before_its_check() {
        let mut state = state();
        let why = hold_of(&state, "S01-B02").unwrap();
        assert!(
            why.contains("waits for slice M01") && why.contains("to start"),
            "{why}"
        );
        for id in ["M01", "M02"] {
            record_start(&mut state, id, Choice::Go, None, 1).unwrap();
        }
        assert_eq!(
            hold_of(&state, "S01-B02"),
            None,
            "it does not wait for the user's check of M01"
        );
    }

    #[test]
    fn at_most_two_slices_wait_for_the_user_at_once() {
        let mut state = state();
        for id in ["M01", "M03", "M04"] {
            record_start(&mut state, id, Choice::Go, None, 1).unwrap();
        }
        stamp_first_order(&mut state, "S01-B01", 10);
        stamp_first_order(&mut state, "S01-B03", 11);
        stamp_first_order(&mut state, "S01-B03", 99);
        assert_eq!(state.slices["M03"].first_order_at, Some(11), "stamped once");
        let why = hold_of(&state, "S01-B04").unwrap();
        assert!(
            why.contains("2 slices already wait for the user's check (M01, M03)"),
            "{why}"
        );
        assert_eq!(
            hold_of(&state, "S01-B03"),
            None,
            "a slice in flight goes on"
        );
        say(&mut state, "M03", Verdict::Change);
        assert_eq!(hold_of(&state, "S01-B04"), None, "a Change frees its place");
    }

    #[test]
    fn an_internal_slice_needs_no_start_and_takes_no_place() {
        let mut state = state();
        state.application.milestones.get_mut("M04").unwrap().slice = Some(Slice {
            internal: true,
            ..Default::default()
        });
        assert_eq!(hold_of(&state, "S01-B04"), None);
        stamp_first_order(&mut state, "S01-B04", 1);
        assert!(in_flight(&state, &state.application).is_empty());
        assert!(record_start(&mut state, "M04", Choice::Go, None, 1).is_err());
    }

    #[test]
    fn the_check_card_comes_after_the_checks_and_takes_one_verdict() {
        let mut state = state();
        record_start(&mut state, "M01", Choice::Go, None, 1).unwrap();
        assert!(
            record_verdict(&mut state, "M01", Verdict::Yes, None, 2).is_err(),
            "no card yet"
        );
        assert!(card_ready(&mut state, "M01", 10));
        assert!(!card_ready(&mut state, "M01", 11), "once a round");
        assert_eq!(cards(&state)[0].kind, CardKind::Check);
        assert!(
            record_verdict(&mut state, "M01", Verdict::Change, None, 20).is_err(),
            "Change needs a note"
        );
        record_verdict(&mut state, "M01", Verdict::Yes, None, 70).unwrap();
        assert_eq!(state.slices["M01"].verdicts[0].waited, 60);
        assert!(validated(&state, "M01"));
        assert!(
            record_verdict(&mut state, "M01", Verdict::Yes, None, 80).is_err(),
            "once a round"
        );
        assert!(!cards(&state).iter().any(|card| card.id == "M01"));
    }

    #[test]
    fn a_change_asks_for_a_follow_up_until_one_is_planned() {
        let mut state = state();
        card_ready(&mut state, "M01", 1);
        record_verdict(
            &mut state,
            "M01",
            Verdict::Change,
            Some("show the battery".into()),
            2,
        )
        .unwrap();
        assert_eq!(asked_changes(&state), BTreeSet::from(["M01".to_string()]));
        let follow_up = state.application.milestones.get_mut("M02").unwrap();
        follow_up.slice.as_mut().unwrap().follows_change = Some("M01".into());
        assert!(asked_changes(&state).is_empty(), "its follow-up is planned");
    }

    #[test]
    fn the_board_shows_the_next_slice_to_start_and_the_questions_waiting() {
        let mut state = state();
        let kinds = |state: &State| {
            cards(state)
                .into_iter()
                .map(|card| (card.id, card.kind))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            kinds(&state),
            [
                ("M01".to_string(), CardKind::Start),
                ("M03".to_string(), CardKind::Start),
                ("M04".to_string(), CardKind::Start)
            ],
            "M02 builds on M01: not offered yet"
        );
        let question = |id: &str, question: &str, recommendation: &str| Question {
            id: id.into(),
            question: question.into(),
            recommendation: recommendation.into(),
            answer: None,
        };
        record_start(&mut state, "M01", Choice::Grill, None, 1).unwrap();
        record_questions(
            &mut state,
            "M01",
            vec![question("q1", "Battery in %?", "yes")],
        )
        .unwrap();
        assert_eq!(
            kinds(&state)[0],
            ("M01".to_string(), CardKind::Questions(1))
        );
        record_start(&mut state, "M03", Choice::Go, None, 1).unwrap();
        record_questions(&mut state, "M03", vec![question("a1", "Units", "percent")]).unwrap();
        card_ready(&mut state, "M03", 5);
        let card = cards(&state)
            .into_iter()
            .find(|card| card.id == "M03")
            .unwrap();
        assert_eq!(
            card.assumed,
            ["Units → percent"],
            "Go: the leader's recommendations"
        );
    }

    fn accepted_step(state: &mut State, id: &str) {
        state.steps.push(crate::state::Step {
            id: id.into(),
            title: id.into(),
            status: crate::state::StepStatus::Accepted,
            attempts: 1,
            spec: None,
            review_since: None,
        });
    }

    #[test]
    fn after_a_no_the_slice_is_reset_and_waits_for_a_new_start() {
        let mut state = state();
        record_start(&mut state, "M01", Choice::Grill, None, 1).unwrap();
        stamp_first_order(&mut state, "S01-B01", 2);
        accepted_step(&mut state, "S01-B01");
        card_ready(&mut state, "M01", 3);
        record_no(
            &mut state,
            "M01",
            Some("wrong screen".into()),
            vec!["abc".into()],
            9,
        )
        .unwrap();
        let record = &state.slices["M01"];
        assert_eq!(record.round, 1);
        assert_eq!(record.verdicts[0].verdict, Verdict::No);
        assert_eq!(record.verdicts[0].reverted, ["abc"]);
        assert!(
            record.start.is_none() && record.card_at.is_none() && record.first_order_at.is_none()
        );
        assert_eq!(state.steps[0].status, crate::state::StepStatus::Rejected);
        let failure = &state.step_failures["S01-B01"][0];
        assert_eq!(failure.kind, crate::failures::FailureKind::SliceRejected);
        assert!(!validated(&state, "M01"));
        let why = hold_of(&state, "S01-B01").unwrap();
        assert!(why.contains("waits for the user to start it"), "{why}");
        assert!(
            in_flight(&state, &state.application).is_empty(),
            "no longer in flight"
        );
    }

    #[test]
    fn a_no_waits_for_open_work_and_finds_every_merge_of_the_slice() {
        let mut state = state();
        let items = BTreeSet::from(["S01-B01".to_string()]);
        assert_eq!(revert_blocker(&state, &items), None);
        state.merges = vec![
            crate::integration::MergeRecord {
                step: "S01-B01".into(),
                repo: "app".into(),
                commit: "old".into(),
                at: 1,
            },
            crate::integration::MergeRecord {
                step: "S01-B03".into(),
                repo: "app".into(),
                commit: "other".into(),
                at: 2,
            },
            crate::integration::MergeRecord {
                step: "S01-B01".into(),
                repo: "app".into(),
                commit: "new".into(),
                at: 3,
            },
        ];
        assert_eq!(
            slice_merges(&state, &items),
            [(
                "app".to_string(),
                vec!["new".to_string(), "old".to_string()]
            )],
            "newest first, only the slice's"
        );
    }

    #[test]
    fn each_slice_has_one_status_for_the_board() {
        let mut state = state();
        // Next with no start; built on a slice not checked; waits for a place.
        assert_eq!(status(&state, "M01"), Some(Status::WaitsForStart));
        assert!(
            matches!(status(&state, "M02"), Some(Status::Queued { ref why }) if why.contains("M01")),
            "{:?}",
            status(&state, "M02")
        );
        assert_eq!(status(&state, "S01-B01"), None, "an item is not a slice");

        // Grill me: questions coming, then open.
        record_start(&mut state, "M01", Choice::Grill, None, 1).unwrap();
        assert_eq!(status(&state, "M01"), Some(Status::Grilling { open: 0 }));
        record_questions(
            &mut state,
            "M01",
            vec![Question {
                id: "q1".into(),
                question: "Dark mode?".into(),
                recommendation: "no".into(),
                answer: None,
            }],
        )
        .unwrap();
        assert_eq!(status(&state, "M01"), Some(Status::Grilling { open: 1 }));
        record_answer(&mut state, "M01", "q1", "no", 3).unwrap();

        // Ordered; then every item accepted, waiting for validate_milestone.
        stamp_first_order(&mut state, "S01-B01", 4);
        assert_eq!(
            status(&state, "M01"),
            Some(Status::InProgress { done: 0, total: 1 })
        );
        accepted_step(&mut state, "S01-B01");
        assert_eq!(status(&state, "M01"), Some(Status::BeingChecked));

        // The card, then each verdict.
        card_ready(&mut state, "M01", 5);
        assert_eq!(status(&state, "M01"), Some(Status::WaitsForCheck));
        record_verdict(&mut state, "M01", Verdict::Change, Some("bigger".into()), 6).unwrap();
        assert_eq!(
            status(&state, "M01"),
            Some(Status::Change { follow_up: None })
        );
        let follow_up = state.application.milestones.get_mut("M03").unwrap();
        follow_up.slice.as_mut().unwrap().follows_change = Some("M01".into());
        assert_eq!(
            status(&state, "M01"),
            Some(Status::Change {
                follow_up: Some("M03".into())
            })
        );
        say(&mut state, "M01", Verdict::Yes);
        assert_eq!(status(&state, "M01"), Some(Status::Yes));

        // After a No: a new round that waits for a new start.
        let record = state.slices.get_mut("M01").unwrap();
        record.verdicts.last_mut().unwrap().verdict = Verdict::No;
        record.round += 1;
        record.start = None;
        record.card_at = None;
        state.steps.clear();
        assert_eq!(
            status(&state, "M01"),
            Some(Status::StartsAgain { round: 1 })
        );

        // An internal slice only shows its progress.
        let internal = state.application.milestones.get_mut("M04").unwrap();
        internal.slice.as_mut().unwrap().internal = true;
        assert_eq!(
            status(&state, "M04"),
            Some(Status::Internal { done: 0, total: 1 })
        );
        assert!(!status(&state, "M04").unwrap().is_checked());
        accepted_step(&mut state, "S01-B04");
        assert!(
            status(&state, "M04").unwrap().is_checked(),
            "a finished internal slice counts as checked"
        );
    }

    #[test]
    fn the_cli_takes_exactly_one_choice() {
        assert_eq!(choice_of(true, None, false).unwrap().0, Choice::Grill);
        assert_eq!(
            choice_of(false, Some("x".into()), false).unwrap().0,
            Choice::Note
        );
        assert!(choice_of(true, None, true).is_err());
        assert!(choice_of(false, None, false).is_err());
    }

    /// A started task whose plan is `state()`'s slices, M01's card shown.
    fn checked_task(directory: &tempfile::TempDir, publish: bool) -> Task {
        let (_home, _devws, task, _repo) = crate::board::tests::started(directory);
        task.transaction(|tx| {
            tx.state.application = state().application;
            tx.state.validated_slices = true;
            tx.state.publish = publish;
            tx.state.slices.entry("M01".into()).or_default().card_at = Some(1);
            Ok(())
        })
        .unwrap();
        task
    }

    fn told_leader(task: &Task) -> String {
        task.state()
            .unwrap()
            .queue
            .iter()
            .filter(|message| message.to == LEADER)
            .map(|message| message.text.clone())
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn the_leader_checks_and_starts_slices_only_with_leader_approves_on() {
        let directory = tempfile::TempDir::new().unwrap();
        let task = checked_task(&directory, false);
        task.transaction(|tx| record_start(&mut tx.state, "M01", Choice::Go, None, 1))
            .unwrap();
        assert!(leader_verdict(&task, "M01", Verdict::Yes, None, vec![]).is_err());
        assert!(leader_start(&task, "M03").is_err());
        crate::approvals::set_enabled(&task, true).unwrap();
        assert!(
            leader_verdict(&task, "M01", Verdict::No, None, vec![]).is_err(),
            "No is the user's"
        );
        let told = leader_verdict(
            &task,
            "M01",
            Verdict::Yes,
            Some("all 4 Expect lines seen".into()),
            vec!["v3".into()],
        )
        .unwrap();
        assert!(told.contains("on the user's list"), "{told}");
        let told = leader_start(&task, "M03").unwrap();
        assert!(told.contains("is started (Go)"), "{told}");

        let state = task.state().unwrap();
        assert!(validated(&state, "M01"), "what builds on it may go on");
        assert!(
            cards(&state).iter().all(|card| card.id != "M01"),
            "the user sees it on their list, not as a check card"
        );
        let listed = crate::approvals::to_check(&state);
        assert_eq!(listed.len(), 2);
        assert_eq!(listed[1].kind, crate::approvals::Kind::Slice);
        assert_eq!(listed[1].evidence, ["v3"]);
        assert_eq!(listed[0].kind, crate::approvals::Kind::SliceStart);

        // The user may still answer after the leader, once.
        verdict(&task, "M01", Verdict::Change, Some("bigger dots".into())).unwrap();
        assert!(verdict(&task, "M01", Verdict::Yes, None).is_err());
    }

    #[test]
    fn a_no_undoes_the_slices_started_on_it() {
        let mut state = state();
        for id in ["M01", "M02"] {
            record_start(&mut state, id, Choice::Go, None, 1).unwrap();
        }
        assert!(
            built_on(&state, "M01").is_empty(),
            "nothing ordered on it yet"
        );
        stamp_first_order(&mut state, "S01-B01", 2);
        stamp_first_order(&mut state, "S01-B02", 3);
        assert_eq!(built_on(&state, "M01"), ["M02"]);

        undo_built_on(&mut state, "M02", "M01", 5);
        let record = &state.slices["M02"];
        assert_eq!(record.first_order_at, None);
        assert!(record.start.is_some(), "it starts again by itself");
        assert!(built_on(&state, "M01").is_empty());
    }

    #[test]
    fn a_yes_publishes_in_the_background_when_the_task_publishes() {
        let directory = tempfile::TempDir::new().unwrap();
        let task = checked_task(&directory, true);
        verdict_publishing(
            &task,
            "M01",
            Verdict::Yes,
            None,
            false,
            || Ok("true".into()),
        )
        .unwrap();
        assert!(
            task.state()
                .unwrap()
                .background_runs
                .contains_key("publish")
        );
        assert!(
            told_leader(&task).contains("do not call open_prs for it"),
            "{}",
            told_leader(&task)
        );

        let directory = tempfile::TempDir::new().unwrap();
        let quiet = checked_task(&directory, false);
        verdict_publishing(&quiet, "M01", Verdict::Yes, None, false, || {
            panic!("a task that does not publish never asks for the program")
        })
        .unwrap();
        assert!(quiet.state().unwrap().background_runs.is_empty());
        assert!(!told_leader(&quiet).contains("publishing"));
    }

    #[test]
    fn a_yes_is_kept_when_its_publish_cannot_start() {
        let directory = tempfile::TempDir::new().unwrap();
        let task = checked_task(&directory, true);
        verdict_publishing(&task, "M01", Verdict::Yes, None, false, || {
            Err(anyhow::anyhow!("no program"))
        })
        .unwrap();
        let state = task.state().unwrap();
        assert!(validated(&state, "M01"), "the verdict is saved");
        assert!(state.background_runs.is_empty());
        assert!(
            told_leader(&task).contains("could not start: no program"),
            "{}",
            told_leader(&task)
        );
    }

    #[test]
    fn the_user_turns_slices_on_and_the_leader_is_told_to_plan_them() {
        let directory = tempfile::TempDir::new().unwrap();
        let (_home, _devws, task, _repo) = crate::board::tests::started(&directory);
        set_enabled(&task, true).unwrap();
        let state = task.state().unwrap();
        assert!(state.validated_slices);
        assert!(state.queue.iter().any(|message| message.to == LEADER
            && message.text.contains("plan the remaining work as slices")));
        set_enabled(&task, false).unwrap();
        assert!(!task.state().unwrap().validated_slices);
    }
}
