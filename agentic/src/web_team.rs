//! A team's page on the devws page: the images waiting for the user's
//! approval first, then the team (each agent's role, state, step, program
//! and model), the user's own reference images, and the history of what
//! they answered. The images are answered one by one in a carousel.

use crate::devws::{Devws, PaneState};
use crate::home::Home;
use crate::http::{MOCKUP_POLICY, Request, Response, boundary, escape, form_fields, multipart};
use crate::references::{self, Answer, FileKind, ReferenceSet, SetStatus, Verdict};
use crate::roles::Group;
use crate::task::Task;
use anyhow::{Context, Result, ensure};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// The team page's script: the dialogs of Needs you, the viewer of the
/// user's images, images to give (each with its own note, from a drop, a
/// paste or a choice) and the refresh while nothing is open or typed.
pub const TEAM_SCRIPT: &str = r#"const zone = document.getElementById("drop");
const input = document.getElementById("image");
const chosen = document.getElementById("chosen");
const give = document.getElementById("give");
function render() {
  const notes = [...chosen.querySelectorAll("input")].map((field) => field.value);
  chosen.replaceChildren();
  [...input.files].forEach((file, index) => {
    const row = document.createElement("div");
    const image = document.createElement("img");
    image.src = URL.createObjectURL(file);
    const name = document.createElement("span");
    name.textContent = file.name || "pasted image";
    const note = document.createElement("input");
    note.name = "note_" + index;
    note.placeholder = "What to take from it (optional)";
    note.value = notes[index] || "";
    row.append(image, name, note);
    chosen.append(row);
  });
  give.disabled = !input.files.length;
}
function take(files) {
  const list = new DataTransfer();
  for (const file of input.files) list.items.add(file);
  for (const file of files) if (file.type.startsWith("image/")) list.items.add(file);
  input.files = list.files;
  render();
}
if (zone) {
  zone.addEventListener("dragover", (event) => { event.preventDefault(); zone.classList.add("over"); });
  zone.addEventListener("dragleave", () => zone.classList.remove("over"));
  zone.addEventListener("drop", (event) => { event.preventDefault(); zone.classList.remove("over"); take(event.dataTransfer.files); });
  // A click on the strip's empty space picks files too; thumbnails open the
  // viewer and the Add button picks by itself.
  zone.addEventListener("click", (event) => { if (event.target === zone || event.target.matches(".empty")) input.click(); });
  document.addEventListener("paste", (event) => { if (event.clipboardData.files.length) { event.preventDefault(); take(event.clipboardData.files); } });
  input.addEventListener("change", render);
}
// Each Needs you item opens its dialog; ✕, Esc or a click beside it closes it.
for (const row of document.querySelectorAll("[data-dialog]")) {
  row.addEventListener("click", () => document.getElementById(row.dataset.dialog).showModal());
}
for (const dialog of document.querySelectorAll("dialog")) {
  dialog.addEventListener("click", (event) => { if (event.target === dialog) dialog.close(); });
  for (const close of dialog.querySelectorAll("[data-close]")) close.addEventListener("click", () => dialog.close());
}
// The user's images: one in the viewer at a time, with its note; ← → go
// round them all.
const thumbs = [...document.querySelectorAll(".thumb")];
const viewer = document.getElementById("viewer");
let shown = 0;
function view(index) {
  shown = (index + thumbs.length) % thumbs.length;
  const thumb = thumbs[shown].dataset;
  const image = document.getElementById("viewer-image");
  image.src = thumb.src;
  image.alt = thumb.id;
  document.getElementById("viewer-id").textContent = thumb.id;
  document.getElementById("viewer-count").textContent = (shown + 1) + " of " + thumbs.length;
  document.getElementById("viewer-note").textContent = thumb.note || "No note";
  document.getElementById("viewer-remove").action = thumb.remove;
  if (!viewer.open) viewer.showModal();
}
thumbs.forEach((thumb, index) => thumb.addEventListener("click", () => view(index)));
if (viewer) {
  document.getElementById("viewer-prev").addEventListener("click", () => view(shown - 1));
  document.getElementById("viewer-next").addEventListener("click", () => view(shown + 1));
  viewer.addEventListener("keydown", (event) => {
    if (event.key === "ArrowLeft") view(shown - 1);
    if (event.key === "ArrowRight") view(shown + 1);
  });
}
const stamp = document.body.dataset.stamp;
setInterval(async () => {
  // Never while the user reads or writes: a dialog open, a field focused.
  const busy = (input && input.files.length) || document.querySelector("dialog[open]") || document.activeElement?.matches("input, textarea");
  if (busy || !stamp) return;
  try {
    const answer = await fetch("state.json", { cache: "no-store" });
    if ((await answer.json()).stamp !== stamp) location.reload();
  } catch (error) {}
}, 5000);
"#;

/// The carousel's script: one image at a time, ← → and the dots to move,
/// a click to zoom, and the summary before sending.
pub const REVIEW_SCRIPT: &str = r##"const slides = [...document.querySelectorAll(".slide")];
const dots = [...document.querySelectorAll(".dots button")];
const count = document.getElementById("count");
const zoom = document.getElementById("zoom");
const images = slides.length - 1;
let at = 0;
const answered = (index) => !!slides[index].querySelector("input[type=radio]:checked");
function summarize() {
  const list = document.getElementById("summary");
  list.replaceChildren();
  slides.slice(0, images).forEach((slide, index) => {
    const item = document.createElement("li");
    const verdict = slide.querySelector("input[type=radio]:checked");
    const comment = slide.querySelector("textarea").value.trim();
    const link = document.createElement("a");
    link.href = "#";
    link.textContent = slide.dataset.id;
    link.addEventListener("click", (event) => { event.preventDefault(); show(index); });
    const words = document.createElement("span");
    const pill = document.createElement("span");
    if (verdict) {
      const approved = verdict.value === "approved";
      pill.className = "pill " + (approved ? "good" : "bad");
      pill.textContent = approved ? "approved" : "rejected";
      words.textContent = comment;
      words.className = "muted";
    } else {
      pill.className = "pill";
      pill.textContent = "not answered yet";
      words.className = "missing";
    }
    item.append(link, pill, words);
    list.append(item);
  });
}
function show(index) {
  at = Math.max(0, Math.min(slides.length - 1, index));
  slides.forEach((slide, number) => { slide.hidden = number !== at; });
  dots.forEach((dot, number) => {
    dot.classList.toggle("here", number === at);
    dot.classList.toggle("done", number < images && answered(number));
  });
  count.textContent = at === images ? "Your answer" : "Image " + (at + 1) + " of " + images;
  if (at === images) summarize();
}
document.getElementById("prev").addEventListener("click", () => show(at - 1));
document.getElementById("next").addEventListener("click", () => show(at + 1));
dots.forEach((dot, number) => dot.addEventListener("click", () => show(number)));
for (const radio of document.querySelectorAll("input[type=radio]")) radio.addEventListener("change", () => show(at));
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
  // A designer's round takes any answer: a note alone sends it on.
  if (document.body.dataset.direct) return;
  const missing = slides.slice(0, images).findIndex((slide, index) => !answered(index));
  if (missing >= 0) { event.preventDefault(); show(images); }
});
// An image of the user's for one slide: dropped on it, pasted while
// writing its comment, or chosen.
for (const slide of slides.slice(0, images)) {
  const field = slide.querySelector("input[type=file]");
  const named = slide.querySelector(".chosen-one");
  const fill = (files) => {
    const image = [...files].find((file) => file.type.startsWith("image/"));
    if (!image) return false;
    const list = new DataTransfer();
    list.items.add(image);
    field.files = list.files;
    named.textContent = image.name || "pasted image";
    return true;
  };
  slide.addEventListener("dragover", (event) => { event.preventDefault(); slide.classList.add("over"); });
  slide.addEventListener("dragleave", () => slide.classList.remove("over"));
  slide.addEventListener("drop", (event) => { event.preventDefault(); slide.classList.remove("over"); fill(event.dataTransfer.files); });
  slide.addEventListener("paste", (event) => { if (fill(event.clipboardData.files)) event.preventDefault(); });
  field.addEventListener("change", () => { named.textContent = field.files.length ? field.files[0].name : ""; });
}
show(Number(document.body.dataset.start || 0));
"##;

