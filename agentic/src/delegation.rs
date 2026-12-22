//! What delegating each step cost: its attempts, orders, agents, wall time
//! and the workers' tokens, so the leader (and the user) can tell which
//! kinds of step small-context agents finish well and which cost retries.
//! The leader's own context per step is not recorded (devAgentics only
//! knows its total), so it is left out rather than guessed.
use crate::log::Entry;
use crate::state::{State, StepStatus};
use crate::task::Task;
use anyhow::Result;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, PartialEq, Serialize)]
pub struct StepCost {
    pub step: String,
    pub status: StepStatus,
    pub attempts: u32,
    pub orders: usize,
    pub agents: Vec<String>,
    /// From the step's first log entry to its last; None without both.
    pub wall_seconds: Option<u64>,
    /// The tokens and cost of the agents that worked on this step alone;
    /// agents shared with other steps are counted in the totals only.
    pub worker_tokens: u64,
    pub worker_cost: f64,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Report {
    pub steps: Vec<StepCost>,
    pub accepted: usize,
    /// Accepted on their first order.
    pub accepted_first_try: usize,
    pub mean_attempts: f64,
    pub worker_tokens: u64,
    pub worker_cost: f64,
    /// Agents that worked on more than one step: their usage is in the
    /// totals, not in any one step.
    pub shared_agents: Vec<String>,
    pub note: &'static str,
    /// Each validated slice: how long it waited for the user, and their
    /// verdicts. Empty for a task without slices.
    pub slices: Vec<SliceWait>,
    /// Seconds the team waited for the user's answers and checks, in all.
    pub user_wait_seconds: u64,
    /// The user's verdicts: Yes, Change, No.
    pub verdicts: (usize, usize, usize),
}

#[derive(Debug, PartialEq, Serialize)]
pub struct SliceWait {
    pub slice: String,
    pub title: String,
    pub internal: bool,
    /// Rounds it took: a No starts another.
    pub rounds: u32,
    pub verdicts: Vec<crate::slices::Verdict>,
    /// Waiting for the user's check cards, all rounds.
    pub check_seconds: u64,
    /// Waiting for the user's answers after Grill me, this round.
    pub grill_seconds: u64,
    pub reverted: usize,
}

/// How long each slice waited for the user and what they said: whether
/// slices are the right size, and whether checks catch what the user would.
fn slice_waits(state: &State) -> Vec<SliceWait> {
    state
        .application
        .milestones
        .iter()
        .filter_map(|(id, milestone)| {
            let slice = milestone.slice.as_ref()?;
            let record = state.slices.get(id).cloned().unwrap_or_default();
            let grill_seconds = match (&record.start, record.grilled_at) {
                (Some(start), Some(grilled)) => grilled.saturating_sub(start.at),
                _ => 0,
            };
            Some(SliceWait {
                slice: id.clone(),
                title: milestone.title.clone(),
                internal: slice.internal,
                rounds: record.round + 1,
                verdicts: record
                    .verdicts
                    .iter()
                    .map(|verdict| verdict.verdict)
                    .collect(),
                check_seconds: record.verdicts.iter().map(|verdict| verdict.waited).sum(),
                grill_seconds,
                reverted: record
                    .verdicts
                    .iter()
                    .map(|verdict| verdict.reverted.len())
                    .sum(),
            })
        })
        .collect()
}

pub fn report_for(task: &Task) -> Result<Report> {
    let log: Vec<Entry> = task
        .log_lines()?
        .iter()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect();
    let state = task.state()?;
    // A worker panel's own log of its turns carries each response's usage,
    // in the current file and the one it rotated to.
    let tokens: BTreeMap<String, u64> = state
        .agents
        .iter()
        .filter_map(|agent| {
            let control = task.dir().join("workers").join(&agent.id).join("control");
            let texts: Vec<String> = ["turns.old.jsonl", "turns.jsonl"]
                .iter()
                .filter_map(|name| std::fs::read_to_string(control.join(name)).ok())
                .collect();
            (!texts.is_empty()).then(|| {
                let tokens = texts.iter().map(|text| turn_tokens(text)).sum();
                (agent.id.clone(), tokens)
            })
        })
        .collect();
    let ledgers: BTreeMap<String, Vec<crate::usage_ledger::Entry>> = state
        .agents
        .iter()
        .map(|agent| (agent.id.clone(), crate::usage_ledger::read(task, &agent.id)))
        .filter(|(_, ledger)| !ledger.is_empty())
        .collect();
    Ok(report(&state, &log, &tokens, &ledgers))
}

/// The tokens a worker's turns used: Claude's `assistant` messages, each
/// counted once (it writes one message on several lines), and Codex's
/// `turn.completed`.
fn turn_tokens(turns: &str) -> u64 {
    let mut messages: BTreeMap<String, u64> = BTreeMap::new();
    let mut codex = 0;
    let count = |usage: &serde_json::Value, names: &[&str]| -> u64 {
        names.iter().filter_map(|name| usage[*name].as_u64()).sum()
    };
    for line in turns.lines() {
        let Ok(event) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };
        match event["type"].as_str() {
            Some("assistant") => {
                let message = &event["message"];
                if let Some(id) = message["id"].as_str() {
                    let tokens = count(
                        &message["usage"],
                        &[
                            "input_tokens",
                            "output_tokens",
                            "cache_creation_input_tokens",
                            "cache_read_input_tokens",
                        ],
                    );
                    messages.insert(id.to_string(), tokens);
                }
            }
            Some("turn.completed") => {
                codex += count(&event["usage"], &["input_tokens", "output_tokens"]);
            }
            _ => {}
        }
    }
    messages.values().sum::<u64>() + codex
}

