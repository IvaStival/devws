//! Previews: screenshots of finished front-end work, for the user to follow
//! the team's work and note what looks wrong. Nothing waits on them: a
//! worker publishes a set, the user looks when they like, and their notes
//! go to the leader together, as findings.

use crate::log::Kind as LogKind;
use crate::references::FileKind;
use crate::state::{LEADER, State};
use crate::task::Task;
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// The most images one set may hold.
pub const MAX_PER_SET: usize = 40;
/// The most one image may weigh.
const MAX_BYTES: usize = 10 * 1024 * 1024;

/// One capture: the screenshots a worker took for a step.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PreviewSet {
    /// `P3`: the task's third set.
    pub id: String,
    pub step: String,
    pub agent: String,
    pub captured_at: u64,
    /// What was captured, and anything that looks broken.
    pub summary: String,
    pub items: Vec<PreviewItem>,
    /// The user's notes, one entry per send.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<SentNotes>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PreviewItem {
    /// `p4`: the set's fourth image.
    pub id: String,
    /// Its file name in the set's folder (`p4.png`).
    pub file: String,
    pub kind: FileKind,
    /// The page, its state and the viewport (`/rabbitmq · Live · 1440×900`).
    pub caption: String,
}

/// The notes the user sent at once on a set.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SentNotes {
    pub at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub general: Option<String>,
    /// By image id.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub per_item: BTreeMap<String, String>,
}

impl PreviewSet {
    pub fn folder(&self, task: &Task) -> PathBuf {
        set_folder(task, &self.id)
    }
}

fn set_folder(task: &Task, id: &str) -> PathBuf {
    task.dir().join("previews").join(id)
}

/// The set with this id.
pub fn find<'a>(state: &'a State, id: &str) -> Option<&'a PreviewSet> {
    state.previews.iter().find(|set| set.id == id)
}

/// The newest sets first, at most `count`.
pub fn recent(state: &State, count: usize) -> Vec<&PreviewSet> {
    state.previews.iter().rev().take(count).collect()
}

/// One image to publish: its bytes and what it shows.
pub struct Capture {
    pub bytes: Vec<u8>,
    pub caption: String,
}

/// Stores a worker's screenshots as a new set for its order's step and
/// tells the leader the sentence to pass on. The files are copied, so what
/// the user sees cannot change after.
pub fn publish(task: &Task, agent: &str, captures: Vec<Capture>, summary: &str) -> Result<String> {
    ensure!(!captures.is_empty(), "publish at least one image");
    ensure!(
        captures.len() <= MAX_PER_SET,
        "a set holds at most {MAX_PER_SET} images: publish the rest as another set"
    );
    ensure!(
        !summary.trim().is_empty(),
        "say in the summary what you captured and anything that looks broken"
    );
    let mut items = Vec::new();
    let mut files = Vec::new();
    for (index, capture) in captures.into_iter().enumerate() {
        let number = index + 1;
        ensure!(
            !capture.caption.trim().is_empty(),
            "image {number} has no caption: say the page, its state and the viewport"
        );
        ensure!(
            capture.bytes.len() <= MAX_BYTES,
            "image {number} is more than {} MB",
            MAX_BYTES / (1024 * 1024)
        );
        let kind = FileKind::of(&capture.bytes)
            .filter(|kind| kind.is_picture())
            .with_context(|| format!("image {number} is not a PNG, JPEG or WebP image"))?;
        let id = format!("p{number}");
        let file = format!("{id}.{}", kind.extension());
        files.push((file.clone(), capture.bytes));
        items.push(PreviewItem {
            id,
            file,
            kind,
            caption: capture.caption.trim().to_string(),
        });
    }
    let task_id = task.config()?.id;
    task.transaction(|tx| {
        let step = tx
            .state
            .open_order_of(agent)
            .map(|order| order.step.clone())
            .context("previews are for the step of your open order")?;
        let id = format!("P{}", tx.state.previews.len() + 1);
        let folder = set_folder(task, &id);
        for (name, bytes) in &files {
            crate::references::write_file(&folder, name, bytes)?;
        }
        let set = PreviewSet {
            id: id.clone(),
            step: step.clone(),
            agent: agent.to_string(),
            captured_at: crate::log::now(),
            summary: summary.trim().to_string(),
            items: items.clone(),
            notes: Vec::new(),
        };
        tx.state.say(LEADER, tell_the_user(&task_id, &set));
        tx.log(
            LogKind::Plan,
            Some(agent),
            Some(&step),
            &format!(
                "{} previews published ({id})",
                crate::references::images(set.items.len())
            ),
        );
        tx.state.previews.push(set);
        Ok(id)
    })
}

