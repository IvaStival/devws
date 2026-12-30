//! The teams in Telegram, for the user's phone: one service for the machine
//! (`devagentics telegram`) that posts what needs the user into each team's
//! topic of their private group, with buttons, and turns their answers,
//! replies and words into what the board does (`needs_you`, `slices`,
//! `leader::tell`). Texts and buttons are `telegram_view.rs`.
//!
//! The Bot API is reached through curl, which devws already needs: no HTTP
//! stack in devagentics. The token never goes on a command line (other
//! accounts on the machine read `ps`): curl reads its request from stdin.
//! Only the paired user, in the paired group, is listened to.

use crate::devws::Devws;
use crate::home::Home;
use crate::leader::About;
use crate::slices::{Choice as Start, Verdict};
use crate::task::{Task, TaskConfig};
use crate::telegram_view::{self as view, Choice};
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// How long a team stays quiet before its topic is told.
const QUIET_SECONDS: u64 = 60;

/// The service's settings and memory, `~/.devagentics/telegram.toml`,
/// readable by the user only: it holds the bot's token.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    pub token: String,
    /// The paired group, and the user in it; None until `/pair`.
    pub chat_id: Option<i64>,
    pub user_id: Option<i64>,
    /// The one-time code `/pair` takes, while not paired.
    pub pair_code: Option<String>,
    /// The next update to read.
    #[serde(default)]
    pub offset: i64,
    /// Each application's topic in the group.
    #[serde(default)]
    pub topics: BTreeMap<String, i64>,
    /// What needs the user, sent: by `<task> <item id>`.
    #[serde(default)]
    pub sent: BTreeMap<String, Sent>,
    /// Each button's answer, behind its short key (Telegram keeps 64 bytes).
    #[serde(default)]
    pub keys: BTreeMap<String, Key>,
    #[serde(default)]
    pub next_key: u64,
    /// The bot's "reply with your words" messages, by their message id.
    #[serde(default)]
    pub asked: BTreeMap<String, Key>,
    /// How many log lines of each task were read already.
    #[serde(default)]
    pub log_read: BTreeMap<String, usize>,
    /// Since when each team is quiet, and those already told.
    #[serde(default)]
    pub quiet_since: BTreeMap<String, u64>,
    #[serde(default)]
    pub quiet_told: BTreeSet<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sent {
    pub message_id: i64,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Key {
    pub task: String,
    pub item: String,
    pub choice: Choice,
}

fn path(home: &Home) -> PathBuf {
    home.root().join("telegram.toml")
}

impl Settings {
    /// None: Telegram is not set up.
    pub fn load(home: &Home) -> Result<Option<Settings>> {
        let path = path(home);
        if !path.exists() {
            return Ok(None);
        }
        let text = std::fs::read_to_string(&path)
            .with_context(|| format!("reading {}", path.display()))?;
        Ok(Some(
            toml::from_str(&text).with_context(|| format!("reading {}", path.display()))?,
        ))
    }

    /// Written whole and private (0600) before it replaces the old one.
    pub fn save(&self, home: &Home) -> Result<()> {
        use std::os::unix::fs::OpenOptionsExt;
        let path = path(home);
        let fresh = path.with_extension("toml.new");
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&fresh)
            .with_context(|| format!("writing {}", fresh.display()))?;
        file.write_all(toml::to_string(self)?.as_bytes())?;
        std::fs::rename(&fresh, &path).with_context(|| format!("writing {}", path.display()))
    }

    fn key(&mut self, task: &str, item: &str, choice: Choice) -> String {
        self.next_key += 1;
        let key = format!("k{}", self.next_key);
        self.keys.insert(
            key.clone(),
            Key {
                task: task.into(),
                item: item.into(),
                choice,
            },
        );
        key
    }

    fn application_of_topic(&self, thread: i64) -> Option<String> {
        self.topics
            .iter()
            .find(|(_, topic)| **topic == thread)
            .map(|(application, _)| application.clone())
    }
}

/// The Bot API.
pub trait Api {
    /// A method with a JSON body: its `result`.
    fn call(&self, method: &str, body: &Value) -> Result<Value>;
    /// A photo from a file, into a topic.
    fn photo(&self, chat: i64, thread: i64, file: &Path, caption: &str) -> Result<()>;
}

/// The Bot API through curl, the request on stdin.
pub struct Curl {
    pub token: String,
}

/// A curl config value, quoted: `\` and `"` escaped; JSON has no raw line
/// breaks, and captions have theirs written as `\n`.
fn quoted(value: &str) -> String {
    let escaped = value
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n");
    format!("\"{escaped}\"")
}

/// What curl reads on stdin for a JSON call: the token is in it, never in
/// curl's arguments.
pub fn json_request(token: &str, method: &str, body: &Value) -> String {
    format!(
        "url = {}\nheader = \"Content-Type: application/json\"\ndata-binary = {}\n",
        quoted(&format!("https://api.telegram.org/bot{token}/{method}")),
        quoted(&body.to_string()),
    )
}

fn photo_request(token: &str, chat: i64, thread: i64, file: &Path, caption: &str) -> String {
    format!(
        "url = {}\nform = {}\nform-string = {}\nform-string = {}\nform-string = {}\n",
        quoted(&format!("https://api.telegram.org/bot{token}/sendPhoto")),
        quoted(&format!("photo=@{}", file.display())),
        quoted(&format!("chat_id={chat}")),
        quoted(&format!("message_thread_id={thread}")),
        quoted(&format!("caption={caption}")),
    )
}

/// curl's arguments: none of them is the token.
pub const CURL_ARGUMENTS: [&str; 5] = ["-sS", "--max-time", "70", "-K", "-"];

