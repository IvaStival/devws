//! Design references: before a designer plans an interface, it shows the
//! user a few directions (images or static HTML mockups), and the user
//! approves or rejects each one. The user can give images of their own,
//! which every designer can read. Only the user answers: the leader has no
//! tool for it.

use crate::log::Kind as LogKind;
use crate::state::{LEADER, State};
use crate::task::Task;
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The most a reference file may weigh.
const MAX_BYTES: u64 = 10 * 1024 * 1024;
/// The most references a round may show: a designer's quick round of
/// different looks runs to about a dozen.
const MAX_PER_ROUND: usize = 12;
/// Where a read-only worker's scratch folder is mounted in its container.
const SCRATCH_MOUNT: &str = "/scratch";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileKind {
    Png,
    Jpeg,
    Webp,
    Svg,
    Html,
}

impl FileKind {
    /// What a file is, from its first bytes: its name can say anything.
    pub fn of(bytes: &[u8]) -> Option<FileKind> {
        if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            return Some(FileKind::Png);
        }
        if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
            return Some(FileKind::Jpeg);
        }
        if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
            return Some(FileKind::Webp);
        }
        let text = std::str::from_utf8(&bytes[..bytes.len().min(4096)]).ok()?;
        let start = text.trim_start().to_ascii_lowercase();
        if start.starts_with("<svg") || (start.starts_with("<?xml") && start.contains("<svg")) {
            return Some(FileKind::Svg);
        }
        if start.starts_with("<!doctype html") || start.starts_with("<html") {
            return Some(FileKind::Html);
        }
        None
    }

    pub fn extension(self) -> &'static str {
        match self {
            FileKind::Png => "png",
            FileKind::Jpeg => "jpg",
            FileKind::Webp => "webp",
            FileKind::Svg => "svg",
            FileKind::Html => "html",
        }
    }

    pub fn content_type(self) -> &'static str {
        match self {
            FileKind::Png => "image/png",
            FileKind::Jpeg => "image/jpeg",
            FileKind::Webp => "image/webp",
            FileKind::Svg => "image/svg+xml",
            FileKind::Html => "text/html; charset=utf-8",
        }
    }

    /// A picture an agent's model can look at: PNG, JPEG or WebP.
    pub fn is_picture(self) -> bool {
        matches!(self, FileKind::Png | FileKind::Jpeg | FileKind::Webp)
    }

    pub fn is_image(self) -> bool {
        self != FileKind::Html
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Approved,
    Rejected,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SetStatus {
    /// The designer is adding references.
    Drafting,
    /// Shown to the user, who has not answered.
    Waiting,
    /// The user approved at least one: the designer may plan.
    Approved,
    /// The user rejected them all: the designer shows a new round.
    Rejected,
    /// No longer asked of the user: its step was finished, or the leader
    /// took it back because the work moved on.
    Withdrawn,
}

/// One direction shown to the user, or one image the user gave.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Reference {
    pub id: String,
    /// Its file name in its folder (`r1.html`).
    pub file: String,
    pub kind: FileKind,
    pub note: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verdict: Option<Verdict>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
    /// An image the user attached to their answer: what they mean, shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub example: Option<Example>,
}

/// The user's own image for one reference, kept beside it (`r2-example.png`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Example {
    pub file: String,
    pub kind: FileKind,
}

/// The references a designer shows for one step, round by round.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReferenceSet {
    pub step: String,
    pub agent: String,
    pub round: u32,
    pub status: SetStatus,
    pub items: Vec<Reference>,
    /// The user's comment on the whole round.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
    /// When the user answered it (seconds since 1970), for the history.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answered_at: Option<u64>,
    /// Why it was withdrawn, when it was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub withdrawn: Option<String>,
    /// Shown straight to the user, its tries named by letters, answered
    /// quickly (the built-in designer's rounds).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub direct: bool,
    /// The designer's contact sheet of the whole round, in its folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sheet: Option<String>,
    /// An image the user gave with a quick answer, in its folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub example: Option<Example>,
}

impl ReferenceSet {
    pub fn folder(&self, task: &Task) -> PathBuf {
        round_folder(task, &self.step, self.round)
    }
}

fn round_folder(task: &Task, step: &str, round: u32) -> PathBuf {
    task.dir()
        .join("references")
        .join(step)
        .join(round.to_string())
}

pub fn user_folder(task: &Task) -> PathBuf {
    task.dir().join("references").join("user")
}

/// The latest round of a step.
pub fn latest<'a>(state: &'a State, step: &str) -> Option<&'a ReferenceSet> {
    state
        .references
        .iter()
        .filter(|set| set.step == step)
        .max_by_key(|set| set.round)
}

/// The round the user approved for a step, if any.
pub fn approved_for<'a>(state: &'a State, step: &str) -> Option<&'a ReferenceSet> {
    latest(state, step).filter(|set| set.status == SetStatus::Approved)
}

/// The sets waiting for the user's answer.
pub fn waiting(state: &State) -> Vec<&ReferenceSet> {
    state
        .references
        .iter()
        .filter(|set| set.status == SetStatus::Waiting)
        .collect()
}

/// The agent showed references for its order and waits for the user: its
/// idle turn is not a stall.
pub fn waits_for_user(state: &State, agent: &str) -> bool {
    state.open_order_of(agent).is_some_and(|order| {
        latest(state, &order.step)
            .is_some_and(|set| set.agent == agent && set.status == SetStatus::Waiting)
    })
}

/// Why a planner's plan for `step` must wait, if its role shows references.
pub fn plan_refusal(state: &State, agent: &str, step: &str) -> Option<String> {
    // A direct designer's brief has no plan: its approved round is the result.
    let shows = state
        .agent(agent)
        .is_some_and(|agent| agent.shows_references && !agent.direct_rounds);
    if !shows || approved_for(state, step).is_some() {
        return None;
    }
    let now = match latest(state, step).map(|set| set.status) {
        Some(SetStatus::Waiting) => "the user has not answered yet: end your turn and wait",
        Some(SetStatus::Rejected) => {
            "the user rejected the last round: read their comments (references_status) and show a new one"
        }
        _ => "show the user 2–3 directions first (references_add, then references_submit)",
    };
    Some(format!(
        "your role plans only from references the user approved; {now}"
    ))
}

/// Reads a reference file, refusing what is not an image or HTML page.
fn read_reference(path: &Path) -> Result<(Vec<u8>, FileKind)> {
    let size = std::fs::metadata(path)
        .with_context(|| format!("reading {}", path.display()))?
        .len();
    ensure!(
        size <= MAX_BYTES,
        "{} is {} MB; a reference may be at most {} MB",
        path.display(),
        size / (1024 * 1024),
        MAX_BYTES / (1024 * 1024)
    );
    let bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    let kind = FileKind::of(&bytes).with_context(|| {
        format!(
            "{} is not a PNG, JPEG, WebP or SVG image or an HTML page",
            path.display()
        )
    })?;
    Ok((bytes, kind))
}

pub(crate) fn write_file(folder: &Path, name: &str, bytes: &[u8]) -> Result<()> {
    std::fs::create_dir_all(folder)?;
    let file = folder.join(name);
    let temporary = file.with_extension("tmp");
    std::fs::write(&temporary, bytes)?;
    std::fs::rename(&temporary, &file)?;
    Ok(())
}

/// A worker's `/scratch/…` path on this machine; refuses anything outside
/// its scratch folder.
pub fn scratch_file(task: &Task, agent: &str, path: &str) -> Result<PathBuf> {
    let scratch = scratch_folder(task, agent);
    let relative = path
        .strip_prefix(SCRATCH_MOUNT)
        .map(|rest| rest.trim_start_matches('/'))
        .unwrap_or(path);
    let file = scratch
        .join(relative)
        .canonicalize()
        .with_context(|| format!("{path} is not a file in your /scratch"))?;
    let root = scratch.canonicalize().context("you have no /scratch")?;
    ensure!(
        file.starts_with(&root) && file.is_file(),
        "{path} is not a file in your /scratch"
    );
    Ok(file)
}

pub(crate) fn scratch_folder(task: &Task, agent: &str) -> PathBuf {
    task.dir().join("workers").join(agent).join("scratch")
}

fn new_round(step: &str, agent: &str, round: u32, direct: bool) -> ReferenceSet {
    ReferenceSet {
        step: step.to_string(),
        agent: agent.to_string(),
        round,
        status: SetStatus::Drafting,
        items: Vec::new(),
        comment: None,
        answered_at: None,
        withdrawn: None,
        direct,
        sheet: None,
        example: None,
    }
}

/// A direct round's name for its `index`-th try of the step: A…Z, then
/// AA, AB…
fn letter(index: usize) -> String {
    let mut name = String::new();
    let mut rest = index + 1;
    while rest > 0 {
        rest -= 1;
        name.insert(0, char::from(b'A' + (rest % 26) as u8));
        rest /= 26;
    }
    name
}

