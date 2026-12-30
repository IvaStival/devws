//! "Leader approves": while the user turns it on for a task, the leader
//! settles what would wait for the user (slice checks and starts, routine
//! permissions, plan revisions, questions it has a recommendation for), and
//! each decision goes on a list for the user to check afterwards: OK takes
//! it off, Undo reverses it. What leaves the machine, another Docker daemon
//! and what the leader marks hard to undo still wait for the user.
use crate::log::Kind as LogKind;
use crate::state::{Route, State};
use crate::task::Task;
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// A slice's check: the leader's Yes or Change.
    Slice,
    /// A slice started with Go.
    SliceStart,
    /// A call outside the project that would have asked the user.
    Permission,
    /// A plan revision that needed the user's approval.
    Revision,
    /// A question the leader settled with its own recommendation.
    Question,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Slice => "Slice",
            Self::SliceStart => "Start",
            Self::Permission => "Permission",
            Self::Revision => "Revision",
            Self::Question => "Question",
        }
    }
}

/// One decision the leader made in the user's place.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Approval {
    pub id: String,
    pub kind: Kind,
    /// What it is about: a slice, a permission request, a revision number.
    pub subject: String,
    /// One line for the list.
    pub title: String,
    /// What the leader decided: Yes, allowed, approved, its recommendation.
    pub decision: String,
    /// Why, in the leader's words.
    pub reason: String,
    /// What the leader looked at: preview ids, files.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub evidence: Vec<String>,
    pub at: u64,
    /// What Undo puts back (a runner change: the configuration before it).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checked: Option<Checked>,
}

/// The user's look at a decision.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Checked {
    pub undone: bool,
    pub at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// What a recorded decision holds besides its kind.
pub struct Decision {
    pub subject: String,
    pub title: String,
    pub decision: String,
    pub reason: String,
    pub evidence: Vec<String>,
    pub before: Option<serde_json::Value>,
}

/// Records a decision the leader made in the user's place; its id.
pub fn record(state: &mut State, kind: Kind, decision: Decision, now: u64) -> String {
    let id = format!("a{}", state.next_number());
    state.approvals.push(Approval {
        id: id.clone(),
        kind,
        subject: decision.subject,
        title: decision.title,
        decision: decision.decision,
        reason: decision.reason,
        evidence: decision.evidence,
        at: now,
        before: decision.before,
        checked: None,
    });
    id
}

/// The decisions the user has not looked at yet, newest first.
pub fn to_check(state: &State) -> Vec<&Approval> {
    state
        .approvals
        .iter()
        .rev()
        .filter(|approval| approval.checked.is_none())
        .collect()
}

/// The user turns "leader approves" on or off. The list stays either way.
pub fn set_enabled(task: &Task, on: bool) -> Result<()> {
    task.transaction(|tx| {
        tx.state.leader_approves = on;
        let told = if on {
            "The user turned on \"leader approves\": settle slice checks and starts, routine permissions, plan revisions and questions you have a recommendation for yourself, without waiting for them; each goes on their list to check later (task_status leader_approves). Still ask them for what leaves this machine, another Docker daemon and anything hard to undo."
        } else {
            "The user turned off \"leader approves\": ask them again for slice checks, permissions, revisions that need them and decisions."
        };
        tx.state.say_routed(told.into(), Route::Urgent);
        tx.log(
            LogKind::Review,
            None,
            None,
            if on {
                "the user turned on leader approves"
            } else {
                "the user turned off leader approves"
            },
        );
        Ok(())
    })
}

fn unchecked<'a>(state: &'a mut State, id: &str) -> Result<&'a mut Approval> {
    let approval = state
        .approvals
        .iter_mut()
        .find(|approval| approval.id == id)
        .with_context(|| format!("there is no approval {id}"))?;
    ensure!(
        approval.checked.is_none(),
        "approval {id} was checked already"
    );
    Ok(approval)
}

/// The user agrees with decision `id`: it leaves their list.
pub fn ok(task: &Task, id: &str) -> Result<()> {
    task.transaction(|tx| {
        let approval = unchecked(&mut tx.state, id)?;
        approval.checked = Some(Checked {
            undone: false,
            at: crate::log::now(),
            note: None,
        });
        let what = format!("the user checked {id} ({}): OK", approval.title);
        tx.log(LogKind::Review, None, None, &what);
        Ok(())
    })
}

/// The user reverses decision `id`; what it did, in a line.
pub fn undo(task: &Task, id: &str, note: Option<String>) -> Result<String> {
    let note = note
        .map(|note| note.trim().to_string())
        .filter(|note| !note.is_empty());
    let approval = {
        let mut state = task.state()?;
        unchecked(&mut state, id)?.clone()
    };
    let words = note
        .as_deref()
        .map(|note| format!(" The user says: {note}"))
        .unwrap_or_default();
    let done = match approval.kind {
        Kind::Slice => {
            let why = note
                .clone()
                .unwrap_or_else(|| format!("the user undid the leader's {}", approval.decision));
            crate::slices::verdict(
                task,
                &approval.subject,
                crate::slices::Verdict::No,
                Some(why),
            )?;
            format!(
                "slice {} is reverted and starts again, with the slices built on it",
                approval.subject
            )
        }
        Kind::Permission => undo_permission(task, &approval, &words)?,
        Kind::SliceStart | Kind::Revision | Kind::Question => {
            task.transaction(|tx| {
                tx.state.say_routed(
                    format!(
                        "The user undid your decision {} ({}: {}, you chose {}). Take it up again as they say, or ask them.{words}",
                        approval.id,
                        approval.kind.label(),
                        approval.title,
                        approval.decision
                    ),
                    Route::Urgent,
                );
                Ok(())
            })?;
            "the leader takes it up again".to_string()
        }
    };
    task.transaction(|tx| {
        let approval = unchecked(&mut tx.state, id)?;
        approval.checked = Some(Checked {
            undone: true,
            at: crate::log::now(),
            note: note.clone(),
        });
        let what = format!("the user undid {id} ({}): {done}", approval.title);
        tx.log(LogKind::Review, None, None, &what);
        Ok(())
    })?;
    Ok(done)
}

