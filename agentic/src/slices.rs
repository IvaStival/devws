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
/// Every slice waits for the slices it builds on; a visible one also for the
/// user's start choice, their answers when they chose to be grilled, and a
/// free place among the slices waiting for their check.
pub fn hold(state: &State, app: &Application, item: &str) -> Option<String> {
    let (id, milestone) = slice_of(app, item)?;
    let slice = milestone.slice.as_ref()?;
    for ancestor in app.milestone_ancestors(id) {
        if let Some(earlier) = app.milestones.get(&ancestor)
            && visible(earlier)
            && !validated(state, &ancestor)
        {
            return Some(format!(
                "{item} waits for the user's check of slice {ancestor} ({}), which slice {id} builds on",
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
    ensure!(
        record
            .start
            .as_ref()
            .is_some_and(|start| start.choice == Choice::Grill),
        "the user did not ask to be grilled on slice {id}"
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
        tx.state.say(LEADER, told);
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

/// `devagentics slice start`'s choice from its flags.
pub fn choice_of(grill: bool, note: Option<String>, go: bool) -> Result<(Choice, Option<String>)> {
    match (grill, note, go) {
        (true, None, false) => Ok((Choice::Grill, None)),
        (false, Some(note), false) => Ok((Choice::Note, Some(note))),
        (false, None, true) => Ok((Choice::Go, None)),
        _ => bail!("choose one: --grill, --note \"…\" or --go"),
    }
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
mod tests {
    use super::*;
    use crate::execution::{CheckCard, Milestone, Slice};

    /// Four visible slices, one item each: M02 builds on M01; M03 and M04
    /// stand alone.
    fn state() -> State {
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

    fn say(state: &mut State, id: &str, verdict: Verdict) {
        let record = state.slices.entry(id.into()).or_default();
        let round = record.round;
        record.verdicts.push(VerdictRecord {
            verdict,
            note: None,
            at: 1,
            round,
            waited: 0,
            reverted: vec![],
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
        assert!(
            record_questions(&mut state, "M03", vec![question("q1")]).is_err(),
            "only when the user asked to be grilled"
        );
    }

    #[test]
    fn work_built_on_a_slice_waits_for_the_users_yes() {
        let mut state = state();
        for id in ["M01", "M02"] {
            record_start(&mut state, id, Choice::Go, None, 1).unwrap();
        }
        let why = hold_of(&state, "S01-B02").unwrap();
        assert!(
            why.contains("waits for the user's check of slice M01"),
            "{why}"
        );
        say(&mut state, "M01", Verdict::Yes);
        assert_eq!(hold_of(&state, "S01-B02"), None);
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
    fn the_cli_takes_exactly_one_choice() {
        assert_eq!(choice_of(true, None, false).unwrap().0, Choice::Grill);
        assert_eq!(
            choice_of(false, Some("x".into()), false).unwrap().0,
            Choice::Note
        );
        assert!(choice_of(true, None, true).is_err());
        assert!(choice_of(false, None, false).is_err());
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
