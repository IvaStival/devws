//! What the Telegram service writes: each thing that needs the user as a
//! message with its buttons, the leader's words, a team's status. Texts are
//! Telegram HTML (`parse_mode: HTML`); the protocol is `telegram.rs`.

use crate::needs_you::{Detail, Item};
use crate::slices::CardKind;

/// Telegram refuses a message over 4096 characters.
pub const MAX_TEXT: usize = 4096;

/// A button's answer, kept behind a short key in the button itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Choice {
    Go,
    Grill,
    /// Asks the user for their words, then starts the slice with them.
    Note,
    Yes,
    /// Asks the user what to change.
    Change,
    /// Asks "sure?" first: a No reverts the slice.
    No,
    NoSure,
    Shots,
    Approve,
    Reject,
    Allow,
    Deny,
    /// Takes a "sure?" back: the item's buttons again.
    Back,
    /// A design round: asks which tries the user takes, by letter.
    Take,
    /// A design round: asks what the next round should change.
    Again,
    /// A design round's tries, each as a photo.
    Tries,
}

impl Choice {
    /// What the edited message says the user chose.
    pub fn said(self) -> &'static str {
        match self {
            Choice::Go => "Go",
            Choice::Grill => "Grill me",
            Choice::Note => "Started with your note",
            Choice::Yes => "Yes",
            Choice::Change => "Change",
            Choice::No | Choice::NoSure => "No: reverted",
            Choice::Shots => "Screenshots sent",
            Choice::Approve => "Approved",
            Choice::Reject => "Not approved",
            Choice::Allow => "Allowed",
            Choice::Deny => "Denied",
            Choice::Back => "Kept",
            Choice::Take => "Taken",
            Choice::Again => "Another round",
            Choice::Tries => "Tries sent",
        }
    }

    /// It needs the user's words before it is done.
    pub fn asks_words(self) -> bool {
        matches!(
            self,
            Choice::Note | Choice::Change | Choice::Take | Choice::Again
        )
    }
}

/// Escapes text for Telegram's HTML.
pub fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Cuts a message to what Telegram takes, on a character boundary.
pub fn fit(text: &str) -> String {
    if text.chars().count() <= MAX_TEXT {
        return text.to_string();
    }
    let mut cut: String = text.chars().take(MAX_TEXT - 2).collect();
    cut.push_str(" …");
    cut
}

fn list(title: &str, lines: &[String]) -> String {
    if lines.is_empty() {
        return String::new();
    }
    let lines: String = lines
        .iter()
        .map(|line| format!("\n• {}", escape(line)))
        .collect();
    format!("\n\n<b>{title}</b>{lines}")
}

