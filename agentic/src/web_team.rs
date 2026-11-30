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

pub const STYLE: &str = "*{box-sizing:border-box}[hidden]{display:none!important}body{font:15px/1.5 system-ui,sans-serif;margin:0;color:#1d1f24;background:#f5f5f2}main{max-width:1180px;margin:0 auto;padding:20px 20px 48px}header{display:flex;align-items:baseline;gap:16px;flex-wrap:wrap}h1{font-size:22px;margin:0}h2{font-size:15px;text-transform:uppercase;letter-spacing:.06em;color:#555;margin:32px 0 10px}a{color:#1f5fbf}.link{color:#1f5fbf;text-decoration:underline;font-weight:600}.muted{color:#6b6f76}.alert{color:#b3261e;font-weight:600}.teams li{margin:6px 0}.approve{background:#fff7e0;border:2px solid #e0a800;border-radius:10px;padding:14px 16px;margin:10px 0}.approve .what{font-size:17px;font-weight:600}.approve .thumbs{display:flex;gap:8px;margin:10px 0;overflow-x:auto}.approve .thumbs img{height:90px;border:1px solid #ddd;border-radius:4px;background:#fff}.button{display:inline-block;background:#1d1f24;color:#fff;border-radius:6px;padding:8px 18px;text-decoration:none;font-weight:600;border:0;font:inherit;cursor:pointer}.button:disabled{opacity:.4;cursor:default}table{border-collapse:collapse;width:100%;background:#fff;border:1px solid #e2e2de;border-radius:8px}td,th{text-align:left;padding:7px 10px;border-bottom:1px solid #eee;vertical-align:top}th{font-size:12px;color:#6b6f76;font-weight:600}.state{white-space:nowrap}.state.you{color:#b3261e;font-weight:600}.state.working{color:#1a7f37}.group{color:#6b6f76;font-size:12px;text-transform:uppercase}.given{display:flex;flex-wrap:wrap;gap:12px}.given figure{margin:0;width:200px;background:#fff;border:1px solid #e2e2de;border-radius:8px;padding:8px}.given img{width:100%;border-radius:4px}.given figcaption{font-size:13px}.quiet{background:none;color:#b3261e;border:none;padding:0;cursor:pointer;font:inherit;font-size:13px}.drop{border:2px dashed #b9b9b4;border-radius:10px;padding:22px;text-align:center;color:#555;background:#fff;cursor:pointer}.drop.over{border-color:#1d1f24;background:#eee}.pick{text-decoration:underline;cursor:pointer}.chosen{display:flex;flex-direction:column;gap:8px;margin:12px 0}.chosen div{display:flex;gap:10px;align-items:center}.chosen img{height:56px;border:1px solid #ddd;border-radius:4px}.chosen input{flex:1;font:inherit;padding:6px}.history li{margin:4px 0}.notice{background:#e6f4ea;border:1px solid #9fd3ad;border-radius:8px;padding:10px 14px}.error{background:#fde8e8;border:1px solid #e0a0a0;border-radius:8px;padding:10px 14px}.review{height:100vh;display:flex;flex-direction:column}.bar{display:flex;align-items:center;gap:14px;padding:10px 16px;background:#1d1f24;color:#fff;flex-wrap:wrap}.bar a{color:#cfe0ff}.dots{display:flex;gap:6px}.dots button{width:14px;height:14px;border-radius:50%;border:2px solid #fff;background:none;padding:0;cursor:pointer}.dots button.done{background:#7bd88f;border-color:#7bd88f}.dots button.here{outline:2px solid #ffd54a;outline-offset:2px}.arrow{background:#fff;color:#1d1f24;border:0;border-radius:6px;padding:4px 14px;font:inherit;font-weight:700;cursor:pointer}.explain{margin:0;padding:8px 16px;background:#fff7e0;border-bottom:1px solid #e9d9a6}form.slides{flex:1;display:flex;min-height:0}.slide{flex:1;display:flex;flex-direction:column;min-height:0;padding:12px 16px;gap:10px}.stage{flex:1;min-height:0;display:flex;align-items:center;justify-content:center;background:#fff;border:1px solid #e2e2de;border-radius:8px}.stage img{max-width:100%;max-height:100%;object-fit:contain;cursor:zoom-in}.stage iframe{width:100%;height:100%;border:0}.answer{display:grid;grid-template-columns:1fr 2fr;gap:12px;align-items:start}.answer .note{margin:0}.choice{display:flex;gap:10px;margin-top:6px}.choice label{border:2px solid #ccc;border-radius:6px;padding:5px 14px;cursor:pointer;background:#fff}.choice input{margin-right:6px}.choice label:has(input[value=approved]:checked){border-color:#1a7f37;background:#e6f4ea}.choice label:has(input[value=rejected]:checked){border-color:#b3261e;background:#fde8e8}textarea{width:100%;min-height:64px;font:inherit;padding:6px}.summary{overflow:auto}.summary ol li{margin:6px 0}.summary .missing{color:#b3261e;font-weight:600}#zoom{position:fixed;inset:0;background:rgba(0,0,0,.85);overflow:auto;cursor:zoom-out;z-index:10}#zoom img{display:block;margin:auto;max-width:none}.slide.over{outline:3px dashed #1d1f24}.attach{font-size:13px}.attach .chosen-one{font-weight:600}@media (max-width:700px){.answer{grid-template-columns:1fr}}";

