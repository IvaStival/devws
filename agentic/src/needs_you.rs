//! What waits for the user, for the devws page: the slices to start or
//! check, images to approve, the leader's question, a plan revision only they
//! may approve, the leader's calls waiting for their permission and agents
//! waiting or gone. The board's NEEDS YOU reads the same sources
//! (`board_view::overview`). It also turns what the user writes about one of
//! them into a message to the leader (`leader::tell`).

use crate::board::{Approval, PermissionRow};
use crate::leader::About;
use crate::references::ReferenceSet;
use crate::slices::{Card, CardKind};
use crate::state::State;
use crate::task::Task;
use crate::web_team::Member;
use anyhow::{Context, Result, bail};

/// One thing waiting for the user, with what the page shows of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    /// Says what the user's answer is about (`About::from_id`), or names the
    /// slice or image set it answers.
    pub id: String,
    pub title: String,
    /// When it started waiting, when that is known.
    pub since: Option<u64>,
    pub detail: Detail,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Detail {
    Slice(Card),
    Images(ReferenceSet),
    /// The leader's question, in its words.
    Question(String),
    Approval(Approval),
    Permission(PermissionRow),
    /// An agent waiting for the user, or gone: its role, state and step.
    Agent {
        role: String,
        state: String,
        step: Option<String>,
    },
}

impl Detail {
    /// Its kind, as the page labels it.
    pub fn kind(&self) -> &'static str {
        match self {
            Detail::Slice(_) => "Slice",
            Detail::Images(_) => "Images",
            Detail::Question(_) => "Question",
            Detail::Approval(_) => "Approval",
            Detail::Permission(_) => "Permission",
            Detail::Agent { .. } => "Agent",
        }
    }
}

/// What the task has waiting for the user now, in the board's order.
pub fn items(task: &Task, state: &State, members: &[Member]) -> Result<Vec<Item>> {
    let question = crate::board::leader_question_entry(&task.log_lines()?, state.leader_wait);
    Ok(collect(
        crate::slices::cards(state),
        crate::references::waiting(state)
            .into_iter()
            .cloned()
            .collect(),
        question.map(|entry| (entry.text, entry.at)),
        crate::board::approval(state),
        crate::board::pending_permissions(state),
        members,
    ))
}

/// The agents' states that need the user (`web_team::members`): the leader's
/// own wait is its question, listed on its own.
const AGENT_STATES: [&str; 3] = ["waiting", "closed", "lost"];

fn collect(
    slices: Vec<Card>,
    images: Vec<ReferenceSet>,
    question: Option<(String, u64)>,
    approval: Option<Approval>,
    permissions: Vec<PermissionRow>,
    members: &[Member],
) -> Vec<Item> {
    let mut items: Vec<Item> = slices
        .into_iter()
        .map(|card| Item {
            id: format!("slice:{}", card.id),
            title: format!(
                "{} · {} — {}",
                card.id,
                card.title,
                match card.kind {
                    CardKind::Start => "is next: how do you want to start it?",
                    CardKind::Questions(_) => "the leader's questions wait in its pane",
                    CardKind::Check => "waits for your check",
                }
            ),
            since: None,
            detail: Detail::Slice(card),
        })
        .collect();
    items.extend(images.into_iter().map(|set| Item {
        id: format!("images:{}", set.step),
        title: format!(
            "{} to approve for {}",
            crate::references::images(set.items.len()),
            set.step
        ),
        since: None,
        detail: Detail::Images(set),
    }));
    if let Some((text, at)) = question {
        items.push(Item {
            id: "leader-asks".into(),
            title: format!(
                "The leader asks: {}",
                text.lines().next().unwrap_or_default()
            ),
            since: Some(at),
            detail: Detail::Question(text),
        });
    }
    if let Some(approval) = approval {
        items.push(Item {
            id: format!("approval:{}", approval.revision),
            title: format!(
                "Plan revision {} waits for your yes or no ({} changes)",
                approval.revision,
                approval.changes.len()
            ),
            since: None,
            detail: Detail::Approval(approval),
        });
    }
    items.extend(permissions.into_iter().map(|permission| Item {
        id: format!("permission:{}", permission.id),
        title: permission.title.clone(),
        since: permission.asked_at,
        detail: Detail::Permission(permission),
    }));
    items.extend(
        members
            .iter()
            .filter(|member| member.id != crate::state::LEADER)
            .filter(|member| AGENT_STATES.contains(&member.state.as_str()))
            .map(|member| Item {
                id: format!("attention:{}", member.id),
                title: format!("{} ({}) is {}", member.id, member.role, member.state),
                since: None,
                detail: Detail::Agent {
                    role: member.role.clone(),
                    state: member.state.clone(),
                    step: member.step.clone(),
                },
            }),
    );
    items
}