/// The report from the task's state and log. An agent with a usage ledger
/// (`ledgers`) has each turn counted for the step it served. One without
/// (older tasks) counts by `tokens`, what its panel's log shows, else its
/// recorded usage, and only for a step it worked on alone.
pub fn report(
    state: &State,
    log: &[Entry],
    tokens: &BTreeMap<String, u64>,
    ledgers: &BTreeMap<String, Vec<crate::usage_ledger::Entry>>,
) -> Report {
    let mut steps_of: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for order in state
        .orders
        .iter()
        .filter(|order| !ledgers.contains_key(&order.agent))
    {
        steps_of
            .entry(order.agent.as_str())
            .or_default()
            .insert(order.step.as_str());
    }
    let ledger_tokens = crate::usage_ledger::tokens_by_step(state, ledgers);
    let usage = |agent: &str| {
        let recorded = state.agent(agent).and_then(|agent| agent.usage);
        let counted = recorded.map_or(0, |usage| usage.input + usage.output + usage.cache);
        (
            tokens.get(agent).copied().unwrap_or(counted),
            recorded.map_or(0.0, |usage| usage.cost),
        )
    };
    let steps: Vec<StepCost> = state
        .steps
        .iter()
        .map(|step| {
            let orders: Vec<_> = state
                .orders
                .iter()
                .filter(|order| order.step == step.id)
                .collect();
            let agents: BTreeSet<&str> = orders.iter().map(|order| order.agent.as_str()).collect();
            let (unledgered_tokens, worker_cost) = agents
                .iter()
                .filter(|agent| steps_of.get(*agent).is_some_and(|steps| steps.len() == 1))
                .map(|agent| usage(agent))
                .fold((0, 0.0), |(tokens, cost), (more, extra)| {
                    (tokens + more, cost + extra)
                });
            let worker_tokens = unledgered_tokens
                + ledger_tokens
                    .get(&Some(step.id.as_str()))
                    .copied()
                    .unwrap_or(0);
            let times: Vec<u64> = log
                .iter()
                .filter(|entry| entry.step.as_deref() == Some(step.id.as_str()))
                .map(|entry| entry.at)
                .collect();
            StepCost {
                step: step.id.clone(),
                status: step.status,
                attempts: step.attempts,
                orders: orders.len(),
                agents: agents.iter().map(|agent| agent.to_string()).collect(),
                wall_seconds: match (times.iter().min(), times.iter().max()) {
                    (Some(first), Some(last)) if last > first => Some(last - first),
                    _ => None,
                },
                worker_tokens,
                worker_cost,
            }
        })
        .collect();
    let accepted: Vec<&StepCost> = steps
        .iter()
        .filter(|step| step.status == StepStatus::Accepted)
        .collect();
    let mean_attempts = if accepted.is_empty() {
        0.0
    } else {
        accepted
            .iter()
            .map(|step| f64::from(step.attempts))
            .sum::<f64>()
            / accepted.len() as f64
    };
    let (unledgered_tokens, worker_cost) = steps_of
        .keys()
        .map(|agent| usage(agent))
        .fold((0, 0.0), |(tokens, cost), (more, extra)| {
            (tokens + more, cost + extra)
        });
    let worker_tokens = unledgered_tokens + ledger_tokens.values().sum::<u64>();
    let slices = slice_waits(state);
    let count = |wanted: crate::slices::Verdict| {
        slices
            .iter()
            .flat_map(|slice| slice.verdicts.iter())
            .filter(|verdict| **verdict == wanted)
            .count()
    };
    let verdicts = (
        count(crate::slices::Verdict::Yes),
        count(crate::slices::Verdict::Change),
        count(crate::slices::Verdict::No),
    );
    let user_wait_seconds = slices
        .iter()
        .map(|slice| slice.check_seconds + slice.grill_seconds)
        .sum();
    Report {
        slices,
        user_wait_seconds,
        verdicts,
        accepted: accepted.len(),
        accepted_first_try: accepted.iter().filter(|step| step.attempts <= 1).count(),
        mean_attempts,
        worker_tokens,
        worker_cost,
        shared_agents: steps_of
            .iter()
            .filter(|(_, steps)| steps.len() > 1)
            .map(|(agent, _)| agent.to_string())
            .collect(),
        steps,
        note: "tokens come from each worker's usage ledger, turn by turn, else from its raw turns; a cost only from usage recorded when it stopped (bench report has every agent's cost from devws); the leader's context per step is not recorded, only its total (board USAGE)",
    }
}