fn curl(request: &str) -> Result<Value> {
    let mut child = std::process::Command::new("curl")
        .args(CURL_ARGUMENTS)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .context("running curl (devws needs it)")?;
    child
        .stdin
        .take()
        .context("curl's stdin")?
        .write_all(request.as_bytes())?;
    let output = child.wait_with_output()?;
    if !output.status.success() {
        bail!(
            "curl failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    let answer: Value = serde_json::from_slice(&output.stdout).context("Telegram's answer")?;
    if answer["ok"] != true {
        bail!(
            "Telegram refused: {}",
            answer["description"].as_str().unwrap_or("no reason given")
        );
    }
    Ok(answer["result"].clone())
}

impl Api for Curl {
    fn call(&self, method: &str, body: &Value) -> Result<Value> {
        curl(&json_request(&self.token, method, body))
    }

    fn photo(&self, chat: i64, thread: i64, file: &Path, caption: &str) -> Result<()> {
        curl(&photo_request(&self.token, chat, thread, file, caption)).map(|_| ())
    }
}

/// The service's work, on its settings.
pub struct Bot<'a> {
    pub home: &'a Home,
    pub api: &'a dyn Api,
    pub devws: &'a dyn Devws,
    pub settings: Settings,
}

impl Bot<'_> {
    fn chat(&self) -> Result<i64> {
        self.settings.chat_id.context("Telegram is not paired yet")
    }

    fn send(&self, thread: Option<i64>, text: &str, keyboard: Option<Value>) -> Result<i64> {
        let mut body = json!({
            "chat_id": self.chat()?,
            "text": text,
            "parse_mode": "HTML",
            "link_preview_options": {"is_disabled": true},
        });
        if let Some(thread) = thread {
            body["message_thread_id"] = json!(thread);
        }
        if let Some(keyboard) = keyboard {
            body["reply_markup"] = keyboard;
        }
        let sent = self.api.call("sendMessage", &body)?;
        sent["message_id"]
            .as_i64()
            .context("Telegram sent no message id")
    }

    fn edit(&self, message: i64, text: &str, keyboard: Option<Value>) -> Result<()> {
        let mut body = json!({
            "chat_id": self.chat()?,
            "message_id": message,
            "text": text,
            "parse_mode": "HTML",
            "link_preview_options": {"is_disabled": true},
        });
        body["reply_markup"] = keyboard.unwrap_or_else(|| json!({"inline_keyboard": []}));
        self.api.call("editMessageText", &body).map(|_| ())
    }

    fn keyboard(&mut self, task: &str, item: &str, rows: &[Vec<(&str, Choice)>]) -> Option<Value> {
        if rows.is_empty() {
            return None;
        }
        let rows: Vec<Value> = rows
            .iter()
            .map(|row| {
                Value::Array(
                    row.iter()
                        .map(|(label, choice)| {
                            json!({"text": label, "callback_data": self.settings.key(task, item, *choice)})
                        })
                        .collect(),
                )
            })
            .collect();
        Some(json!({ "inline_keyboard": rows }))
    }

    /// The application's topic, made the first time; every team on the
    /// application shares it.
    fn topic(&mut self, application: &str) -> Result<i64> {
        if let Some(topic) = self.settings.topics.get(application) {
            return Ok(*topic);
        }
        let made = self.api.call(
            "createForumTopic",
            &json!({"chat_id": self.chat()?, "name": application}),
        )?;
        let topic = made["message_thread_id"]
            .as_i64()
            .context("Telegram made no topic: turn Topics on in the group's settings")?;
        self.settings.topics.insert(application.into(), topic);
        Ok(topic)
    }

    /// The application's teams: those with an open workspace, or all of them
    /// when none is open.
    fn teams_of(&self, application: &str) -> Result<Vec<TaskConfig>> {
        let mut teams = Vec::new();
        for id in self.home.task_ids()? {
            let config = Task::open(self.home, &id)?.config()?;
            if view::application(&config) == application {
                teams.push(config);
            }
        }
        let (open, closed): (Vec<_>, Vec<_>) = teams
            .into_iter()
            .partition(|config| crate::web::workspace_is_open(self.devws, config));
        Ok(if open.is_empty() { closed } else { open })
    }

    /// Topics used to be one per task. An open team's becomes its
    /// application's; the others (closed teams, a second team on the same
    /// application) are deleted.
    fn adopt_topics_per_task(&mut self) -> Result<()> {
        for id in self.home.task_ids()? {
            let config = Task::open(self.home, &id)?.config()?;
            let application = view::application(&config);
            if application == id {
                continue;
            }
            let Some(topic) = self.settings.topics.remove(&id) else {
                continue;
            };
            let chat = self.chat()?;
            let kept = crate::web::workspace_is_open(self.devws, &config)
                && !self.settings.topics.contains_key(&application);
            let changed = if kept {
                self.settings.topics.insert(application.clone(), topic);
                self.api.call(
                    "editForumTopic",
                    &json!({"chat_id": chat, "message_thread_id": topic, "name": application}),
                )
            } else {
                let of_task = |key: &str| key.split_once(' ').is_some_and(|(task, _)| task == id);
                self.settings.sent.retain(|key, _| !of_task(key));
                self.settings.keys.retain(|_, key| key.task != id);
                self.api.call(
                    "deleteForumTopic",
                    &json!({"chat_id": chat, "message_thread_id": topic}),
                )
            };
            if let Err(error) = changed {
                eprintln!("telegram: the old topic of {id}: {error:#}");
            }
        }
        Ok(())
    }

    /// What is new in every team: what needs the user, the leader's words,
    /// a team gone quiet.
    pub fn push(&mut self, now: u64) -> Result<()> {
        for id in self.home.task_ids()? {
            let task = Task::open(self.home, &id)?;
            if let Err(error) = self.push_task(&task, now) {
                eprintln!("telegram: {id}: {error:#}");
            }
        }
        Ok(())
    }

    fn push_task(&mut self, task: &Task, now: u64) -> Result<()> {
        let config = task.config()?;
        // Old tasks and benchmarks are not followed.
        if !crate::web::workspace_is_open(self.devws, &config) {
            return Ok(());
        }
        let application = view::application(&config);
        // Teams sharing a topic are told apart by their branch.
        let label = if self.teams_of(&application)?.len() > 1 {
            format!("<i>{}</i>\n", view::escape(&config.branch))
        } else {
            String::new()
        };
        let id = config.id;
        let state = task.state()?;
        let members = crate::web_team::members(self.home, task, self.devws)?;
        let items = crate::needs_you::items(task, &state, &members)?;
        let topic = self.topic(&application)?;

        let waiting: BTreeSet<String> = items
            .iter()
            .map(|item| format!("{id} {}", item.id))
            .collect();
        for item in &items {
            let sent_key = format!("{id} {}", item.id);
            if self.settings.sent.contains_key(&sent_key) {
                continue;
            }
            // A designer's round is seen first: its sheet above its words.
            if let crate::needs_you::Detail::Images(set) = &item.detail
                && set.direct
            {
                self.round_pictures(task, set, topic, false)?;
            }
            let text = view::fit(&format!("{label}{}", view::item_text(item)));
            let keyboard = self.keyboard(&id, &item.id, &view::buttons(item));
            let message = self.send(Some(topic), &text, keyboard)?;
            self.settings.sent.insert(
                sent_key,
                Sent {
                    message_id: message,
                    text,
                },
            );
        }
        let gone: Vec<String> = self
            .settings
            .sent
            .keys()
            .filter(|key| {
                key.split_once(' ').is_some_and(|(task, _)| task == id) && !waiting.contains(*key)
            })
            .cloned()
            .collect();
        for key in gone {
            if let Some(sent) = self.settings.sent.remove(&key) {
                self.edit(
                    sent.message_id,
                    &view::settled(&sent.text, "answered"),
                    None,
                )?;
            }
            self.forget_keys_of(&key);
        }

        let lines = task.log_lines()?;
        let read = *self
            .settings
            .log_read
            .entry(id.clone())
            .or_insert(lines.len());
        for line in lines.iter().skip(read) {
            if let Ok(entry) = serde_json::from_str::<crate::log::Entry>(line)
                && entry.kind == crate::log::Kind::User
            {
                let text = view::fit(&format!("{label}{}", view::leader_says(&entry.text)));
                self.send(Some(topic), &text, None)?;
            }
        }
        self.settings.log_read.insert(id.clone(), lines.len());

        let working = members.iter().any(|member| member.state == "working");
        if working || !items.is_empty() {
            self.settings.quiet_since.remove(&id);
            self.settings.quiet_told.remove(&id);
        } else {
            let since = *self.settings.quiet_since.entry(id.clone()).or_insert(now);
            if now.saturating_sub(since) >= QUIET_SECONDS
                && self.settings.quiet_told.insert(id.clone())
            {
                let why = if crate::watch::is_running(task).unwrap_or(false) {
                    "nobody is working and nothing waits for you"
                } else {
                    "its dispatcher is not running"
                };
                self.send(
                    Some(topic),
                    &format!("{label}⏸ <b>The team stopped</b>: {why}."),
                    None,
                )?;
            }
        }
        Ok(())
    }

    fn forget_keys_of(&mut self, sent_key: &str) {
        let Some((task, item)) = sent_key.split_once(' ') else {
            return;
        };
        self.settings
            .keys
            .retain(|_, key| !(key.task == task && key.item == item));
    }

    /// One update from Telegram.
    pub fn handle(&mut self, update: &Value) -> Result<()> {
        if let Some(message) = update.get("message") {
            return self.message(message);
        }
        if let Some(callback) = update.get("callback_query") {
            return self.callback(callback);
        }
        Ok(())
    }

    /// Only the paired user in the paired group; before pairing, only the
    /// right `/pair` code.
    fn is_the_user(&self, chat: i64, from: i64) -> bool {
        self.settings.chat_id == Some(chat) && self.settings.user_id == Some(from)
    }

    fn message(&mut self, message: &Value) -> Result<()> {
        let chat = message["chat"]["id"].as_i64().unwrap_or_default();
        let from = message["from"]["id"].as_i64().unwrap_or_default();
        let text = message["text"]
            .as_str()
            .unwrap_or_default()
            .trim()
            .to_string();
        if self.settings.chat_id.is_none() {
            return self.pair(chat, from, &text);
        }
        if !self.is_the_user(chat, from) {
            eprintln!("telegram: ignored a message from chat {chat}, user {from}");
            return Ok(());
        }
        let thread = message["message_thread_id"].as_i64();
        let application = thread.and_then(|thread| self.settings.application_of_topic(thread));
        let command = text.split_whitespace().next().unwrap_or_default();
        if command == "/status" || command.starts_with("/status@") {
            return self.status(thread, application.as_deref());
        }
        if text.is_empty() {
            return Ok(());
        }
        let Some(application) = application else {
            self.send(
                thread,
                "Write in an application's topic to reach its leader; /status lists the teams.",
                None,
            )?;
            return Ok(());
        };
        let teams = self.teams_of(&application)?;
        let first = teams
            .first()
            .with_context(|| format!("no team works on {application} any more"))?;
        let replied = message["reply_to_message"]["message_id"].as_i64();
        let outcome = match replied {
            Some(asked) if self.settings.asked.contains_key(&asked.to_string()) => {
                let key = self
                    .settings
                    .asked
                    .remove(&asked.to_string())
                    .expect("checked");
                self.settle(&key, Some(text))
            }
            _ => {
                let about = replied.and_then(|replied| self.item_of_message(replied));
                let id = about.as_ref().map_or(&first.id, |(task, _)| task);
                let task = Task::open(self.home, id)?;
                match &about {
                    Some((id, item)) if is_design_round(&task, item) => {
                        answer_round(&task, item, &text)
                            .and_then(|()| self.answered(id, item, &format!("Your words: {text}")))
                            .map(|()| "Sent to the designer".into())
                    }
                    _ => {
                        let told = match &about {
                            Some((_, item)) => tell_about(&task, item, &text),
                            None => crate::leader::tell(&task, &About::General, &text),
                        };
                        let branch = task.config()?.branch;
                        told.map(|()| {
                            if teams.len() > 1 {
                                format!("Sent to the leader of {branch}")
                            } else {
                                "Sent to the leader".into()
                            }
                        })
                    }
                }
            }
        };
        let reply = match outcome {
            Ok(done) => format!("✓ {}", view::escape(&done)),
            Err(error) => format!("✕ {}", view::escape(&format!("{error:#}"))),
        };
        self.send(thread, &reply, None)?;
        Ok(())
    }

    fn pair(&mut self, chat: i64, from: i64, text: &str) -> Result<()> {
        let Some(code) = self.settings.pair_code.clone() else {
            return Ok(());
        };
        let given = text
            .strip_prefix("/pair")
            .map(|rest| rest.trim_start_matches(|c: char| c != ' ').trim())
            .unwrap_or_default();
        if given != code {
            eprintln!("telegram: ignored an unpaired message from chat {chat}");
            return Ok(());
        }
        self.settings.chat_id = Some(chat);
        self.settings.user_id = Some(from);
        self.settings.pair_code = None;
        self.send(
            None,
            "✓ Paired. Each application gets its own topic here; what needs you arrives in it. /status lists the teams.",
            None,
        )?;
        Ok(())
    }

    /// The team and the item a message is about.
    fn item_of_message(&self, message: i64) -> Option<(String, String)> {
        self.settings.sent.iter().find_map(|(key, sent)| {
            let (task, item) = key.split_once(' ')?;
            (sent.message_id == message).then(|| (task.to_string(), item.to_string()))
        })
    }

    fn callback(&mut self, callback: &Value) -> Result<()> {
        let chat = callback["message"]["chat"]["id"]
            .as_i64()
            .unwrap_or_default();
        let from = callback["from"]["id"].as_i64().unwrap_or_default();
        let query = callback["id"].as_str().unwrap_or_default().to_string();
        if !self.is_the_user(chat, from) {
            eprintln!("telegram: ignored a button from chat {chat}, user {from}");
            return Ok(());
        }
        let message = callback["message"]["message_id"]
            .as_i64()
            .unwrap_or_default();
        let thread = callback["message"]["message_thread_id"].as_i64();
        let data = callback["data"].as_str().unwrap_or_default();
        let Some(key) = self.settings.keys.get(data).cloned() else {
            return self.answer(&query, "This button is from an answered item.");
        };
        match key.choice {
            Choice::Shots => {
                let sent = self.shots(&key, thread)?;
                self.answer(&query, &format!("{sent} screenshots"))
            }
            Choice::Tries => {
                let task = Task::open(self.home, &key.task)?;
                let sent = match self.item(&key)?.detail {
                    crate::needs_you::Detail::Images(set) => {
                        self.round_pictures(&task, &set, thread.unwrap_or_default(), true)?
                    }
                    _ => 0,
                };
                self.answer(&query, &format!("{sent} tries"))
            }
            Choice::No => {
                let keyboard = self.keyboard(
                    &key.task,
                    &key.item,
                    &[vec![
                        ("❌ Yes, revert it", Choice::NoSure),
                        ("↩ Keep it", Choice::Back),
                    ]],
                );
                self.api.call(
                    "editMessageReplyMarkup",
                    &json!({"chat_id": chat, "message_id": message, "reply_markup": keyboard}),
                )?;
                self.answer(&query, "Sure? No reverts the slice and starts it again.")
            }
            Choice::Back => {
                let item = self.item(&key)?;
                let keyboard = self.keyboard(&key.task, &key.item, &view::buttons(&item));
                self.api.call(
                    "editMessageReplyMarkup",
                    &json!({"chat_id": chat, "message_id": message, "reply_markup": keyboard}),
                )?;
                self.answer(&query, "Kept")
            }
            choice if choice.asks_words() => {
                let prompt = match choice {
                    Choice::Change => "Reply to this message with what to change.",
                    Choice::Take => {
                        "Reply with the letters you take, then anything to add (C, with darker blacks)."
                    }
                    Choice::Again => "Reply with what the next round should change or keep.",
                    _ => "Reply to this message with your note.",
                };
                let asked = self.send(
                    thread,
                    prompt,
                    Some(json!({"force_reply": true, "selective": true})),
                )?;
                self.settings.asked.insert(asked.to_string(), key);
                self.answer(&query, "Waiting for your reply")
            }
            _ => match self.settle(&key, None) {
                Ok(_) => self.answer(&query, key.choice.said()),
                Err(error) => self.answer(&query, &format!("{error:#}")),
            },
        }
    }

    fn answer(&self, query: &str, text: &str) -> Result<()> {
        let text: String = text.chars().take(190).collect();
        self.api
            .call(
                "answerCallbackQuery",
                &json!({"callback_query_id": query, "text": text}),
            )
            .map(|_| ())
    }

    /// The item a key is about, as it waits now.
    fn item(&self, key: &Key) -> Result<crate::needs_you::Item> {
        let task = Task::open(self.home, &key.task)?;
        let members = crate::web_team::members(self.home, &task, self.devws)?;
        crate::needs_you::items(&task, &task.state()?, &members)?
            .into_iter()
            .find(|item| item.id == key.item)
            .with_context(|| format!("{} no longer waits for you", key.item))
    }

    /// Does what a button (and the user's words) answer, as the board
    /// does, then marks its message answered.
    fn settle(&mut self, key: &Key, words: Option<String>) -> Result<String> {
        let task = Task::open(self.home, &key.task)?;
        let slice = key.item.strip_prefix("slice:");
        let words_or_empty = words.clone().unwrap_or_default();
        match (key.choice, slice) {
            (Choice::Go, Some(id)) => crate::slices::start(&task, id, Start::Go, None)?,
            (Choice::Grill, Some(id)) => crate::slices::start(&task, id, Start::Grill, None)?,
            (Choice::Note, Some(id)) => {
                crate::slices::start(&task, id, Start::Note, words.clone())?
            }
            (Choice::Yes, Some(id)) => {
                crate::slices::verdict(&task, id, Verdict::Yes, words.clone())?
            }
            (Choice::Change, Some(id)) => {
                crate::slices::verdict(&task, id, Verdict::Change, words.clone())?
            }
            (Choice::NoSure, Some(id)) => {
                crate::slices::verdict(&task, id, Verdict::No, words.clone())?
            }
            (Choice::Approve, _) => {
                crate::needs_you::answer(&task, &key.item, Some("approve"), &words_or_empty)?
            }
            (Choice::Reject, _) => {
                crate::needs_you::answer(&task, &key.item, Some("reject"), &words_or_empty)?
            }
            (Choice::Allow, _) => {
                crate::needs_you::answer(&task, &key.item, Some("allow"), &words_or_empty)?
            }
            (Choice::Deny, _) => {
                crate::needs_you::answer(&task, &key.item, Some("deny"), &words_or_empty)?
            }
            (Choice::Take | Choice::Again, _) => {
                let step = key
                    .item
                    .strip_prefix("images:")
                    .with_context(|| format!("{} is not a design round", key.item))?;
                let approve = if key.choice == Choice::Take {
                    let state = task.state()?;
                    let set = crate::references::latest(&state, step)
                        .with_context(|| format!("no round of {step} waits for you"))?;
                    let letters = crate::references::letters_in(set, &words_or_empty);
                    anyhow::ensure!(
                        !letters.is_empty(),
                        "say which tries you take, by their letters (C, or B and E)"
                    );
                    letters
                } else {
                    Vec::new()
                };
                crate::references::quick_answer(
                    &task,
                    step,
                    &crate::references::QuickAnswer {
                        comment: words_or_empty.clone(),
                        approve,
                        example: None,
                    },
                )?;
            }
            (choice, _) => bail!("{choice:?} does not answer {}", key.item),
        }
        let sent_key = format!("{} {}", key.task, key.item);
        if let Some(sent) = self.settings.sent.remove(&sent_key) {
            let outcome = match &words {
                Some(words) => format!("{}: {words}", key.choice.said()),
                None => key.choice.said().to_string(),
            };
            self.edit(sent.message_id, &view::settled(&sent.text, &outcome), None)?;
        }
        self.forget_keys_of(&sent_key);
        Ok(key.choice.said().to_string())
    }

    /// Marks an item's message answered and forgets its buttons, so the
    /// next thing under the same item (a designer's next round) is sent.
    fn answered(&mut self, task: &str, item: &str, outcome: &str) -> Result<()> {
        let sent_key = format!("{task} {item}");
        if let Some(sent) = self.settings.sent.remove(&sent_key) {
            self.edit(sent.message_id, &view::settled(&sent.text, outcome), None)?;
        }
        self.forget_keys_of(&sent_key);
        Ok(())
    }

    /// A designer's round as photos in `thread`: its contact sheet, or each
    /// try when it has none or the user asked for them (`each`).
    fn round_pictures(
        &self,
        task: &Task,
        set: &crate::references::ReferenceSet,
        thread: i64,
        each: bool,
    ) -> Result<usize> {
        let chat = self.chat()?;
        let folder = set.folder(task);
        if !each && let Some(sheet) = &set.sheet {
            self.api.photo(
                chat,
                thread,
                &folder.join(sheet),
                &format!("Round {} for {}", set.round, set.step),
            )?;
            return Ok(1);
        }
        let mut sent = 0;
        for item in set.items.iter().filter(|item| item.kind.is_picture()) {
            self.api.photo(
                chat,
                thread,
                &folder.join(&item.file),
                &format!("{} · {}", item.id, item.note),
            )?;
            sent += 1;
        }
        Ok(sent)
    }

    /// The slice's latest screenshots, as photos in its topic.
    fn shots(&self, key: &Key, thread: Option<i64>) -> Result<usize> {
        let task = Task::open(self.home, &key.task)?;
        let state = task.state()?;
        let slice = key
            .item
            .strip_prefix("slice:")
            .context("only a slice has screenshots")?;
        let required = state
            .application
            .milestones
            .get(slice)
            .map(|milestone| milestone.required.clone())
            .unwrap_or_default();
        let chat = self.chat()?;
        let thread = thread.unwrap_or_default();
        let mut sent = 0;
        for set in state
            .previews
            .iter()
            .rev()
            .filter(|set| required.contains(&set.step))
        {
            for item in &set.items {
                if sent == 10 {
                    return Ok(sent);
                }
                // Telegram shows these as photos; a page or a drawing it does not.
                use crate::references::FileKind;
                if !matches!(item.kind, FileKind::Png | FileKind::Jpeg | FileKind::Webp) {
                    continue;
                }
                let file = set.folder(&task).join(&item.file);
                self.api.photo(
                    chat,
                    thread,
                    &file,
                    &format!("{} {} · {}", set.id, item.id, item.caption),
                )?;
                sent += 1;
            }
            if sent > 0 {
                break;
            }
        }
        if sent == 0 {
            self.send(Some(thread), "No screenshots for this slice yet.", None)?;
        }
        Ok(sent)
    }

    fn status(&self, thread: Option<i64>, application: Option<&str>) -> Result<()> {
        let in_topic = application.is_some();
        let ids = match application {
            Some(application) => self
                .teams_of(application)?
                .into_iter()
                .map(|config| config.id)
                .collect(),
            None => self.home.task_ids()?,
        };
        let mut lines = Vec::new();
        let mut closed = Vec::new();
        for id in ids {
            let task = Task::open(self.home, &id)?;
            let config = task.config()?;
            if !in_topic && !crate::web::workspace_is_open(self.devws, &config) {
                closed.push(config);
                continue;
            }
            let running = crate::watch::is_running(&task).unwrap_or(false);
            let summary = crate::status::summary(&task, self.devws, self.home)?;
            // Inside an application's topic, its teams in detail.
            lines.push(view::status(&config, running, &summary, in_topic));
        }
        if !closed.is_empty() {
            lines.push(view::closed(&closed));
        }
        let text = if lines.is_empty() {
            "No teams on this machine.".to_string()
        } else {
            lines.join("\n\n")
        };
        self.send(thread, &view::fit(&text), None).map(|_| ())
    }
}