/// One agent of the team, as the page shows it.
#[derive(Debug, PartialEq)]
pub struct Member {
    pub group: Group,
    pub id: String,
    pub role: String,
    pub program: String,
    pub model: Option<String>,
    pub state: String,
    pub step: Option<String>,
}

/// The team as the board sees it: the leader, then each live agent, with
/// what it does now.
pub fn members(home: &Home, task: &Task, devws: &dyn Devws) -> Result<Vec<Member>> {
    let config = task.config()?;
    let state = task.state()?;
    let worktree = config.repos.first().map(|repo| repo.worktree.clone());
    let roles = crate::roles::Roles::load(home, worktree.as_deref()).ok();
    let role_model = |role: &str, program: &str| {
        roles
            .as_ref()
            .and_then(|roles| roles.get(role))
            .filter(|role| role.agent == program)
            .and_then(|role| role.model.clone())
    };
    let words = |pane: PaneState| match pane {
        PaneState::Working => "working",
        PaneState::Waiting => "waiting",
        PaneState::Done => "done",
        PaneState::Idle => "idle",
        PaneState::Gone => "closed",
    };
    let mut members = Vec::new();
    if let Some(program) = &state.leader_agent {
        let pane_state = devws
            .pane_with_role(&config.workspace, "agent")
            .ok()
            .flatten()
            .and_then(|pane| devws.pane_state(&pane).ok());
        members.push(Member {
            group: Group::Cto,
            id: "leader".into(),
            role: "leader".into(),
            program: program.clone(),
            model: role_model("leader", program),
            state: pane_state.map_or("unknown", words).into(),
            step: None,
        });
    }
    for agent in state.agents.iter().filter(|agent| agent.live) {
        let now = if agent.unavailable {
            "unavailable".to_string()
        } else if agent.lost {
            "lost".to_string()
        } else if references::waits_for_user(&state, &agent.id) {
            "waits for you".to_string()
        } else if agent.paired {
            "pairing with you".to_string()
        } else {
            devws
                .pane_state(&agent.pane)
                .map_or("unknown", words)
                .to_string()
        };
        let model = state
            .worker_launches
            .get(&agent.id)
            .and_then(|launch| launch.selected.as_ref())
            .and_then(|selected| selected.model.clone())
            .or_else(|| role_model(&agent.role, &agent.agent));
        members.push(Member {
            group: agent.group(),
            id: agent.id.clone(),
            role: agent.role.clone(),
            program: agent.agent.clone(),
            model,
            state: now,
            step: state
                .open_order_of(&agent.id)
                .map(|order| order.step.clone()),
        });
    }
    members.sort_by_key(|member| match member.group {
        Group::Cto => 0,
        Group::Senior => 1,
        Group::Floor => 2,
    });
    Ok(members)
}

/// The answer to a request under `/team/<task>/`.
pub fn respond(
    home: &Home,
    devws: &dyn Devws,
    task: &Task,
    rest: &[&str],
    request: &Request,
) -> Response {
    let Ok(id) = task.config().map(|config| config.id) else {
        return Response::not_found();
    };
    let base = format!("/team/{id}/");
    if let Some(response) = crate::web_previews::respond(task, &base, rest, request) {
        return response;
    }
    if let Some(response) = crate::web_slices::respond(task, &base, rest, request) {
        return response;
    }
    if let Some(response) = crate::web_needs::respond(task, &base, rest, request) {
        return response;
    }
    if let Some(response) = crate::web_approvals::respond(task, &base, rest, request) {
        return response;
    }
    if let Some(response) = crate::web_files::respond(task, &base, rest, request) {
        return response;
    }
    let result = match (request.method.as_str(), rest) {
        ("GET", [""]) => team_page(
            home,
            devws,
            task,
            Banners {
                sent: query(request, "sent").as_deref(),
                noted: query(request, "noted").as_deref(),
                told: query(request, "told").as_deref(),
                error: None,
            },
        )
        .map(|page| Response::page(200, page)),
        ("GET", ["state.json"]) => stamp(home, devws, task)
            .map(|stamp| Response::json(&serde_json::json!({ "stamp": stamp }))),
        ("GET", ["review", step]) => {
            review_page(task, step, None, &BTreeMap::new()).map(|page| match page {
                Some(page) => Response::page(200, page),
                None => Response::back_to(base.clone()),
            })
        }
        ("GET", ["history", step, round]) => {
            history_page(task, step, round).map(|page| Response::page(200, page))
        }
        ("GET", ["file", step, round, name]) => Ok(round_file(task, step, round, name)),
        ("GET", ["user", name]) => Ok(user_file(task, name)),
        ("POST", ["answer", step]) => {
            let (form, files) = answer_form(request);
            match answer(task, step, &form, files) {
                Ok(()) => Ok(Response::back_to(format!("{base}?sent={step}"))),
                Err(error) => {
                    // Back to the carousel with why, and what was typed.
                    let page = review_page(task, step, Some(&format!("{error:#}")), &form);
                    return match page {
                        Ok(Some(page)) => Response::page(400, page),
                        _ => Response::page(400, escape(&format!("{error:#}"))),
                    };
                }
            }
        }
        ("POST", ["upload"]) => upload(task, request).map(|()| Response::back_to(base.clone())),
        ("POST", ["remove", id]) => {
            references::remove_given(task, id).map(|()| Response::back_to(base.clone()))
        }
        _ => return Response::not_found(),
    };
    result.unwrap_or_else(|error| {
        let why = format!("{error:#}");
        let banners = Banners {
            error: Some(&why),
            ..Banners::default()
        };
        let page =
            team_page(home, devws, task, banners).unwrap_or_else(|_| escape(&format!("{error:#}")));
        Response::page(400, page)
    })
}

fn query(request: &Request, name: &str) -> Option<String> {
    let query = request.path.split_once('?')?.1;
    form_fields(query.as_bytes()).remove(name)
}

/// The installed devagentics this server runs, by its file's modification
/// time: a reinstall replaces the file and the server runs the new one.
fn build() -> &'static str {
    static BUILD: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    BUILD.get_or_init(|| {
        std::env::current_exe()
            .and_then(std::fs::metadata)
            .and_then(|metadata| metadata.modified())
            .map(|modified| format!("{modified:?}"))
            .unwrap_or_default()
    })
}

