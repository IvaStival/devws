//! The devws page's "Needs you": everything waiting for the user
//! (`needs_you::items`) as one list, newest last. A row opens its dialog:
//! the whole item, a field for the user's words and its answers. What they
//! write goes to the leader (`POST tell`); slices keep their own answers
//! (`web_slices`), images their carousel.

use crate::http::{Request, Response, escape, form_fields};
use crate::needs_you::{Detail, Item};
use crate::slices::CardKind;
use crate::task::Task;
use std::collections::BTreeMap;

/// The files a slice's card names, by its id: links in its dialog
/// (`code_access::committed_paths`).
pub type SliceFiles = BTreeMap<String, Vec<String>>;

/// The section, first on the team page: its rows, then their dialogs.
pub fn section(base: &str, items: &[Item], files: &SliceFiles) -> String {
    if items.is_empty() {
        return crate::web_team::section(
            "Needs you",
            None,
            "",
            "<div class=\"card\"><p class=\"empty\">Nothing needs you right now.</p></div>",
        );
    }
    let rows: String = items
        .iter()
        .enumerate()
        .map(|(index, item)| row(index, item))
        .collect();
    let dialogs: String = items
        .iter()
        .enumerate()
        .map(|(index, item)| dialog(base, index, item, files))
        .collect();
    crate::web_team::section(
        "Needs you",
        Some(items.len()),
        "Click one to see it whole and answer.",
        &format!("<ul class=\"needs\">{rows}</ul>{dialogs}"),
    )
}

/// What waits, in the amber flag on its row, and the row's button: a
/// slice to check "Needs your review" / "Review slice".
fn flag(item: &Item) -> (String, &'static str) {
    match &item.detail {
        Detail::Slice(card) => match card.kind {
            CardKind::Check => ("Needs your review".into(), "Review slice"),
            CardKind::Start => ("Ready to start".into(), "Start slice"),
            CardKind::Questions(_) => ("Grilling".into(), "Open"),
        },
        Detail::Images(_) => ("Images to approve".into(), "Review images"),
        Detail::Question(_) => ("The leader asks".into(), "Answer"),
        Detail::Approval(_) => ("Needs your approval".into(), "Review"),
        Detail::Permission(_) => ("Needs your permission".into(), "Review"),
        Detail::Agent { state, .. } => (format!("Agent {state}"), "Open"),
    }
}

/// The short id the row and dialog name: a slice's, the step of images, or
/// the item's own after its kind (`permission:p7` is `p7`).
fn short_id(item: &Item) -> &str {
    match &item.detail {
        Detail::Slice(card) => &card.id,
        Detail::Images(set) => &set.step,
        _ => item
            .id
            .split_once(':')
            .map_or(item.id.as_str(), |(_, id)| id),
    }
}

/// The warning triangle on each row.
const WARNING: &str = "<svg width=\"20\" height=\"20\" viewBox=\"0 0 24 24\" aria-hidden=\"true\" focusable=\"false\"><path d=\"M12 3 2 21h20L12 3Z\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"1.8\" stroke-linejoin=\"round\"/><path d=\"M12 10v5M12 17.6v.4\" stroke=\"currentColor\" stroke-width=\"1.8\" stroke-linecap=\"round\"/></svg>";

/// "12 min ago", "3 h ago", "2 d ago"; empty when unknown.
fn waited(since: Option<u64>) -> String {
    let Some(since) = since else {
        return String::new();
    };
    let minutes = crate::log::now().saturating_sub(since) / 60;
    match minutes {
        0 => "just now".into(),
        1..=59 => format!("{minutes} min ago"),
        60..=1439 => format!("{} h ago", minutes / 60),
        _ => format!("{} d ago", minutes / 1440),
    }
}

fn row(index: usize, item: &Item) -> String {
    let (label, action) = flag(item);
    let since = waited(item.since);
    let since = if since.is_empty() {
        String::new()
    } else {
        format!(" · {since}")
    };
    format!(
        "<li><button type=\"button\" class=\"need\" data-dialog=\"need-{index}\"><span class=\"need-flag\">{WARNING}{label}</span><span class=\"sep\"></span><span class=\"need-what\"><span class=\"need-title\">{title}</span><span class=\"meta\">{id} · {kind}{since}</span></span><span class=\"button\">{action} →</span></button></li>",
        label = escape(&label),
        title = escape(&item.title),
        id = escape(short_id(item)),
        kind = item.detail.kind(),
    )
}

fn dialog(base: &str, index: usize, item: &Item, files: &SliceFiles) -> String {
    // The question is shown whole below: its first line again on top would
    // only repeat it.
    let title = match &item.detail {
        Detail::Question(_) => "The leader's question to you",
        Detail::Slice(card) => card.title.as_str(),
        _ => item.title.as_str(),
    };
    format!(
        "<dialog id=\"need-{index}\" class=\"sheet\" aria-labelledby=\"need-{index}-title\"><header><span class=\"dialog-kicker\"><b>{id}</b> · {kind} review</span><button type=\"button\" class=\"close\" data-close aria-label=\"Close\"><b>✕</b> Close</button></header><h2 class=\"dialog-title\" id=\"need-{index}-title\">{title}</h2><div class=\"sheet-body\">{body}</div></dialog>",
        id = escape(short_id(item)),
        kind = item.detail.kind(),
        title = escape(title),
        body = body(base, item, files),
    )
}