/// Undoes a permission the leader gave itself: a preview stops, a runner
/// change goes back; anything else the leader takes back itself.
fn undo_permission(task: &Task, approval: &Approval, words: &str) -> Result<String> {
    let done = if approval.subject == "preview_start" {
        crate::preview::stop(task, "the user undid the leader's approval")?;
        "the preview is stopped".to_string()
    } else if let Some(before) = &approval.before {
        task.transaction(|tx| {
            tx.state.runner = serde_json::from_value(before.clone())?;
            Ok(())
        })?;
        "the runner is back to what it was".to_string()
    } else {
        "the leader takes it back".to_string()
    };
    task.transaction(|tx| {
        tx.state.say_routed(
            format!(
                "The user undid your approval {} ({}, {}): {done}. Do not make that call again without asking them.{words}",
                approval.id, approval.subject, approval.title
            ),
            Route::Urgent,
        );
        Ok(())
    })?;
    Ok(done)
}

/// The leader may not settle this itself even with "leader approves" on.
pub fn always_asks(tool: &str, action: Option<&str>, moves_daemon: bool) -> bool {
    matches!(tool, "open_prs" | "add_repo")
        || matches!(action, Some("provision_roles"))
        || moves_daemon
}

/// Refuses the leader's own approval when the mode is off.
pub fn ensure_on(state: &State, what: &str) -> Result<()> {
    if !state.leader_approves {
        bail!(
            "\"leader approves\" is off for this task: {what} is the user's; ask them (escalate)"
        );
    }
    Ok(())
}

/// The leader's line to the user about what it settled: always named.
pub fn told(id: &str) -> String {
    format!("It is on the user's list to check ({id}); tell them in one line of your next summary.")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decision(subject: &str) -> Decision {
        Decision {
            subject: subject.into(),
            title: format!("preview_start {subject}"),
            decision: "allowed".into(),
            reason: "the slice needs a look".into(),
            evidence: vec![],
            before: None,
        }
    }

    #[test]
    fn the_list_holds_what_the_user_has_not_checked_newest_first() {
        let dir = tempfile::TempDir::new().unwrap();
        let (_home, _devws, task, _repo) = crate::board::tests::started(&dir);
        let (first, second) = task
            .transaction(|tx| {
                let first = record(&mut tx.state, Kind::Permission, decision("p1"), 10);
                let second = record(&mut tx.state, Kind::Question, decision("q"), 20);
                Ok((first, second))
            })
            .unwrap();
        let ids = |state: &State| {
            to_check(state)
                .iter()
                .map(|approval| approval.id.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(&task.state().unwrap()), [second.clone(), first.clone()]);

        ok(&task, &first).unwrap();
        assert_eq!(ids(&task.state().unwrap()), std::slice::from_ref(&second));
        assert!(ok(&task, &first).is_err(), "checked already");

        let done = undo(&task, &second, Some("keep 7 days".into())).unwrap();
        assert!(done.contains("takes it up again"), "{done}");
        let state = task.state().unwrap();
        assert!(ids(&state).is_empty());
        assert!(
            state
                .queue
                .iter()
                .any(|message| message.text.contains("undid your decision")
                    && message.text.contains("keep 7 days"))
        );
        assert!(undo(&task, "a999", None).is_err());
    }

    #[test]
    fn undoing_a_runner_change_puts_the_runner_back() {
        let dir = tempfile::TempDir::new().unwrap();
        let (_home, _devws, task, _repo) = crate::board::tests::started(&dir);
        let before = crate::runner::tests::configuration();
        let id = task
            .transaction(|tx| {
                let mut after = before.clone();
                after.scratch_gb = Some(16);
                tx.state.runner = Some(after);
                Ok(record(
                    &mut tx.state,
                    Kind::Permission,
                    Decision {
                        title: "runner_configure".into(),
                        before: Some(serde_json::to_value(Some(&before)).unwrap()),
                        ..decision("p2")
                    },
                    10,
                ))
            })
            .unwrap();
        undo(&task, &id, None).unwrap();
        assert_eq!(task.state().unwrap().runner, Some(before));
    }

    #[test]
    fn turning_it_on_tells_the_leader_and_keeps_the_list_when_off() {
        let dir = tempfile::TempDir::new().unwrap();
        let (_home, _devws, task, _repo) = crate::board::tests::started(&dir);
        assert!(ensure_on(&task.state().unwrap(), "a slice check").is_err());
        set_enabled(&task, true).unwrap();
        assert!(ensure_on(&task.state().unwrap(), "a slice check").is_ok());
        task.transaction(|tx| {
            record(&mut tx.state, Kind::Revision, decision("7"), 10);
            Ok(())
        })
        .unwrap();
        set_enabled(&task, false).unwrap();
        let state = task.state().unwrap();
        assert!(!state.leader_approves);
        assert_eq!(to_check(&state).len(), 1);
        assert!(always_asks("open_prs", None, false));
        assert!(always_asks(
            "application_workflow",
            Some("provision_roles"),
            false
        ));
        assert!(always_asks(
            "application_workflow",
            Some("runner_configure"),
            true
        ));
        assert!(!always_asks(
            "application_workflow",
            Some("preview_start"),
            false
        ));
    }
}