/// What changes when the page should show something new: the team's
/// states, what waits, the user's images and the answers.
fn stamp(home: &Home, devws: &dyn Devws, task: &Task) -> Result<String> {
    stamp_of(home, devws, task, build())
}

/// The stamp, with the build that draws the page: an open page reloads
/// after an install, or it keeps the old page's dialogs and links.
fn stamp_of(home: &Home, devws: &dyn Devws, task: &Task, build: &str) -> Result<String> {
    let state = task.state()?;
    let team = members(home, task, devws)?;
    // Everything under Needs you, so a new question, permission, revision
    // or slice shows on an open page.
    let needs: Vec<String> = crate::needs_you::items(task, &state, &team)?
        .into_iter()
        .map(|item| format!("{}:{}", item.id, item.title))
        .collect();
    let members: Vec<String> = team
        .into_iter()
        .map(|member| format!("{}:{}:{:?}", member.id, member.state, member.step))
        .collect();
    let rounds: Vec<String> = state
        .references
        .iter()
        .map(|set| format!("{}:{}:{:?}", set.step, set.round, set.status))
        .collect();
    let given: Vec<&str> = state
        .user_references
        .iter()
        .map(|item| item.id.as_str())
        .collect();
    let previews: Vec<String> = state
        .previews
        .iter()
        .map(|set| format!("{}:{}", set.id, set.notes.len()))
        .collect();
    let approvals: Vec<&str> = crate::approvals::to_check(&state)
        .into_iter()
        .map(|approval| approval.id.as_str())
        .collect();
    let leader_approves = state.leader_approves;
    use sha2::Digest;
    let digest = sha2::Sha256::digest(
        format!("{build}{needs:?}{members:?}{rounds:?}{given:?}{previews:?}{approvals:?}{leader_approves}").as_bytes(),
    );
    Ok(digest
        .iter()
        .take(8)
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

fn file_response(path: PathBuf, kind: FileKind) -> Response {
    match std::fs::read(path) {
        Ok(body) => Response {
            status: 200,
            content_type: kind.content_type(),
            policy: MOCKUP_POLICY,
            location: None,
            download: None,
            body,
        },
        Err(_) => Response::not_found(),
    }
}

/// A file of a round, only by a name the state lists for it.
fn round_file(task: &Task, step: &str, round: &str, name: &str) -> Response {
    let Ok(state) = task.state() else {
        return Response::not_found();
    };
    let found = state.references.iter().find_map(|set| {
        if set.step != step || set.round.to_string() != round {
            return None;
        }
        set.items.iter().find_map(|item| {
            if item.file == name {
                return Some((set.folder(task), item.kind));
            }
            let example = item
                .example
                .as_ref()
                .filter(|example| example.file == name)?;
            Some((set.folder(task), example.kind))
        })
    });
    match found {
        Some((folder, kind)) => file_response(folder.join(name), kind),
        None => Response::not_found(),
    }
}

fn user_file(task: &Task, name: &str) -> Response {
    let Ok(state) = task.state() else {
        return Response::not_found();
    };
    match state.user_references.iter().find(|item| item.file == name) {
        Some(item) => file_response(references::user_folder(task).join(name), item.kind),
        None => Response::not_found(),
    }
}

/// The carousel's form: its fields, and `f_rN`, an image of the user's for
/// rN.
fn answer_form(request: &Request) -> (BTreeMap<String, String>, BTreeMap<String, Vec<u8>>) {
    match boundary(request) {
        Some(boundary) => {
            let mut form = BTreeMap::new();
            let mut files = BTreeMap::new();
            for part in multipart(&request.body, &boundary) {
                match part.name.strip_prefix("f_") {
                    Some(id) => {
                        files.insert(id.to_string(), part.body);
                    }
                    None => {
                        form.insert(part.name, String::from_utf8_lossy(&part.body).to_string());
                    }
                }
            }
            (form, files)
        }
        None => (form_fields(&request.body), BTreeMap::new()),
    }
}

/// `v_r1=approved&c_r1=…&comment=…` into each image's answer.
fn answer(
    task: &Task,
    step: &str,
    form: &BTreeMap<String, String>,
    mut files: BTreeMap<String, Vec<u8>>,
) -> Result<()> {
    let mut answers = BTreeMap::new();
    for (name, value) in form {
        let Some(id) = name.strip_prefix("v_") else {
            continue;
        };
        let verdict = match value.as_str() {
            "approved" => Verdict::Approved,
            "rejected" => Verdict::Rejected,
            other => anyhow::bail!("{other} is not approved or rejected"),
        };
        answers.insert(
            id.to_string(),
            Answer {
                verdict,
                comment: form.get(&format!("c_{id}")).cloned(),
                example: files.remove(id).filter(|bytes| !bytes.is_empty()),
            },
        );
    }
    // On a designer's round a comment on an unmarked try still counts: it
    // goes in the note, named by its letter.
    let mut note: Vec<String> = form
        .get("comment")
        .map(|comment| comment.trim().to_string())
        .filter(|comment| !comment.is_empty())
        .into_iter()
        .collect();
    if references::is_direct(task, step) {
        for (name, comment) in form {
            if let Some(id) = name.strip_prefix("c_")
                && !answers.contains_key(id)
                && !comment.trim().is_empty()
            {
                note.push(format!("{id}: {}", comment.trim()));
            }
        }
    }
    let note = note.join("\n");
    references::answer(
        task,
        step,
        &answers,
        Some(note.as_str()).filter(|note| !note.is_empty()),
    )?;
    Ok(())
}

/// Images the user gives: every `image` part, in order, with its own
/// optional `note_<n>`. All are checked before any is kept.
fn upload(task: &Task, request: &Request) -> Result<()> {
    let boundary = boundary(request).context("the upload is not a multipart form")?;
    let parts = multipart(&request.body, &boundary);
    let notes: BTreeMap<String, String> = parts
        .iter()
        .filter(|part| part.name.starts_with("note_"))
        .map(|part| {
            (
                part.name.clone(),
                String::from_utf8_lossy(&part.body).trim().to_string(),
            )
        })
        .collect();
    let images: Vec<&Vec<u8>> = parts
        .iter()
        .filter(|part| part.name == "image" && !part.body.is_empty())
        .map(|part| &part.body)
        .collect();
    ensure!(!images.is_empty(), "choose, drop or paste an image first");
    let mut kinds = Vec::new();
    for image in &images {
        kinds.push(
            FileKind::of(image)
                .filter(|kind| kind.is_image())
                .context("one of them is not a PNG, JPEG, WebP or SVG image")?,
        );
    }
    for (index, (image, kind)) in images.iter().zip(kinds).enumerate() {
        let note = notes
            .get(&format!("note_{index}"))
            .map(String::as_str)
            .unwrap_or("");
        references::give_bytes(task, image, kind, note)?;
    }
    Ok(())
}

fn when(seconds: Option<u64>) -> String {
    seconds
        .and_then(|seconds| chrono::DateTime::from_timestamp(seconds as i64, 0))
        .map(|time| {
            time.with_timezone(&chrono::Local)
                .format("%Y-%m-%d %H:%M")
                .to_string()
        })
        .unwrap_or_else(|| "earlier".to_string())
}

pub(crate) fn source(base: &str, set: &ReferenceSet, file: &str) -> String {
    format!(
        "{base}file/{}/{}/{}",
        escape(&set.step),
        set.round,
        escape(file)
    )
}

/// "1 agent", "9 agents".
pub fn agents(count: usize) -> String {
    if count == 1 {
        "1 agent".to_string()
    } else {
        format!("{count} agents")
    }
}

pub(crate) fn made_by(set: &ReferenceSet) -> String {
    if set.agent == crate::state::LEADER {
        "the team".to_string()
    } else {
        set.agent.clone()
    }
}

/// A section: its title and count followed by a rule, then `aside` as a
/// note under it, then `body`.
pub(crate) fn section(title: &str, count: Option<usize>, aside: &str, body: &str) -> String {
    let count = count
        .map(|count| format!("<span class=\"count\">{count}</span>"))
        .unwrap_or_default();
    let aside = if aside.is_empty() {
        String::new()
    } else {
        format!("<p class=\"section-note\">{aside}</p>")
    };
    format!(
        "<section class=\"section\"><div class=\"section-head\"><h2>{title}</h2>{count}</div>{aside}{body}</section>"
    )
}

/// A faint circuit line drawn beside the page's title; decoration only.
const CIRCUIT: &str = "<svg class=\"circuit\" viewBox=\"0 0 260 96\" aria-hidden=\"true\" focusable=\"false\"><polyline points=\"0,4 56,4 80,26 150,26 170,48 214,48 214,92\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"1.2\"/><rect x=\"147\" y=\"23\" width=\"6\" height=\"6\" fill=\"currentColor\"/><rect x=\"211\" y=\"70\" width=\"6\" height=\"6\" fill=\"currentColor\"/></svg>";

/// The team's head: its id, whether its dispatcher runs, how many agents,
/// and on what the leader runs.
fn page_head(task: &Task, id: &str, agents_count: usize, leader: Option<&str>) -> String {
    // An unreadable lock reads as stopped: the page never claims a team runs.
    let status = if crate::watch::is_running(task).unwrap_or(false) {
        "<span class=\"pill good\">Running</span>"
    } else {
        "<span class=\"pill\">Stopped</span>"
    };
    format!(
        "<div class=\"page-head\">{CIRCUIT}<h1>{}</h1><div class=\"status-row\">{status}<span class=\"sep\"></span><span>{}</span><span class=\"sep\"></span><span>Leader · {}</span></div><p class=\"subtitle\">What the team is doing, and what waits for you.</p></div>",
        escape(id),
        agents(agents_count),
        escape(leader.unwrap_or("nothing yet")),
    )
}

/// What the page says on top after the user did something: the answer
/// sent on a step's images, the notes on previews, the words to the leader
/// about something waiting (its id, `needs_you::Item::id`), or why it failed.
#[derive(Default)]
struct Banners<'a> {
    sent: Option<&'a str>,
    noted: Option<&'a str>,
    told: Option<&'a str>,
    error: Option<&'a str>,
}

fn team_page(home: &Home, devws: &dyn Devws, task: &Task, banners: Banners) -> Result<String> {
    let id = task.config()?.id;
    let base = format!("/team/{id}/");
    let state = task.state()?;
    let members = members(home, task, devws)?;
    let mut body = format!(
        "<main class=\"page\">{}",
        page_head(task, &id, members.len(), state.leader_agent.as_deref())
    );
    if let Some(step) = banners.sent {
        body.push_str(&format!(
            "<div class=\"banner good\">Your answer on {} went to {}.</div>",
            escape(step),
            if references::is_direct(task, step) {
                "the designer"
            } else {
                "the leader"
            }
        ));
    }
    if let Some(about) = banners.told {
        body.push_str(&format!(
            "<div class=\"banner good\">Your answer on {} went to the leader.</div>",
            escape(&about.replace(':', " "))
        ));
    }
    if let Some(set) = banners.noted {
        body.push_str(&format!(
            "<div class=\"banner good\">Your notes on {} went to the leader.</div>",
            escape(set)
        ));
    }
    if let Some(error) = banners.error {
        body.push_str(&format!(
            "<div class=\"banner bad\">{}</div>",
            escape(error)
        ));
    }
    let needs = crate::needs_you::items(task, &state, &members)?;
    let files: crate::web_needs::SliceFiles = needs
        .iter()
        .filter_map(|item| match &item.detail {
            crate::needs_you::Detail::Slice(card) => {
                let texts: Vec<&str> = [
                    &card.open,
                    &card.steps,
                    &card.expect,
                    &card.assumed,
                    &card.unverified,
                ]
                .into_iter()
                .flatten()
                .map(String::as_str)
                .collect();
                Some((
                    card.id.clone(),
                    crate::code_access::committed_paths(task, &texts),
                ))
            }
            _ => None,
        })
        .collect();
    body.push_str(&crate::web_needs::section(&base, &needs, &files));
    body.push_str(&crate::web_approvals::section(
        &base,
        state.leader_approves,
        &crate::approvals::to_check(&state),
    ));
    body.push_str(&crate::web_previews::section(&base, &state));
    body.push_str(&roster(&members));
    body.push_str(&reference_strip(&base, &state.user_references));
    body.push_str(&history(&base, &state));
    body.push_str("</main>");
    let page = crate::web_design::page(
        &format!("{id} · devws"),
        &[("Teams", Some("/")), (&id, None)],
        &body,
        Some("team.js"),
    );
    Ok(page.replacen(
        "<body>",
        &format!("<body data-stamp=\"{}\">", stamp(home, devws, task)?),
        1,
    ))
}

/// The agent roster: each agent, its group, what it runs on, its state and
/// its step.
fn roster(members: &[Member]) -> String {
    let rows: String = members
        .iter()
        .map(|member| {
            let program = match &member.model {
                Some(model) => format!("{} · {model}", member.program),
                None => member.program.clone(),
            };
            format!(
                "<tr><td class=\"who\"><strong>{id}</strong> <span class=\"muted\">{role}</span></td><td>{group}</td><td>{program}</td><td>{state}</td><td>{step}</td></tr>",
                id = escape(&member.id),
                role = escape(&member.role),
                group = member.group.label(),
                program = escape(&program),
                state = crate::web_design::state_pill(&member.state),
                step = escape(member.step.as_deref().unwrap_or("—")),
            )
        })
        .collect();
    section(
        "Agent roster",
        Some(members.len()),
        "",
        &format!(
            "<div class=\"card roster\"><table class=\"table\"><tr><th>Agent</th><th>Group</th><th>Model</th><th>State</th><th>Step</th></tr>{rows}</table></div>"
        ),
    )
}

/// The user's reference images: one strip of thumbnails (a click shows one
/// in the viewer, with its note, and ← → go through them all), and the
/// button that adds more. Dropping on the strip and pasting anywhere add too.
fn reference_strip(base: &str, references: &[crate::references::Reference]) -> String {
    let thumbs: String = references
        .iter()
        .enumerate()
        .map(|(index, item)| {
            format!(
                "<button type=\"button\" class=\"thumb\" data-index=\"{index}\" data-id=\"{id}\" data-src=\"{image}\" data-note=\"{note}\" data-remove=\"{base}remove/{id}\" title=\"{id}\"><img src=\"{image}\" alt=\"{id}\" loading=\"lazy\"></button>",
                id = escape(&item.id),
                image = format_args!("{base}user/{}", escape(&item.file)),
                note = escape(&item.note),
            )
        })
        .collect();
    let (shown, viewer) = if thumbs.is_empty() {
        (
            "<p class=\"empty\">No images yet: add, drop or paste one</p>".to_string(),
            String::new(),
        )
    } else {
        (
            format!("<div class=\"thumbs-small\">{thumbs}</div>"),
            "<dialog id=\"viewer\" class=\"sheet viewer\" aria-labelledby=\"viewer-heading\"><header><h3 id=\"viewer-heading\">Reference image</h3><span class=\"sep\"></span><span class=\"viewer-where\"><b id=\"viewer-id\"></b> · <span id=\"viewer-count\"></span></span><button type=\"button\" class=\"close\" data-close aria-label=\"Close\">✕</button></header><div class=\"viewer-stage\"><button type=\"button\" class=\"arrow\" id=\"viewer-prev\" aria-label=\"Previous image\">‹</button><img id=\"viewer-image\" alt=\"\"><button type=\"button\" class=\"arrow\" id=\"viewer-next\" aria-label=\"Next image\">›</button></div><div class=\"viewer-foot\"><p id=\"viewer-note\"></p><form id=\"viewer-remove\" method=\"post\"><button type=\"submit\" class=\"button danger\">Remove image</button></form></div></dialog>".to_string(),
        )
    };
    section(
        "Reference images",
        Some(references.len()),
        "Examples of what you like. The leader and every designer see them, with your note.",
        &format!(
            "<form method=\"post\" action=\"{base}upload\" enctype=\"multipart/form-data\"><div id=\"drop\" class=\"card strip\">{shown}<span class=\"sep\"></span><label class=\"button\">Add reference images<input id=\"image\" type=\"file\" name=\"image\" multiple accept=\"image/png,image/jpeg,image/webp,image/svg+xml\" hidden></label></div><div id=\"chosen\" class=\"chosen\"></div><div class=\"upload-actions\"><button id=\"give\" class=\"button primary\" type=\"submit\" disabled>Give these images to the team</button></div></form>{viewer}"
        ),
    )
}

/// The rounds of images the user answered, newest first: each a row that
/// opens the round.
fn history(base: &str, state: &crate::state::State) -> String {
    let answered: Vec<&ReferenceSet> = state
        .references
        .iter()
        .filter(|set| {
            matches!(
                set.status,
                SetStatus::Approved | SetStatus::Rejected | SetStatus::Withdrawn
            )
        })
        .rev()
        .collect();
    let mut rows = String::new();
    for set in &answered {
        let approved: Vec<&str> = set
            .items
            .iter()
            .filter(|item| item.verdict == Some(Verdict::Approved))
            .map(|item| item.id.as_str())
            .collect();
        let (verdict, tone, detail) = if let Some(why) = &set.withdrawn {
            ("Withdrawn", "muted", why.clone())
        } else if approved.is_empty() {
            ("Rejected", "bad", "all rejected".to_string())
        } else {
            (
                "Approved",
                "good",
                format!("approved {}", approved.join(", ")),
            )
        };
        rows.push_str(&format!(
            "<li><a class=\"history-row\" href=\"{base}history/{step}/{round}\"><strong>{step}</strong><span class=\"sep\"></span><span>Round {round} · <b class=\"{tone}\">{verdict}</b></span><span class=\"meta\">{when} · {detail}</span><span class=\"chevron\" aria-hidden=\"true\">›</span></a></li>",
            step = escape(&set.step),
            round = set.round,
            when = when(set.answered_at),
            detail = escape(&detail),
        ));
    }
    if rows.is_empty() {
        rows = "<li class=\"card empty\">Nothing answered yet.</li>".to_string();
    }
    section(
        "History",
        Some(answered.len()),
        "",
        &format!("<ul class=\"history\">{rows}</ul>"),
    )
}

/// The carousel of a step's waiting images; None when nothing waits there.
/// `typed` puts back what the user had chosen and written.
fn review_page(
    task: &Task,
    step: &str,
    error: Option<&str>,
    typed: &BTreeMap<String, String>,
) -> Result<Option<String>> {
    let id = task.config()?.id;
    let base = format!("/team/{id}/");
    let state = task.state()?;
    let Some(set) = references::latest(&state, step).filter(|set| set.status == SetStatus::Waiting)
    else {
        return Ok(None);
    };
    let count = set.items.len();
    let by = if set.agent == crate::state::LEADER {
        "The team".to_string()
    } else {
        set.agent.clone()
    };
    let dots: String = (0..=count)
        .map(|index| {
            let label = if index == count {
                "your answer".to_string()
            } else {
                format!("image {}", index + 1)
            };
            format!("<button type=\"button\" title=\"{label}\" aria-label=\"{label}\"></button>")
        })
        .collect();
    let mut slides = String::new();
    for item in &set.items {
        let shown = if item.kind.is_image() {
            format!(
                "<img src=\"{}\" alt=\"{}\">",
                source(&base, set, &item.file),
                escape(&item.id)
            )
        } else {
            format!(
                "<iframe sandbox src=\"{}\" title=\"{}\"></iframe>",
                source(&base, set, &item.file),
                escape(&item.id)
            )
        };
        let checked = |value: &str| {
            if typed.get(&format!("v_{}", item.id)).map(String::as_str) == Some(value) {
                " checked"
            } else {
                ""
            }
        };
        slides.push_str(&format!(
            "<section class=\"slide\" data-id=\"{id}\" hidden><div class=\"stage\">{shown}</div><div class=\"answer\"><p class=\"note\"><span class=\"mono\">{id}</span>{note}</p><div class=\"choice\"><label><input type=\"radio\" name=\"v_{id}\" value=\"approved\"{approve}>Approve</label><label><input type=\"radio\" name=\"v_{id}\" value=\"rejected\"{reject}>Reject</label></div><div><textarea name=\"c_{id}\" placeholder=\"Your comment on this image (optional): what to keep, what to change\">{comment}</textarea><div class=\"attach\">An image of yours for this one (optional): drop or paste it here, or <label class=\"pick\">choose it<input type=\"file\" name=\"f_{id}\" accept=\"image/png,image/jpeg,image/webp,image/svg+xml\" hidden></label> <span class=\"chosen-one\"></span></div></div></div></section>",
            id = escape(&item.id),
            note = escape(&item.note),
            approve = checked("approved"),
            reject = checked("rejected"),
            comment = escape(typed.get(&format!("c_{}", item.id)).map(String::as_str).unwrap_or("")),
        ));
    }
    let error_line = error
        .map(|error| format!("<div class=\"banner bad\">{}</div>", escape(error)))
        .unwrap_or_default();
    slides.push_str(&format!(
        "<section class=\"slide summary\" hidden><div class=\"card\"><h2>Your answer</h2><p class=\"muted\">Check each image's answer, add a note on all of them if you want, then send.</p>{error_line}<ol id=\"summary\"></ol><label for=\"round-note\">A note on the whole round (optional)</label><textarea id=\"round-note\" name=\"comment\" placeholder=\"What all of them should keep or change\">{comment}</textarea><div class=\"send\"><button class=\"button primary\" type=\"submit\">{send}</button><span class=\"muted\">{how}</span></div></div></section>",
        comment = escape(typed.get("comment").map(String::as_str).unwrap_or("")),
        send = if set.direct { "Send to the designer" } else { "Send to the leader" },
        how = if set.direct {
            "Approve the one you take and the brief is done; or just write what you think, and the designer starts the next round."
        } else {
            "Approve at least one and the designer plans from it; reject all and it makes new ones from your comments."
        },
    ));
    let body = format!(
        "<div class=\"review\"><div class=\"toolbar\"><a href=\"{base}\">← {team}</a><span class=\"title\">{step}</span><span id=\"count\" class=\"where\"></span><nav class=\"dots\">{dots}</nav><div class=\"nav\"><span class=\"where\">arrow keys to move · click an image to zoom</span><button type=\"button\" id=\"prev\" class=\"arrow\" aria-label=\"previous\">←</button><button type=\"button\" id=\"next\" class=\"arrow\" aria-label=\"next\">→</button></div></div><p class=\"explain\">{by} made {images} for {step}. {explain}</p><form class=\"slides\" method=\"post\" action=\"{base}answer/{step}\" enctype=\"multipart/form-data\">{slides}</form></div><div id=\"zoom\" hidden><img alt=\"zoomed image\"></div>",
        team = escape(&id),
        step = escape(step),
        by = escape(&by),
        images = references::images(count),
        explain = if set.direct {
            "Answer any of them, or just write a note: it goes straight to the designer."
        } else {
            "Nothing is planned until you approve them."
        },
    );
    let start = if error.is_some() { count } else { 0 };
    let direct = if set.direct { " data-direct=\"1\"" } else { "" };
    let page = crate::web_design::document(
        &format!("{step} · images to approve"),
        &body,
        Some("review.js"),
    );
    Ok(Some(page.replacen(
        "<body>",
        &format!("<body data-start=\"{start}\"{direct}>"),
        1,
    )))
}

/// One answered round: what the user approved first, with their comments.
fn history_page(task: &Task, step: &str, round: &str) -> Result<String> {
    let id = task.config()?.id;
    let base = format!("/team/{id}/");
    let state = task.state()?;
    let set = state
        .references
        .iter()
        .find(|set| set.step == step && set.round.to_string() == round)
        .with_context(|| format!("no round {round} of {step}"))?;
    let mut items: Vec<&references::Reference> = set.items.iter().collect();
    items.sort_by_key(|item| item.verdict != Some(Verdict::Approved));
    let mut body = format!(
        "<main class=\"page\"><div class=\"page-head\"><h1>{step} · round {round}</h1><p>Answered {when} · made by {by}</p></div>",
        step = escape(step),
        round = set.round,
        when = when(set.answered_at),
        by = escape(&made_by(set)),
    );
    if let Some(comment) = &set.comment {
        body.push_str(&format!(
            "<div class=\"banner good\">Your note: {}</div>",
            escape(comment)
        ));
    }
    let mut tiles = String::new();
    for item in items {
        let verdict = match item.verdict {
            Some(Verdict::Approved) => "<span class=\"pill good\">approved</span>",
            Some(Verdict::Rejected) => "<span class=\"pill bad\">rejected</span>",
            None => "",
        };
        let file = source(&base, set, &item.file);
        let shown = if item.kind.is_image() {
            format!(
                "<a class=\"shot\" href=\"{file}\" target=\"_blank\" rel=\"noreferrer\"><img src=\"{file}\" alt=\"{}\"></a>",
                escape(&item.id)
            )
        } else {
            format!("<a class=\"shot\" href=\"{file}\" target=\"_blank\" rel=\"noreferrer\"></a>")
        };
        let comment = item
            .comment
            .as_ref()
            .map(|comment| format!("<div class=\"comment\">“{}”</div>", escape(comment)))
            .unwrap_or_default();
        let example = item
            .example
            .as_ref()
            .map(|example| {
                format!(
                    "<a href=\"{}\" target=\"_blank\" rel=\"noreferrer\">Your image for it</a>",
                    source(&base, set, &example.file)
                )
            })
            .unwrap_or_default();
        tiles.push_str(&format!(
            "<figure class=\"card tile\">{shown}<figcaption><div class=\"row\"><span class=\"mono\">{id}</span>{verdict}</div><div>{note}</div>{comment}{example}</figcaption></figure>",
            id = escape(&item.id),
            note = escape(&item.note),
        ));
    }
    body.push_str(&format!(
        "<div class=\"section\"><div class=\"grid\">{tiles}</div></div></main>"
    ));
    Ok(crate::web_design::page(
        &format!("{step} · round {round}"),
        &[
            ("Teams", Some("/")),
            (&id, Some(&base)),
            (&format!("{step} · round {round}"), None),
        ],
        &body,
        None,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::devws::fake::FakeDevws;
    use crate::state::{Agent, Order, OrderStatus};

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\nrest";

    struct Fixture {
        _dir: tempfile::TempDir,
        home: Home,
        task: Task,
        devws: FakeDevws,
    }

    impl Fixture {
        fn call(&self, request: &Request) -> Response {
            let route = request.route().to_string();
            let rest: Vec<&str> = route.trim_start_matches("/team/t/").split('/').collect();
            respond(&self.home, &self.devws, &self.task, &rest, request)
        }

        fn get(&self, path: &str) -> Response {
            self.call(&get(path))
        }

        fn text(&self, path: &str) -> String {
            String::from_utf8(self.get(path).body).unwrap()
        }
    }

    fn get(path: &str) -> Request {
        Request {
            method: "GET".into(),
            path: path.into(),
            content_type: String::new(),
            body: Vec::new(),
        }
    }

    fn post(path: &str, content_type: &str, body: Vec<u8>) -> Request {
        Request {
            method: "POST".into(),
            path: path.into(),
            content_type: content_type.into(),
            body,
        }
    }

    fn multipart_body(fields: &[(&str, &[u8])]) -> Vec<u8> {
        let mut body = Vec::new();
        for (name, value) in fields {
            body.extend_from_slice(
                format!("--XyZ\r\nContent-Disposition: form-data; name=\"{name}\"; filename=\"a.png\"\r\n\r\n").as_bytes(),
            );
            body.extend_from_slice(value);
            body.extend_from_slice(b"\r\n");
        }
        body.extend_from_slice(b"--XyZ--\r\n");
        body
    }

    const MULTIPART: &str = "multipart/form-data; boundary=XyZ";

    fn waiting_team() -> Fixture {
        waiting_team_of(false)
    }

    /// A team whose designer shows its round straight to the user, or not.
    fn waiting_team_of(direct: bool) -> Fixture {
        let dir = tempfile::TempDir::new().unwrap();
        let home = Home::at(dir.path().to_path_buf());
        let config: crate::task::TaskConfig =
            toml::from_str("id = \"t\"\nbranch = \"feat/x\"\nworkspace = \"dev-a\"\n").unwrap();
        let task = Task::create(&home, &config).unwrap();
        task.transaction(|tx| {
            tx.state.leader_agent = Some("claude".into());
            tx.state.agents.push(Agent {
                id: "designer-1".into(),
                role: "designer".into(),
                agent: "codex".into(),
                repo: "app".into(),
                session: String::new(),
                pane: "%1".into(),
                writes: false,
                group: Some(Group::Senior),
                lane: None,
                seat: 0,
                live: true,
                unavailable: false,
                ready: true,
                lost: false,
                usage: None,
                shows_references: true,
                direct_rounds: direct,
                paired: false,
            });
            tx.state.orders.push(Order {
                id: "o1".into(),
                step: "G9".into(),
                agent: "designer-1".into(),
                text: "plan".into(),
                allowed: vec![],
                forbidden: vec![],
                check: None,
                base: String::new(),
                status: OrderStatus::Open,
                delivered: true,
                stalled: false,
                plan: None,
                read: vec![],
                targets: vec![],
            });
            Ok(())
        })
        .unwrap();
        let scratch = task.dir().join("workers/designer-1/scratch");
        std::fs::create_dir_all(&scratch).unwrap();
        std::fs::write(scratch.join("a.png"), PNG).unwrap();
        std::fs::write(scratch.join("b.html"), b"<!doctype html><p>mock</p>").unwrap();
        references::add(
            &task,
            "designer-1",
            &scratch.join("a.png"),
            "dense <b>table</b>",
        )
        .unwrap();
        let second = if direct { "a.png" } else { "b.html" };
        references::add(&task, "designer-1", &scratch.join(second), "cards").unwrap();
        references::submit(&task, "designer-1").unwrap();
        let devws = FakeDevws::new(dir.path());
        Fixture {
            _dir: dir,
            home,
            task,
            devws,
        }
    }

    #[test]
    fn the_team_page_puts_what_needs_you_first_then_the_roster() {
        let f = waiting_team();
        let page = f.text("/team/t/");
        let needs = page.find("<h2>Needs you</h2>").expect("in evidence");
        let roster = page.find("<h2>Agent roster</h2>").unwrap();
        assert!(needs < roster, "what waits for you comes first");
        assert!(page.contains("2 images to approve for G9"), "{page}");
        assert!(page.contains("Images to approve</span>") && page.contains("Review images →"));
        assert!(page.contains(
            "<tr><th>Agent</th><th>Group</th><th>Model</th><th>State</th><th>Step</th></tr>"
        ));
        assert!(
            page.contains("<dialog id=\"need-0\""),
            "its row opens a dialog"
        );
        assert!(page.contains("Nothing is planned until you approve them."));
        assert!(page.contains("href=\"/team/t/review/G9\""));
        assert!(page.contains("<strong>designer-1</strong> <span class=\"muted\">designer</span>"));
        assert!(
            page.contains("waits for you"),
            "the designer waits for the user"
        );
        assert!(page.contains("<strong>leader</strong>"));
        assert!(page.contains("dense &lt;b&gt;table&lt;/b&gt;") || !page.contains("<b>table</b>"));
    }

    #[test]
    fn the_head_says_whether_the_teams_dispatcher_runs() {
        use fs2::FileExt;
        let f = waiting_team();
        let page = f.text("/team/t/");
        assert!(
            page.contains("<span class=\"pill\">Stopped</span>"),
            "{page}"
        );
        assert!(page.contains("Leader · claude"), "{page}");
        assert!(page.contains("class=\"circuit\"") && page.contains("aria-hidden=\"true\""));
        let lock = std::fs::File::create(f.task.dir().join("watch.lock")).unwrap();
        lock.try_lock_exclusive().unwrap();
        let page = f.text("/team/t/");
        assert!(
            page.contains("<span class=\"pill good\">Running</span>"),
            "{page}"
        );
    }

    #[test]
    fn reference_images_are_one_strip_with_an_add_button_and_drop_onto_it() {
        let f = waiting_team();
        let page = f.text("/team/t/");
        assert!(page.contains("<h2>Reference images</h2>"));
        assert!(page.contains("No images yet: add, drop or paste one"));
        assert!(page.contains("<div id=\"drop\" class=\"card strip\">"));
        assert!(page.contains(
            "<label class=\"button\">Add reference images<input id=\"image\" type=\"file\""
        ));
        assert!(
            !page.contains("<dialog id=\"viewer\""),
            "no viewer without images"
        );
        for id in [
            "\"drop\"",
            "\"image\"",
            "\"chosen\"",
            "\"give\"",
            "\"viewer-id\"",
            "\"viewer-count\"",
        ] {
            assert!(TEAM_SCRIPT.contains(id), "the script names {id}");
        }
    }

    #[test]
    fn the_team_is_read_with_role_state_step_and_program() {
        let f = waiting_team();
        let members = members(&f.home, &f.task, &f.devws).unwrap();
        assert_eq!(members[0].id, "leader");
        assert_eq!(members[0].group, Group::Cto);
        let designer = &members[1];
        assert_eq!(
            (
                designer.role.as_str(),
                designer.program.as_str(),
                designer.state.as_str(),
                designer.step.as_deref()
            ),
            ("designer", "codex", "waits for you", Some("G9"))
        );
    }

    #[test]
    fn the_page_reloads_only_when_something_changed() {
        let f = waiting_team();
        let before = f.text("/team/t/state.json");
        assert_eq!(
            before,
            f.text("/team/t/state.json"),
            "the same team, the same stamp"
        );
        let given = f.task.dir().join("g.png");
        std::fs::write(&given, PNG).unwrap();
        references::give(&f.task, &given, "").unwrap();
        assert_ne!(before, f.text("/team/t/state.json"));
        let page = f.text("/team/t/");
        let stamp: serde_json::Value = serde_json::from_str(&f.text("/team/t/state.json")).unwrap();
        assert!(page.contains(&format!(
            "data-stamp=\"{}\"",
            stamp["stamp"].as_str().unwrap()
        )));
    }

    #[test]
    fn the_carousel_has_a_slide_per_image_then_the_summary() {
        let f = waiting_team();
        let page = f.text("/team/t/review/G9");
        assert_eq!(page.matches("<section class=\"slide\"").count(), 2);
        assert_eq!(page.matches("<section class=\"slide summary\"").count(), 1);
        assert!(page.contains(
            "designer-1 made 2 images for G9. Nothing is planned until you approve them."
        ));
        assert!(page.contains("src=\"/team/t/file/G9/1/r1.png\""));
        assert!(page.contains("<iframe sandbox src=\"/team/t/file/G9/1/r2.html\""));
        assert!(page.contains("name=\"c_r1\""));
        assert!(page.contains("src=\"/review.js\""));
        assert_eq!(
            f.get("/team/t/review/NOPE").status,
            303,
            "nothing waits there"
        );
    }

    #[test]
    fn a_designers_round_takes_a_note_alone_and_comments_on_unmarked_tries() {
        let f = waiting_team_of(true);
        let page = f.text("/team/t/review/G9");
        assert!(
            page.contains("data-direct=\"1\""),
            "the page sends any answer"
        );
        assert!(page.contains("it goes straight to the designer"), "{page}");
        assert!(page.contains("Send to the designer"));

        let response = f.call(&post(
            "/team/t/answer/G9",
            "application/x-www-form-urlencoded",
            b"c_B=more+like+it&comment=warmer".to_vec(),
        ));
        assert_eq!(response.status, 303);
        let told: Vec<String> = f
            .task
            .state()
            .unwrap()
            .queue
            .iter()
            .filter(|message| message.to == "designer-1")
            .map(|message| message.text.clone())
            .collect();
        let told = told.join("\n");
        assert!(told.contains("warmer\nB: more like it"), "{told}");
        assert!(told.contains("start the next round now"), "{told}");
        assert!(
            f.text("/team/t/?sent=G9")
                .contains("Your answer on G9 went to the designer.")
        );
    }

    #[test]
    fn only_the_files_of_a_round_are_served_with_a_sandbox() {
        let f = waiting_team();
        let mockup = f.get("/team/t/file/G9/1/r2.html");
        assert_eq!(mockup.status, 200);
        assert!(mockup.policy.contains("sandbox"));
        for path in [
            "/team/t/file/G9/1/key",
            "/team/t/file/G9/1/../../key",
            "/team/t/file/G9/2/r1.png",
            "/team/t/user/../state.json",
        ] {
            assert_eq!(f.get(path).status, 404, "{path}");
        }
    }

    #[test]
    fn an_answer_reaches_the_designer_and_shows_in_the_history() {
        let f = waiting_team();
        let body =
            b"v_r1=rejected&c_r1=too+busy&v_r2=approved&c_r2=less%20shadow&comment=calmer".to_vec();
        let response = f.call(&post(
            "/team/t/answer/G9",
            "application/x-www-form-urlencoded",
            body.clone(),
        ));
        assert_eq!(response.status, 303);
        assert_eq!(response.location.as_deref(), Some("/team/t/?sent=G9"));
        let state = f.task.state().unwrap();
        let set = references::approved_for(&state, "G9").unwrap();
        assert_eq!(set.items[1].comment.as_deref(), Some("less shadow"));
        assert!(set.answered_at.is_some());
        assert!(
            state
                .queue
                .iter()
                .any(|message| message.to == "designer-1" && message.text.contains("too busy"))
        );

        let page = f.text("/team/t/?sent=G9");
        assert!(page.contains("Your answer on G9 went to the leader."));
        assert!(
            !page.contains("images to approve for G9"),
            "nothing waits any more"
        );
        assert!(page.contains("href=\"/team/t/history/G9/1\""), "{page}");
        assert!(
            page.contains("Round 1 · <b class=\"good\">Approved</b>")
                && page.contains("approved r2"),
            "{page}"
        );
        let history = f.text("/team/t/history/G9/1");
        assert!(
            history.find(">r2<").unwrap() < history.find(">r1<").unwrap(),
            "approved first"
        );
        assert!(history.contains("“less shadow”") && history.contains("Your note: calmer"));

        let again = f.call(&post(
            "/team/t/answer/G9",
            "application/x-www-form-urlencoded",
            body,
        ));
        assert_eq!(again.status, 400, "a round is answered once");
    }

    #[test]
    fn a_partial_answer_comes_back_with_why_and_what_was_typed() {
        let f = waiting_team();
        let response = f.call(&post(
            "/team/t/answer/G9",
            "application/x-www-form-urlencoded",
            b"v_r1=approved&c_r1=keep+the+grid".to_vec(),
        ));
        assert_eq!(response.status, 400);
        let page = String::from_utf8(response.body).unwrap();
        assert!(page.contains("r2 not answered"), "{page}");
        assert!(
            page.contains("value=\"approved\" checked"),
            "the verdict is kept"
        );
        assert!(
            page.contains(">keep the grid</textarea>"),
            "the comment is kept"
        );
        assert!(page.contains("data-start=\"2\""), "it opens on the summary");
    }

    #[test]
    fn the_user_attaches_an_image_of_theirs_to_one_image() {
        let f = waiting_team();
        let body = multipart_body(&[
            ("v_r1", b"approved"),
            ("f_r1", PNG),
            ("v_r2", b"rejected"),
            ("f_r2", b""),
        ]);
        assert_eq!(
            f.call(&post("/team/t/answer/G9", MULTIPART, body)).status,
            303
        );
        let state = f.task.state().unwrap();
        let set = references::approved_for(&state, "G9").unwrap();
        assert_eq!(
            set.items[0].example.as_ref().unwrap().file,
            "r1-example.png"
        );
        assert!(set.items[1].example.is_none());
        assert_eq!(f.get("/team/t/file/G9/1/r1-example.png").status, 200);
    }

    // The open page reloads when its stamp changes: a new permission (or
    // question, revision, slice) must change it, or it would not show.
    // An install changes what the page draws (a dialog's links): a page
    // opened before it must reload, or the user clicks the old one.
    #[test]
    fn a_new_install_changes_the_pages_stamp() {
        let f = waiting_team();
        let before = stamp_of(&f.home, &f.devws, &f.task, "build 1").unwrap();
        assert_eq!(
            stamp_of(&f.home, &f.devws, &f.task, "build 1").unwrap(),
            before
        );
        assert_ne!(
            stamp_of(&f.home, &f.devws, &f.task, "build 2").unwrap(),
            before
        );
    }

    #[test]
    fn what_newly_needs_you_changes_the_pages_stamp() {
        let f = waiting_team();
        let before = stamp(&f.home, &f.devws, &f.task).unwrap();
        f.task
            .transaction(|tx| {
                tx.state.permissions.push(crate::state::PermissionRequest {
                    id: "p1".into(),
                    tool: "application_workflow".into(),
                    arguments: serde_json::json!({"action": "preview_start"}),
                    effect: crate::state::Effect::External,
                    status: crate::state::PermissionStatus::Pending,
                    asked_at: None,
                });
                Ok(())
            })
            .unwrap();
        assert_ne!(stamp(&f.home, &f.devws, &f.task).unwrap(), before);
        assert!(
            f.text("/team/t/")
                .contains("Start a preview of the app, for you to open")
        );
    }

    #[test]
    fn images_are_given_each_with_its_own_note_or_none_when_one_is_wrong() {
        let f = waiting_team();
        let wrong = multipart_body(&[("image", PNG), ("image", b"#!/bin/sh")]);
        assert_eq!(
            f.call(&post("/team/t/upload", MULTIPART, wrong)).status,
            400
        );
        assert!(
            f.task.state().unwrap().user_references.is_empty(),
            "none kept"
        );

        let body = multipart_body(&[
            ("image", PNG),
            ("note_0", b"the cards on the left"),
            ("image", PNG),
            ("note_1", b""),
        ]);
        let response = f.call(&post("/team/t/upload", MULTIPART, body));
        assert_eq!(response.status, 303);
        let given = f.task.state().unwrap().user_references;
        assert_eq!(given.len(), 2);
        assert_eq!(given[0].note, "the cards on the left");
        assert_eq!(given[1].note, "");
        let page = f.text("/team/t/");
        assert_eq!(
            page.matches("class=\"thumb\"").count(),
            2,
            "small thumbnails, not big tiles"
        );
        assert!(page.contains("data-note=\"the cards on the left\""));
        assert!(page.contains("data-src=\"/team/t/user/u1.png\""));
        assert!(page.contains("data-remove=\"/team/t/remove/u2\""));
        assert_eq!(
            page.matches("<dialog id=\"viewer\"").count(),
            1,
            "one viewer for all"
        );

        let removed = f.call(&post(
            "/team/t/remove/u1",
            "application/x-www-form-urlencoded",
            Vec::new(),
        ));
        assert_eq!(removed.status, 303);
        assert_eq!(f.task.state().unwrap().user_references.len(), 1);
        assert_eq!(f.get("/team/t/user/u1.png").status, 404);
    }
}