/// A dialog's content: the item whole, then what the user can answer.
fn body(base: &str, item: &Item, files: &SliceFiles) -> String {
    match &item.detail {
        Detail::Slice(card) => crate::web_slices::dialog_body(
            base,
            card,
            files.get(&card.id).map(Vec::as_slice).unwrap_or_default(),
        ),
        Detail::Images(set) => {
            let thumbs: String = set
                .items
                .iter()
                .filter(|reference| reference.kind.is_image())
                .map(|reference| {
                    format!(
                        "<img src=\"{}\" alt=\"{}\">",
                        crate::web_team::source(base, set, &reference.file),
                        escape(&reference.id)
                    )
                })
                .collect();
            format!(
                "<p class=\"lead\">Made by {by}. Nothing is planned until you approve them.</p><div class=\"thumbs\">{thumbs}</div><div class=\"actions\"><a class=\"button\" href=\"{base}review/{step}\">Review them, one by one →</a></div>",
                by = escape(&crate::web_team::made_by(set)),
                step = escape(&set.step),
            )
        }
        Detail::Question(text) => format!(
            "<p class=\"quote\">{}</p>{}",
            escape(text),
            tell_form(base, &item.id, "Your answer", &[])
        ),
        Detail::Approval(approval) => {
            let changes: String = approval
                .changes
                .iter()
                .map(|change| format!("<li>{}</li>", escape(change)))
                .collect();
            format!(
                "<h4>Why it needs you</h4><p>{why}</p><h4>What it changes</h4><ul>{changes}</ul>{form}",
                why = escape(&approval.why),
                form = tell_form(
                    base,
                    &item.id,
                    "Your words to the leader (optional with a choice)",
                    &[
                        ("reject", "Don't approve", "ghost"),
                        ("approve", "Approve", "primary")
                    ],
                ),
            )
        }
        Detail::Permission(permission) => format!(
            "<ul>{facts}</ul><p class=\"muted\">{answers}</p>{form}<details><summary>The exact call</summary><dl class=\"facts\"><dt>Tool</dt><dd class=\"mono\">{tool}</dd><dt>Effect</dt><dd>{effect}</dd><dt>Arguments</dt><dd><pre class=\"quote mono\">{arguments}</pre></dd></dl></details>",
            facts = permission
                .facts
                .iter()
                .map(|fact| format!("<li>{}</li>", escape(fact)))
                .collect::<String>(),
            answers = crate::permission_text::ANSWERS,
            tool = escape(&permission.tool),
            effect = escape(permission.effect.name()),
            arguments = escape(&permission.arguments),
            form = tell_form(
                base,
                &item.id,
                "Your words to the leader (optional with a choice)",
                &[("deny", "Deny", "ghost"), ("allow", "Allow", "primary")],
            ),
        ),
        Detail::Agent { role, state, step } => format!(
            "<dl class=\"facts\"><dt>Role</dt><dd>{role}</dd><dt>State</dt><dd>{state}</dd><dt>Step</dt><dd class=\"mono\">{step}</dd></dl>{form}",
            role = escape(role),
            state = crate::web_design::state_pill(state),
            step = escape(step.as_deref().unwrap_or("—")),
            form = tell_form(base, &item.id, "Your message to the leader about it", &[]),
        ),
    }
}

/// A field for the user's words to the leader about `id`, with `choices`
/// (value, label, style) sent along, and Send for the words alone.
fn tell_form(base: &str, id: &str, label: &str, choices: &[(&str, &str, &str)]) -> String {
    let field = format!("text-{}", id.replace(':', "-"));
    let buttons: String = choices
        .iter()
        .map(|(value, text, style)| {
            format!(
                "<button class=\"button {style}\" name=\"choice\" value=\"{value}\">{text}</button>"
            )
        })
        .collect();
    let send = if choices.is_empty() {
        "<button class=\"button primary\">Send to the leader</button>"
    } else {
        "<button class=\"button ghost\">Send only my words</button>"
    };
    format!(
        "<form method=\"post\" action=\"{base}tell\"><input type=\"hidden\" name=\"about\" value=\"{about}\"><label for=\"{field}\">{label}</label><textarea id=\"{field}\" name=\"text\" placeholder=\"Write here; several lines are fine\"></textarea><div class=\"actions\">{send}{buttons}</div></form>",
        about = escape(id),
        field = escape(&field),
    )
}

