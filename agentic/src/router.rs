//! The leader router: what code settles before the leader is woken.
//!
//! The leader is the team's most expensive agent, and every wake rereads its
//! whole context. Each message to it carries a `Route` (state.rs): a notice
//! never wakes it, messages are batched for `settle_seconds`, and the two
//! moves its rules already fix are made here, through the same functions
//! its tools call: a report whose checks passed goes to review, and, when
//! the task allows it, a clean approval is accepted. Every judgment stays
//! the leader's, and it reads every outcome in its inbox.

use crate::execution::Workflow;
use crate::log::Kind;
use crate::state::{LEADER, Route, State, StepStatus};
use crate::task::Task;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

/// How long the newest message may wait for others to join it.
pub const DEFAULT_SETTLE_SECONDS: u64 = 30;
/// How long the oldest unread message may wait, however many follow it.
pub const MAX_WAIT_SECONDS: u64 = 120;

/// `[router]` in task.toml.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Settings {
    /// Off: every message wakes the leader at once, and nothing is routed.
    pub enabled: bool,
    pub settle_seconds: u64,
    /// A report whose checks passed goes to an idle code-reviewer.
    pub auto_review: bool,
    /// An approval with no blocking finding, no second opinion advised and
    /// no question from the reviewer is accepted.
    pub auto_accept: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            enabled: true,
            settle_seconds: DEFAULT_SETTLE_SECONDS,
            auto_review: true,
            auto_accept: false,
        }
    }
}

impl Settings {
    pub fn is_default(&self) -> bool {
        *self == Settings::default()
    }

    /// On in task.toml, and not turned off on this machine
    /// (`DEVAGENTICS_ROUTER=off`).
    pub fn is_on(&self) -> bool {
        self.enabled && !switched_off(std::env::var("DEVAGENTICS_ROUTER").ok().as_deref())
    }
}

fn switched_off(setting: Option<&str>) -> bool {
    setting.is_some_and(|value| value.eq_ignore_ascii_case("off"))
}

/// The newest leader message the leader should be woken for now, if any.
/// With the router off, any unread message wakes it at once.
pub fn wakes(state: &State, settings: &Settings, router_on: bool, now: u64) -> Option<u64> {
    let unread = state
        .queue
        .iter()
        .filter(|message| message.to == LEADER && message.id > state.leader_nudged);
    if !router_on {
        return unread.map(|message| message.id).max();
    }
    let waking: Vec<_> = unread
        .filter(|message| matches!(message.route, Route::Act | Route::Urgent))
        .collect();
    let newest = waking.iter().map(|message| message.id).max()?;
    if waking.iter().any(|message| message.route == Route::Urgent) {
        return Some(newest);
    }
    let created = |id: u64| state.message_created.get(&id).copied().unwrap_or(0);
    let youngest = waking.iter().map(|message| created(message.id)).max()?;
    let oldest = waking.iter().map(|message| created(message.id)).min()?;
    let settled = now.saturating_sub(youngest) >= settings.settle_seconds;
    let waited = now.saturating_sub(oldest) >= MAX_WAIT_SECONDS;
    (settled || waited).then_some(newest)
}

/// The leader's unread messages by what they need, for the nudge's log line:
/// "2 act, 1 urgent, 3 notices".
pub fn unread_counts(state: &State) -> String {
    let mut act = 0;
    let mut urgent = 0;
    let mut notices = 0;
    for message in state.queue.iter().filter(|message| message.to == LEADER) {
        match message.route {
            Route::Urgent => urgent += 1,
            Route::Notice => notices += 1,
            _ => act += 1,
        }
    }
    let mut parts = vec![format!("{act} act")];
    if urgent > 0 {
        parts.push(format!("{urgent} urgent"));
    }
    if notices > 0 {
        parts.push(format!("{notices} notices"));
    }
    parts.join(", ")
}