/// An item's message: what it is, whole, and how to answer.
pub fn item_text(item: &Item) -> String {
    let body = match &item.detail {
        Detail::Slice(card) => {
            let (headline, how) = match &card.kind {
                CardKind::Start => (
                    "is ready to start",
                    "Go: the leader goes on its recommendations. Grill me: it asks its questions first. Add a note: reply with it.",
                ),
                CardKind::Check => (
                    "needs your check",
                    "The file above is its whole document: what the team made, where it is, how to test it and what nobody verified. Yes: what builds on it may start. Change: reply with what to change. No: it is reverted and starts again.",
                ),
                CardKind::Questions(_) => (
                    "is being grilled",
                    "The leader asks its questions: reply here to answer.",
                ),
            };
            format!(
                "⚠ <b>Slice {} · {}</b> {headline}{}{}{}{}{}\n\n<i>{how}</i>",
                escape(&card.id),
                escape(&card.title),
                list("Open", &card.open),
                list("Do", &card.steps),
                list("Expect", &card.expect),
                list("The leader assumed", &card.assumed),
                list("Not verified by the checks", &card.unverified),
            )
        }
        Detail::Images(set) if set.direct => {
            let tries: Vec<String> = set
                .items
                .iter()
                .map(|item| format!("<b>{}</b> {}", escape(&item.id), escape(&item.note)))
                .collect();
            format!(
                "🎨 <b>Round {} for {}</b>, by {}\n\n{}\n\n<i>Reply with what you think (keep B and E, try more…): the designer starts the next round. ✅ Take… when one is it.</i>",
                set.round,
                escape(&set.step),
                escape(&set.agent),
                tries.join("\n"),
            )
        }
        Detail::Images(set) => format!(
            "⚠ <b>Images to approve</b> for {} (round {}, by {})\n\n<i>Review them on the devws page; or reply here with a note for the leader.</i>",
            escape(&set.step),
            set.round,
            escape(&set.agent),
        ),
        Detail::Question(question) => format!(
            "❓ <b>The leader asks</b>\n\n{}\n\n<i>Reply to this message to answer.</i>",
            escape(question)
        ),
        Detail::Approval(approval) => format!(
            "⚠ <b>Plan revision {} needs your approval</b>\n\n{}{}\n\n<i>Approve or not; or reply with your words.</i>",
            approval.revision,
            escape(&approval.why),
            list("Changes", &approval.changes),
        ),
        Detail::Permission(permission) => format!(
            "🔐 <b>Permission {}</b>: {} ({:?})\n\n<code>{}</code>\n\n<i>Allow runs this exact call once.</i>",
            escape(&permission.id),
            escape(&permission.tool),
            permission.effect,
            escape(&permission.arguments),
        ),
        Detail::Agent { role, state, step } => format!(
            "● <b>{}</b> ({}) {}{}\n\n<i>Reply with words for the leader about it.</i>",
            escape(item.id.split_once(':').map_or(&item.id, |(_, id)| id)),
            escape(role),
            escape(state),
            step.as_deref()
                .map(|step| format!(" on {}", escape(step)))
                .unwrap_or_default(),
        ),
    };
    fit(&body)
}

/// An item's buttons, in rows.
pub fn buttons(item: &Item) -> Vec<Vec<(&'static str, Choice)>> {
    match &item.detail {
        Detail::Slice(card) => match card.kind {
            CardKind::Start => vec![vec![
                ("▶ Go", Choice::Go),
                ("❓ Grill me", Choice::Grill),
                ("✏ Add a note", Choice::Note),
            ]],
            CardKind::Check => vec![
                vec![
                    ("✅ Yes", Choice::Yes),
                    ("✏ Change", Choice::Change),
                    ("❌ No", Choice::No),
                ],
                vec![("📷 Screenshots", Choice::Shots)],
            ],
            CardKind::Questions(_) => vec![],
        },
        Detail::Approval(_) => vec![vec![
            ("✅ Approve", Choice::Approve),
            ("✖ Don't approve", Choice::Reject),
        ]],
        Detail::Permission(_) => vec![vec![("✅ Allow", Choice::Allow), ("✖ Deny", Choice::Deny)]],
        Detail::Images(set) if set.direct => vec![
            vec![
                ("✅ Take…", Choice::Take),
                ("🔁 Another round…", Choice::Again),
            ],
            vec![("📷 Each try", Choice::Tries)],
        ],
        Detail::Images(_) | Detail::Question(_) | Detail::Agent { .. } => vec![],
    }
}

/// The message once answered or gone: its text, and what happened.
pub fn settled(text: &str, outcome: &str) -> String {
    fit(&format!("{text}\n\n<b>→ {}</b>", escape(outcome)))
}

/// What the leader told the user (`tell_user`).
pub fn leader_says(text: &str) -> String {
    fit(&format!("🗣 <b>Leader</b>\n\n{}", escape(text)))
}