/// Adds an image to the round an agent is drafting for its order's step.
/// Any agent may show the user what it made; only a role that shows
/// references waits for the approval before it plans. The file is copied,
/// so what the user sees cannot change after.
pub fn add(task: &Task, agent: &str, file: &Path, note: &str) -> Result<String> {
    ensure!(
        !note.trim().is_empty(),
        "say in the note what this image shows and what the user should look at"
    );
    let (bytes, kind) = read_reference(file)?;
    task.transaction(|tx| {
        let step = tx
            .state
            .open_order_of(agent)
            .map(|order| order.step.clone())
            .context("references are for the step of your open order")?;
        let direct = tx
            .state
            .agent(agent)
            .is_some_and(|found| found.direct_rounds);
        // Telegram and the terminal show pictures only.
        ensure!(
            !direct || kind.is_picture(),
            "{} is not a picture: render it to a PNG first (Chrome headless or cairosvg in your /scratch), then add the PNG",
            file.display()
        );
        let round = match latest(&tx.state, &step).map(|set| (set.status, set.round)) {
            Some((SetStatus::Drafting, round)) => round,
            Some((SetStatus::Waiting, _)) => bail!("the user has not answered your references yet"),
            Some((SetStatus::Approved, _)) if direct => {
                bail!("the user approved a direction for {step}: write it down and report your order done")
            }
            Some((SetStatus::Approved, _)) => {
                bail!("the user approved references for {step}: write your plan")
            }
            Some((SetStatus::Rejected | SetStatus::Withdrawn, round)) => {
                tx.state
                    .references
                    .push(new_round(&step, agent, round + 1, direct));
                round + 1
            }
            None => {
                tx.state.references.push(new_round(&step, agent, 1, direct));
                1
            }
        };
        // A direct round's tries go on from the letters of the rounds before.
        let earlier: usize = tx
            .state
            .references
            .iter()
            .filter(|set| set.step == step && set.round < round)
            .map(|set| set.items.len())
            .sum();
        let set = tx
            .state
            .references
            .iter_mut()
            .find(|set| set.step == step && set.round == round)
            .expect("the round exists");
        ensure!(
            set.items.len() < MAX_PER_ROUND,
            "a round shows at most {MAX_PER_ROUND} references"
        );
        let id = if set.direct {
            letter(earlier + set.items.len())
        } else {
            format!("r{}", set.items.len() + 1)
        };
        let name = format!("{id}.{}", kind.extension());
        write_file(&round_folder(task, &step, round), &name, &bytes)?;
        set.items.push(Reference {
            id: id.clone(),
            file: name,
            kind,
            note: note.trim().to_string(),
            verdict: None,
            comment: None,
            example: None,
        });
        Ok(id)
    })
}

/// "1 image", "6 images".
pub fn images(count: usize) -> String {
    if count == 1 {
        "1 image".to_string()
    } else {
        format!("{count} images")
    }
}

/// What the leader hears when images wait for the user: the one sentence
/// to pass on, word for word, so the user always reads the same plain thing.
pub fn tell_the_user(task_id: &str, made_by: &str, count: usize, step: &str) -> String {
    format!(
        "Images wait for the user's approval (step {step}). Tell the user now, first in your reply and in these words:\n\n\"{made_by} made {} for {step}. Nothing is planned until you approve them: {}\"\n\nOnly the user answers, on that page or on the board's NEEDS YOU line; never approve or reject them in chat. Their answer comes to you.",
        images(count),
        crate::web::review_url(task_id, step)
    )
}

/// Shows the drafted round to the user, and tells the leader.
#[cfg(test)]
pub fn submit(task: &Task, agent: &str) -> Result<(String, usize)> {
    submit_with_sheet(task, agent, None)
}

/// `submit`, keeping the designer's contact sheet of the round (a picture of
/// all its tries, labelled) for the places that show one image first. A
/// direct round goes to the user as it is: the leader is only informed.
pub fn submit_with_sheet(
    task: &Task,
    agent: &str,
    sheet: Option<&Path>,
) -> Result<(String, usize)> {
    let task_id = task.config()?.id;
    let sheet = match sheet {
        Some(path) => {
            let (bytes, kind) = read_reference(path)?;
            ensure!(
                kind.is_picture(),
                "the contact sheet must be a PNG, JPEG or WebP picture"
            );
            Some((bytes, kind))
        }
        None => None,
    };
    task.transaction(|tx| {
        let step = tx
            .state
            .open_order_of(agent)
            .map(|order| order.step.clone())
            .context("references are for the step of your open order")?;
        let set = tx
            .state
            .references
            .iter_mut()
            .filter(|set| set.step == step)
            .max_by_key(|set| set.round)
            .filter(|set| set.status == SetStatus::Drafting)
            .context("add your references first (references_add)")?;
        ensure!(
            !set.items.is_empty(),
            "add your references first (references_add)"
        );
        if let Some((bytes, kind)) = &sheet {
            let name = format!("sheet.{}", kind.extension());
            write_file(&set.folder(task), &name, bytes)?;
            set.sheet = Some(name);
        }
        set.status = SetStatus::Waiting;
        let (round, count, direct) = (set.round, set.items.len(), set.direct);
        if direct {
            let letters = match (set.items.first(), set.items.last()) {
                (Some(first), Some(last)) if first.id != last.id => {
                    format!("{}–{}", first.id, last.id)
                }
                (Some(only), _) => only.id.clone(),
                _ => String::new(),
            };
            tx.state.notify(format!(
                "{agent}'s round {round} for {step} ({letters}) waits for the user, who answers it directly; nothing to do."
            ));
        } else {
            tx.state
                .say(LEADER, tell_the_user(&task_id, agent, count, &step));
        }
        tx.log(
            LogKind::Plan,
            Some(agent),
            Some(&step),
            &format!("{count} design references wait for the user (round {round})"),
        );
        Ok((step, count))
    })
}

/// The leader shows the user images the team already made for a step (a
/// worker's mockups in its lane, say) as a round waiting for the user's
/// answer, each with a note on what to look at. Only files in this task's
/// folder: the leader shows the team's work, not files from elsewhere.
pub fn show(task: &Task, step: &str, images: &[(PathBuf, String)]) -> Result<u32> {
    ensure!(!images.is_empty(), "name the images to show");
    ensure!(
        images.len() <= MAX_PER_ROUND,
        "a round shows at most {MAX_PER_ROUND} images"
    );
    let root = task.dir().canonicalize()?;
    let mut files = Vec::new();
    for (path, note) in images {
        ensure!(
            !note.trim().is_empty(),
            "{}: say in its note what the user should look at",
            path.display()
        );
        let file = path
            .canonicalize()
            .with_context(|| format!("{} is not a file", path.display()))?;
        ensure!(
            file.starts_with(&root) && file.is_file(),
            "{} is not a file of this task (its lanes or the workers' scratch)",
            path.display()
        );
        let (bytes, kind) = read_reference(&file)?;
        files.push((bytes, kind, note.trim().to_string()));
    }
    task.transaction(|tx| {
        ensure!(
            tx.state.steps.iter().any(|known| known.id == step),
            "{step} is not a step of this task"
        );
        let round = match latest(&tx.state, step).map(|set| (set.status, set.round, &set.agent)) {
            Some((SetStatus::Drafting | SetStatus::Waiting, _, agent)) => {
                bail!("{agent} already has a round of {step} open for the user")
            }
            Some((_, round, _)) => round + 1,
            None => 1,
        };
        let folder = round_folder(task, step, round);
        let mut items = Vec::new();
        for (index, (bytes, kind, note)) in files.iter().enumerate() {
            let id = format!("r{}", index + 1);
            let name = format!("{id}.{}", kind.extension());
            write_file(&folder, &name, bytes)?;
            items.push(Reference {
                id,
                file: name,
                kind: *kind,
                note: note.clone(),
                verdict: None,
                comment: None,
                example: None,
            });
        }
        let count = items.len();
        tx.state.references.push(ReferenceSet {
            step: step.to_string(),
            agent: LEADER.to_string(),
            round,
            status: SetStatus::Waiting,
            items,
            comment: None,
            answered_at: None,
            withdrawn: None,
            direct: false,
            sheet: None,
            example: None,
        });
        tx.log(
            LogKind::Plan,
            Some(LEADER),
            Some(step),
            &format!("{count} images wait for the user (round {round})"),
        );
        Ok(round)
    })
}