/// What the leader hears when a set is published: the one sentence to pass
/// on, so the user always reads the same plain thing.
pub fn tell_the_user(task_id: &str, set: &PreviewSet) -> String {
    format!(
        "{agent} published previews {id} of {step}. Tell the user in one line, in these words:\n\n\"New previews of {step} ({count}): {url} Nothing waits on you; add notes if something looks wrong.\"\n\nWhat {agent} says about them: {summary}\n\nThe user's notes, if any, come to you together.",
        agent = set.agent,
        id = set.id,
        step = set.step,
        count = crate::references::images(set.items.len()),
        url = crate::web::previews_url(task_id, &set.id),
        summary = set.summary,
    )
}

/// The user's notes on a set: kept with it, and sent to the leader in one
/// message. Empty notes are left out; at least one must be written.
pub fn send_notes(
    task: &Task,
    set_id: &str,
    general: &str,
    per_item: &BTreeMap<String, String>,
) -> Result<()> {
    let per_item: BTreeMap<String, String> = per_item
        .iter()
        .filter(|(_, note)| !note.trim().is_empty())
        .map(|(id, note)| (id.clone(), note.trim().to_string()))
        .collect();
    let general = Some(general.trim()).filter(|note| !note.is_empty());
    ensure!(
        general.is_some() || !per_item.is_empty(),
        "write a note on an image, or a general note, before sending"
    );
    task.transaction(|tx| {
        let set = tx
            .state
            .previews
            .iter_mut()
            .find(|set| set.id == set_id)
            .with_context(|| format!("there are no previews {set_id}"))?;
        for id in per_item.keys() {
            ensure!(
                set.items.iter().any(|item| &item.id == id),
                "{set_id} has no image {id}"
            );
        }
        set.notes.push(SentNotes {
            at: crate::log::now(),
            general: general.map(str::to_string),
            per_item: per_item.clone(),
        });
        let message = notes_message(set, general, &per_item);
        let step = set.step.clone();
        tx.state.say(LEADER, message);
        tx.log(
            LogKind::Answer,
            None,
            Some(&step),
            &format!("the user sent notes on previews {set_id}"),
        );
        Ok(())
    })
}

fn notes_message(
    set: &PreviewSet,
    general: Option<&str>,
    per_item: &BTreeMap<String, String>,
) -> String {
    let mut message = format!(
        "The user's notes on previews {} (step {}, captured by {}):\n",
        set.id, set.step, set.agent
    );
    for item in &set.items {
        if let Some(note) = per_item.get(&item.id) {
            message.push_str(&format!(
                "- {}/{} ({}): {note}\n",
                set.id, item.id, item.caption
            ));
        }
    }
    if let Some(general) = general {
        message.push_str(&format!("General: {general}\n"));
    }
    message.push_str(&format!(
        "\nEach note is a finding: look at the image (previews view={}/<image>), decide the fix, and tell the user in one line what will change.",
        set.id
    ));
    message
}

/// The file of a preview image (`P3/p4`) and its caption.
pub fn file_of(task: &Task, id: &str) -> Result<(PathBuf, String)> {
    let (set_id, item_id) = id
        .split_once('/')
        .with_context(|| format!("{id} is not a preview image (like P3/p4)"))?;
    let state = task.state()?;
    let set = find(&state, set_id).with_context(|| format!("there are no previews {set_id}"))?;
    let item = set
        .items
        .iter()
        .find(|item| item.id == item_id)
        .with_context(|| format!("{set_id} has no image {item_id}"))?;
    Ok((set.folder(task).join(&item.file), item.caption.clone()))
}

/// Whether `id` names a preview image (`P3/p4`), not a reference or a path.
pub fn is_preview_id(id: &str) -> bool {
    id.split_once('/').is_some_and(|(set, item)| {
        set.strip_prefix('P')
            .is_some_and(|number| !number.is_empty() && number.chars().all(|c| c.is_ascii_digit()))
            && item.strip_prefix('p').is_some_and(|number| {
                !number.is_empty() && number.chars().all(|c| c.is_ascii_digit())
            })
    })
}