/// One team's line in `/status`, or its detail inside its topic, from
/// `status::summary`.
pub fn status(task: &str, running: bool, summary: &serde_json::Value, detail: bool) -> String {
    let steps = summary["steps"].as_array().cloned().unwrap_or_default();
    let done = steps
        .iter()
        .filter(|step| matches!(step["status"].as_str(), Some("accepted" | "closed")))
        .count()
        + summary["finished_steps"].as_u64().unwrap_or(0) as usize;
    let total = steps.len() + summary["finished_steps"].as_u64().unwrap_or(0) as usize;
    let agents = summary["agents"].as_array().cloned().unwrap_or_default();
    let working: Vec<String> = agents
        .iter()
        .filter(|agent| agent["state"] == "working")
        .map(|agent| {
            let order = agent["order"]["step"]
                .as_str()
                .or_else(|| agent["step"].as_str())
                .map(|step| format!(" on {step}"))
                .unwrap_or_default();
            format!("{}{order}", agent["id"].as_str().unwrap_or("?"))
        })
        .collect();
    let mark = if running { "▶" } else { "⏸" };
    let mut text = format!(
        "{mark} <b>{}</b> · {} · {done}/{total} steps · {} working",
        escape(task),
        if running { "running" } else { "stopped" },
        working.len()
    );
    if detail {
        if let Some(phase) = summary["phase"].as_str() {
            text.push_str(&format!("\nPhase: {}", escape(phase)));
        }
        for agent in &working {
            text.push_str(&format!("\n• {}", escape(agent)));
        }
        let open: Vec<String> = steps
            .iter()
            .filter(|step| !matches!(step["status"].as_str(), Some("accepted" | "closed")))
            .take(10)
            .map(|step| {
                format!(
                    "{} {} ({})",
                    step["id"].as_str().unwrap_or("?"),
                    step["title"].as_str().unwrap_or(""),
                    step["status"].as_str().unwrap_or("?")
                )
            })
            .collect();
        text.push_str(&list("Open steps", &open));
    }
    fit(&text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::{Approval, PermissionRow};
    use crate::slices::Card;

    fn item(id: &str, detail: Detail) -> Item {
        Item {
            id: id.into(),
            title: String::new(),
            since: None,
            detail,
        }
    }

    fn card(kind: CardKind) -> Card {
        Card {
            id: "SL2".into(),
            title: "Endpoint <filter>".into(),
            kind,
            open: vec![],
            steps: vec!["Pick an endpoint".into()],
            expect: vec!["only its events".into()],
            assumed: vec![],
            unverified: vec!["Safari".into()],
        }
    }

    #[test]
    fn each_kind_reads_whole_and_gets_its_buttons() {
        let check = item("slice:SL2", Detail::Slice(card(CardKind::Check)));
        let text = item_text(&check);
        assert!(
            text.contains("Slice SL2 · Endpoint &lt;filter&gt;</b> needs your check"),
            "{text}"
        );
        assert!(
            text.contains("• only its events") && text.contains("• Safari"),
            "{text}"
        );
        let choices: Vec<Choice> = buttons(&check)
            .concat()
            .into_iter()
            .map(|(_, choice)| choice)
            .collect();
        assert_eq!(
            choices,
            [Choice::Yes, Choice::Change, Choice::No, Choice::Shots]
        );

        let start = item("slice:SL2", Detail::Slice(card(CardKind::Start)));
        assert_eq!(buttons(&start)[0].len(), 3);

        let permission = item(
            "permission:p7",
            Detail::Permission(PermissionRow {
                id: "p7".into(),
                tool: "application_workflow".into(),
                effect: crate::state::Effect::External,
                arguments: "{\"action\":\"preview_start\"}".into(),
            }),
        );
        assert!(item_text(&permission).contains("<code>{\"action\":\"preview_start\"}</code>"));
        assert_eq!(buttons(&permission)[0][0].1, Choice::Allow);

        let approval = item(
            "approval:248",
            Detail::Approval(Approval {
                revision: 248,
                why: "it changes the goal".into(),
                changes: vec!["goal: desktop app".into()],
            }),
        );
        assert!(item_text(&approval).contains("Plan revision 248"));
        assert_eq!(buttons(&approval)[0][1].1, Choice::Reject);

        let question = item("leader-asks", Detail::Question("Port 3000 or 8080?".into()));
        assert!(item_text(&question).contains("Reply to this message"));
        assert!(
            buttons(&question).is_empty(),
            "a question is answered by a reply"
        );
    }

    #[test]
    fn long_texts_are_cut_to_what_telegram_takes() {
        let long = "é".repeat(MAX_TEXT + 50);
        let cut = fit(&long);
        assert_eq!(cut.chars().count(), MAX_TEXT);
        assert!(cut.ends_with(" …"));
        assert_eq!(fit("short"), "short");
        assert!(leader_says("a < b").contains("a &lt; b"));
    }
}