/// What the user says to the leader about item `id` from the page: `choice`
/// is a button's answer (approve or reject a revision, allow or deny a
/// call), put first; `text` is their own words.
pub fn answer(task: &Task, id: &str, choice: Option<&str>, text: &str) -> Result<()> {
    let text = text.trim();
    let said = |choice: String| {
        if text.is_empty() {
            choice
        } else {
            format!("{choice} {text}")
        }
    };
    // A revision has no subject of its own in leader::tell: its number goes
    // in the words, as the user would say it in the leader's pane.
    if let Some(revision) = id.strip_prefix("approval:") {
        let words = match choice {
            Some("approve") => said(format!("Yes: I approve plan revision {revision}.")),
            Some("reject") => said(format!("No: I do not approve plan revision {revision}.")),
            None => format!("About plan revision {revision}: {text}"),
            Some(other) => bail!("unknown answer to a plan revision: {other}"),
        };
        return crate::leader::tell(task, &About::General, &words);
    }
    let about =
        About::from_id(id).with_context(|| format!("nothing to answer the leader about: {id}"))?;
    let words = match (&about, choice) {
        (About::Permission(permission), Some("allow")) => {
            said(format!("Allow {permission}: this exact call."))
        }
        (About::Permission(permission), Some("deny")) => said(format!("Deny {permission}.")),
        (_, None) => text.to_string(),
        (_, Some(other)) => bail!("unknown answer: {other}"),
    };
    crate::leader::tell(task, &about, &words)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::roles::Group;
    use crate::state::Effect;

    fn member(id: &str, state: &str) -> Member {
        Member {
            group: Group::Floor,
            id: id.into(),
            role: "hammer".into(),
            program: "claude".into(),
            model: None,
            state: state.into(),
            step: Some("S01-B01".into()),
        }
    }

    fn card() -> Card {
        Card {
            id: "SL1".into(),
            title: "Device list".into(),
            kind: CardKind::Check,
            open: vec![],
            steps: vec![],
            expect: vec!["the mock board is listed".into()],
            assumed: vec![],
            unverified: vec![],
        }
    }

    fn images() -> ReferenceSet {
        ReferenceSet {
            step: "FR-UI".into(),
            agent: "designer-1".into(),
            round: 1,
            status: crate::references::SetStatus::Waiting,
            items: vec![],
            comment: None,
            answered_at: None,
            withdrawn: None,
            direct: false,
            sheet: None,
            example: None,
        }
    }

    fn permission() -> PermissionRow {
        PermissionRow {
            id: "p7".into(),
            tool: "application_workflow".into(),
            effect: Effect::External,
            title: "Start a preview".into(),
            facts: vec!["Runs for 4 hours.".into()],
            asked_at: Some(50),
            arguments: "{\"action\":\"preview_start\"}".into(),
        }
    }

    #[test]
    fn every_kind_waiting_is_listed_once_in_the_boards_order() {
        let approval = Approval {
            revision: 248,
            why: "it changes the goal".into(),
            changes: vec!["goal".into(), "M02".into()],
        };
        let items = collect(
            vec![card()],
            vec![images()],
            Some(("Should the preview run on 3000?\nOr 4000?".into(), 90)),
            Some(approval),
            vec![permission()],
            &[
                member("leader", "waiting"),
                member("hammer-1", "working"),
                member("hammer-2", "waiting"),
                member("hammer-3", "closed"),
            ],
        );
        let listed: Vec<(&str, &str)> = items
            .iter()
            .map(|item| (item.detail.kind(), item.id.as_str()))
            .collect();
        assert_eq!(
            listed,
            [
                ("Slice", "slice:SL1"),
                ("Images", "images:FR-UI"),
                ("Question", "leader-asks"),
                ("Approval", "approval:248"),
                ("Permission", "permission:p7"),
                ("Agent", "attention:hammer-2"),
                ("Agent", "attention:hammer-3"),
            ],
            "a working agent waits for nothing; the leader's wait is its question"
        );
        assert_eq!(items[0].title, "SL1 · Device list — waits for your check");
        assert_eq!(
            items[2].title,
            "The leader asks: Should the preview run on 3000?"
        );
        assert_eq!(items[2].since, Some(90));
        assert_eq!(
            items[3].title,
            "Plan revision 248 waits for your yes or no (2 changes)"
        );
        assert_eq!(
            (items[4].title.as_str(), items[4].since),
            ("Start a preview", Some(50))
        );
        assert!(collect(vec![], vec![], None, None, vec![], &[]).is_empty());
    }

    fn leader_messages(task: &Task) -> Vec<String> {
        task.state()
            .unwrap()
            .queue
            .iter()
            .filter(|message| message.to == crate::state::LEADER)
            .map(|message| message.text.clone())
            .collect()
    }

    #[test]
    fn what_the_user_writes_about_an_item_reaches_the_leader_with_its_subject() {
        let directory = tempfile::TempDir::new().unwrap();
        let (_home, _devws, task, _repo) = crate::board::tests::started(&directory);
        task.transaction(|tx| {
            tx.state.permissions.push(crate::state::PermissionRequest {
                id: "p7".into(),
                tool: "application_workflow".into(),
                arguments: serde_json::json!({"action": "preview_start"}),
                effect: Effect::External,
                status: crate::state::PermissionStatus::Pending,
                asked_at: None,
            });
            Ok(())
        })
        .unwrap();

        answer(&task, "permission:p7", Some("allow"), "ports 13000 only").unwrap();
        answer(&task, "approval:248", Some("reject"), "").unwrap();
        answer(&task, "approval:248", None, "why does M02 move?").unwrap();
        answer(&task, "leader-asks", None, "use 4000\nand keep 3000 free").unwrap();
        let said = leader_messages(&task);
        assert!(
            said[0].contains("permission p7")
                && said[0].ends_with("Allow p7: this exact call. ports 13000 only"),
            "{said:?}"
        );
        assert_eq!(
            said[1],
            "The user says: No: I do not approve plan revision 248."
        );
        assert_eq!(
            said[2],
            "The user says: About plan revision 248: why does M02 move?"
        );
        assert_eq!(said[3], "The user says: use 4000\nand keep 3000 free");

        for (id, choice, text) in [
            ("leader-asks", None, "  "),
            ("slice:SL1", None, "hello"),
            ("permission:p7", Some("maybe"), "x"),
            ("approval:248", Some("maybe"), "x"),
        ] {
            assert!(
                answer(&task, id, choice, text).is_err(),
                "{id} {choice:?} {text:?} is refused"
            );
        }
    }
}