/// Settles each routed message (`Route::Review`, `Route::Accept`) before the
/// leader is woken: what code did becomes a notice, and what it could not do
/// goes to the leader with why. Slow work runs in the background, as the
/// leader's own requests do (`command` is this program); a reviewer is never
/// spawned here, the leader decides that.
pub fn settle(task: &Task, command: &str) -> Result<()> {
    let state = task.state()?;
    let routed: Vec<_> = state
        .queue
        .iter()
        .filter(|message| message.to == LEADER && message.route.is_routed())
        .cloned()
        .collect();
    if routed.is_empty() {
        return Ok(());
    }
    let settings = task.config()?.router;
    let on = settings.is_on() && state.workflow == Workflow::Reviewed;
    for message in routed {
        let (note, route) = match &message.route {
            Route::Review { order } if on && settings.auto_review => review(task, order, command)?,
            Route::Accept { step } if on && settings.auto_accept => accept(task, step, command),
            _ => (None, Route::Act),
        };
        task.transaction(|tx| {
            // The leader may have handled it meanwhile.
            let Some(position) = tx.state.queue.iter().position(|each| each.id == message.id)
            else {
                return Ok(());
            };
            tx.state.queue.remove(position);
            tx.state.message_created.remove(&message.id);
            let text = match &note {
                Some(note) => format!("{}\n{note}", message.text),
                None => message.text.clone(),
            };
            // A new id: a leader that read past the old one is still woken.
            tx.state.say_routed(text, route.clone());
            if let Some(note) = &note {
                tx.log(Kind::Route, Some(LEADER), None, note);
            }
            Ok(())
        })?;
    }
    Ok(())
}

/// A report whose checks passed, sent to an idle code-reviewer as the
/// leader's `review_request` without a reviewer does.
fn review(task: &Task, order_id: &str, command: &str) -> Result<(Option<String>, Route)> {
    let state = task.state()?;
    let refused = |why: String| {
        Ok((
            Some(format!(
                "devAgentics did not send {order_id} to review: {why}."
            )),
            Route::Act,
        ))
    };
    let order = state
        .orders
        .iter()
        .find(|order| order.id == order_id)
        .context("unknown order")?;
    let latest = state
        .orders
        .iter()
        .rev()
        .find(|each| each.step == order.step)
        .is_some_and(|each| each.id == order.id);
    let reported = state
        .steps
        .iter()
        .any(|step| step.id == order.step && step.status == StepStatus::Reported);
    if !latest || !reported {
        return refused("its step moved on since the report".into());
    }
    if state
        .background_runs
        .contains_key(&format!("review {order_id}"))
    {
        return Ok((None, Route::Notice));
    }
    if crate::reviews::light(task, &state, &order.step).is_ok() {
        return refused(format!(
            "{} is light: read its git_diff, then accept_step with accept_reason",
            order.step
        ));
    }
    // Only the base moved since its approval: it carries over (off by
    // default, [reviews] carry_over), after the candidate checks.
    if let Some(Ok(previous)) = crate::reviews::carry_over_from(task, &state, order_id)? {
        return Ok(
            match crate::reviews::start_or_carry(task, order_id, None, command) {
                Ok(_) => (
                    Some(format!(
                        "devAgentics is carrying over {previous}'s approval of {order_id}: only the base moved, and the merge check runs again in the background. Do not request this review again."
                    )),
                    Route::Notice,
                ),
                Err(error) => (
                    Some(format!(
                        "devAgentics could not carry over the approval of {order_id}: {error:#}"
                    )),
                    Route::Act,
                ),
            },
        );
    }
    let Some(reviewer) = crate::reviews::idle_reviewer(&state, order_id) else {
        return refused(format!(
            "no code-reviewer is free: spawn_agent a code-reviewer, then review_request {order_id}"
        ));
    };
    let reviewer = reviewer.to_string();
    Ok(
        match crate::reviews::start(task, order_id, &reviewer, command) {
            Ok(_) => (
                Some(format!(
                    "devAgentics sent {order_id} to review by {reviewer}: its merge check runs in the background and the result comes to your inbox. Do not request this review again."
                )),
                Route::Notice,
            ),
            Err(error) => (
                Some(format!(
                    "devAgentics could not send {order_id} to review: {error:#}"
                )),
                Route::Act,
            ),
        },
    )
}

/// A clean approval, accepted in the background (`route_accept`).
fn accept(task: &Task, step: &str, command: &str) -> (Option<String>, Route) {
    match crate::background::start(
        task,
        &format!("accept {step}"),
        &format!("accepting {step} after its approval"),
        "route_accept",
        serde_json::json!({ "step": step }),
        command,
        None,
    ) {
        Ok(()) => (
            Some(format!(
                "devAgentics is accepting {step} (task.toml [router] auto_accept): the result comes to your inbox. Do not accept it again."
            )),
            Route::Notice,
        ),
        Err(error) => (
            Some(format!("devAgentics could not accept {step}: {error:#}")),
            Route::Act,
        ),
    }
}