/// The report as text, for `devagentics task report`.
pub fn text(report: &Report) -> String {
    let mut lines = vec![format!(
        "{} steps accepted, {} on the first try, {:.1} attempts on average; workers used {} tokens, ${:.2}",
        report.accepted,
        report.accepted_first_try,
        report.mean_attempts,
        report.worker_tokens,
        report.worker_cost
    )];
    for step in &report.steps {
        let wall = step
            .wall_seconds
            .map_or_else(|| "-".to_string(), |seconds| format!("{}m", seconds / 60));
        lines.push(format!(
            "{:<28} {:<9} attempts {:<2} orders {:<2} {:>6}  {:>9} tokens ${:<7.2} {}",
            step.step,
            format!("{:?}", step.status).to_lowercase(),
            step.attempts,
            step.orders,
            wall,
            step.worker_tokens,
            step.worker_cost,
            step.agents.join(", ")
        ));
    }
    if !report.shared_agents.is_empty() {
        lines.push(format!(
            "Shared across steps (in the totals only): {}",
            report.shared_agents.join(", ")
        ));
    }
    if !report.slices.is_empty() {
        let (yes, change, no) = report.verdicts;
        lines.push(format!(
            "Slices: {} · your verdicts {yes} Yes, {change} Change, {no} No · the team waited {}m for you",
            report.slices.len(),
            report.user_wait_seconds / 60
        ));
        for slice in &report.slices {
            let said: Vec<String> = slice
                .verdicts
                .iter()
                .map(|verdict| format!("{verdict:?}").to_lowercase())
                .collect();
            lines.push(format!(
                "  {:<10} {:<28} {} round(s)  check {:>4}m  grill {:>4}m  {}{}",
                slice.slice,
                slice.title,
                slice.rounds,
                slice.check_seconds / 60,
                slice.grill_seconds / 60,
                if slice.internal {
                    "internal"
                } else if said.is_empty() {
                    "not checked yet"
                } else {
                    ""
                },
                said.join(", ")
            ));
        }
    }
    lines.push(format!("Note: {}", report.note));
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn state() -> State {
        serde_json::from_value(json!({
            "steps": [
                {"id": "a", "title": "A", "status": "accepted", "attempts": 1},
                {"id": "b", "title": "B", "status": "accepted", "attempts": 3},
                {"id": "c", "title": "C", "status": "ordered", "attempts": 1}
            ],
            "agents": [
                {"id": "executor-1", "role": "executor", "agent": "claude", "repo": "app",
                 "session": "s", "pane": "%1", "writes": true, "live": false, "ready": true,
                 "usage": {"input": 100, "output": 50, "cache": 850, "cost": 1.5, "unpriced": false}},
                {"id": "reviewer-1", "role": "code-reviewer", "agent": "claude", "repo": "app",
                 "session": "s", "pane": "%2", "writes": false, "live": false, "ready": true,
                 "usage": {"input": 10, "output": 10, "cache": 80, "cost": 0.25, "unpriced": false}}
            ],
            "orders": [
                {"id": "o1", "step": "a", "agent": "executor-1", "text": "", "allowed": [], "forbidden": [], "base": "x", "status": "closed", "delivered": true},
                {"id": "o2", "step": "b", "agent": "reviewer-1", "text": "", "allowed": [], "forbidden": [], "base": "x", "status": "closed", "delivered": true},
                {"id": "o3", "step": "a", "agent": "reviewer-1", "text": "", "allowed": [], "forbidden": [], "base": "x", "status": "closed", "delivered": true}
            ]
        }))
        .unwrap()
    }

    fn entry(at: u64, step: &str) -> Entry {
        serde_json::from_value(json!({"at": at, "kind": "order", "step": step, "text": ""}))
            .unwrap()
    }

    fn turn(order: Option<&str>, review: Option<&str>, input: u64) -> crate::usage_ledger::Entry {
        crate::usage_ledger::Entry {
            order: order.map(str::to_string),
            review: review.map(str::to_string),
            program: "claude".into(),
            input,
            ..crate::usage_ledger::Entry::default()
        }
    }

    #[test]
    fn an_agent_with_two_steps_splits_its_usage_by_step() {
        let ledgers = BTreeMap::from([(
            "reviewer-1".to_string(),
            vec![turn(Some("o2"), None, 300), turn(Some("o3"), None, 40)],
        )]);

        let report = report(&state(), &[], &BTreeMap::new(), &ledgers);

        assert_eq!(
            report.steps[0].worker_tokens,
            1000 + 40,
            "a: executor-1's and o3's"
        );
        assert_eq!(report.steps[1].worker_tokens, 300, "b: o2's");
        assert!(
            report.shared_agents.is_empty(),
            "an agent with a ledger is split, not shared"
        );
        assert_eq!(report.worker_tokens, 1000 + 340);
    }

    #[test]
    fn a_reviewers_ledger_counts_for_the_step_it_reviewed() {
        let mut state = state();
        state.reviews.push(crate::reviews::Review {
            id: "r9".into(),
            order: "o2".into(),
            ..crate::reviews::Review::default()
        });
        let ledgers = BTreeMap::from([(
            "code-reviewer-1".to_string(),
            vec![turn(None, Some("r9"), 70)],
        )]);

        let report = report(&state, &[], &BTreeMap::new(), &ledgers);

        let b = report.steps.iter().find(|step| step.step == "b").unwrap();
        assert_eq!(
            b.worker_tokens, 70,
            "reviewer-1 is shared; the review's turn is b's"
        );
    }

    #[test]
    fn each_step_shows_its_attempts_time_and_its_own_workers_cost() {
        let log = vec![entry(1000, "a"), entry(1600, "a"), entry(2000, "b")];
        let report = report(&state(), &log, &BTreeMap::new(), &BTreeMap::new());
        let a = &report.steps[0];
        assert_eq!((a.attempts, a.orders), (1, 2));
        assert_eq!(a.agents, ["executor-1", "reviewer-1"]);
        assert_eq!(a.wall_seconds, Some(600));
        assert_eq!(
            (a.worker_tokens, a.worker_cost),
            (1000, 1.5),
            "only executor-1 worked on a alone; reviewer-1 is shared"
        );
        assert_eq!(report.steps[1].wall_seconds, None, "one entry has no span");
        assert_eq!(report.accepted, 2);
        assert_eq!(report.accepted_first_try, 1);
        assert_eq!(report.mean_attempts, 2.0);
        assert_eq!((report.worker_tokens, report.worker_cost), (1100, 1.75));
        assert_eq!(report.shared_agents, ["reviewer-1"]);
    }

    #[test]
    fn each_slice_shows_how_long_it_waited_for_the_user_and_what_they_said() {
        use crate::execution::{CheckCard, Milestone, Slice};
        use crate::slices::{Choice, Record, Start, Verdict, VerdictRecord};
        let mut state = state();
        state.application.milestones.insert(
            "M01".into(),
            Milestone {
                version: "1.1.0".into(),
                title: "Device list".into(),
                required: vec!["a".into()],
                slice: Some(Slice {
                    check: CheckCard {
                        expect: vec!["it shows".into()],
                        ..Default::default()
                    },
                    ..Default::default()
                }),
                ..Default::default()
            },
        );
        let verdict = |verdict, waited, round, reverted: usize| VerdictRecord {
            verdict,
            note: None,
            at: 0,
            round,
            waited,
            reverted: vec!["c".into(); reverted],
            by_leader: false,
        };
        state.slices.insert(
            "M01".into(),
            Record {
                round: 1,
                start: Some(Start {
                    choice: Choice::Grill,
                    note: None,
                    at: 100,
                }),
                grilled_at: Some(400),
                verdicts: vec![
                    verdict(Verdict::No, 600, 0, 2),
                    verdict(Verdict::Yes, 120, 1, 0),
                ],
                ..Default::default()
            },
        );
        let report = report(&state, &[], &BTreeMap::new(), &BTreeMap::new());
        let slice = &report.slices[0];
        assert_eq!(slice.rounds, 2);
        assert_eq!(slice.verdicts, [Verdict::No, Verdict::Yes]);
        assert_eq!(
            (slice.check_seconds, slice.grill_seconds, slice.reverted),
            (720, 300, 2)
        );
        assert_eq!(report.verdicts, (1, 0, 1));
        assert_eq!(report.user_wait_seconds, 1020);
        let text = text(&report);
        assert!(
            text.contains(
                "Slices: 1 · your verdicts 1 Yes, 0 Change, 1 No · the team waited 17m for you"
            ),
            "{text}"
        );
        assert!(text.contains("M01        Device list"), "{text}");
    }

    #[test]
    fn a_workers_turns_count_each_message_once() {
        let turns = [
            r#"{"type":"assistant","message":{"id":"m1","usage":{"input_tokens":2,"output_tokens":3,"cache_creation_input_tokens":5,"cache_read_input_tokens":90}}}"#,
            r#"{"type":"assistant","message":{"id":"m1","usage":{"input_tokens":2,"output_tokens":3,"cache_creation_input_tokens":5,"cache_read_input_tokens":90}}}"#,
            r#"{"type":"assistant","message":{"id":"m2","usage":{"input_tokens":1,"output_tokens":9}}}"#,
            r#"{"type":"turn.completed","usage":{"input_tokens":40,"cached_input_tokens":30,"output_tokens":10}}"#,
            r#"{"type":"system"}"#,
            "not json",
        ]
        .join("\n");
        assert_eq!(turn_tokens(&turns), 100 + 10 + 50);
        let counted = BTreeMap::from([("executor-1".to_string(), 7)]);
        let report = report(&state(), &[], &counted, &BTreeMap::new());
        assert_eq!(
            report.steps[0].worker_tokens, 7,
            "the turns' count wins over recorded usage"
        );
    }

    #[test]
    fn the_text_report_names_the_totals_and_what_it_leaves_out() {
        let text = text(&report(&state(), &[], &BTreeMap::new(), &BTreeMap::new()));
        assert!(
            text.starts_with("2 steps accepted, 1 on the first try, 2.0 attempts on average"),
            "{text}"
        );
        assert!(
            text.contains("Shared across steps (in the totals only): reviewer-1"),
            "{text}"
        );
        assert!(
            text.contains("the leader's context per step is not recorded"),
            "{text}"
        );
    }
}
