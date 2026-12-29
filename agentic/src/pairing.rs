//! Pair programming: a step the factory floor and the expert could not
//! finish in all its attempts goes to the user and the leader together. The
//! leader shows the user what was tried, they agree on a fix, and the leader
//! makes it while the user watches in its pane.
//!
//! The leader's hands are a pair agent: a writer with no panel, in the
//! step's lane, in the same sealed runner the workers use. Its work goes
//! through the step's checks, the merge check and an independent review like
//! any other, and has no attempt limit (failures::ensure_may_take).

use crate::failures::{Diagnosis, PAIR};
use crate::log::Kind;
use crate::orders::OrderRequest;
use crate::state::{Agent, OrderStatus, State};
use crate::team::Team;
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};

/// How many review findings and diff hints the story carries.
const SHOWN_REVIEWS: usize = 4;

/// The leader's `pair` tool: `story`, `start`, `execute`, `checkpoint`,
/// `check`, `report`, `stop`.
pub fn call(team: &Team, action: &str, input: &Value) -> Result<Value> {
    let task = team.task;
    match action {
        "story" => story(&task.state()?, text(input, "step")?),
        "start" => {
            let diagnosis = input
                .get("diagnosis")
                .filter(|value| !value.is_null())
                .map(|value| serde_json::from_value::<Diagnosis>(value.clone()))
                .transpose()
                .context("diagnosis must be {cause, evidence, change[, premise]}")?;
            Ok(json!(start(
                team,
                text(input, "step")?,
                text(input, "text")?,
                diagnosis
            )?))
        }
        "execute" => crate::runner::execute_compact(task, &open_id(task)?, text(input, "command")?),
        "checkpoint" => Ok(json!({"changed": crate::runner::checkpoint(
            task,
            &open_id(task)?,
            text(input, "summary")?
        )?})),
        "check" => {
            let order = open_order(task)?;
            Ok(crate::check_profiles::run(task, &order, None)?.response())
        }
        "report" => {
            let id = open_id(task)?;
            let order = open_order(task)?;
            Ok(json!(crate::orders::report_as(
                task,
                &id,
                &order,
                crate::orders::Outcome::Done,
                text(input, "summary")?,
                crate::orders::check_timeout(),
            )?))
        }
        "stop" => Ok(json!(stop(team)?)),
        _ => bail!("pair action must be story, start, execute, checkpoint, check, report or stop"),
    }
}

fn text<'a>(input: &'a Value, field: &str) -> Result<&'a str> {
    input[field]
        .as_str()
        .filter(|value| !value.trim().is_empty())
        .with_context(|| format!("input.{field} is required"))
}

/// The open pairing's agent.
fn open(state: &State) -> Option<&Agent> {
    state.agents.iter().find(|agent| agent.live && agent.paired)
}

fn open_id(task: &crate::task::Task) -> Result<String> {
    Ok(open(&task.state()?)
        .context(
            "no pairing is open: start one (pair, action start) once the user agrees on a fix",
        )?
        .id
        .clone())
}

fn open_order(task: &crate::task::Task) -> Result<String> {
    let state = task.state()?;
    let agent = open(&state).context("no pairing is open")?;
    Ok(state
        .open_order_of(&agent.id)
        .context("the pairing has no open round: start the next one (pair, action start)")?
        .id
        .clone())
}