/// Takes a round back from the user: the open one of `step` (waiting, or
/// being drafted) is withdrawn, with why. The agent that made it is told,
/// when it still works on the step. The leader does it when the images no
/// longer matter for the work.
pub fn withdraw(task: &Task, step: &str, reason: &str) -> Result<u32> {
    let reason = reason.trim();
    ensure!(!reason.is_empty(), "say why the images no longer matter");
    task.transaction(|tx| {
        let set = tx
            .state
            .references
            .iter_mut()
            .filter(|set| set.step == step)
            .max_by_key(|set| set.round)
            .filter(|set| matches!(set.status, SetStatus::Waiting | SetStatus::Drafting))
            .with_context(|| format!("no images of {step} wait for the user"))?;
        set.status = SetStatus::Withdrawn;
        set.withdrawn = Some(reason.to_string());
        let (agent, round) = (set.agent.clone(), set.round);
        let still_working = tx
            .state
            .open_order_of(&agent)
            .is_some_and(|order| order.step == step);
        if agent != LEADER && still_working {
            tx.state.say(
                &agent,
                format!(
                    "The leader withdrew your images for step {step} (round {round}): {reason}. The user will not answer them."
                ),
            );
        }
        tx.log(
            LogKind::Plan,
            Some(LEADER),
            Some(step),
            &format!("images withdrawn (round {round}): {reason}"),
        );
        Ok(round)
    })
}

/// Rounds still open for the user whose step is already accepted or
/// closed: nothing waits on them any more.
pub fn of_finished_steps(state: &State) -> Vec<String> {
    state
        .references
        .iter()
        .filter(|set| matches!(set.status, SetStatus::Waiting | SetStatus::Drafting))
        .filter(|set| {
            state.steps.iter().any(|step| {
                step.id == set.step
                    && matches!(
                        step.status,
                        crate::state::StepStatus::Accepted | crate::state::StepStatus::Closed
                    )
            })
        })
        .map(|set| set.step.clone())
        .collect()
}

/// The user's answer to one reference.
#[derive(Clone, Debug, PartialEq)]
pub struct Answer {
    pub verdict: Verdict,
    pub comment: Option<String>,
    /// An image of the user's own beside their answer: what they mean.
    pub example: Option<Vec<u8>>,
}

/// The user's answer to a waiting round: every reference approved or
/// rejected. One approved lets the designer plan; none, and it shows a new
/// round. The designer is told what the user said.
pub fn answer(
    task: &Task,
    step: &str,
    answers: &BTreeMap<String, Answer>,
    comment: Option<&str>,
) -> Result<SetStatus> {
    // Every example is checked before anything is kept.
    let mut examples = BTreeMap::new();
    for (id, answer) in answers {
        let Some(bytes) = answer.example.as_ref().filter(|bytes| !bytes.is_empty()) else {
            continue;
        };
        ensure!(
            bytes.len() as u64 <= MAX_BYTES,
            "your image for {id} is more than {} MB",
            MAX_BYTES / (1024 * 1024)
        );
        let kind = FileKind::of(bytes)
            .filter(|kind| kind.is_image())
            .with_context(|| {
                format!("your image for {id} is not a PNG, JPEG, WebP or SVG image")
            })?;
        examples.insert(id.clone(), (bytes, kind));
    }
    task.transaction(|tx| {
        let set = tx
            .state
            .references
            .iter_mut()
            .filter(|set| set.step == step)
            .max_by_key(|set| set.round)
            .filter(|set| set.status == SetStatus::Waiting)
            .with_context(|| format!("no references wait for an answer on {step}"))?;
        for id in answers.keys() {
            ensure!(
                set.items.iter().any(|item| &item.id == id),
                "{step} has no reference {id}"
            );
        }
        // A direct round is answered quickly: the tries the user says nothing
        // about keep no verdict.
        let missing: Vec<&str> = set
            .items
            .iter()
            .filter(|item| !answers.contains_key(&item.id))
            .map(|item| item.id.as_str())
            .collect();
        ensure!(
            set.direct || missing.is_empty(),
            "approve or reject every reference: {} not answered",
            missing.join(", ")
        );
        let folder = set.folder(task);
        for item in &mut set.items {
            let Some(answer) = answers.get(&item.id) else {
                continue;
            };
            item.verdict = Some(answer.verdict);
            item.comment = answer
                .comment
                .as_deref()
                .map(str::trim)
                .filter(|text| !text.is_empty())
                .map(str::to_string);
            if let Some((bytes, kind)) = examples.get(&item.id) {
                let file = format!("{}-example.{}", item.id, kind.extension());
                write_file(&folder, &file, bytes)?;
                item.example = Some(Example { file, kind: *kind });
            }
        }
        set.comment = comment
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_string);
        let answered = conclude(set);
        tx.state.say(&answered.agent, answered.designer);
        if let Some(leader) = answered.leader {
            tx.state.say(LEADER, leader);
        }
        tx.log(
            LogKind::Plan,
            Some(&answered.agent),
            Some(step),
            &answered.log,
        );
        Ok(answered.status)
    })
}

/// The user's quick answer to a direct round: their words, the tries they
/// take (none: another round), and an image of theirs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct QuickAnswer {
    pub comment: String,
    /// Letters, in any case. One or more closes the brief.
    pub approve: Vec<String>,
    pub example: Option<Vec<u8>>,
}

/// Answers a waiting round in a few words, as the user would say them to
/// the designer: nothing has to be said about each try.
pub fn quick_answer(task: &Task, step: &str, quick: &QuickAnswer) -> Result<SetStatus> {
    let example = match quick.example.as_ref().filter(|bytes| !bytes.is_empty()) {
        Some(bytes) => {
            ensure!(
                bytes.len() as u64 <= MAX_BYTES,
                "your image is more than {} MB",
                MAX_BYTES / (1024 * 1024)
            );
            let kind = FileKind::of(bytes)
                .filter(|kind| kind.is_image())
                .context("your image is not a PNG, JPEG, WebP or SVG image")?;
            Some((bytes, kind))
        }
        None => None,
    };
    let comment = quick.comment.trim();
    let approve: Vec<String> = quick
        .approve
        .iter()
        .map(|letter| letter.trim().to_uppercase())
        .filter(|letter| !letter.is_empty())
        .collect();
    ensure!(
        !comment.is_empty() || !approve.is_empty() || example.is_some(),
        "say what you think of the round, or take one of its tries"
    );
    task.transaction(|tx| {
        let set = tx
            .state
            .references
            .iter_mut()
            .filter(|set| set.step == step)
            .max_by_key(|set| set.round)
            .filter(|set| set.status == SetStatus::Waiting)
            .with_context(|| format!("no round waits for an answer on {step}"))?;
        for letter in &approve {
            ensure!(
                set.items.iter().any(|item| &item.id == letter),
                "round {} of {step} has no try {letter}",
                set.round
            );
        }
        for item in &mut set.items {
            if approve.contains(&item.id) {
                item.verdict = Some(Verdict::Approved);
            }
        }
        if let Some((bytes, kind)) = example {
            let file = format!("example.{}", kind.extension());
            write_file(&set.folder(task), &file, bytes)?;
            set.example = Some(Example { file, kind });
        }
        set.comment = (!comment.is_empty()).then(|| comment.to_string());
        let answered = conclude(set);
        tx.state.say(&answered.agent, answered.designer);
        if let Some(leader) = answered.leader {
            tx.state.say(LEADER, leader);
        }
        tx.log(
            LogKind::Plan,
            Some(&answered.agent),
            Some(step),
            &answered.log,
        );
        Ok(answered.status)
    })
}

/// `step`'s latest round is a designer's, answered straight to it.
pub fn is_direct(task: &Task, step: &str) -> bool {
    task.state()
        .is_ok_and(|state| latest(&state, step).is_some_and(|set| set.direct))
}

/// The tries of `set` that `words` start with ("C, with darker blacks"
/// takes C; "B and E" takes both), in the round's order. Only the opening
/// letters count, so an "a" later in the words never takes try A.
pub fn letters_in(set: &ReferenceSet, words: &str) -> Vec<String> {
    let mut named: Vec<String> = Vec::new();
    for word in words
        .split(|character: char| !character.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
    {
        let upper = word.to_ascii_uppercase();
        if set.items.iter().any(|item| item.id == upper) {
            named.push(upper);
        } else if !matches!(upper.as_str(), "AND" | "OR" | "E" | "Y") {
            break;
        }
    }
    set.items
        .iter()
        .filter(|item| named.contains(&item.id))
        .map(|item| item.id.clone())
        .collect()
}

/// What an answered round becomes, and who is told what.
struct Answered {
    status: SetStatus,
    agent: String,
    designer: String,
    /// None when the leader needs not hear it: a direct round going on.
    leader: Option<String>,
    log: String,
}

/// Closes an answered round: approved when the user took at least one
/// try, else rejected (the designer shows another round).
fn conclude(set: &mut ReferenceSet) -> Answered {
    set.answered_at = Some(crate::log::now());
    let approved: Vec<String> = set
        .items
        .iter()
        .filter(|item| item.verdict == Some(Verdict::Approved))
        .map(|item| item.id.clone())
        .collect();
    set.status = if approved.is_empty() {
        SetStatus::Rejected
    } else {
        SetStatus::Approved
    };
    let (step, agent, round) = (set.step.clone(), set.agent.clone(), set.round);
    let leader = if agent == LEADER {
        None
    } else if set.direct {
        (!approved.is_empty()).then(|| {
            format!(
                "The user approved {} for {step} ({agent}'s round {round}). It writes the direction down and reports; plan the build from it.\n{}",
                approved.join(", "),
                plan_section(set)
            )
        })
    } else {
        Some(format!(
            "The user {} {agent}'s design references for step {step} (round {round}).",
            if approved.is_empty() {
                "rejected all of"
            } else {
                "approved"
            }
        ))
    };
    Answered {
        status: set.status,
        designer: told_designer(set),
        leader,
        log: format!(
            "the user answered the design references (round {round}): {}",
            if approved.is_empty() {
                "rejected".to_string()
            } else {
                format!("approved {}", approved.join(", "))
            }
        ),
        agent,
    }
}

fn verdict_word(verdict: Option<Verdict>) -> &'static str {
    match verdict {
        Some(Verdict::Approved) => "approved",
        Some(Verdict::Rejected) => "rejected",
        None => "not answered",
    }
}