/// The team page's script: images to give (each with its own note, from a
/// drop, a paste or a choice) and the refresh while nothing is being typed.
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
  zone.addEventListener("click", (event) => { if (event.target === zone) input.click(); });
  document.addEventListener("paste", (event) => { if (event.clipboardData.files.length) { event.preventDefault(); take(event.clipboardData.files); } });
  input.addEventListener("change", render);
}
const stamp = document.body.dataset.stamp;
setInterval(async () => {
  const busy = (input && input.files.length) || document.activeElement?.matches("input, textarea");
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
    if (verdict) {
      words.textContent = " — " + (verdict.value === "approved" ? "approved" : "rejected") + (comment ? ": " + comment : "");
    } else {
      words.textContent = " — not answered yet";
      words.className = "missing";
    }
    item.append(link, words);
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
  count.textContent = at === images ? "Your answer" : (at + 1) + " of " + images;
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
    let result = match (request.method.as_str(), rest) {
        ("GET", [""]) => team_page(home, devws, task, query(request, "sent").as_deref(), None)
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
        let page = team_page(home, devws, task, None, Some(&format!("{error:#}")))
            .unwrap_or_else(|_| escape(&format!("{error:#}")));
        Response::page(400, page)
    })
}

fn query(request: &Request, name: &str) -> Option<String> {
    let query = request.path.split_once('?')?.1;
    form_fields(query.as_bytes()).remove(name)
}