/// What the leader shows the user before anything changes: what the step is
/// for, every try and why it failed, what the reviewers asked, and where
/// its latest change is.
pub fn story(state: &State, step: &str) -> Result<Value> {
    let item = state
        .application
        .items
        .get(step)
        .with_context(|| format!("the plan has no step {step}"))?;
    let orders: Vec<&crate::state::Order> = state
        .orders
        .iter()
        .filter(|order| order.step == step)
        .collect();
    let reviews: Vec<Value> = state
        .reviews
        .iter()
        .filter(|review| orders.iter().any(|order| order.id == review.order))
        .filter(|review| !review.findings.is_empty())
        .rev()
        .take(SHOWN_REVIEWS)
        .map(|review| {
            json!({
                "review": review.id,
                "order": review.order,
                "verdict": review.verdict,
                "blocking": review.findings.iter().filter(|finding| finding.blocking).map(|finding| format!("{}:{} {}", finding.file, finding.line, finding.rationale)).collect::<Vec<_>>(),
            })
        })
        .collect();
    Ok(json!({
        "step": step,
        "for": item.title,
        "behavior": item.behavior,
        "files": item.allowed,
        "tries": crate::failures::tried(state, step).trim(),
        "reviews_asking_changes": reviews,
        "latest_change": orders.last().map(|order| format!("git_diff at={}", order.id)),
        "say": "Tell the user this in plain words first: what the step is for, each try and why it failed, where the code stands. Then propose a fix and wait for their yes before pair start.",
    }))
}

/// Opens the pairing on `step`, or, after a review asked for changes, starts
/// its next round: an order to the pair agent with the fix the user agreed
/// on (`text`), delivered at once, since the leader is its worker.
pub fn start(team: &Team, step: &str, text: &str, diagnosis: Option<Diagnosis>) -> Result<String> {
    let task = team.task;
    let state = task.state()?;
    ensure!(
        state.workflow == crate::execution::Workflow::Reviewed,
        "pair programming is for the reviewed workflow"
    );
    let item = state.application.ready(step, &state)?.clone();
    let last = state
        .orders
        .iter()
        .rev()
        .find(|order| order.step == step)
        .cloned();
    let id = match open(&state) {
        Some(agent) => {
            ensure!(
                last.as_ref().is_some_and(|order| order.agent == agent.id),
                "{} is pairing on another step: finish it, or end it (pair, action stop)",
                agent.id
            );
            ensure!(
                state.open_order_of(&agent.id).is_none(),
                "the pairing on {step} is still open: checkpoint, check and report it"
            );
            agent.id.clone()
        }
        None => {
            let next = crate::failures::next_worker(&state, step, task.config()?.max_attempts);
            ensure!(
                next == PAIR,
                "{step} still has attempts (next: the {next}): pairing comes once every attempt is used"
            );
            drop(state);
            open_pair(team, step, &item, last.as_ref())?
        }
    };
    let order = (|| {
        let order = crate::orders::send_order(
            task,
            OrderRequest {
                agent: id.clone(),
                step: step.to_string(),
                title: item.title.clone(),
                text: format!("Pair programming with the user. The fix you agreed on: {text}"),
                allowed: Vec::new(),
                forbidden: Vec::new(),
                check: None,
                profiles: Vec::new(),
                plan: last.as_ref().and_then(|order| order.plan.clone()),
                spec: None,
                read: last
                    .as_ref()
                    .map(|order| order.read.clone())
                    .unwrap_or_default(),
                targets: last
                    .as_ref()
                    .map(|order| order.targets.clone())
                    .unwrap_or_default(),
                diagnosis,
                read_lane: None,
            },
        )?;
        deliver(task, &id, &order)?;
        Ok::<_, anyhow::Error>(order)
    })();
    let order = match order {
        Ok(order) => order,
        Err(error) => {
            // A pairing that never got its first round is not left open.
            if task.state()?.orders.iter().all(|order| order.agent != id) {
                stop(team).context(format!("{error:#}; and ending the pairing failed too"))?;
            }
            return Err(error);
        }
    };
    Ok(format!(
        "Pairing on {step} ({id}, order {order}): edit and run tests with pair execute, \
         explaining each change to the user; then pair checkpoint, pair check, pair report, \
         and review_request as usual."
    ))
}