/// The sets for the leader: what each holds, and where the user sees them.
pub fn listing(task_id: &str, state: &State) -> serde_json::Value {
    serde_json::json!({
        "page": crate::web::team_url(task_id),
        "sets": state.previews.iter().rev().map(|set| serde_json::json!({
            "id": set.id,
            "step": set.step,
            "agent": set.agent,
            "captured_at": set.captured_at,
            "summary": set.summary,
            "images": set.items.iter().map(|item| serde_json::json!({
                "id": format!("{}/{}", set.id, item.id),
                "caption": item.caption,
            })).collect::<Vec<_>>(),
            "notes_sent": set.notes.len(),
            "address": crate::web::previews_url(task_id, &set.id),
        })).collect::<Vec<_>>(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::references::tests::{PNG, task_with_designer};

    fn capture(caption: &str) -> Capture {
        Capture {
            bytes: PNG.to_vec(),
            caption: caption.into(),
        }
    }

    fn leader_messages(task: &Task) -> Vec<String> {
        task.state()
            .unwrap()
            .queue
            .iter()
            .filter(|message| message.to == LEADER)
            .map(|message| message.text.clone())
            .collect()
    }

    #[test]
    fn a_published_set_is_kept_and_the_leader_gets_the_sentence() {
        let (_dir, task) = task_with_designer();
        let id = publish(
            &task,
            "designer-1",
            vec![
                capture("/rabbitmq · Live · 1440×900"),
                capture("/team · History · 1280×720"),
            ],
            "Both pages; the inspector clips at 1280.",
        )
        .unwrap();
        assert_eq!(id, "P1");
        let state = task.state().unwrap();
        let set = find(&state, "P1").unwrap();
        assert_eq!(set.step, "G9");
        assert_eq!(set.items[1].id, "p2");
        assert_eq!(
            std::fs::read(set.folder(&task).join("p1.png")).unwrap(),
            PNG
        );
        let told = leader_messages(&task).join("\n");
        assert!(
            told.contains("New previews of G9 (2 images): http://127.0.0.1:"),
            "{told}"
        );
        assert!(told.contains("/team/t/previews/P1"), "{told}");
        assert!(told.contains("Nothing waits on you"), "{told}");
        assert!(told.contains("the inspector clips"), "{told}");
        let (file, caption) = file_of(&task, "P1/p2").unwrap();
        assert!(file.ends_with("previews/P1/p2.png"));
        assert_eq!(caption, "/team · History · 1280×720");
    }

    #[test]
    fn a_set_needs_captions_pictures_a_summary_and_an_open_order() {
        let (_dir, task) = task_with_designer();
        let refuse = |captures: Vec<Capture>, summary: &str, agent: &str| {
            publish(&task, agent, captures, summary)
                .unwrap_err()
                .to_string()
        };
        assert!(refuse(vec![capture(" ")], "s", "designer-1").contains("no caption"));
        assert!(refuse(vec![capture("a")], " ", "designer-1").contains("summary"));
        assert!(refuse(Vec::new(), "s", "designer-1").contains("at least one"));
        let html = Capture {
            bytes: b"<!doctype html><p>x".to_vec(),
            caption: "a".into(),
        };
        assert!(refuse(vec![html], "s", "designer-1").contains("not a PNG"));
        let many = (0..=MAX_PER_SET).map(|_| capture("a")).collect();
        assert!(refuse(many, "s", "designer-1").contains("at most"));
        assert!(refuse(vec![capture("a")], "s", "nobody").contains("open order"));
        assert!(task.state().unwrap().previews.is_empty());
    }

    #[test]
    fn the_users_notes_go_to_the_leader_together() {
        let (_dir, task) = task_with_designer();
        publish(
            &task,
            "designer-1",
            vec![capture("/rabbitmq · Live"), capture("/team · Live")],
            "s",
        )
        .unwrap();
        let empty = BTreeMap::from([("p1".to_string(), "  ".to_string())]);
        assert!(
            send_notes(&task, "P1", " ", &empty).is_err(),
            "nothing written"
        );
        let unknown = BTreeMap::from([("p9".to_string(), "x".to_string())]);
        assert!(send_notes(&task, "P1", "", &unknown).is_err());

        let notes = BTreeMap::from([
            ("p2".to_string(), "the flow is empty".to_string()),
            ("p1".to_string(), String::new()),
        ]);
        send_notes(&task, "P1", "colours look washed out", &notes).unwrap();
        let state = task.state().unwrap();
        let set = find(&state, "P1").unwrap();
        assert_eq!(set.notes.len(), 1);
        assert_eq!(set.notes[0].per_item.len(), 1, "empty notes are left out");
        let told = leader_messages(&task).pop().unwrap();
        assert!(
            told.contains("- P1/p2 (/team · Live): the flow is empty"),
            "{told}"
        );
        assert!(told.contains("General: colours look washed out"), "{told}");
        assert!(!told.contains("P1/p1 ("), "{told}");
        send_notes(&task, "P1", "one more", &BTreeMap::new()).unwrap();
        assert_eq!(find(&task.state().unwrap(), "P1").unwrap().notes.len(), 2);
    }

    #[test]
    fn preview_ids_are_told_apart_from_paths_and_references() {
        assert!(is_preview_id("P3/p4"));
        assert!(!is_preview_id("G9/1/r2"));
        assert!(!is_preview_id("u1"));
        assert!(!is_preview_id("web/shots/P3/p4.png"));
        assert!(!is_preview_id("P/p1"));
    }
}