/// The user's words about an item they replied to.
/// The item is a designer's round waiting for the user: their words answer
/// it, not the leader.
fn is_design_round(task: &Task, item: &str) -> bool {
    let Some(step) = item.strip_prefix("images:") else {
        return false;
    };
    task.state().is_ok_and(|state| {
        crate::references::latest(&state, step)
            .is_some_and(|set| set.direct && set.status == crate::references::SetStatus::Waiting)
    })
}

/// The user's reply to a round: their words to the designer, for the next
/// round.
fn answer_round(task: &Task, item: &str, text: &str) -> Result<()> {
    let step = item.strip_prefix("images:").unwrap_or(item);
    crate::references::quick_answer(
        task,
        step,
        &crate::references::QuickAnswer {
            comment: text.to_string(),
            ..crate::references::QuickAnswer::default()
        },
    )
    .map(|_| ())
}

fn tell_about(task: &Task, item: &str, text: &str) -> Result<()> {
    if item.starts_with("approval:") || About::from_id(item).is_some() {
        return crate::needs_you::answer(task, item, None, text);
    }
    // A slice or images have no subject in leader::tell: name them.
    let name = item.split_once(':').map_or(item, |(_, name)| name);
    crate::leader::tell(task, &About::General, &format!("About {name}: {text}"))
}

