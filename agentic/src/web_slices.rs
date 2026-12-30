//! The devws page's slices: the ones waiting for the user, to start (Grill
//! me, Add a note, Go) or to check (Yes, Change, No), answered from the
//! browser as on the board, in their dialog under Needs you (`web_needs`).
use crate::http::{Request, Response, escape, form_fields};
use crate::slices::{self, Card, CardKind, Choice, Verdict};
use crate::task::Task;

fn list(title: &str, lines: &[String], base: &str, files: &[String]) -> String {
    if lines.is_empty() {
        return String::new();
    }
    let items: String = lines
        .iter()
        .map(|line| format!("<li>{}</li>", linked(line, base, files)))
        .collect();
    format!("<h4>{}</h4><ul>{items}</ul>", escape(title))
}

/// A file's page, in a new tab: the user reads it formatted there.
fn file_link(base: &str, path: &str) -> String {
    format!(
        "<a href=\"{}\" target=\"_blank\" rel=\"noopener\">{}</a>",
        escape(&crate::web_files::link(base, path)),
        escape(path)
    )
}

/// `text`, escaped, with each mention of one of `files` a link to it. A
/// mention stands alone: `README.md` inside `docs/README.md` is not one.
fn linked(text: &str, base: &str, files: &[String]) -> String {
    let is_path = |character: char| character.is_ascii_alphanumeric() || "._/-".contains(character);
    let mut html = String::new();
    let mut rest = text;
    'scan: while !rest.is_empty() {
        for file in files {
            if let Some(after) = rest.strip_prefix(file.as_str()) {
                let starts_alone = !html.ends_with(is_path);
                // A sentence's full stop may follow it; more of a path may not.
                let continues = after
                    .strip_prefix('.')
                    .unwrap_or(after)
                    .starts_with(is_path);
                let ends_alone = !continues;
                if starts_alone && ends_alone {
                    html.push_str(&file_link(base, file));
                    rest = after;
                    continue 'scan;
                }
            }
        }
        let next = rest.chars().next().unwrap_or_default();
        html.push_str(&escape(&next.to_string()));
        rest = &rest[next.len_utf8()..];
    }
    html
}

/// A slice's dialog on the devws page (`web_needs`): what the checks did
/// not cover as warnings, the files it names (each opens formatted,
/// `web_files`) beside its review checklist, what to open and expect, then
/// how to start it (Grill me, Add a note, Go) or the verdict (Yes, Change,
/// No), each with the user's words.
pub(crate) fn dialog_body(base: &str, card: &Card, files: &[String]) -> String {
    let id = escape(&card.id);
    let warnings: String = card
        .unverified
        .iter()
        .map(|line| format!("<p class=\"warning\">{}</p>", linked(line, base, files)))
        .collect();
    let named = if files.is_empty() {
        "<p class=\"muted\">No files named.</p>".to_string()
    } else {
        let links: String = files
            .iter()
            .map(|file| format!("<li>{}</li>", file_link(base, file)))
            .collect();
        format!("<ul class=\"files-box\">{links}</ul>")
    };
    let checklist = if card.steps.is_empty() {
        "<p class=\"muted\">No steps written.</p>".to_string()
    } else {
        let steps: String = card
            .steps
            .iter()
            .enumerate()
            .map(|(index, step)| {
                format!(
                    "<li><span class=\"n\">{}</span><span>{}</span></li>",
                    index + 1,
                    linked(step, base, files)
                )
            })
            .collect();
        format!("<ol class=\"checklist\">{steps}</ol>")
    };
    let check = format!(
        "{warnings}<div class=\"slice-columns\"><section><h4>Files</h4>{named}</section><span class=\"sep\"></span><section><h4>Review checklist</h4>{checklist}</section></div>{}{}{}",
        list("Open", &card.open, base, files),
        list("Expect", &card.expect, base, files),
        list(
            "The leader assumed (look at these)",
            &card.assumed,
            base,
            files
        ),
    );
    let action = match card.kind {
        CardKind::Start => format!(
            "<form method=\"post\" action=\"{base}slice/{id}/start\">\
             <label for=\"note-{id}\">How do you want to start it? Your note, for Add a note</label>\
             <textarea id=\"note-{id}\" name=\"note\" placeholder=\"What the team should know before it starts\"></textarea>\
             <div class=\"actions\"><button class=\"button ghost\" name=\"choice\" value=\"grill\">Grill me</button>\
             <button class=\"button ghost\" name=\"choice\" value=\"go\">Go on its recommendations</button>\
             <button class=\"button primary\" name=\"choice\" value=\"note\">Add a note</button></div></form>"
        ),
        CardKind::Questions(open) => format!(
            "<p class=\"lead\">You asked to be grilled: {open} of the leader's questions wait for your answer in its pane.</p>"
        ),
        CardKind::Check => format!(
            "<p><a class=\"button primary\" href=\"{}\">Open the full document →</a> what the team made, where it is, how to test it and what nobody verified</p>\
             <form method=\"post\" action=\"{base}slice/{id}/verdict\">\
             <label for=\"note-{id}\">What should change?</label>\
             <textarea id=\"note-{id}\" name=\"note\" placeholder=\"Its work passed its checks. If it is not right: what is wrong, and what you expected\"></textarea>\
             <div class=\"actions split\"><button class=\"button danger\" name=\"verdict\" value=\"no\" onclick=\"return confirm('Revert this slice and start it again?')\">No: revert it</button>\
             <button class=\"button ghost\" name=\"verdict\" value=\"change\">Change</button>\
             <button class=\"button primary\" name=\"verdict\" value=\"yes\">Yes</button></div></form>",
            escape(&check_link(base, &card.id))
        ),
    };
    format!("{check}{action}")
}