/// What a designer does next on `step`, from its rounds.
fn next_for(state: &State, agent: &str, step: Option<&str>) -> String {
    let direct = state.agent(agent).is_some_and(|found| found.direct_rounds);
    let Some(step) = step else {
        return "you have no open order".to_string();
    };
    if !direct {
        return plan_refusal(state, agent, step)
            .unwrap_or_else(|| "write your plan from the approved references".to_string());
    }
    match latest(state, step).map(|set| set.status) {
        Some(SetStatus::Waiting) => "the user has your round: end your turn; their answer is typed into you".to_string(),
        Some(SetStatus::Approved) => "the user took a direction: write it down in your report and report your order done".to_string(),
        Some(SetStatus::Drafting) => "add your other tries, then references_submit with your contact sheet".to_string(),
        _ => "draw a round of 8–12 different tries (references_add each, then references_submit with a contact sheet)".to_string(),
    }
}

/// A direct round's answer, in the user's words, and what comes next: the
/// next round at once, or the approved direction written down.
fn told_direct_designer(set: &ReferenceSet) -> String {
    let mut lines = vec![format!(
        "The user answered your round {} for {}:",
        set.round, set.step
    )];
    lines.extend(
        set.items
            .iter()
            .filter(|item| {
                item.verdict.is_some() || item.comment.is_some() || item.example.is_some()
            })
            .map(|item| item_line(set, item)),
    );
    if let Some(comment) = &set.comment {
        lines.push(format!("Their words: \"{comment}\""));
    }
    if set.example.is_some() {
        lines.push(format!(
            "With an image of theirs showing what they mean: {}/{}/example (references_status copies it to your /scratch).",
            set.step, set.round
        ));
    }
    lines.push(if set.status == SetStatus::Approved {
        "They took a direction. Write it down for the builders in your report: what it is, its colours, shapes, type and materials, and what to keep from their words. Then report your order done.".to_string()
    } else {
        "Nothing taken yet: start the next round now, built from their words (references_add, then references_submit). Its letters go on from this round's.".to_string()
    });
    lines.join("\n")
}

fn item_line(set: &ReferenceSet, item: &Reference) -> String {
    let comment = item
        .comment
        .as_ref()
        .map_or_else(String::new, |comment| format!(" — \"{comment}\""));
    let example = if item.example.is_some() {
        format!(
            " — with an image of theirs showing what they mean: {}/{}/{}-example (references_status copies it to your /scratch; the leader sees it with design_references view)",
            set.step, set.round, item.id
        )
    } else {
        String::new()
    };
    format!(
        "- {} ({}): {}{comment}{example}",
        item.id,
        verdict_word(item.verdict),
        item.note
    )
}

fn told_designer(set: &ReferenceSet) -> String {
    if set.direct {
        return told_direct_designer(set);
    }
    let mut lines = vec![format!(
        "The user answered your design references for step {} (round {}):",
        set.step, set.round
    )];
    lines.extend(set.items.iter().map(|item| item_line(set, item)));
    if let Some(comment) = &set.comment {
        lines.push(format!("Their comment: \"{comment}\""));
    }
    lines.push(if set.agent == LEADER {
        format!(
            "Pass their answer to the agent who builds {}, with each comment.",
            set.step
        )
    } else if set.status == SetStatus::Approved {
        "Write your execution plan from the approved ones, following their comments.".to_string()
    } else {
        "None was approved: show a new round built from their comments (references_add, then references_submit).".to_string()
    });
    lines.join("\n")
}

/// The plan's References section: what the user approved, and what they
/// said, for the floor and the reviewers who read the plan.
pub fn plan_section(set: &ReferenceSet) -> String {
    let mut lines = vec![
        String::new(),
        "## References".to_string(),
        String::new(),
        format!(
            "Approved by the user (round {}). Build to these; the comments are the user's.",
            set.round
        ),
        String::new(),
    ];
    lines.extend(
        set.items
            .iter()
            .filter(|item| item.verdict == Some(Verdict::Approved))
            .map(|item| item_line(set, item)),
    );
    let rejected: Vec<String> = set
        .items
        .iter()
        .filter(|item| item.verdict == Some(Verdict::Rejected))
        .map(|item| item_line(set, item))
        .collect();
    if !rejected.is_empty() {
        lines.push(String::new());
        lines.push("Rejected (do not build these):".to_string());
        lines.extend(rejected);
    }
    if let Some(comment) = &set.comment {
        lines.push(String::new());
        lines.push(format!("The user's comment: \"{comment}\""));
    }
    lines.push(String::new());
    lines.join("\n")
}

/// Keeps an image the user gives for the designers.
pub fn give(task: &Task, file: &Path, note: &str) -> Result<String> {
    let (bytes, kind) = read_reference(file)?;
    ensure!(
        kind.is_image(),
        "{} is an HTML page; give an image",
        file.display()
    );
    give_bytes(task, &bytes, kind, note)
}

/// Keeps an image the user gives, from its bytes (the page's upload).
pub fn give_bytes(task: &Task, bytes: &[u8], kind: FileKind, note: &str) -> Result<String> {
    ensure!(
        bytes.len() as u64 <= MAX_BYTES,
        "an image may be at most {} MB",
        MAX_BYTES / (1024 * 1024)
    );
    task.transaction(|tx| {
        // Never a number used before: a removed image's id stays its own.
        let next = tx
            .state
            .user_references
            .iter()
            .filter_map(|item| item.id.strip_prefix('u')?.parse::<u32>().ok())
            .max()
            .unwrap_or(0)
            .max(tx.state.user_references_given);
        tx.state.user_references_given = next + 1;
        let id = format!("u{}", next + 1);
        let name = format!("{id}.{}", kind.extension());
        write_file(&user_folder(task), &name, bytes)?;
        tx.state.user_references.push(Reference {
            id: id.clone(),
            file: name,
            kind,
            note: note.trim().to_string(),
            verdict: None,
            comment: None,
            example: None,
        });
        tx.log(
            LogKind::Plan,
            None,
            None,
            &format!("the user gave design reference {id}"),
        );
        let about = if note.trim().is_empty() {
            String::new()
        } else {
            format!(" (\"{}\")", note.trim())
        };
        tx.state.say(
            LEADER,
            format!("The user gave design reference {id}{about}: look at it with design_references view={id}. Every designer reads it before showing directions."),
        );
        Ok(id)
    })
}

/// Takes back an image the user gave.
pub fn remove_given(task: &Task, id: &str) -> Result<()> {
    task.transaction(|tx| {
        let place = tx
            .state
            .user_references
            .iter()
            .position(|item| item.id == id)
            .with_context(|| format!("you gave no image {id}"))?;
        let removed = tx.state.user_references.remove(place);
        let _ = std::fs::remove_file(user_folder(task).join(&removed.file));
        tx.log(
            LogKind::Plan,
            None,
            None,
            &format!("the user took back design reference {id}"),
        );
        Ok(())
    })
}

/// The most an image the leader looks at may weigh: what its model takes in.
const VIEW_BYTES: usize = 5 * 1024 * 1024;

/// What the leader sees of a reference: `u1` (one the user gave) or
/// `G9/1/r2` (a designer's). An image comes as itself; an SVG or a mockup as
/// its source.
pub enum View {
    Image {
        note: String,
        mime: &'static str,
        bytes: Vec<u8>,
    },
    Source {
        note: String,
        text: String,
    },
}

/// Where one reference's file is on this machine, and its note.
pub fn file_of(task: &Task, id: &str) -> Result<(PathBuf, String)> {
    let (path, item) = locate(task, id)?;
    Ok((path, item.note))
}

