//! Durable interrupt intent and resumption, independent of pane lifetime.
use crate::{
    devws::{Devws, PaneState},
    orders,
    state::{LEADER, Recovery},
    task::Task,
};
use anyhow::{Result, bail};

pub fn interrupt(task: &Task, devws: &dyn Devws, invoking: Option<&str>) -> Result<()> {
    let state = task.state()?;
    let mut targets: Vec<_> = state
        .agents
        .iter()
        .filter(|agent| agent.live && !agent.lost)
        .map(|agent| (agent.id.clone(), agent.pane.clone()))
        .collect();
    if let Some(pane) = devws.pane_with_role(&task.config()?.workspace, "agent")? {
        targets.push((LEADER.into(), pane));
    }
    let mut failures = Vec::new();
    for (id, pane) in targets {
        if invoking == Some(pane.as_str()) {
            continue;
        }
        if state
            .recovery
            .get(&id)
            .is_some_and(|entry| entry.interrupted)
        {
            continue;
        }
        let current = match devws.pane_state(&pane) {
            Ok(current) => current,
            Err(error) => {
                failures.push(format!("{id}: {error}"));
                continue;
            }
        };
        if !matches!(current, PaneState::Working | PaneState::Waiting) {
            continue;
        }
        // Persist intent first: a crash after the terminal action is recoverable.
        task.transaction(|tx| {
            tx.state.recovery.insert(
                id.clone(),
                Recovery {
                    pane: pane.clone(),
                    interrupted: false,
                    error: Some("interruption pending; inspect before retry".into()),
                },
            );
            Ok(())
        })?;
        let result = devws.interrupt(&pane);
        task.transaction(|tx| {
            let entry = tx.state.recovery.get_mut(&id).unwrap();
            entry.interrupted = result.is_ok();
            entry.error = result.as_ref().err().map(ToString::to_string);
            Ok(())
        })?;
        if let Err(error) = result {
            failures.push(format!("{id}: {error}"));
        }
    }
    if !failures.is_empty() {
        bail!("task remains paused: {}", failures.join("; "));
    }
    Ok(())
}

pub fn queue_resumption(task: &Task, devws: &dyn Devws, invoking: Option<&str>) -> Result<()> {
    let state = task.state()?;
    // The leader's pane now: a leader started again (its workspace closed and
    // opened) has a new one, and its old one is gone for good.
    let leader_pane = devws.pane_with_role(&task.config()?.workspace, "agent")?;
    for (id, entry) in &state.recovery {
        if state.agent(id).is_some_and(|agent| !agent.live) {
            continue;
        }
        let pane = state
            .agent(id)
            .filter(|agent| agent.live)
            .map(|agent| agent.pane.as_str())
            .or_else(|| leader_pane.as_deref().filter(|_| id == LEADER))
            .unwrap_or(&entry.pane);
        // A leader waiting for the user sits at its prompt: the user's resume
        // is the answer it waits for.
        if pane.is_empty() {
            bail!("task remains paused: {id} has no pane to resume");
        }
        let ready = invoking == Some(pane)
            || match devws.pane_state(pane)? {
                PaneState::Done | PaneState::Idle => true,
                PaneState::Waiting => id == LEADER,
                _ => false,
            };
        if !ready {
            bail!("task remains paused: {id} is not ready to resume");
        }
    }
    task.transaction(|tx| {
        if state.recovery.contains_key(LEADER) {
            tx.state.leader_wait = crate::state::LeaderWait::No;
        }
        for id in state.recovery.keys() {
            if tx.state.agent(id).is_some_and(|agent| !agent.live) {
                tx.state.recovery.remove(id);
                continue;
            }
            tx.state.queue.retain(|message| {
                &message.to != id || (id == LEADER && !message.text.starts_with("RESUME"))
            });
            if id == LEADER {
                tx.state.say(
                    LEADER,
                    "RESUME: Read task_status and continue the authoritative current work.".into(),
                );
            } else if let Some(order) = tx.state.open_order_of(id).cloned() {
                let title = tx
                    .state
                    .steps
                    .iter()
                    .find(|step| step.id == order.step)
                    .map(|step| step.title.as_str())
                    .unwrap_or(&order.step);
                let text = orders::order_message(
                    &order,
                    title,
                    tx.state
                        .order_profiles
                        .get(&order.id)
                        .map(Vec::as_slice)
                        .unwrap_or(&[]),
                    tx.state.workflow,
                );
                tx.state.say_about(id, text, Some(order.id.clone()));
                if let Some(current) = tx
                    .state
                    .orders
                    .iter_mut()
                    .find(|current| current.id == order.id)
                {
                    current.delivered = false;
                    current.stalled = false;
                }
            } else if let Some(message) = crate::reviews::resumption(&tx.state, id) {
                tx.state.say(id, message);
            } else {
                tx.state.recovery.remove(id);
            }
        }
        Ok(())
    })
}