/// A slice's whole check document (`check_doc`), with the verdict at its
/// foot: what the team made, where, how to test it and what nobody verified.
fn check_page(task: &Task, base: &str, id: &str) -> Response {
    let Ok(state) = task.state() else {
        return Response::page(500, escape("the team's state could not be read"));
    };
    let Some(card) = slices::cards(&state)
        .into_iter()
        .find(|card| card.id == id && card.kind == CardKind::Check)
    else {
        return Response::not_found();
    };
    let document = match crate::check_doc::assemble(task, &state, id) {
        Ok(document) => document,
        Err(error) => return Response::page(500, escape(&format!("{error:#}"))),
    };
    let team = task.config().map(|config| config.id).unwrap_or_default();
    let form = format!(
        "<form method=\"post\" action=\"{base}slice/{id}/verdict\">\
         <label for=\"note-{id}\">What should change?</label>\
         <textarea id=\"note-{id}\" name=\"note\" placeholder=\"If it is not right: what is wrong, and what you expected\"></textarea>\
         <div class=\"actions split\"><button class=\"button danger\" name=\"verdict\" value=\"no\" onclick=\"return confirm('Revert this slice and start it again?')\">No: revert it</button>\
         <button class=\"button ghost\" name=\"verdict\" value=\"change\">Change</button>\
         <button class=\"button primary\" name=\"verdict\" value=\"yes\">Yes</button></div></form>",
        id = escape(&card.id)
    );
    let body = format!(
        "<main class=\"page\"><div class=\"card\"><article class=\"prose\">{}</article>{form}</div></main>",
        crate::check_doc::to_html(&document)
    );
    Response::page(
        200,
        crate::web_design::page(
            &format!("Check {id} · devws"),
            &[("Teams", Some("/")), (&team, Some(base)), (id, None)],
            &body,
            None,
        ),
    )
}

/// The link to slice `id`'s check document page.
pub fn check_link(base: &str, id: &str) -> String {
    format!("{base}check/{id}")
}