pub fn view(task: &Task, id: &str) -> Result<View> {
    let (path, item) = locate(task, id)?;
    let bytes = std::fs::read(&path).with_context(|| format!("reading {id}"))?;
    let note = item.note.clone();
    Ok(match item.kind {
        FileKind::Png | FileKind::Jpeg | FileKind::Webp => {
            ensure!(
                bytes.len() <= VIEW_BYTES,
                "{id} is {} MB, more than you can look at ({} MB): ask the user for a smaller one",
                bytes.len() / (1024 * 1024),
                VIEW_BYTES / (1024 * 1024)
            );
            View::Image {
                note,
                mime: item.kind.content_type(),
                bytes,
            }
        }
        FileKind::Svg | FileKind::Html => View::Source {
            note,
            text: String::from_utf8_lossy(&bytes)
                .chars()
                .take(40_000)
                .collect(),
        },
    })
}

/// A reference by its id: u1 for the user's, G9/1/r2 for a round's.
fn locate(task: &Task, id: &str) -> Result<(PathBuf, Reference)> {
    let state = task.state()?;
    let (path, item) = if let Some(item) = state.user_references.iter().find(|item| item.id == id) {
        (user_folder(task).join(&item.file), item.clone())
    } else {
        let mut parts = id.split('/');
        let (Some(step), Some(round), Some(name), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            bail!(
                "{id} is not a reference: u1 for yours, G9/1/r2 for a designer's (design_references lists them)"
            );
        };
        let set = state
            .references
            .iter()
            .find(|set| set.step == step && set.round.to_string() == round)
            .with_context(|| format!("no round {round} of {step}"))?;
        // `r2-example`: the image the user attached to their answer on r2.
        let (wanted, example) = match name.strip_suffix("-example") {
            Some(id) => (id, true),
            None => (name, false),
        };
        let item = set
            .items
            .iter()
            .find(|item| item.id == wanted)
            .with_context(|| format!("round {round} of {step} has no {name}"))?;
        match (&item.example, example) {
            (Some(attached), true) => (
                set.folder(task).join(&attached.file),
                Reference {
                    file: attached.file.clone(),
                    kind: attached.kind,
                    note: format!(
                        "the user's image for {wanted}: {}",
                        item.comment.clone().unwrap_or_default()
                    ),
                    ..item.clone()
                },
            ),
            (None, true) => bail!("the user attached no image to {wanted}"),
            _ => (set.folder(task).join(&item.file), item.clone()),
        }
    };
    Ok((path, item))
}

