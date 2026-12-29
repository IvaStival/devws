//! Design briefs: the leader asks for a look (`design_request`), and the
//! built-in designer shows the user rounds of tries straight away. The
//! rounds, the user's quick answers and the approved result are
//! references.rs's; this only starts the brief.

use crate::orders::{self, OrderRequest};
use crate::state::State;
use crate::task::Task;
use crate::team::Team;
use anyhow::{Result, ensure};

/// The built-in designer's role (roles/designer.md).
pub const ROLE: &str = "designer";

/// A brief given to a designer.
#[derive(Debug, PartialEq)]
pub struct Brief {
    pub agent: String,
    pub step: String,
    pub order: String,
    /// A designer was started for it: none was free.
    pub started: bool,
}

/// Gives `brief` to an idle designer, or starts one, on a step of its own
/// (`design-<title>`). Its rounds need no plan and no approval of the
/// leader's: they go to the user, who answers the designer directly.
pub fn request(team: &Team, task: &Task, title: &str, brief: &str) -> Result<Brief> {
    let (title, brief) = (title.trim(), brief.trim());
    ensure!(!title.is_empty(), "name the brief (title)");
    ensure!(
        !brief.is_empty(),
        "say what the user wants to see (brief): the thing, its purpose, what to keep"
    );
    let state = task.state()?;
    let step = free_step(&state, &format!("design-{}", slug(title)));
    let idle = state
        .agents
        .iter()
        .find(|agent| {
            agent.role == ROLE
                && agent.live
                && !agent.lost
                && state.open_order_of(&agent.id).is_none()
        })
        .map(|agent| agent.id.clone());
    let (agent, started) = match idle {
        Some(agent) => (agent, false),
        None => (team.spawn_agent_on(ROLE, None, None, None)?.id, true),
    };
    let text = format!(
        "Design brief: {title}\n\n{brief}\n\nShow the user rounds of different tries (references_status, references_add, then references_submit with your contact sheet). Each round goes straight to them, and their answer comes straight to you: start the next round at once. When they take a direction, write it down in your report and report done."
    );
    let order = orders::send_order(
        task,
        OrderRequest {
            agent: agent.clone(),
            step: step.clone(),
            title: title.to_string(),
            text,
            allowed: Vec::new(),
            forbidden: Vec::new(),
            // A brief changes no files: its result is the approved round.
            check: Some("true".to_string()),
            profiles: Vec::new(),
            plan: None,
            spec: None,
            read: Vec::new(),
            targets: Vec::new(),
            diagnosis: None,
            read_lane: None,
        },
    )?;
    Ok(Brief {
        agent,
        step,
        order,
        started,
    })
}

/// A title as a step id: lowercase words joined by `-`, at most 40 long.
fn slug(title: &str) -> String {
    let words: Vec<String> = title
        .split(|character: char| !character.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_ascii_lowercase)
        .collect();
    let mut slug = String::new();
    for word in words {
        if slug.len() + word.len() + 1 > 40 {
            break;
        }
        if !slug.is_empty() {
            slug.push('-');
        }
        slug.push_str(&word);
    }
    if slug.is_empty() {
        "brief".to_string()
    } else {
        slug
    }
}

/// `base`, or `base-2`, `base-3`… when a step or order already has it.
fn free_step(state: &State, base: &str) -> String {
    let taken = |id: &str| {
        state.steps.iter().any(|step| step.id == id)
            || state.orders.iter().any(|order| order.step == id)
    };
    if !taken(base) {
        return base.to_string();
    }
    (2..)
        .map(|number| format!("{base}-{number}"))
        .find(|id| !taken(id))
        .expect("an unused number")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_title_becomes_a_short_step_id() {
        assert_eq!(slug("Main screen: the LOOK!"), "main-screen-the-look");
        assert_eq!(slug("   ***  "), "brief");
        assert!(slug(&"word ".repeat(30)).len() <= 40);
    }
}