/// Sets the bot up: checks the token, then waits for `/pair <code>` in the
/// user's group.
pub fn setup(home: &Home, token: &str) -> Result<()> {
    let token = token.trim();
    anyhow::ensure!(
        token.contains(':'),
        "that is not a bot token (it looks like 123456:ABC…)"
    );
    let api = Curl {
        token: token.into(),
    };
    let me = api
        .call("getMe", &json!({}))
        .context("checking the token")?;
    let bot = me["username"].as_str().unwrap_or("your bot").to_string();
    let code = pairing_code()?;
    let settings = Settings {
        token: token.into(),
        pair_code: Some(code.clone()),
        ..Settings::default()
    };
    settings.save(home)?;
    println!(
        "Token works: @{bot}.\n\nIn Telegram:\n1. Make a group (only you in it), and in its settings turn Topics on.\n2. Add @{bot} to it and make it an admin (with Manage topics).\n3. Send in the group:  /pair {code}\n\nWaiting for it (10 minutes)…"
    );
    let devws = crate::devws::CommandDevws::from_env();
    let mut service = Bot {
        home,
        api: &api,
        devws: &devws,
        settings,
    };
    let deadline = std::time::Instant::now() + Duration::from_secs(600);
    while service.settings.chat_id.is_none() {
        anyhow::ensure!(
            std::time::Instant::now() < deadline,
            "no /pair {code} came: run `devagentics telegram setup` again"
        );
        service.poll(20)?;
    }
    let chat = api.call("getChat", &json!({"chat_id": service.settings.chat_id}))?;
    if chat["is_forum"] != true {
        println!(
            "The group has no Topics: turn them on in its settings, or every team writes in one thread."
        );
    }
    service.settings.save(home)?;
    println!("Paired. The service starts with your next board; or run `devagentics telegram` now.");
    start_in_background(home)
}