/// Every reference, for the leader: the user's images and each round.
pub fn listing(state: &State) -> serde_json::Value {
    serde_json::json!({
        "yours": state.user_references.iter().map(|item| serde_json::json!({
            "id": item.id, "note": item.note, "kind": item.kind,
        })).collect::<Vec<_>>(),
        "rounds": state.references.iter().map(|set| serde_json::json!({
            "step": set.step, "agent": set.agent, "round": set.round, "status": set.status,
            "comment": set.comment,
            "items": set.items.iter().map(|item| serde_json::json!({
                "id": format!("{}/{}/{}", set.step, set.round, item.id),
                "note": item.note, "kind": item.kind, "verdict": item.verdict, "comment": item.comment,
            })).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
        "how": "page is where the user gives images and answers rounds (give them that address); design_references view=<id> shows one; show={step, images:[{file, note}]} puts the team's images on the references page for the user; the user answers rounds there, never you",
    })
}

/// One reference to look at in the terminal: the user's, or one a round
/// showed.
#[derive(Clone, Debug, PartialEq)]
pub struct GalleryItem {
    pub id: String,
    /// waiting, approved, rejected, yours, or your image for one.
    pub status: String,
    pub note: String,
    pub file: PathBuf,
    pub is_image: bool,
}

/// Every reference, in the order the user wants them: `first`'s rounds,
/// then what waits for an answer, then the user's own, then the answered
/// ones, newest first.
pub fn gallery(task: &Task, state: &State, first: Option<&str>) -> Vec<GalleryItem> {
    let mut rounds: Vec<&ReferenceSet> = state.references.iter().collect();
    rounds.sort_by_key(|set| {
        (
            Some(set.step.as_str()) != first,
            set.status != SetStatus::Waiting,
            std::cmp::Reverse(set.round),
        )
    });
    let (waiting, answered): (Vec<_>, Vec<_>) = rounds
        .into_iter()
        .partition(|set| Some(set.step.as_str()) == first || set.status == SetStatus::Waiting);
    let round_items = |set: &ReferenceSet| -> Vec<GalleryItem> {
        set.items
            .iter()
            .flat_map(|item| {
                let example = item.example.as_ref().map(|attached| GalleryItem {
                    id: format!("{}/{}/{}-example", set.step, set.round, item.id),
                    status: format!("your image for {}", item.id),
                    note: item.comment.clone().unwrap_or_default(),
                    file: set.folder(task).join(&attached.file),
                    is_image: attached.kind.is_image(),
                });
                std::iter::once(GalleryItem {
                    id: format!("{}/{}/{}", set.step, set.round, item.id),
                    status: match set.status {
                        SetStatus::Waiting | SetStatus::Drafting => "waiting",
                        SetStatus::Withdrawn => "withdrawn",
                        _ => verdict_word(item.verdict),
                    }
                    .to_string(),
                    note: item.note.clone(),
                    file: set.folder(task).join(&item.file),
                    is_image: item.kind.is_image(),
                })
                .chain(example)
            })
            .collect()
    };
    let mut items: Vec<GalleryItem> = waiting.into_iter().flat_map(round_items).collect();
    items.extend(state.user_references.iter().map(|item| GalleryItem {
        id: item.id.clone(),
        status: "yours".to_string(),
        note: item.note.clone(),
        file: user_folder(task).join(&item.file),
        is_image: item.kind.is_image(),
    }));
    items.extend(answered.into_iter().flat_map(round_items));
    items
}

/// What a designer sees: the user's images, copied into its scratch folder
/// so it can open them, and its rounds with the user's answers.
pub fn worker_status(task: &Task, agent: &str) -> Result<serde_json::Value> {
    let state = task.state()?;
    let folder = scratch_folder(task, agent).join("references");
    let mut given = Vec::new();
    for reference in &state.user_references {
        std::fs::create_dir_all(&folder)?;
        std::fs::copy(
            user_folder(task).join(&reference.file),
            folder.join(&reference.file),
        )
        .with_context(|| format!("copying the user's image {}", reference.id))?;
        given.push(serde_json::json!({
            "id": reference.id,
            "file": format!("{SCRATCH_MOUNT}/references/{}", reference.file),
            // The same file where your own program can open it as an image.
            "on_this_machine": folder.join(&reference.file),
            "note": reference.note,
        }));
    }
    let step = state.open_order_of(agent).map(|order| order.step.clone());
    let rounds: Vec<&ReferenceSet> = state
        .references
        .iter()
        .filter(|set| Some(&set.step) == step.as_ref())
        .collect();
    // The images the user attached to their answers, where it can open them.
    let mut examples = Vec::new();
    for set in &rounds {
        // The image they gave with a quick answer, about the whole round.
        if let Some(attached) = &set.example {
            let name = format!("{}-{}-{}", set.step, set.round, attached.file);
            std::fs::create_dir_all(&folder)?;
            std::fs::copy(set.folder(task).join(&attached.file), folder.join(&name))
                .with_context(|| format!("copying the user's image for round {}", set.round))?;
            examples.push(serde_json::json!({
                "for": format!("{}/{}", set.step, set.round),
                "file": format!("{SCRATCH_MOUNT}/references/{name}"),
                "on_this_machine": folder.join(&name),
                "their_comment": set.comment,
            }));
        }
        for item in &set.items {
            let Some(attached) = &item.example else {
                continue;
            };
            let name = format!("{}-{}-{}", set.step, set.round, attached.file);
            std::fs::create_dir_all(&folder)?;
            std::fs::copy(set.folder(task).join(&attached.file), folder.join(&name))
                .with_context(|| format!("copying the user's image for {}", item.id))?;
            examples.push(serde_json::json!({
                "for": format!("{}/{}/{}", set.step, set.round, item.id),
                "file": format!("{SCRATCH_MOUNT}/references/{name}"),
                "on_this_machine": folder.join(&name),
                "their_comment": item.comment,
            }));
        }
    }
    Ok(serde_json::json!({
        "user_images": given,
        "user_examples": examples,
        "step": step,
        "rounds": rounds,
        "next": next_for(&state, agent, step.as_deref()),
    }))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::state::{Agent, Order, OrderStatus};

    pub(crate) const PNG: &[u8] = b"\x89PNG\r\n\x1a\nrest";

    fn designer(id: &str) -> Agent {
        Agent {
            id: id.into(),
            role: "designer".into(),
            agent: "codex".into(),
            repo: "app".into(),
            session: String::new(),
            pane: "%1".into(),
            writes: false,
            group: Some(crate::roles::Group::Senior),
            lane: None,
            seat: 0,
            live: true,
            unavailable: false,
            ready: true,
            lost: false,
            usage: None,
            shows_references: true,
            direct_rounds: false,
            paired: false,
        }
    }

    pub(crate) fn task_with_designer() -> (tempfile::TempDir, Task) {
        let dir = tempfile::TempDir::new().unwrap();
        let config: crate::task::TaskConfig =
            toml::from_str("id = \"t\"\nbranch = \"feat/x\"\nworkspace = \"dev-a\"\n").unwrap();
        let task = Task::create(&crate::home::Home::at(dir.path().to_path_buf()), &config).unwrap();
        task.transaction(|tx| {
            tx.state.agents.push(designer("designer-1"));
            tx.state.orders.push(Order {
                id: "o1".into(),
                step: "G9".into(),
                agent: "designer-1".into(),
                text: "plan G9".into(),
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
        (dir, task)
    }

    fn scratch_png(task: &Task, name: &str) -> PathBuf {
        let folder = scratch_folder(task, "designer-1");
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join(name);
        std::fs::write(&file, PNG).unwrap();
        file
    }

    fn answers(pairs: &[(&str, Verdict)]) -> BTreeMap<String, Answer> {
        pairs
            .iter()
            .map(|(id, verdict)| {
                (
                    id.to_string(),
                    Answer {
                        verdict: *verdict,
                        comment: Some(format!("about {id}")),
                        example: None,
                    },
                )
            })
            .collect()
    }

    #[test]
    fn a_file_is_known_by_its_content_not_its_name() {
        assert_eq!(FileKind::of(PNG), Some(FileKind::Png));
        assert_eq!(
            FileKind::of(&[0xFF, 0xD8, 0xFF, 0xE0]),
            Some(FileKind::Jpeg)
        );
        assert_eq!(FileKind::of(b"RIFF\0\0\0\0WEBPVP8 "), Some(FileKind::Webp));
        assert_eq!(FileKind::of(b"  <svg xmlns='x'/>"), Some(FileKind::Svg));
        assert_eq!(FileKind::of(b"<!DOCTYPE html><p>"), Some(FileKind::Html));
        assert_eq!(FileKind::of(b"#!/bin/sh\nrm -rf /"), None);
    }

    #[test]
    fn a_designer_plans_only_after_the_user_approves_references() {
        let (_dir, task) = task_with_designer();
        let refusal = plan_refusal(&task.state().unwrap(), "designer-1", "G9").unwrap();
        assert!(refusal.contains("references_add"), "{refusal}");
        let error = crate::plans::store_execution(&task, "designer-1", "# Plan")
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("plans only from references the user approved"),
            "{error}"
        );

        add(
            &task,
            "designer-1",
            &scratch_png(&task, "a.png"),
            "dense table",
        )
        .unwrap();
        add(&task, "designer-1", &scratch_png(&task, "b.png"), "cards").unwrap();
        submit(&task, "designer-1").unwrap();
        let state = task.state().unwrap();
        assert!(waits_for_user(&state, "designer-1"));
        assert!(
            plan_refusal(&state, "designer-1", "G9")
                .unwrap()
                .contains("not answered")
        );
        assert!(
            state.queue.iter().any(|message| message.to == LEADER
                && message.text.contains("\"designer-1 made 2 images for G9. Nothing is planned until you approve them: http://127.0.0.1:13100/team/t/review/G9\"")),
            "the leader is told the one sentence to pass on"
        );

        let status = answer(
            &task,
            "G9",
            &answers(&[("r1", Verdict::Rejected), ("r2", Verdict::Approved)]),
            Some("less shadow"),
        )
        .unwrap();
        assert_eq!(status, SetStatus::Approved);
        let state = task.state().unwrap();
        assert_eq!(plan_refusal(&state, "designer-1", "G9"), None);
        let told = state
            .queue
            .iter()
            .find(|message| message.to == "designer-1")
            .unwrap();
        assert!(
            told.text.contains("r2 (approved): cards — \"about r2\""),
            "{}",
            told.text
        );
        assert!(told.text.contains("less shadow"));
        let stored =
            crate::plans::store_execution(&task, "designer-1", "# Plan\n1. Build B.\n").unwrap();
        assert_eq!(stored, "G9");
        let plan = crate::plans::read(&task, "G9").unwrap();
        assert!(plan.starts_with("# Plan\n1. Build B.\n"), "{plan}");
        assert!(
            plan.contains("## References"),
            "the plan carries what the user approved: {plan}"
        );
        let section = plan_section(approved_for(&state, "G9").unwrap());
        assert!(section.contains("## References"));
        assert!(section.contains("r2 (approved)"));
        assert!(section.contains("Rejected (do not build these):\n- r1"));
    }

    #[test]
    fn a_round_rejected_whole_starts_a_new_one() {
        let (_dir, task) = task_with_designer();
        add(&task, "designer-1", &scratch_png(&task, "a.png"), "dense").unwrap();
        submit(&task, "designer-1").unwrap();
        let status = answer(&task, "G9", &answers(&[("r1", Verdict::Rejected)]), None).unwrap();
        assert_eq!(status, SetStatus::Rejected);
        assert!(
            plan_refusal(&task.state().unwrap(), "designer-1", "G9")
                .unwrap()
                .contains("rejected")
        );

        add(&task, "designer-1", &scratch_png(&task, "b.png"), "airy").unwrap();
        let state = task.state().unwrap();
        let latest = latest(&state, "G9").unwrap();
        assert_eq!((latest.round, latest.status), (2, SetStatus::Drafting));
        assert!(round_folder(&task, "G9", 2).join("r1.png").is_file());
    }

    #[test]
    fn every_reference_needs_an_answer() {
        let (_dir, task) = task_with_designer();
        add(&task, "designer-1", &scratch_png(&task, "a.png"), "a").unwrap();
        add(&task, "designer-1", &scratch_png(&task, "b.png"), "b").unwrap();
        submit(&task, "designer-1").unwrap();
        let error = answer(&task, "G9", &answers(&[("r1", Verdict::Approved)]), None)
            .unwrap_err()
            .to_string();
        assert!(error.contains("r2 not answered"), "{error}");
        let error = answer(
            &task,
            "G9",
            &answers(&[
                ("r1", Verdict::Approved),
                ("r2", Verdict::Approved),
                ("r9", Verdict::Approved),
            ]),
            None,
        )
        .unwrap_err()
        .to_string();
        assert!(error.contains("no reference r9"), "{error}");
    }

    #[test]
    fn what_the_user_saw_cannot_change_after() {
        let (_dir, task) = task_with_designer();
        let source = scratch_png(&task, "a.png");
        add(&task, "designer-1", &source, "a").unwrap();
        std::fs::write(&source, b"<!doctype html>changed").unwrap();
        let stored = round_folder(&task, "G9", 1).join("r1.png");
        assert_eq!(std::fs::read(stored).unwrap(), PNG);
    }

    #[test]
    fn add_refuses_what_is_not_a_reference() {
        let (_dir, task) = task_with_designer();
        let script = scratch_folder(&task, "designer-1").join("x.png");
        std::fs::create_dir_all(script.parent().unwrap()).unwrap();
        std::fs::write(&script, b"#!/bin/sh").unwrap();
        let error = add(&task, "designer-1", &script, "x")
            .unwrap_err()
            .to_string();
        assert!(error.contains("not a PNG"), "{error}");

        for number in 0..MAX_PER_ROUND {
            add(
                &task,
                "designer-1",
                &scratch_png(&task, &format!("{number}.png")),
                "n",
            )
            .unwrap();
        }
        let error = add(&task, "designer-1", &scratch_png(&task, "z.png"), "n")
            .unwrap_err()
            .to_string();
        assert!(error.contains("at most 12"), "{error}");

        task.transaction(|tx| {
            tx.state.orders[0].status = OrderStatus::Closed;
            Ok(())
        })
        .unwrap();
        let error = add(&task, "designer-1", &scratch_png(&task, "y.png"), "n")
            .unwrap_err()
            .to_string();
        assert!(error.contains("open order"), "{error}");
    }

    #[test]
    fn a_role_without_references_plans_as_before() {
        let (_dir, task) = task_with_designer();
        task.transaction(|tx| {
            tx.state.agents[0].shows_references = false;
            Ok(())
        })
        .unwrap();
        assert_eq!(
            plan_refusal(&task.state().unwrap(), "designer-1", "G9"),
            None
        );
        add(&task, "designer-1", &scratch_png(&task, "a.png"), "a").unwrap();
        submit(&task, "designer-1").unwrap();
        assert_eq!(
            plan_refusal(&task.state().unwrap(), "designer-1", "G9"),
            None,
            "it may show the user images, and plans without waiting"
        );
    }

    fn with_step(task: &Task, id: &str) {
        task.transaction(|tx| {
            tx.state.steps.push(crate::state::Step {
                id: id.into(),
                title: id.into(),
                status: crate::state::StepStatus::Accepted,
                attempts: 1,
                spec: None,
                review_since: None,
            });
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn the_leader_shows_the_user_images_the_team_made_and_hears_the_answer() {
        let (_dir, task) = task_with_designer();
        with_step(&task, "ORG");
        let lane = task.dir().join("lanes/docs/design");
        std::fs::create_dir_all(&lane).unwrap();
        std::fs::write(lane.join("01.png"), PNG).unwrap();
        std::fs::write(lane.join("02.png"), PNG).unwrap();
        let images = vec![
            (lane.join("01.png"), "live view".to_string()),
            (lane.join("02.png"), "history view".to_string()),
        ];
        assert_eq!(show(&task, "ORG", &images).unwrap(), 1);
        let state = task.state().unwrap();
        let set = latest(&state, "ORG").unwrap();
        assert_eq!(set.status, SetStatus::Waiting);
        assert_eq!(set.agent, LEADER);
        assert_eq!(set.items[1].note, "history view");
        assert!(set.folder(&task).join("r2.png").is_file());
        assert!(
            show(&task, "ORG", &images).is_err(),
            "one open round per step"
        );

        let mut answers = BTreeMap::new();
        for (id, verdict, comment) in [
            ("r1", Verdict::Rejected, Some("more room for the chart")),
            ("r2", Verdict::Approved, None),
        ] {
            answers.insert(
                id.to_string(),
                Answer {
                    verdict,
                    comment: comment.map(str::to_string),
                    example: None,
                },
            );
        }
        answer(&task, "ORG", &answers, None).unwrap();
        let told: Vec<_> = task
            .state()
            .unwrap()
            .queue
            .iter()
            .filter(|message| message.to == LEADER)
            .map(|message| message.text.clone())
            .collect();
        assert_eq!(told.len(), 1, "the leader hears it once: {told:?}");
        assert!(told[0].contains("more room for the chart"), "{}", told[0]);
        assert!(told[0].contains("agent who builds ORG"), "{}", told[0]);
    }

    #[test]
    fn the_leader_withdraws_images_that_no_longer_matter() {
        let (_dir, task) = task_with_designer();
        add(&task, "designer-1", &scratch_png(&task, "a.png"), "dense").unwrap();
        submit(&task, "designer-1").unwrap();
        assert!(withdraw(&task, "G9", " ").is_err(), "a reason is needed");
        assert_eq!(withdraw(&task, "G9", "the design moved on").unwrap(), 1);
        let state = task.state().unwrap();
        assert!(
            waiting(&state).is_empty(),
            "it leaves NEEDS YOU and the page"
        );
        let set = latest(&state, "G9").unwrap();
        assert_eq!(set.status, SetStatus::Withdrawn);
        assert_eq!(set.withdrawn.as_deref(), Some("the design moved on"));
        assert!(state.queue.iter().any(|message| message.to == "designer-1"
            && message.text.contains("withdrew your images for step G9")));
        assert!(
            withdraw(&task, "G9", "again").is_err(),
            "nothing waits any more"
        );
        add(&task, "designer-1", &scratch_png(&task, "b.png"), "calmer").unwrap();
        assert_eq!(
            latest(&task.state().unwrap(), "G9").unwrap().round,
            2,
            "a new round may follow"
        );
    }

    #[test]
    fn images_of_a_finished_step_are_found_for_withdrawing() {
        let (_dir, task) = task_with_designer();
        with_step(&task, "ORG");
        let image = task.dir().join("a.png");
        std::fs::write(&image, PNG).unwrap();
        show(&task, "ORG", &[(image, "chart".into())]).unwrap();
        task.transaction(|tx| {
            tx.state.step_mut("ORG").unwrap().status = crate::state::StepStatus::Ordered;
            Ok(())
        })
        .unwrap();
        assert!(
            of_finished_steps(&task.state().unwrap()).is_empty(),
            "still worked on"
        );
        task.transaction(|tx| {
            tx.state.step_mut("ORG").unwrap().status = crate::state::StepStatus::Closed;
            Ok(())
        })
        .unwrap();
        assert_eq!(of_finished_steps(&task.state().unwrap()), ["ORG"]);
    }

    #[test]
    fn the_gallery_starts_with_the_chosen_step_then_what_waits() {
        let (_dir, task) = task_with_designer();
        with_step(&task, "ORG");
        with_step(&task, "NAV");
        let image = task.dir().join("a.png");
        std::fs::write(&image, PNG).unwrap();
        show(&task, "NAV", &[(image.clone(), "menu".into())]).unwrap();
        show(&task, "ORG", &[(image.clone(), "chart".into())]).unwrap();
        give(&task, &image, "calm").unwrap();
        let state = task.state().unwrap();
        let ids: Vec<String> = gallery(&task, &state, Some("ORG"))
            .into_iter()
            .map(|item| item.id)
            .collect();
        assert_eq!(ids, ["ORG/1/r1", "NAV/1/r1", "u1"]);
        let first = &gallery(&task, &state, None)[0];
        assert_eq!(first.status, "waiting");
        assert!(first.file.is_file() && first.is_image);
    }

    #[test]
    fn the_leader_shows_only_this_tasks_files_for_a_known_step() {
        let (dir, task) = task_with_designer();
        with_step(&task, "ORG");
        let outside = dir.path().join("elsewhere.png");
        std::fs::write(&outside, PNG).unwrap();
        let error = show(&task, "ORG", &[(outside, "x".into())])
            .unwrap_err()
            .to_string();
        assert!(error.contains("not a file of this task"), "{error}");
        let inside = task.dir().join("a.png");
        std::fs::write(&inside, PNG).unwrap();
        let error = show(&task, "../ORG", &[(inside.clone(), "x".into())])
            .unwrap_err()
            .to_string();
        assert!(error.contains("not a step"), "{error}");
        let error = show(&task, "ORG", &[(inside, " ".into())])
            .unwrap_err()
            .to_string();
        assert!(error.contains("note"), "{error}");
    }

    #[test]
    fn a_scratch_path_never_leaves_the_scratch_folder() {
        let (_dir, task) = task_with_designer();
        scratch_png(&task, "a.png");
        assert!(scratch_file(&task, "designer-1", "/scratch/a.png").is_ok());
        std::fs::write(task.dir().join("secret.png"), PNG).unwrap();
        assert!(scratch_file(&task, "designer-1", "/scratch/../../../secret.png").is_err());
        assert!(scratch_file(&task, "designer-1", "/scratch/missing.png").is_err());
    }

    #[test]
    fn the_users_images_reach_the_designer() {
        let (dir, task) = task_with_designer();
        let image = dir.path().join("mine.png");
        std::fs::write(&image, PNG).unwrap();
        assert_eq!(give(&task, &image, "like Linear's density").unwrap(), "u1");
        let status = worker_status(&task, "designer-1").unwrap();
        assert_eq!(
            status["user_images"][0]["file"],
            "/scratch/references/u1.png"
        );
        assert!(
            scratch_folder(&task, "designer-1")
                .join("references/u1.png")
                .is_file()
        );

        let page = dir.path().join("page.html");
        std::fs::write(&page, b"<!doctype html>").unwrap();
        assert!(
            give(&task, &page, "x")
                .unwrap_err()
                .to_string()
                .contains("give an image")
        );
    }

    #[test]
    fn the_leader_hears_of_a_given_image_and_can_look_at_it() {
        let (dir, task) = task_with_designer();
        let image = dir.path().join("mine.png");
        std::fs::write(&image, PNG).unwrap();
        give(&task, &image, "this density").unwrap();
        let state = task.state().unwrap();
        let told = state
            .queue
            .iter()
            .find(|message| message.to == LEADER)
            .unwrap();
        assert!(
            told.text.contains("design_references view=u1"),
            "{}",
            told.text
        );
        assert!(told.text.contains("this density"));

        match view(&task, "u1").unwrap() {
            View::Image { note, mime, bytes } => {
                assert_eq!(
                    (note.as_str(), mime, bytes.as_slice()),
                    ("this density", "image/png", PNG)
                );
            }
            View::Source { .. } => panic!("a PNG is shown as an image"),
        }
        let mockup = scratch_folder(&task, "designer-1").join("m.html");
        std::fs::create_dir_all(mockup.parent().unwrap()).unwrap();
        std::fs::write(&mockup, b"<!doctype html><h1>Cards</h1>").unwrap();
        add(&task, "designer-1", &mockup, "cards").unwrap();
        match view(&task, "G9/1/r1").unwrap() {
            View::Source { text, .. } => assert!(text.contains("<h1>Cards</h1>")),
            View::Image { .. } => panic!("a mockup is shown as its source"),
        }
        assert!(view(&task, "G9/2/r1").is_err());
        assert!(view(&task, "../../key").is_err());
        let listing = listing(&task.state().unwrap());
        assert_eq!(listing["yours"][0]["id"], "u1");
        assert_eq!(listing["rounds"][0]["items"][0]["id"], "G9/1/r1");
    }

    #[test]
    fn a_removed_images_id_is_never_given_again() {
        let (dir, task) = task_with_designer();
        let image = dir.path().join("mine.png");
        std::fs::write(&image, PNG).unwrap();
        give(&task, &image, "a").unwrap();
        give(&task, &image, "b").unwrap();
        remove_given(&task, "u2").unwrap();
        assert!(!user_folder(&task).join("u2.png").exists());
        assert_eq!(give(&task, &image, "c").unwrap(), "u3");
        assert!(remove_given(&task, "u9").is_err());
    }

    /// The built-in designer's rounds go straight to the user: no plan
    /// step, letters for its tries, and the leader only informed.
    fn direct_designer() -> (tempfile::TempDir, Task) {
        let (dir, task) = task_with_designer();
        task.transaction(|tx| {
            tx.state.agents[0].direct_rounds = true;
            tx.state.orders[0].step = "design-look".into();
            Ok(())
        })
        .unwrap();
        (dir, task)
    }

    fn told(task: &Task, to: &str) -> Vec<String> {
        task.state()
            .unwrap()
            .queue
            .iter()
            .filter(|message| message.to == to)
            .map(|message| message.text.clone())
            .collect()
    }

    #[test]
    fn a_direct_round_names_its_tries_by_letters_across_rounds() {
        let (_dir, task) = direct_designer();
        let png = scratch_png(&task, "a.png");
        assert_eq!(add(&task, "designer-1", &png, "ink").unwrap(), "A");
        assert_eq!(add(&task, "designer-1", &png, "pixel").unwrap(), "B");
        submit(&task, "designer-1").unwrap();
        quick_answer(
            &task,
            "design-look",
            &QuickAnswer {
                comment: "keep B, try more".into(),
                ..QuickAnswer::default()
            },
        )
        .unwrap();
        assert_eq!(add(&task, "designer-1", &png, "clay").unwrap(), "C");
        let state = task.state().unwrap();
        let round = latest(&state, "design-look").unwrap();
        assert_eq!((round.round, round.items[0].file.as_str()), (2, "C.png"));
    }

    #[test]
    fn a_direct_round_goes_to_the_user_and_only_informs_the_leader() {
        let (_dir, task) = direct_designer();
        let png = scratch_png(&task, "a.png");
        add(&task, "designer-1", &png, "ink").unwrap();
        add(&task, "designer-1", &png, "pixel").unwrap();
        submit(&task, "designer-1").unwrap();
        let state = task.state().unwrap();
        assert!(waits_for_user(&state, "designer-1"));
        let leader = state
            .queue
            .iter()
            .filter(|message| message.to == LEADER)
            .collect::<Vec<_>>();
        assert_eq!(leader.len(), 1, "{leader:?}");
        assert_eq!(leader[0].route, crate::state::Route::Notice);
        assert!(
            leader[0]
                .text
                .contains("designer-1's round 1 for design-look (A–B) waits for the user"),
            "{}",
            leader[0].text
        );
        assert_eq!(plan_refusal(&state, "designer-1", "design-look"), None);
    }

    #[test]
    fn the_boards_answer_with_only_a_note_sends_the_designer_on() {
        let (_dir, task) = direct_designer();
        let png = scratch_png(&task, "a.png");
        add(&task, "designer-1", &png, "ink").unwrap();
        add(&task, "designer-1", &png, "pixel").unwrap();
        submit(&task, "designer-1").unwrap();
        let status = answer(
            &task,
            "design-look",
            &BTreeMap::new(),
            Some("B: more like it"),
        )
        .unwrap();
        assert_eq!(status, SetStatus::Rejected);
        let designer = told(&task, "designer-1").join("\n");
        assert!(designer.contains("\"B: more like it\""), "{designer}");
        assert!(designer.contains("start the next round now"), "{designer}");
    }

    #[test]
    fn letters_in_the_users_words_name_the_tries_they_take() {
        let (_dir, task) = direct_designer();
        let png = scratch_png(&task, "a.png");
        for note in ["ink", "pixel", "clay"] {
            add(&task, "designer-1", &png, note).unwrap();
        }
        let state = task.state().unwrap();
        let round = latest(&state, "design-look").unwrap();
        assert_eq!(letters_in(round, "c, with darker blacks"), ["C"]);
        assert_eq!(letters_in(round, "B and A"), ["A", "B"]);
        assert!(
            letters_in(round, "make it darker").is_empty(),
            "no D in this round"
        );
    }

    #[test]
    fn a_quick_answer_needs_no_verdict_for_each_try() {
        let (_dir, task) = direct_designer();
        let png = scratch_png(&task, "a.png");
        add(&task, "designer-1", &png, "ink").unwrap();
        add(&task, "designer-1", &png, "pixel").unwrap();
        submit(&task, "designer-1").unwrap();
        let status = quick_answer(
            &task,
            "design-look",
            &QuickAnswer {
                comment: "keep B, more like it".into(),
                example: Some(PNG.to_vec()),
                ..QuickAnswer::default()
            },
        )
        .unwrap();
        assert_eq!(status, SetStatus::Rejected);
        let designer = told(&task, "designer-1").join("\n");
        assert!(designer.contains("\"keep B, more like it\""), "{designer}");
        assert!(designer.contains("start the next round now"), "{designer}");
        assert!(designer.contains("an image of theirs"), "{designer}");
        let state = task.state().unwrap();
        let round = latest(&state, "design-look").unwrap();
        assert!(round.folder(&task).join("example.png").is_file());
        assert!(
            told(&task, LEADER).len() == 1,
            "no leader message for another round"
        );
    }

    #[test]
    fn approving_letters_closes_the_brief_and_hands_the_leader_the_result() {
        let (_dir, task) = direct_designer();
        let png = scratch_png(&task, "a.png");
        add(&task, "designer-1", &png, "ink").unwrap();
        add(&task, "designer-1", &png, "pixel").unwrap();
        submit(&task, "designer-1").unwrap();
        let status = quick_answer(
            &task,
            "design-look",
            &QuickAnswer {
                comment: "B, with darker blacks".into(),
                approve: vec!["b".into()],
                ..QuickAnswer::default()
            },
        )
        .unwrap();
        assert_eq!(status, SetStatus::Approved);
        let designer = told(&task, "designer-1").join("\n");
        assert!(designer.contains("report your order done"), "{designer}");
        let leader = told(&task, LEADER).join("\n");
        assert!(leader.contains("approved B for design-look"), "{leader}");
        assert!(leader.contains("B (approved): pixel"), "{leader}");
        assert!(leader.contains("darker blacks"), "{leader}");
    }

    #[test]
    fn a_quick_answer_refuses_a_letter_the_round_does_not_have() {
        let (_dir, task) = direct_designer();
        add(&task, "designer-1", &scratch_png(&task, "a.png"), "ink").unwrap();
        submit(&task, "designer-1").unwrap();
        let error = quick_answer(
            &task,
            "design-look",
            &QuickAnswer {
                approve: vec!["Q".into()],
                ..QuickAnswer::default()
            },
        )
        .unwrap_err()
        .to_string();
        assert!(error.contains("no try Q"), "{error}");
    }

    #[test]
    fn a_direct_round_takes_pictures_only_and_up_to_twelve() {
        let (_dir, task) = direct_designer();
        let png = scratch_png(&task, "a.png");
        let folder = scratch_folder(&task, "designer-1");
        std::fs::write(folder.join("page.html"), "<!doctype html><p>x").unwrap();
        let error = add(&task, "designer-1", &folder.join("page.html"), "page")
            .unwrap_err()
            .to_string();
        assert!(error.contains("render it to a PNG"), "{error}");
        for _ in 0..12 {
            add(&task, "designer-1", &png, "try").unwrap();
        }
        assert!(add(&task, "designer-1", &png, "one more").is_err());
    }

    #[test]
    fn a_round_keeps_the_designers_contact_sheet() {
        let (_dir, task) = direct_designer();
        let png = scratch_png(&task, "a.png");
        add(&task, "designer-1", &png, "ink").unwrap();
        let sheet = scratch_png(&task, "sheet.png");
        submit_with_sheet(&task, "designer-1", Some(&sheet)).unwrap();
        let state = task.state().unwrap();
        let round = latest(&state, "design-look").unwrap();
        assert_eq!(round.sheet.as_deref(), Some("sheet.png"));
        assert!(round.folder(&task).join("sheet.png").is_file());
    }
}
