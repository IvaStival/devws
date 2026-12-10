//! Previews on the devws page: the sets of screenshots the team published,
//! on the team page, and a carousel to look at a set one image at a time
//! and send notes on it. Nothing here asks for an answer.

use crate::http::{MOCKUP_POLICY, Request, Response, escape, form_fields};
use crate::previews::{self, PreviewSet};
use crate::state::State;
use crate::task::Task;
use anyhow::Result;
use std::collections::BTreeMap;

/// The most sets the team page shows open; older ones are folded.
const SHOWN: usize = 10;

/// The carousel's script: moving between images, zoom, and the notes'
/// summary before sending.
pub const PREVIEWS_SCRIPT: &str = r##"const slides = [...document.querySelectorAll(".slide")];
const dots = [...document.querySelectorAll(".dots button")];
const count = document.getElementById("count");
const zoom = document.getElementById("zoom");
const images = slides.length - 1;
let at = 0;
const noted = (index) => slides[index].querySelector("textarea").value.trim() !== "";
function summarize() {
  const list = document.getElementById("summary");
  list.replaceChildren();
  slides.slice(0, images).forEach((slide, index) => {
    if (!noted(index)) return;
    const item = document.createElement("li");
    const link = document.createElement("a");
    link.href = "#";
    link.textContent = slide.dataset.id;
    link.addEventListener("click", (event) => { event.preventDefault(); show(index); });
    const words = document.createElement("span");
    words.textContent = slide.querySelector("textarea").value.trim();
    item.append(link, words);
    list.append(item);
  });
  if (!list.children.length) {
    const item = document.createElement("li");
    item.className = "muted";
    item.textContent = "No note on an image yet.";
    list.append(item);
  }
}
function show(index) {
  at = Math.max(0, Math.min(slides.length - 1, index));
  slides.forEach((slide, number) => { slide.hidden = number !== at; });
  dots.forEach((dot, number) => {
    dot.classList.toggle("here", number === at);
    dot.classList.toggle("done", number < images && noted(number));
  });
  count.textContent = at === images ? "Your notes" : "Image " + (at + 1) + " of " + images;
  if (at === images) summarize();
}
document.getElementById("prev").addEventListener("click", () => show(at - 1));
document.getElementById("next").addEventListener("click", () => show(at + 1));
dots.forEach((dot, number) => dot.addEventListener("click", () => show(number)));
for (const field of document.querySelectorAll("textarea")) field.addEventListener("input", () => {
  dots.forEach((dot, number) => dot.classList.toggle("done", number < images && noted(number)));
});
document.addEventListener("keydown", (event) => {
  if (event.key === "Escape") { zoom.hidden = true; return; }
  if (event.target.matches("textarea, input[type=text]")) return;
  if (event.key === "ArrowLeft") show(at - 1);
  if (event.key === "ArrowRight") show(at + 1);
});
for (const shot of document.querySelectorAll(".stage img")) {
  shot.addEventListener("click", () => { zoom.querySelector("img").src = shot.src; zoom.hidden = false; });
}
zoom.addEventListener("click", () => { zoom.hidden = true; });
document.querySelector("form.slides").addEventListener("submit", (event) => {
  const written = [...document.querySelectorAll("textarea")].some((field) => field.value.trim() !== "");
  if (!written) { event.preventDefault(); show(images); document.getElementById("nothing").hidden = false; }
});
show(Number(document.body.dataset.start || 0));
"##;

fn image_source(base: &str, set: &PreviewSet, file: &str) -> String {
    format!("{base}preview-file/{}/{}", escape(&set.id), escape(file))
}

fn when(seconds: u64) -> String {
    chrono::DateTime::from_timestamp(seconds as i64, 0)
        .map(|time| {
            time.with_timezone(&chrono::Local)
                .format("%Y-%m-%d %H:%M")
                .to_string()
        })
        .unwrap_or_default()
}

fn card(base: &str, set: &PreviewSet) -> String {
    let thumbs: String = set
        .items
        .iter()
        .map(|item| {
            format!(
                "<img src=\"{}\" alt=\"{}\" title=\"{}\">",
                image_source(base, set, &item.file),
                escape(&item.id),
                escape(&item.caption)
            )
        })
        .collect();
    let notes = match set.notes.len() {
        0 => String::new(),
        1 => " · <span class=\"pill good\">notes sent</span>".to_string(),
        count => format!(" · <span class=\"pill good\">notes sent {count} times</span>"),
    };
    format!(
        "<div class=\"card preview\"><div class=\"preview-head\"><div><h3>{id} · {step}</h3><p>{when} · {agent} · {count}{notes}</p></div><a class=\"button action\" href=\"{base}previews/{id}\">Open →</a></div><p class=\"preview-summary\">{summary}</p><div class=\"thumbs\">{thumbs}</div></div>",
        id = escape(&set.id),
        step = escape(&set.step),
        when = when(set.captured_at),
        agent = escape(&set.agent),
        count = crate::references::images(set.items.len()),
        summary = escape(&set.summary),
    )
}