fn pairing_code() -> Result<String> {
    let mut bytes = [0u8; 4];
    std::fs::File::open("/dev/urandom")
        .and_then(|mut random| std::io::Read::read_exact(&mut random, &mut bytes))
        .context("reading /dev/urandom")?;
    Ok(format!("{:06}", u32::from_le_bytes(bytes) % 1_000_000))
}

impl Bot<'_> {
    /// Reads Telegram's updates for up to `wait` seconds and handles them.
    pub fn poll(&mut self, wait: u64) -> Result<()> {
        let updates = self.api.call(
            "getUpdates",
            &json!({"offset": self.settings.offset, "timeout": wait, "allowed_updates": ["message", "callback_query"]}),
        )?;
        for update in updates.as_array().into_iter().flatten() {
            if let Some(id) = update["update_id"].as_i64() {
                self.settings.offset = id + 1;
            }
            if let Err(error) = self.handle(update) {
                eprintln!("telegram: {error:#}");
            }
        }
        Ok(())
    }
}

fn lock(home: &Home) -> Result<Option<std::fs::File>> {
    use fs2::FileExt;
    let file = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(home.root().join("telegram.lock"))?;
    Ok(file.try_lock_exclusive().is_ok().then_some(file))
}

/// The service, until it is stopped; one for the machine.
pub fn run(home: &Home) -> Result<()> {
    let Some(_held) = lock(home)? else {
        bail!("the Telegram service already runs");
    };
    let settings = Settings::load(home)?
        .context("Telegram is not set up: run `devagentics telegram setup`")?;
    anyhow::ensure!(
        settings.chat_id.is_some(),
        "Telegram is not paired: run `devagentics telegram setup`"
    );
    let api = Curl {
        token: settings.token.clone(),
    };
    let devws = crate::devws::CommandDevws::from_env();
    let mut service = Bot {
        home,
        api: &api,
        devws: &devws,
        settings,
    };
    eprintln!("telegram: running");
    service.adopt_topics_per_task()?;
    service.settings.save(home)?;
    loop {
        // Short polls: what needs the user is pushed every few seconds.
        if let Err(error) = service.poll(5) {
            eprintln!("telegram: {error:#}");
            std::thread::sleep(Duration::from_secs(10));
        }
        if let Err(error) = service.push(crate::log::now()) {
            eprintln!("telegram: {error:#}");
        }
        service.settings.save(home)?;
        if let Some(binary) = std::env::current_exe()
            .ok()
            .and_then(|running| crate::executable::replacement(&running))
        {
            // A reinstall: the new program carries on, with the settings saved.
            use std::os::unix::process::CommandExt;
            drop(_held);
            let error = std::process::Command::new(&binary).arg("telegram").exec();
            bail!("could not start {}: {error}", binary.display());
        }
    }
}