/// What changes when the page should show something new: the team's
/// states, what waits, the user's images and the answers.
fn stamp(home: &Home, devws: &dyn Devws, task: &Task) -> Result<String> {
    let state = task.state()?;
    let members: Vec<String> = members(home, task, devws)?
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
    use sha2::Digest;
    let digest = sha2::Sha256::digest(format!("{members:?}{rounds:?}{given:?}").as_bytes());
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
    references::answer(
        task,
        step,
        &answers,
        form.get("comment").map(String::as_str),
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

fn source(base: &str, set: &ReferenceSet, file: &str) -> String {
    format!(
        "{base}file/{}/{}/{}",
        escape(&set.step),
        set.round,
        escape(file)
    )
}

fn waiting_card(base: &str, set: &ReferenceSet) -> String {
    let thumbs: String = set
        .items
        .iter()
        .filter(|item| item.kind.is_image())
        .map(|item| {
            format!(
                "<img src=\"{}\" alt=\"{}\">",
                source(base, set, &item.file),
                escape(&item.id)
            )
        })
        .collect();
    let by = if set.agent == crate::state::LEADER {
        "the team".to_string()
    } else {
        set.agent.clone()
    };
    format!(
        "<div class=\"approve\"><div class=\"what\">🖼 {count} to approve · {step}</div><div class=\"muted\">Made by {by}. Nothing is planned until you approve them.</div><div class=\"thumbs\">{thumbs}</div><a class=\"button\" href=\"{base}review/{step}\">Review them, one by one →</a></div>",
        count = references::images(set.items.len()),
        step = escape(&set.step),
        by = escape(&by),
    )
}

fn team_page(
    home: &Home,
    devws: &dyn Devws,
    task: &Task,
    sent: Option<&str>,
    error: Option<&str>,
) -> Result<String> {
    let id = task.config()?.id;
    let base = format!("/team/{id}/");
    let state = task.state()?;
    let mut body = format!(
        "<main><header><a href=\"/\">devws</a><h1>{}</h1><span class=\"muted\">team</span></header>",
        escape(&id)
    );
    if let Some(step) = sent {
        body.push_str(&format!(
            "<p class=\"notice\">Your answer on {} went to the leader.</p>",
            escape(step)
        ));
    }
    if let Some(error) = error {
        body.push_str(&format!("<p class=\"error\">{}</p>", escape(error)));
    }
    let waiting = references::waiting(&state);
    if !waiting.is_empty() {
        body.push_str("<h2>Images to approve</h2>");
        for set in waiting {
            body.push_str(&waiting_card(&base, set));
        }
    }
    body.push_str("<h2>Team</h2><table><tr><th>Group</th><th>Agent</th><th>Program · model</th><th>State</th><th>Step</th></tr>");
    for member in members(home, task, devws)? {
        let class = match member.state.as_str() {
            "waits for you" => "state you",
            "working" => "state working",
            _ => "state",
        };
        let program = match &member.model {
            Some(model) => format!("{} · {model}", member.program),
            None => member.program.clone(),
        };
        body.push_str(&format!(
            "<tr><td class=\"group\">{group}</td><td><strong>{id}</strong> <span class=\"muted\">{role}</span></td><td>{program}</td><td class=\"{class}\">{state}</td><td>{step}</td></tr>",
            group = member.group.label(),
            id = escape(&member.id),
            role = escape(&member.role),
            program = escape(&program),
            state = escape(&member.state),
            step = escape(member.step.as_deref().unwrap_or("")),
        ));
    }
    body.push_str("</table>");
    body.push_str("<h2>Your reference images</h2><p class=\"muted\">Examples of what you like. The leader and every designer see them, with your note.</p><div class=\"given\">");
    for item in &state.user_references {
        let image = format!("{base}user/{}", escape(&item.file));
        let note = if item.note.is_empty() {
            "<span class=\"muted\">no note</span>".to_string()
        } else {
            escape(&item.note)
        };
        body.push_str(&format!(
            "<figure><a href=\"{image}\" target=\"_blank\" rel=\"noreferrer\"><img src=\"{image}\" alt=\"{id}\"></a><figcaption><strong>{id}</strong> {note}</figcaption><form method=\"post\" action=\"{base}remove/{id}\"><button type=\"submit\" class=\"quiet\">Remove</button></form></figure>",
            id = escape(&item.id),
        ));
    }
    body.push_str(&format!("</div><form method=\"post\" action=\"{base}upload\" enctype=\"multipart/form-data\"><p id=\"drop\" class=\"drop\">Drop images here, paste a screenshot (Ctrl+V), or <label class=\"pick\">choose files<input id=\"image\" type=\"file\" name=\"image\" multiple accept=\"image/png,image/jpeg,image/webp,image/svg+xml\" hidden></label></p><div id=\"chosen\" class=\"chosen\"></div><button id=\"give\" class=\"button\" type=\"submit\" disabled>Give these images to the team</button></form>"));
    let answered: Vec<&ReferenceSet> = state
        .references
        .iter()
        .filter(|set| matches!(set.status, SetStatus::Approved | SetStatus::Rejected))
        .rev()
        .collect();
    if !answered.is_empty() {
        body.push_str("<h2>History</h2><ul class=\"history\">");
        for set in answered {
            let approved: Vec<&str> = set
                .items
                .iter()
                .filter(|item| item.verdict == Some(Verdict::Approved))
                .map(|item| item.id.as_str())
                .collect();
            let result = if approved.is_empty() {
                "all rejected".to_string()
            } else {
                format!("approved {}", approved.join(", "))
            };
            body.push_str(&format!(
                "<li><a class=\"link\" href=\"{base}history/{step}/{round}\">{step}</a> <span class=\"muted\">· {when} · round {round} · {result}</span></li>",
                step = escape(&set.step),
                round = set.round,
                when = when(set.answered_at),
                result = escape(&result),
            ));
        }
        body.push_str("</ul>");
    }
    body.push_str("</main>");
    let page = crate::web::frame(&format!("{id} · devws"), &body, Some("team.js"));
    Ok(page.replacen(
        "<body>",
        &format!("<body data-stamp=\"{}\">", stamp(home, devws, task)?),
        1,
    ))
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
            "<section class=\"slide\" data-id=\"{id}\" hidden><div class=\"stage\">{shown}</div><div class=\"answer\"><div><p class=\"note\"><strong>{id}</strong> · {note}</p><div class=\"choice\"><label><input type=\"radio\" name=\"v_{id}\" value=\"approved\"{approve}>Approve</label><label><input type=\"radio\" name=\"v_{id}\" value=\"rejected\"{reject}>Reject</label></div></div><div><textarea name=\"c_{id}\" placeholder=\"Your comment on this image (optional): what to keep, what to change\">{comment}</textarea><div class=\"attach muted\">An image of yours for this one (optional): drop or paste it here, or <label class=\"pick\">choose it<input type=\"file\" name=\"f_{id}\" accept=\"image/png,image/jpeg,image/webp,image/svg+xml\" hidden></label> <span class=\"chosen-one\"></span></div></div></div></section>",
            id = escape(&item.id),
            note = escape(&item.note),
            approve = checked("approved"),
            reject = checked("rejected"),
            comment = escape(typed.get(&format!("c_{}", item.id)).map(String::as_str).unwrap_or("")),
        ));
    }
    let error_line = error
        .map(|error| format!("<p class=\"error\">{}</p>", escape(error)))
        .unwrap_or_default();
    slides.push_str(&format!(
        "<section class=\"slide summary\" hidden><h2>Your answer</h2>{error_line}<ol id=\"summary\"></ol><p>A note on the whole round (optional):</p><textarea name=\"comment\" placeholder=\"What all of them should keep or change\">{comment}</textarea><p><button class=\"button\" type=\"submit\">Send to the leader</button> <span class=\"muted\">Approve at least one and the designer plans from it; reject all and it makes new ones from your comments.</span></p></section>",
        comment = escape(typed.get("comment").map(String::as_str).unwrap_or("")),
    ));
    let body = format!(
        "<div class=\"review\"><div class=\"bar\"><a href=\"{base}\">← {team}</a><strong>{step}</strong><span id=\"count\"></span><nav class=\"dots\">{dots}</nav><button type=\"button\" id=\"prev\" class=\"arrow\" aria-label=\"previous\">←</button><button type=\"button\" id=\"next\" class=\"arrow\" aria-label=\"next\">→</button></div><p class=\"explain\">{by} made {images} for {step}. Nothing is planned until you approve them. Approve or reject each one (← → to move, click an image to zoom), then send.</p><form class=\"slides\" method=\"post\" action=\"{base}answer/{step}\" enctype=\"multipart/form-data\">{slides}</form></div><div id=\"zoom\" hidden><img alt=\"zoomed image\"></div>",
        team = escape(&id),
        step = escape(step),
        by = escape(&by),
        images = references::images(count),
    );
    let start = if error.is_some() { count } else { 0 };
    let page = crate::web::frame(
        &format!("{step} · images to approve"),
        &body,
        Some("review.js"),
    );
    Ok(Some(page.replacen(
        "<body>",
        &format!("<body data-start=\"{start}\">"),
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
        "<main><header><a href=\"{base}\">← {team}</a><h1>{step} · round {round}</h1><span class=\"muted\">{when}</span></header>",
        team = escape(&id),
        step = escape(step),
        round = set.round,
        when = when(set.answered_at),
    );
    if let Some(comment) = &set.comment {
        body.push_str(&format!("<p>Your note: {}</p>", escape(comment)));
    }
    body.push_str("<div class=\"given\">");
    for item in items {
        let verdict = match item.verdict {
            Some(Verdict::Approved) => "<span class=\"state working\">approved</span>",
            Some(Verdict::Rejected) => "<span class=\"alert\">rejected</span>",
            None => "",
        };
        let file = source(&base, set, &item.file);
        let shown = if item.kind.is_image() {
            format!(
                "<a href=\"{file}\" target=\"_blank\" rel=\"noreferrer\"><img src=\"{file}\" alt=\"{}\"></a>",
                escape(&item.id)
            )
        } else {
            format!(
                "<a class=\"link\" href=\"{file}\" target=\"_blank\" rel=\"noreferrer\">open the mockup</a>"
            )
        };
        let comment = item
            .comment
            .as_ref()
            .map(|comment| format!("<br>“{}”", escape(comment)))
            .unwrap_or_default();
        let example = item
            .example
            .as_ref()
            .map(|example| {
                format!(
                    "<br><a class=\"link\" href=\"{}\" target=\"_blank\" rel=\"noreferrer\">your image for it</a>",
                    source(&base, set, &example.file)
                )
            })
            .unwrap_or_default();
        body.push_str(&format!(
            "<figure>{shown}<figcaption><strong>{id}</strong> {verdict} · {note}{comment}{example}</figcaption></figure>",
            id = escape(&item.id),
            note = escape(&item.note),
        ));
    }
    body.push_str("</div></main>");
    Ok(crate::web::frame(
        &format!("{step} · round {round}"),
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
        references::add(&task, "designer-1", &scratch.join("b.html"), "cards").unwrap();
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
    fn the_team_page_puts_the_images_to_approve_first_then_the_team() {
        let f = waiting_team();
        let page = f.text("/team/t/");
        let approve = page.find("Images to approve").expect("in evidence");
        let team = page.find("<h2>Team</h2>").unwrap();
        assert!(approve < team, "what waits for you comes first");
        assert!(page.contains("2 images to approve · G9"), "{page}");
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
            !page.contains("Images to approve"),
            "nothing waits any more"
        );
        assert!(page.contains("href=\"/team/t/history/G9/1\""), "{page}");
        assert!(page.contains("round 1 · approved r2"));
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
        assert!(page.contains("the cards on the left") && page.contains("no note"));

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