/// The team page's PREVIEWS section: the newest sets first, the older ones
/// folded. Empty when the team published none.
pub fn section(base: &str, state: &State) -> String {
    if state.previews.is_empty() {
        return String::new();
    }
    let newest: Vec<&PreviewSet> = state.previews.iter().rev().collect();
    let mut cards: String = newest
        .iter()
        .take(SHOWN)
        .map(|set| card(base, set))
        .collect();
    if newest.len() > SHOWN {
        let older: String = newest[SHOWN..].iter().map(|set| card(base, set)).collect();
        cards.push_str(&format!(
            "<details class=\"older\"><summary>{} older</summary>{older}</details>",
            newest.len() - SHOWN
        ));
    }
    crate::web_team::section(
        "Previews",
        Some(state.previews.len()),
        "Screenshots of finished work, to follow the team. Nothing waits on you: open a set to add notes when something looks wrong.",
        &cards,
    )
}

/// A set's carousel: each image with its caption and a note box, then the
/// notes and a general note to send. `typed` puts back what was written.
fn carousel(
    task: &Task,
    set_id: &str,
    error: Option<&str>,
    typed: &BTreeMap<String, String>,
) -> Result<Option<String>> {
    let id = task.config()?.id;
    let base = format!("/team/{id}/");
    let state = task.state()?;
    let Some(set) = previews::find(&state, set_id) else {
        return Ok(None);
    };
    let count = set.items.len();
    let dots: String = (0..=count)
        .map(|index| {
            let label = if index == count {
                "your notes".to_string()
            } else {
                format!("image {}", index + 1)
            };
            format!("<button type=\"button\" title=\"{label}\" aria-label=\"{label}\"></button>")
        })
        .collect();
    let mut slides = String::new();
    for item in &set.items {
        slides.push_str(&format!(
            "<section class=\"slide\" data-id=\"{id}\" hidden><div class=\"stage\"><img src=\"{source}\" alt=\"{id}\"></div><div class=\"answer notes\"><p class=\"note\"><span class=\"mono\">{id}</span>{caption}</p><textarea name=\"n_{id}\" placeholder=\"Your note on this image (optional): what looks wrong\">{note}</textarea></div></section>",
            id = escape(&item.id),
            source = image_source(&base, set, &item.file),
            caption = escape(&item.caption),
            note = escape(typed.get(&format!("n_{}", item.id)).map(String::as_str).unwrap_or("")),
        ));
    }
    let error_line = error
        .map(|error| format!("<div class=\"banner bad\">{}</div>", escape(error)))
        .unwrap_or_default();
    slides.push_str(&format!(
        "<section class=\"slide summary\" hidden><div class=\"card\"><h2>Your notes</h2><p class=\"muted\">The notes go to the leader together, each with its image. It decides the fixes and tells you what will change.</p>{error_line}<div id=\"nothing\" class=\"banner bad\" hidden>Write a note on an image, or a general note, before sending.</div><ol id=\"summary\"></ol><label for=\"general\">A general note (optional)</label><textarea id=\"general\" name=\"general\" placeholder=\"What all of them should change\">{general}</textarea><div class=\"send\"><button class=\"button primary\" type=\"submit\">Send to the leader</button></div></div></section>",
        general = escape(typed.get("general").map(String::as_str).unwrap_or("")),
    ));
    let body = format!(
        "<div class=\"review\"><div class=\"toolbar\"><a href=\"{base}\">← {team}</a><span class=\"title\">{set} · {step}</span><span id=\"count\" class=\"where\"></span><nav class=\"dots\">{dots}</nav><div class=\"nav\"><span class=\"where\">arrow keys to move · click an image to zoom</span><button type=\"button\" id=\"prev\" class=\"arrow\" aria-label=\"previous\">←</button><button type=\"button\" id=\"next\" class=\"arrow\" aria-label=\"next\">→</button></div></div><p class=\"explain calm\">{agent} captured {images} of {step}. Nothing waits on you: add notes where something looks wrong. {summary}</p><form class=\"slides\" method=\"post\" action=\"{base}previews/{set}/notes\">{slides}</form></div><div id=\"zoom\" hidden><img alt=\"zoomed image\"></div>",
        team = escape(&id),
        set = escape(&set.id),
        step = escape(&set.step),
        agent = escape(&set.agent),
        images = crate::references::images(count),
        summary = escape(&set.summary),
    );
    let start = if error.is_some() { count } else { 0 };
    let page = crate::web_design::document(
        &format!("{} · previews of {}", set.id, set.step),
        &body,
        Some("previews.js"),
    );
    Ok(Some(page.replacen(
        "<body>",
        &format!("<body data-start=\"{start}\">"),
        1,
    )))
}

/// An image of a set, only by a name the state lists for it.
fn image(task: &Task, set_id: &str, name: &str) -> Response {
    let Ok(state) = task.state() else {
        return Response::not_found();
    };
    let Some(set) = previews::find(&state, set_id) else {
        return Response::not_found();
    };
    let Some(item) = set.items.iter().find(|item| item.file == name) else {
        return Response::not_found();
    };
    match std::fs::read(set.folder(task).join(name)) {
        Ok(body) => Response {
            status: 200,
            content_type: item.kind.content_type(),
            policy: MOCKUP_POLICY,
            location: None,
            download: None,
            body,
        },
        Err(_) => Response::not_found(),
    }
}