/// The background accept: what the leader's `accept_step` does, then one
/// line in its inbox.
pub fn accept_in_background(task: &Task, step: &str) -> Result<String> {
    let devws = crate::devws::CommandDevws::from_env();
    let outcome = crate::orders::accept_and_record(
        task,
        &devws,
        step,
        "Accepted by devAgentics after an approval with nothing left to answer (task.toml [router] auto_accept).",
    );
    let (message, route) = match &outcome {
        Ok(_) => (
            format!("devAgentics accepted {step} after its approval."),
            Route::Notice,
        ),
        Err(error) => (
            format!(
                "devAgentics could not accept {step}: {error:#}. Settle it yourself (accept_step, or a fresh review_request)."
            ),
            Route::Act,
        ),
    };
    crate::background::finish_routed(task, &format!("accept {step}"), message, route)?;
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;

    fn leader_message(state: &mut State, route: Route, at: u64) -> u64 {
        let id = state.say_routed(format!("{route:?}"), route);
        state.message_created.insert(id, at);
        id
    }

    #[test]
    fn a_notice_alone_never_wakes_the_leader() {
        let mut state = State::default();
        leader_message(&mut state, Route::Notice, 0);
        assert_eq!(wakes(&state, &Settings::default(), true, 1_000), None);
    }

    #[test]
    fn messages_wait_for_the_inbox_to_settle_and_never_longer_than_the_cap() {
        let settings = Settings::default();
        let mut state = State::default();
        leader_message(&mut state, Route::Act, 1_000);
        assert_eq!(wakes(&state, &settings, true, 1_010), None);
        let second = leader_message(&mut state, Route::Act, 1_025);
        assert_eq!(wakes(&state, &settings, true, 1_040), None);
        assert_eq!(wakes(&state, &settings, true, 1_055), Some(second));

        // A steady trickle never settles: the oldest one's wait ends it.
        let third = leader_message(&mut state, Route::Act, 1_110);
        assert_eq!(
            wakes(&state, &settings, true, 1_000 + MAX_WAIT_SECONDS),
            Some(third)
        );
    }

    #[test]
    fn an_urgent_message_wakes_the_leader_at_once() {
        let mut state = State::default();
        leader_message(&mut state, Route::Act, 1_000);
        let urgent = leader_message(&mut state, Route::Urgent, 1_000);
        assert_eq!(
            wakes(&state, &Settings::default(), true, 1_000),
            Some(urgent)
        );
    }

    #[test]
    fn messages_already_nudged_for_do_not_wake_it_again() {
        let mut state = State::default();
        let id = leader_message(&mut state, Route::Act, 0);
        state.leader_nudged = id;
        assert_eq!(wakes(&state, &Settings::default(), true, 1_000), None);
    }

    #[test]
    fn with_the_router_off_every_message_wakes_the_leader_at_once() {
        let mut state = State::default();
        let id = leader_message(&mut state, Route::Notice, 1_000);
        assert_eq!(wakes(&state, &Settings::default(), false, 1_000), Some(id));
        assert!(switched_off(Some("OFF")));
        assert!(!switched_off(None));
        let off: Settings = toml::from_str("enabled = false").unwrap();
        assert!(!off.is_on());
    }

    #[test]
    fn the_nudge_counts_what_the_leader_will_read() {
        let mut state = State::default();
        leader_message(&mut state, Route::Act, 0);
        leader_message(&mut state, Route::Notice, 0);
        leader_message(&mut state, Route::Notice, 0);
        assert_eq!(unread_counts(&state), "1 act, 2 notices");
    }
    /// A reviewed task where executor-1 reported o5 (step s1) with passing
    /// checks, and the leader's inbox holds `route`.
    fn reported(
        reviewer: bool,
        route: Route,
    ) -> (tempfile::TempDir, crate::task::Task, tempfile::TempDir) {
        let dir = tempfile::TempDir::new().unwrap();
        let (_home, _devws, task, repo) = crate::board::tests::started(&dir);
        let agent = |id: &str, role: &str| -> crate::state::Agent {
            serde_json::from_value(serde_json::json!({
                "id": id, "role": role, "agent": "claude", "repo": "app", "session": "",
                "pane": "%9", "writes": role == "executor", "live": true,
                "unavailable": false, "ready": true, "lost": false
            }))
            .unwrap()
        };
        task.transaction(|tx| {
            tx.state.workflow = Workflow::Reviewed;
            tx.state.agents.push(agent("executor-1", "executor"));
            if reviewer {
                tx.state
                    .agents
                    .push(agent("code-reviewer-1", "code-reviewer"));
            }
            tx.state.steps.push(crate::state::Step {
                id: "s1".into(),
                title: "the step".into(),
                status: StepStatus::Reported,
                attempts: 1,
                spec: None,
                review_since: None,
            });
            tx.state.orders.push(
                serde_json::from_value(serde_json::json!({
                    "id": "o5", "step": "s1", "agent": "executor-1", "text": "",
                    "allowed": [], "forbidden": [], "check": null, "base": "",
                    "status": "closed", "delivered": true
                }))
                .unwrap(),
            );
            tx.state
                .say_routed("executor-1 reports step s1 done.".into(), route);
            Ok(())
        })
        .unwrap();
        (dir, task, repo)
    }

    fn set(task: &crate::task::Task, change: impl Fn(&mut Settings)) {
        let mut config = task.config().unwrap();
        change(&mut config.router);
        task.write_config(&config).unwrap();
    }

    fn leader_messages(task: &crate::task::Task) -> Vec<crate::state::Message> {
        task.state()
            .unwrap()
            .queue
            .into_iter()
            .filter(|message| message.to == LEADER)
            .collect()
    }

    fn review_o5() -> Route {
        Route::Review { order: "o5".into() }
    }

    // Spawns nothing that matters: the background run is `true workflow …`.
    const COMMAND: &str = "true";

    #[test]
    fn a_passing_report_goes_to_an_idle_reviewer_and_the_leader_gets_a_notice() {
        let (_dir, task, _repo) = reported(true, review_o5());
        let before = leader_messages(&task)[0].id;
        settle(&task, COMMAND).unwrap();
        let messages = leader_messages(&task);
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0].route, Route::Notice);
        assert!(messages[0].id > before, "queued again under a new id");
        assert!(
            messages[0]
                .text
                .contains("devAgentics sent o5 to review by code-reviewer-1"),
            "{}",
            messages[0].text
        );
        assert!(
            task.state()
                .unwrap()
                .background_runs
                .contains_key("review o5")
        );
        let log = std::fs::read_to_string(task.dir().join("log.jsonl")).unwrap();
        assert!(log.contains("\"kind\":\"route\""), "{log}");
    }

    #[test]
    fn with_no_idle_reviewer_the_leader_decides_and_nothing_is_spawned() {
        let (_dir, task, _repo) = reported(false, review_o5());
        settle(&task, COMMAND).unwrap();
        let messages = leader_messages(&task);
        assert_eq!(messages[0].route, Route::Act);
        assert!(
            messages[0]
                .text
                .contains("no code-reviewer is free: spawn_agent"),
            "{}",
            messages[0].text
        );
        let state = task.state().unwrap();
        assert!(state.background_runs.is_empty());
        assert_eq!(state.agents.len(), 1);
    }

    #[test]
    fn with_the_router_or_auto_review_off_the_report_goes_to_the_leader_as_it_was() {
        for change in [
            (|settings: &mut Settings| settings.enabled = false) as fn(&mut Settings),
            |settings: &mut Settings| settings.auto_review = false,
        ] {
            let (_dir, task, _repo) = reported(true, review_o5());
            set(&task, change);
            settle(&task, COMMAND).unwrap();
            let messages = leader_messages(&task);
            assert_eq!(messages[0].route, Route::Act);
            assert_eq!(messages[0].text, "executor-1 reports step s1 done.");
            assert!(task.state().unwrap().background_runs.is_empty());
        }
    }

    #[test]
    fn a_clean_approval_is_accepted_only_when_the_task_allows_it() {
        let accept = || Route::Accept { step: "s1".into() };
        let (_dir, task, _repo) = reported(true, accept());
        settle(&task, COMMAND).unwrap();
        assert_eq!(leader_messages(&task)[0].route, Route::Act);
        assert!(task.state().unwrap().background_runs.is_empty());

        let (_dir, task, _repo) = reported(true, accept());
        set(&task, |settings| settings.auto_accept = true);
        settle(&task, COMMAND).unwrap();
        let messages = leader_messages(&task);
        assert_eq!(messages[0].route, Route::Notice);
        assert!(messages[0].text.contains("devAgentics is accepting s1"));
        assert!(
            task.state()
                .unwrap()
                .background_runs
                .contains_key("accept s1")
        );
    }

    #[test]
    fn the_leader_never_reads_a_message_the_router_is_settling() {
        let (_dir, task, _repo) = reported(true, review_o5());
        let inbox = crate::workflow::leader_inbox(&task).unwrap();
        assert_eq!(inbox["messages"], serde_json::json!([]));
        settle(&task, COMMAND).unwrap();
        let inbox = crate::workflow::leader_inbox(&task).unwrap();
        assert_eq!(inbox["messages"].as_array().unwrap().len(), 1);
    }
}