/// The slices' routes: `GET check/<id>`, `POST slice/<id>/start` and
/// `POST slice/<id>/verdict`.
pub fn respond(task: &Task, base: &str, rest: &[&str], request: &Request) -> Option<Response> {
    if let ("GET", ["check", id]) = (request.method.as_str(), rest) {
        return Some(check_page(task, base, id));
    }
    let ("POST", ["slice", id, what]) = (request.method.as_str(), rest) else {
        return None;
    };
    let form = form_fields(&request.body);
    let note = form
        .get("note")
        .cloned()
        .filter(|note| !note.trim().is_empty());
    let result = match (
        *what,
        form.get("choice").map(String::as_str),
        form.get("verdict").map(String::as_str),
    ) {
        ("start", Some("grill"), _) => slices::start(task, id, Choice::Grill, None),
        ("start", Some("note"), _) => slices::start(task, id, Choice::Note, note),
        ("start", Some("go"), _) => slices::start(task, id, Choice::Go, None),
        ("verdict", _, Some("yes")) => slices::verdict(task, id, Verdict::Yes, note),
        ("verdict", _, Some("change")) => slices::verdict(task, id, Verdict::Change, note),
        ("verdict", _, Some("no")) => slices::verdict(task, id, Verdict::No, note),
        _ => return Some(Response::page(400, escape("unknown slice answer"))),
    };
    Some(match result {
        Ok(()) => Response::back_to(format!("{base}?told=slice:{id}")),
        Err(error) => Response::page(400, escape(&format!("{error:#}"))),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn post(task: &Task, path: &str, body: &str) -> Response {
        let rest: Vec<&str> = path.split('/').collect();
        let request = Request {
            method: "POST".into(),
            path: format!("/team/t/{path}"),
            content_type: "application/x-www-form-urlencoded".into(),
            body: body.as_bytes().to_vec(),
        };
        respond(task, "/team/t/", &rest, &request).expect("a slice route")
    }

    #[test]
    fn the_page_answers_a_slice_like_the_board() {
        let directory = tempfile::TempDir::new().unwrap();
        let (_home, _devws, task, _repo) = crate::board::tests::started(&directory);
        let unknown = post(&task, "slice/M9/start", "choice=go");
        assert_eq!(unknown.status, 400, "an unknown slice is refused");
        let bad = post(&task, "slice/M9/start", "choice=maybe");
        assert_eq!(bad.status, 400);
        let get = Request {
            method: "GET".into(),
            path: "/team/t/".into(),
            content_type: String::new(),
            body: Vec::new(),
        };
        assert!(
            respond(&task, "/team/t/", &[""], &get).is_none(),
            "other pages pass through"
        );
    }

    fn get(task: &Task, path: &str) -> Response {
        let rest: Vec<&str> = path.split('/').collect();
        let request = Request {
            method: "GET".into(),
            path: format!("/team/t/{path}"),
            content_type: String::new(),
            body: Vec::new(),
        };
        respond(task, "/team/t/", &rest, &request).expect("a slice route")
    }

    #[test]
    fn a_slice_to_check_has_its_whole_document_on_its_own_page() {
        let directory = tempfile::TempDir::new().unwrap();
        let (_home, _devws, task, _repo) = crate::board::tests::started(&directory);
        task.transaction(|tx| {
            tx.state.application.milestones.insert(
                "M1".into(),
                crate::execution::Milestone {
                    title: "Log <in>".into(),
                    required: vec!["s1".into()],
                    slice: Some(crate::execution::Slice::default()),
                    ..Default::default()
                },
            );
            tx.state.slices.entry("M1".into()).or_default().card_at = Some(1);
            Ok(())
        })
        .unwrap();
        let page = get(&task, "check/M1");
        assert_eq!(page.status, 200);
        let html = String::from_utf8(page.body).unwrap();
        for heading in crate::check_doc::SECTIONS {
            assert!(
                html.contains(&format!("<h2>{heading}</h2>")),
                "{heading}: {html}"
            );
        }
        assert!(html.contains("Log &lt;in&gt;"), "escaped");
        assert!(
            html.contains("action=\"/team/t/slice/M1/verdict\""),
            "the verdict sits at its foot"
        );
        assert_eq!(
            get(&task, "check/M9").status,
            404,
            "only a slice waiting for its check"
        );

        let card = slices::cards(&task.state().unwrap()).remove(0);
        assert!(
            dialog_body("/team/t/", &card, &[]).contains("href=\"/team/t/check/M1\""),
            "Needs you links to it"
        );

        let answered = post(&task, "slice/M1/verdict", "verdict=yes");
        assert_eq!(
            answered.status,
            303,
            "{}",
            String::from_utf8_lossy(&answered.body)
        );
        assert_eq!(
            get(&task, "check/M1").status,
            404,
            "answered, it is off the list"
        );
    }

    #[test]
    fn a_card_shows_how_to_check_and_its_buttons() {
        let card = Card {
            id: "M01".into(),
            title: "Device list".into(),
            kind: CardKind::Check,
            open: vec!["apps/desktop/dev.sh".into()],
            steps: vec![],
            expect: vec!["The <mock> board is listed".into()],
            assumed: vec![],
            unverified: vec![],
        };
        let html = dialog_body("/team/t/", &card, &[]);
        assert!(
            html.contains("<li>The &lt;mock&gt; board is listed</li>"),
            "escaped: {html}"
        );
        assert!(
            html.contains("action=\"/team/t/slice/M01/verdict\"") && html.contains("<textarea"),
            "{html}"
        );
        assert!(html.contains("value=\"change\""));
        assert!(html.contains("No files named."));
    }

    #[test]
    fn a_check_card_numbers_its_steps_warns_what_was_not_verified_and_keeps_no_s_confirm() {
        let card = Card {
            id: "INSTALL".into(),
            title: "Install guide".into(),
            kind: CardKind::Check,
            open: vec![],
            steps: vec![
                "Check private network access".into(),
                "Verify <launchd>".into(),
            ],
            expect: vec![],
            assumed: vec![],
            unverified: vec!["The guide has not been run on macOS.".into()],
        };
        let html = dialog_body("/team/t/", &card, &[]);
        assert!(
            html.starts_with("<p class=\"warning\">The guide has not been run on macOS.</p>"),
            "{html}"
        );
        assert!(html.contains(
            "<ol class=\"checklist\"><li><span class=\"n\">1</span><span>Check private network access</span></li><li><span class=\"n\">2</span><span>Verify &lt;launchd&gt;</span></li></ol>"
        ), "{html}");
        assert!(html.contains("<label for=\"note-INSTALL\">What should change?</label>"));
        let no = html.find("value=\"no\"").unwrap();
        let change = html.find("value=\"change\"").unwrap();
        let yes = html.find("value=\"yes\"").unwrap();
        assert!(no < change && change < yes, "No on the left, Yes last");
        assert!(html.contains(
            "class=\"button danger\" name=\"verdict\" value=\"no\" onclick=\"return confirm("
        ));
        assert!(html.contains("class=\"button primary\" name=\"verdict\" value=\"yes\""));
    }

    #[test]
    fn the_files_a_card_names_open_from_its_dialog() {
        let card = Card {
            id: "INSTALL".into(),
            title: "Install guide".into(),
            kind: CardKind::Check,
            open: vec![
                "docs/11-install.md on the task branch, plus the new link in README.md.".into(),
            ],
            steps: vec!["Read docs/README.md and docs/11-install.md: <all> of it".into()],
            expect: vec![],
            assumed: vec![],
            unverified: vec![],
        };
        let files = ["docs/11-install.md".to_string(), "README.md".to_string()];
        let html = dialog_body("/team/t/", &card, &files);
        let link = |path: &str| {
            format!(
                "<a href=\"/team/t/file?path={}\" target=\"_blank\" rel=\"noopener\">{path}</a>",
                crate::http::encode(path)
            )
        };
        assert!(
            html.contains(&format!(
                "<h4>Files</h4><ul class=\"files-box\"><li>{}</li><li>{}</li></ul>",
                link("docs/11-install.md"),
                link("README.md")
            )),
            "{html}"
        );
        assert!(
            html.contains(&format!(
                "<li>{} on the task branch, plus the new link in {}.</li>",
                link("docs/11-install.md"),
                link("README.md")
            )),
            "{html}"
        );
        assert!(
            html.contains(&format!(
                "<span>Read docs/README.md and {}: &lt;all&gt; of it</span></li>",
                link("docs/11-install.md")
            )),
            "docs/README.md is another file: {html}"
        );
    }
}