/// `POST tell`: the user's words, and a choice, about an item.
pub fn respond(task: &Task, base: &str, rest: &[&str], request: &Request) -> Option<Response> {
    let ("POST", ["tell"]) = (request.method.as_str(), rest) else {
        return None;
    };
    let form = form_fields(&request.body);
    let about = form.get("about").cloned().unwrap_or_default();
    let choice = form
        .get("choice")
        .map(String::as_str)
        .filter(|choice| !choice.is_empty());
    let text = form.get("text").map(String::as_str).unwrap_or_default();
    Some(match crate::needs_you::answer(task, &about, choice, text) {
        Ok(()) => Response::back_to(format!("{base}?told={about}")),
        Err(error) => Response::page(400, escape(&format!("{error:#}"))),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::{Approval, PermissionRow};
    use crate::slices::{Card, CardKind};

    fn item(id: &str, title: &str, detail: Detail) -> Item {
        Item {
            id: id.into(),
            title: title.into(),
            since: None,
            detail,
        }
    }

    #[test]
    fn each_thing_waiting_is_a_row_that_opens_its_dialog_with_a_field_to_answer() {
        let items = vec![
            item(
                "slice:SL1",
                "SL1 · Device <list>",
                Detail::Slice(Card {
                    id: "SL1".into(),
                    title: "Device list".into(),
                    kind: CardKind::Check,
                    open: vec![],
                    steps: vec!["Click Fit".into()],
                    expect: vec![],
                    assumed: vec![],
                    unverified: vec![],
                }),
            ),
            Item {
                since: Some(crate::log::now() - 12 * 60),
                ..item(
                    "leader-asks",
                    "The leader asks: port?",
                    Detail::Question("Which port?\nIt matters".into()),
                )
            },
            item(
                "approval:248",
                "Plan revision 248",
                Detail::Approval(Approval {
                    revision: 248,
                    why: "it changes the goal".into(),
                    changes: vec!["goal".into()],
                }),
            ),
            item(
                "permission:p7",
                "Start a preview",
                Detail::Permission(PermissionRow {
                    id: "p7".into(),
                    tool: "application_workflow".into(),
                    effect: crate::state::Effect::External,
                    title: "Start a preview".into(),
                    facts: vec!["Runs for 4 hours.".into()],
                    asked_at: None,
                    arguments: "{\"action\":\"preview_start\"}".into(),
                }),
            ),
        ];
        let html = section("/team/t/", &items, &SliceFiles::new());
        assert_eq!(
            html.matches("<button type=\"button\" class=\"need\"")
                .count(),
            4
        );
        assert_eq!(html.matches("<dialog id=\"need-").count(), 4);
        assert!(html.contains("data-dialog=\"need-0\"") && html.contains("id=\"need-3\""));
        assert!(
            html.contains("SL1 · Device &lt;list&gt;"),
            "escaped: {html}"
        );
        for (label, action) in [
            ("Needs your review", "Review slice →"),
            ("The leader asks", "Answer →"),
            ("Needs your approval", "Review →"),
            ("Needs your permission", "Review →"),
        ] {
            assert!(
                html.contains(&format!("{label}</span>")) && html.contains(action),
                "{label}: {html}"
            );
        }
        assert!(
            html.contains("SL1 · Slice"),
            "its id and kind under the title"
        );
        assert!(html.contains("<b>SL1</b> · Slice review"));
        assert!(html.contains("p7 · Permission"));
        assert!(html.contains("12 min ago"));
        assert!(html.contains("action=\"/team/t/slice/SL1/verdict\""));
        assert!(html.contains("Which port?\nIt matters"));
        assert!(html.contains("name=\"about\" value=\"permission:p7\""));
        assert!(html.contains("value=\"allow\">Allow"));
        assert!(html.contains("value=\"approve\">Approve"));
        assert_eq!(
            html.matches("<textarea").count(),
            4,
            "every dialog has a field for the user's words"
        );

        let empty = section("/team/t/", &[], &SliceFiles::new());
        assert!(empty.contains("Nothing needs you right now."));
    }

    #[test]
    fn the_page_sends_what_the_user_wrote_to_the_leader() {
        let directory = tempfile::TempDir::new().unwrap();
        let (_home, _devws, task, _repo) = crate::board::tests::started(&directory);
        let post = |body: &str| {
            let request = Request {
                method: "POST".into(),
                path: "/team/t/tell".into(),
                content_type: "application/x-www-form-urlencoded".into(),
                body: body.as_bytes().to_vec(),
            };
            respond(&task, "/team/t/", &["tell"], &request).expect("the tell route")
        };
        let sent = post("about=leader-asks&text=use+4000%0Aand+keep+3000&choice=");
        assert_eq!(sent.status, 303);
        assert!(
            task.state()
                .unwrap()
                .queue
                .iter()
                .any(|message| message.text == "The user says: use 4000\nand keep 3000"),
            "the words go as written, lines too"
        );
        assert_eq!(post("about=leader-asks&text=+").status, 400);
        assert_eq!(post("about=slice%3ASL1&text=x").status, 400);
    }
}