/// The previews' routes under a team; None for any other route.
pub fn respond(task: &Task, base: &str, rest: &[&str], request: &Request) -> Option<Response> {
    Some(match (request.method.as_str(), rest) {
        ("GET", ["previews", set]) => match carousel(task, set, None, &BTreeMap::new()) {
            Ok(Some(page)) => Response::page(200, page),
            Ok(None) => Response::not_found(),
            Err(error) => Response::page(400, escape(&format!("{error:#}"))),
        },
        ("GET", ["preview-file", set, name]) => image(task, set, name),
        ("POST", ["previews", set, "notes"]) => {
            let form = form_fields(&request.body);
            let per_item: BTreeMap<String, String> = form
                .iter()
                .filter_map(|(name, note)| {
                    Some((name.strip_prefix("n_")?.to_string(), note.clone()))
                })
                .collect();
            let general = form.get("general").map(String::as_str).unwrap_or("");
            match previews::send_notes(task, set, general, &per_item) {
                Ok(()) => Response::back_to(format!("{base}?noted={set}")),
                Err(error) => match carousel(task, set, Some(&format!("{error:#}")), &form) {
                    Ok(Some(page)) => Response::page(400, page),
                    _ => Response::page(400, escape(&format!("{error:#}"))),
                },
            }
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::references::tests::{PNG, task_with_designer};

    fn published(task: &Task) {
        let capture = |caption: &str| previews::Capture {
            bytes: PNG.to_vec(),
            caption: caption.into(),
        };
        previews::publish(
            task,
            "designer-1",
            vec![capture("/live · 1440×900"), capture("/history · 1280×720")],
            "The live and history pages.",
        )
        .unwrap();
    }

    fn get(task: &Task, path: &str) -> Response {
        let rest: Vec<&str> = path.split('/').collect();
        let request = Request {
            method: "GET".into(),
            path: format!("/team/t/{path}"),
            content_type: String::new(),
            body: Vec::new(),
        };
        respond(task, "/team/t/", &rest, &request).expect("a previews route")
    }

    fn post_notes(task: &Task, body: &str) -> Response {
        let request = Request {
            method: "POST".into(),
            path: "/team/t/previews/P1/notes".into(),
            content_type: "application/x-www-form-urlencoded".into(),
            body: body.as_bytes().to_vec(),
        };
        respond(task, "/team/t/", &["previews", "P1", "notes"], &request).unwrap()
    }

    #[test]
    fn the_team_page_lists_the_sets_newest_first() {
        let (_dir, task) = task_with_designer();
        assert!(section("/team/t/", &task.state().unwrap()).is_empty());
        published(&task);
        published(&task);
        let html = section("/team/t/", &task.state().unwrap());
        let (p2, p1) = (html.find("P2 · G9").unwrap(), html.find("P1 · G9").unwrap());
        assert!(p2 < p1, "newest first");
        assert!(html.contains("/team/t/preview-file/P1/p1.png"), "{html}");
        assert!(html.contains("href=\"/team/t/previews/P2\""), "{html}");
        assert!(html.contains("Nothing waits on you"), "{html}");
    }

    #[test]
    fn a_set_opens_one_image_at_a_time_with_a_note_each_and_no_verdict() {
        let (_dir, task) = task_with_designer();
        published(&task);
        let page = String::from_utf8(get(&task, "previews/P1").body).unwrap();
        assert_eq!(page.matches("class=\"slide\"").count(), 2);
        assert!(page.contains("class=\"slide summary\""));
        assert!(page.contains("name=\"n_p1\"") && page.contains("name=\"general\""));
        assert!(!page.contains("type=\"radio\""), "nothing to approve");
        assert!(page.contains("/history · 1280×720"));
        assert!(page.contains("src=\"/previews.js\""));
        assert_eq!(get(&task, "preview-file/P1/p2.png").body, PNG);
        assert_eq!(get(&task, "preview-file/P1/other.png").status, 404);
        assert_eq!(get(&task, "previews/P9").status, 404);
    }

    #[test]
    fn notes_reach_the_leader_and_an_empty_send_comes_back_with_why() {
        let (_dir, task) = task_with_designer();
        published(&task);
        let empty = post_notes(&task, "n_p1=&general=+");
        assert_eq!(empty.status, 400);
        let page = String::from_utf8(empty.body).unwrap();
        assert!(page.contains("write a note"), "{page}");

        let sent = post_notes(&task, "n_p2=the+table+is+empty&general=");
        assert_eq!(sent.status, 303);
        assert_eq!(sent.location.as_deref(), Some("/team/t/?noted=P1"));
        let state = task.state().unwrap();
        assert!(state.queue.iter().any(|message| {
            message
                .text
                .contains("P1/p2 (/history · 1280×720): the table is empty")
        }));
    }
}