/// Starts the service on its own when Telegram is paired and it is not
/// running yet. A board calls it, as it starts the devws page.
pub fn start_in_background(home: &Home) -> Result<()> {
    let Some(settings) = Settings::load(home)? else {
        return Ok(());
    };
    if settings.chat_id.is_none() || lock(home)?.is_none() {
        return Ok(());
    }
    use std::os::unix::process::CommandExt;
    let log = std::fs::File::create(home.root().join("telegram.log"))?;
    let mut process = std::process::Command::new(crate::executable::own()?);
    process
        .arg("telegram")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(log);
    // Its own session: closing the board's pane does not close it.
    unsafe {
        process.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    process.spawn().context("starting the Telegram service")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    /// Telegram, faked: what was called, and the updates to hand out.
    #[derive(Default)]
    struct Fake {
        calls: RefCell<Vec<(String, Value)>>,
        updates: RefCell<Vec<Value>>,
        next_message: RefCell<i64>,
    }

    impl Api for Fake {
        fn call(&self, method: &str, body: &Value) -> Result<Value> {
            self.calls.borrow_mut().push((method.into(), body.clone()));
            Ok(match method {
                "getUpdates" => Value::Array(self.updates.borrow_mut().drain(..).collect()),
                "createForumTopic" => json!({"message_thread_id": 77}),
                "sendMessage" => {
                    *self.next_message.borrow_mut() += 1;
                    json!({"message_id": *self.next_message.borrow()})
                }
                _ => json!(true),
            })
        }

        fn photo(&self, _chat: i64, _thread: i64, file: &Path, _caption: &str) -> Result<()> {
            self.calls
                .borrow_mut()
                .push(("sendPhoto".into(), json!(file.display().to_string())));
            Ok(())
        }
    }

    impl Fake {
        fn sent(&self, method: &str) -> Vec<Value> {
            self.calls
                .borrow()
                .iter()
                .filter(|(called, _)| called == method)
                .map(|(_, body)| body.clone())
                .collect()
        }
    }

    const CHAT: i64 = -100;
    const USER: i64 = 42;

    fn paired() -> Settings {
        Settings {
            token: "1:secret".into(),
            chat_id: Some(CHAT),
            user_id: Some(USER),
            ..Settings::default()
        }
    }

    /// A started team whose workspace is open: its leader's pane is there.
    fn open_team(
        dir: &tempfile::TempDir,
    ) -> (Home, crate::devws::fake::FakeDevws, Task, tempfile::TempDir) {
        let (home, devws, task, repo) = crate::board::tests::started(dir);
        devws.set_role(&task.config().unwrap().workspace, "agent", "%1");
        (home, devws, task, repo)
    }

    fn message(text: &str, thread: Option<i64>, reply_to: Option<i64>) -> Value {
        let mut message = json!({"chat": {"id": CHAT}, "from": {"id": USER}, "text": text});
        if let Some(thread) = thread {
            message["message_thread_id"] = json!(thread);
        }
        if let Some(reply_to) = reply_to {
            message["reply_to_message"] = json!({"message_id": reply_to});
        }
        json!({"update_id": 1, "message": message})
    }

    fn press(data: &str, message: i64) -> Value {
        json!({"update_id": 2, "callback_query": {
            "id": "q1", "from": {"id": USER}, "data": data,
            "message": {"message_id": message, "chat": {"id": CHAT}, "message_thread_id": 77},
        }})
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

    fn pending_permission(task: &Task) {
        task.transaction(|tx| {
            tx.state.permissions.push(crate::state::PermissionRequest {
                id: "p7".into(),
                tool: "application_workflow".into(),
                arguments: json!({"action": "preview_start"}),
                effect: crate::state::Effect::External,
                status: crate::state::PermissionStatus::Pending,
                asked_at: None,
            });
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn what_needs_the_user_goes_once_to_its_topic_and_a_button_answers_it() {
        let dir = tempfile::TempDir::new().unwrap();
        let (home, devws, task, _repo) = open_team(&dir);
        pending_permission(&task);
        let fake = Fake::default();
        let mut bot = Bot {
            home: &home,
            api: &fake,
            devws: &devws,
            settings: paired(),
        };

        bot.push(1000).unwrap();
        bot.push(1001).unwrap();
        let sent = fake.sent("sendMessage");
        let permission: Vec<&Value> = sent
            .iter()
            .filter(|body| {
                body["text"]
                    .as_str()
                    .unwrap()
                    .contains("The exact call (p7)")
            })
            .collect();
        assert_eq!(permission.len(), 1, "sent once: {sent:?}");
        assert_eq!(
            permission[0]["message_thread_id"], 77,
            "in the team's topic"
        );
        assert_eq!(fake.sent("createForumTopic").len(), 1);
        let allow = permission[0]["reply_markup"]["inline_keyboard"][0][0]["callback_data"]
            .as_str()
            .unwrap()
            .to_string();

        let message = bot.settings.sent.values().next().unwrap().message_id;
        bot.handle(&press(&allow, message)).unwrap();
        assert!(
            leader_messages(&task)
                .iter()
                .any(|said| said.ends_with("Allow p7: this exact call.")),
            "{:?}",
            leader_messages(&task)
        );
        let edited = fake.sent("editMessageText");
        assert!(
            edited.last().unwrap()["text"]
                .as_str()
                .unwrap()
                .contains("→ Allowed"),
            "{edited:?}"
        );
        assert!(bot.settings.keys.is_empty(), "its buttons are forgotten");
    }

    /// A designer on a brief with a round of `notes` waiting for the user,
    /// its contact sheet included.
    fn designer_round(
        home: &Home,
        devws: &crate::devws::fake::FakeDevws,
        task: &Task,
        notes: &[&str],
    ) -> String {
        let team = crate::team::Team { task, home, devws };
        let agent = match task
            .state()
            .unwrap()
            .agents
            .iter()
            .find(|agent| agent.role == "designer")
        {
            Some(agent) => agent.id.clone(),
            None => {
                crate::design::request(&team, task, "Look", "Show me styles")
                    .unwrap()
                    .agent
            }
        };
        let scratch = crate::references::scratch_folder(task, &agent);
        std::fs::create_dir_all(&scratch).unwrap();
        let png = scratch.join("try.png");
        std::fs::write(&png, crate::references::tests::PNG).unwrap();
        for note in notes {
            crate::references::add(task, &agent, &png, note).unwrap();
        }
        crate::references::submit_with_sheet(task, &agent, Some(&png)).unwrap();
        agent
    }

    fn designer_messages(task: &Task, agent: &str) -> Vec<String> {
        task.state()
            .unwrap()
            .queue
            .iter()
            .filter(|message| message.to == agent)
            .map(|message| message.text.clone())
            .collect()
    }

    #[test]
    fn a_designers_round_goes_to_the_phone_and_the_users_reply_goes_to_the_designer() {
        let dir = tempfile::TempDir::new().unwrap();
        let (home, devws, task, _repo) = open_team(&dir);
        let agent = designer_round(&home, &devws, &task, &["ink house", "pixel hero"]);
        let fake = Fake::default();
        let mut bot = Bot {
            home: &home,
            api: &fake,
            devws: &devws,
            settings: paired(),
        };

        bot.push(1000).unwrap();
        let photos = fake.sent("sendPhoto");
        assert_eq!(photos.len(), 1, "the contact sheet first: {photos:?}");
        assert!(photos[0].as_str().unwrap().ends_with("sheet.png"));
        let sent = fake.sent("sendMessage");
        let round = sent
            .iter()
            .find(|body| body["text"].as_str().unwrap().contains("Round 1"))
            .unwrap();
        let text = round["text"].as_str().unwrap();
        assert!(text.contains("<b>A</b> ink house"), "{text}");
        assert!(text.contains("<b>B</b> pixel hero"), "{text}");
        let labels: Vec<&str> = round["reply_markup"]["inline_keyboard"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|row| row.as_array().unwrap())
            .map(|button| button["text"].as_str().unwrap())
            .collect();
        assert_eq!(labels, ["✅ Take…", "🔁 Another round…", "📷 Each try"]);

        // Each try, as photos, on demand.
        let shown = bot.settings.sent.values().next().unwrap().message_id;
        let tries = round["reply_markup"]["inline_keyboard"][1][0]["callback_data"]
            .as_str()
            .unwrap()
            .to_string();
        bot.handle(&press(&tries, shown)).unwrap();
        assert_eq!(fake.sent("sendPhoto").len(), 3, "the sheet, then A and B");

        // A plain reply is the user's word to the designer: another round.
        bot.handle(&message("keep B, more like it", Some(77), Some(shown)))
            .unwrap();
        let told = designer_messages(&task, &agent).join("\n");
        assert!(told.contains("\"keep B, more like it\""), "{told}");
        assert!(told.contains("start the next round now"), "{told}");
        assert!(
            !leader_messages(&task)
                .iter()
                .any(|said| said.contains("keep B")),
            "the leader does not relay it"
        );
        let reply = fake.sent("sendMessage").last().unwrap()["text"].clone();
        assert_eq!(reply, "✓ Sent to the designer");

        // Round 2: Take…, then the letters, closes the brief.
        designer_round(&home, &devws, &task, &["clay"]);
        bot.push(1001).unwrap();
        let round = fake
            .sent("sendMessage")
            .into_iter()
            .find(|body| body["text"].as_str().unwrap().contains("Round 2"))
            .unwrap();
        assert!(round["text"].as_str().unwrap().contains("<b>C</b> clay"));
        let take = round["reply_markup"]["inline_keyboard"][0][0]["callback_data"]
            .as_str()
            .unwrap()
            .to_string();
        let shown = bot
            .settings
            .sent
            .values()
            .map(|sent| sent.message_id)
            .max()
            .unwrap();
        bot.handle(&press(&take, shown)).unwrap();
        let asked = *fake.next_message.borrow();
        bot.handle(&message_reply("C, with darker blacks", asked))
            .unwrap();
        let leader = leader_messages(&task).join("\n");
        assert!(leader.contains("approved C for design-look"), "{leader}");
        assert!(leader.contains("darker blacks"), "{leader}");
    }

    fn message_reply(text: &str, reply_to: i64) -> Value {
        message(text, Some(77), Some(reply_to))
    }

    #[test]
    fn teams_go_by_their_application_and_closed_ones_get_no_topic() {
        let dir = tempfile::TempDir::new().unwrap();
        let (home, devws, task, _repo) = open_team(&dir);
        let config = task.config().unwrap();
        let application = view::application(&config);
        let mut same_application = config.clone();
        same_application.id = "second".into();
        same_application.branch = "feat/second".into();
        same_application.workspace = "dev-second".into();
        Task::create(&home, &same_application).unwrap();
        let fake = Fake::default();
        let mut bot = Bot {
            home: &home,
            api: &fake,
            devws: &devws,
            settings: paired(),
        };

        bot.push(1000).unwrap();
        let topics = fake.sent("createForumTopic");
        assert_eq!(topics.len(), 1, "none for the closed team: {topics:?}");
        assert_eq!(topics[0]["name"], json!(application));

        bot.handle(&message("/status", None, None)).unwrap();
        let sent = fake.sent("sendMessage");
        let status = sent.last().unwrap()["text"].as_str().unwrap();
        assert!(
            status.contains(&format!("<b>{application}</b>")),
            "{status}"
        );
        assert!(
            status.ends_with(&format!("<i>Closed: {application} (feat/second)</i>")),
            "{status}"
        );

        devws.set_role("dev-second", "agent", "%9");
        pending_permission(&Task::open(&home, "second").unwrap());
        bot.push(1001).unwrap();
        assert_eq!(
            fake.sent("createForumTopic").len(),
            1,
            "two teams on one application share its topic"
        );
        let sent = fake.sent("sendMessage");
        let permission = sent.last().unwrap();
        assert_eq!(permission["message_thread_id"], 77);
        assert!(
            permission["text"]
                .as_str()
                .unwrap()
                .starts_with("<i>feat/second</i>\n"),
            "told apart by branch: {permission}"
        );
        let asked = bot.settings.sent["second permission:p7"].message_id;
        bot.handle(&message("only once", Some(77), Some(asked)))
            .unwrap();
        assert!(
            leader_messages(&Task::open(&home, "second").unwrap())
                .iter()
                .any(|said| said.contains("only once")),
            "a reply reaches the team that asked"
        );
        assert!(leader_messages(&task).is_empty());
    }

    #[test]
    fn topics_made_per_task_become_the_applications_and_closed_teams_are_deleted() {
        let dir = tempfile::TempDir::new().unwrap();
        let (home, devws, task, _repo) = open_team(&dir);
        let config = task.config().unwrap();
        let mut closed = config.clone();
        closed.id = "second".into();
        closed.workspace = "dev-second".into();
        Task::create(&home, &closed).unwrap();
        let fake = Fake::default();
        let mut settings = paired();
        settings.topics = [(config.id.clone(), 13), ("second".to_string(), 16)].into();
        settings.sent.insert(
            "second leader-asks".into(),
            Sent {
                message_id: 5,
                text: "old".into(),
            },
        );
        let mut bot = Bot {
            home: &home,
            api: &fake,
            devws: &devws,
            settings,
        };

        bot.adopt_topics_per_task().unwrap();
        bot.adopt_topics_per_task().unwrap();
        let application = view::application(&config);
        assert_eq!(bot.settings.topics, [(application.clone(), 13)].into());
        assert!(bot.settings.sent.is_empty());
        let renamed = fake.sent("editForumTopic");
        assert_eq!(renamed.len(), 1);
        assert_eq!(renamed[0]["name"], json!(application));
        let deleted = fake.sent("deleteForumTopic");
        assert_eq!(deleted.len(), 1);
        assert_eq!(deleted[0]["message_thread_id"], 16);
    }

    #[test]
    fn words_in_a_topic_reach_its_leader_and_strangers_are_ignored() {
        let dir = tempfile::TempDir::new().unwrap();
        let (home, devws, task, _repo) = open_team(&dir);
        let fake = Fake::default();
        let mut bot = Bot {
            home: &home,
            api: &fake,
            devws: &devws,
            settings: paired(),
        };
        bot.push(1000).unwrap();

        bot.handle(&message("keep port 3000 free", Some(77), None))
            .unwrap();
        assert!(
            leader_messages(&task)
                .iter()
                .any(|said| said.contains("keep port 3000 free"))
        );

        let mut stranger = message("stop everything", Some(77), None);
        stranger["message"]["from"]["id"] = json!(7);
        bot.handle(&stranger).unwrap();
        let mut other_chat = message("stop everything", Some(77), None);
        other_chat["message"]["chat"]["id"] = json!(-5);
        bot.handle(&other_chat).unwrap();
        assert!(
            !leader_messages(&task)
                .iter()
                .any(|said| said.contains("stop everything"))
        );

        bot.handle(&message("hello", None, None)).unwrap();
        assert!(
            fake.sent("sendMessage").last().unwrap()["text"]
                .as_str()
                .unwrap()
                .contains("application's topic"),
            "outside a topic it says where to write"
        );
    }

    #[test]
    fn a_reply_answers_the_item_it_replies_to_and_the_leaders_words_come_back() {
        let dir = tempfile::TempDir::new().unwrap();
        let (home, devws, task, _repo) = open_team(&dir);
        pending_permission(&task);
        let fake = Fake::default();
        let mut bot = Bot {
            home: &home,
            api: &fake,
            devws: &devws,
            settings: paired(),
        };
        bot.push(1000).unwrap();
        let message_id = bot.settings.sent.values().next().unwrap().message_id;

        bot.handle(&message("only port 13000", Some(77), Some(message_id)))
            .unwrap();
        assert!(
            leader_messages(&task)
                .iter()
                .any(|said| said.contains("permission p7") && said.contains("only port 13000")),
            "{:?}",
            leader_messages(&task)
        );

        task.transaction(|tx| {
            tx.log(
                crate::log::Kind::User,
                Some(crate::state::LEADER),
                None,
                "SL2 is done; SL3 next",
            );
            Ok(())
        })
        .unwrap();
        bot.push(1001).unwrap();
        assert!(fake.sent("sendMessage").iter().any(|body| {
            body["text"]
                .as_str()
                .unwrap()
                .contains("SL2 is done; SL3 next")
        }));
    }

    #[test]
    fn only_the_printed_code_pairs_and_only_once() {
        let dir = tempfile::TempDir::new().unwrap();
        let (home, devws, _task, _repo) = open_team(&dir);
        let fake = Fake::default();
        let settings = Settings {
            token: "1:secret".into(),
            pair_code: Some("123456".into()),
            ..Settings::default()
        };
        let mut bot = Bot {
            home: &home,
            api: &fake,
            devws: &devws,
            settings,
        };

        bot.handle(&message("/pair 000000", None, None)).unwrap();
        assert_eq!(bot.settings.chat_id, None);
        bot.handle(&message("/pair 123456", None, None)).unwrap();
        assert_eq!(
            (bot.settings.chat_id, bot.settings.user_id),
            (Some(CHAT), Some(USER))
        );
        assert_eq!(bot.settings.pair_code, None, "the code is used up");
    }

    #[test]
    fn the_token_is_never_in_curls_arguments_and_the_settings_are_private() {
        assert!(
            CURL_ARGUMENTS
                .iter()
                .all(|argument| !argument.contains("secret"))
        );
        let request = json_request(
            "1:secret",
            "sendMessage",
            &json!({"text": "a \"quote\" \\ and\nline"}),
        );
        assert!(request.starts_with("url = \"https://api.telegram.org/bot1:secret/sendMessage\""));
        assert!(
            request.contains(r#"data-binary = "{\"text\":\"a \\\"quote\\\" \\\\ and\\nline\"}""#),
            "{request}"
        );

        let dir = tempfile::TempDir::new().unwrap();
        let home = Home::at(dir.path().to_path_buf());
        paired().save(&home).unwrap();
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(dir.path().join("telegram.toml"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
        assert_eq!(Settings::load(&home).unwrap(), Some(paired()));
    }
}