/// The pair agent for `step`, on the seat of the step's last worker: the
/// step's work so far is there, and nowhere else (orders::send_order keeps a
/// step in its seat). That worker is stopped first, once it has no order
/// open; a step that never had a worker gets a free seat.
fn open_pair(
    team: &Team,
    step: &str,
    item: &crate::execution::Contract,
    last: Option<&crate::state::Order>,
) -> Result<String> {
    let task = team.task;
    let config = task.config()?;
    let previous = {
        let state = task.state()?;
        last.and_then(|order| state.agent(&order.agent))
            .filter(|agent| agent.writes && agent.lane.as_deref() == Some(item.lane.as_str()))
            .cloned()
    };
    if let Some(worker) = previous.as_ref().filter(|agent| agent.live) {
        if let Some(busy) = task.state()?.open_order_of(&worker.id) {
            bail!(
                "{step}'s work is in {}'s seat, and it is on order {} ({}): pair once it is done, or stop it",
                worker.id,
                busy.id,
                busy.step
            );
        }
        team.stop_agent(&worker.id)?;
    }
    let lane = crate::lanes::get(task, &item.lane)?;
    let (id, seat) = {
        let _control = task.control_lock()?;
        task.transaction(|tx| {
            let taken = |seat: u32| {
                tx.state.agents.iter().any(|agent| {
                    agent.live
                        && agent.writes
                        && agent.lane.as_deref() == Some(item.lane.as_str())
                        && agent.seat.max(1) == seat
                })
            };
            let seat = match &previous {
                Some(agent) if !taken(agent.seat.max(1)) => agent.seat.max(1),
                _ => crate::team::free_seat(
                    &tx.state,
                    &item.repo,
                    Some(&item.lane),
                    config.max_seats,
                )?,
            };
            let number = tx.state.agents.iter().filter(|agent| agent.paired).count() + 1;
            let id = format!("pair-{number}");
            tx.state.agents.push(Agent {
                id: id.clone(),
                role: item.role.clone(),
                agent: crate::state::LEADER.into(),
                repo: item.repo.clone(),
                session: String::new(),
                pane: String::new(),
                writes: true,
                group: Some(crate::roles::Group::Floor),
                lane: Some(item.lane.clone()),
                seat,
                live: true,
                unavailable: false,
                ready: true,
                lost: false,
                usage: None,
                shows_references: false,
                direct_rounds: false,
                paired: true,
            });
            tx.log(
                Kind::Spawn,
                Some(&id),
                Some(step),
                &format!(
                    "pair programming with the user, seat {seat} of {}",
                    item.lane
                ),
            );
            Ok((id, seat))
        })?
    };
    let prepared = (|| {
        let worktree = crate::lanes::open_seat(task, &lane, seat)?.worktree;
        crate::runner::prepare(task, &id, &worktree, false)
    })();
    if let Err(error) = prepared {
        stop(team).context(format!("{error:#}; and ending the pairing failed too"))?;
        return Err(error);
    }
    Ok(id)
}

/// What a worker's panel does when it takes an order: the snapshot follows
/// the order, and the order counts as delivered. The leader is the pair
/// agent's worker, so nothing waits in a queue for it.
fn deliver(task: &crate::task::Task, agent: &str, order: &str) -> Result<()> {
    let _control = task.control_lock()?;
    crate::runner::bind_order(task, agent, order)?;
    task.transaction(|tx| {
        let queued: Vec<u64> = tx
            .state
            .queue
            .iter()
            .filter(|message| message.to == agent)
            .map(|message| message.id)
            .collect();
        tx.state.queue.retain(|message| message.to != agent);
        for id in queued {
            tx.state.message_created.remove(&id);
        }
        let order = tx
            .state
            .orders
            .iter_mut()
            .find(|found| found.id == order)
            .context("the order was sent")?;
        order.delivered = true;
        Ok(())
    })
}

/// Ends the pairing: its seat is free again, and an open round is closed
/// (stop_agent records it).
fn stop(team: &Team) -> Result<String> {
    let task = team.task;
    let id = open_id(task)?;
    let had_open = task
        .state()?
        .orders
        .iter()
        .any(|order| order.agent == id && order.status == OrderStatus::Open);
    team.stop_agent(&id)?;
    crate::runner::forget(task, &id)?;
    Ok(format!(
        "The pairing ({id}) ended{}.",
        if had_open {
            "; its open round was closed"
        } else {
            ""
        }
    ))
}
