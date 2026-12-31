//! `devagentics board <task>`: the board in a terminal, kept up to date, with
//! the dispatcher running beside it. `--once` prints it as text instead.

use crate::board::Board;
use crate::board_usage::UsageReader;
use crate::board_view::{self, Navigation, ScreenMap, View};
use crate::devws::Devws;
use crate::home::Home;
use crate::roles::{Group, Roles};
use crate::task::Task;
use crate::watch;
use anyhow::{Context, Result};
use ratatui::crossterm::event::{
    self, DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture,
    Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEventKind,
};
use ratatui::crossterm::execute;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use std::collections::BTreeMap;
use std::process::Command;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// How often the board reads the team again.
const REFRESH: Duration = Duration::from_secs(2);
/// How often the board checks that the dispatcher runs, and what it said.
const SUPERVISE: Duration = Duration::from_secs(2);
/// How old a reading of an agent's usage may be.
const USAGE_EVERY: Duration = Duration::from_secs(30);
const KEY_WAIT: Duration = Duration::from_millis(250);
/// Rows one turn of the mouse wheel scrolls.
const WHEEL: u16 = 3;

/// The board as it is now. The roles are read again each time, so a role file
/// added while the team runs shows up.
fn load(task: &Task, devws: &dyn Devws, home: &Home, usage: &mut UsageReader) -> Result<Board> {
    let worktree = task
        .config()?
        .repos
        .first()
        .map(|repo| repo.worktree.clone());
    let roles = Roles::load(home, worktree.as_deref())?;
    Board::build(task, devws, &roles, usage.of_team(task, devws)?)
}

/// The board as text, for a script or a look: `height` rows, or as many as
/// the whole board takes.
pub fn once(
    task: &Task,
    devws: &dyn Devws,
    home: &Home,
    width: u16,
    height: u16,
    view: View,
) -> Result<String> {
    let board = load(task, devws, home, &mut UsageReader::new(Duration::ZERO))?;
    let log = if view == View::Activity {
        task.log_lines()?
    } else {
        Vec::new()
    };
    let entries = board_view::entries(&board, view, false, &log, None);
    let mut nav = Navigation::new(view);
    nav.reconcile(&entries);
    // As tall as the whole list takes: the header, every row (in its card on
    // the Overview) and the keys.
    let height = if height == 0 {
        let header = board_view::header_rows(&board, &nav, width, u16::MAX) as usize;
        (header + board_view::list_rows(&entries) + 1).clamp(8, u16::MAX as usize) as u16
    } else {
        height
    };
    Ok(board_view::plain(&board_view::screen(
        &board, &nav, &entries, width, height, None,
    )))
}

/// Keeps the task's dispatcher running while the board is open, and shows
/// what it last said. The dispatcher is its own process (`devagentics watch`):
/// it goes on when the board closes, so quitting the board no longer stops
/// the team.
fn supervise(task: &Task, stop: &AtomicBool, problem: &Mutex<Option<String>>) {
    while !stop.load(Ordering::Relaxed) {
        let said = watch::supervise_for_board(task);
        if let Ok(mut slot) = problem.lock() {
            *slot = said;
        }
        let until = Instant::now() + SUPERVISE;
        while Instant::now() < until && !stop.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

fn tmux(arguments: &[&str]) -> Result<String> {
    let program = std::env::var("DEVAGENTICS_TMUX").unwrap_or_else(|_| "tmux".to_string());
    let output = Command::new(program).args(arguments).output()?;
    anyhow::ensure!(
        output.status.success(),
        "tmux: {}",
        String::from_utf8_lossy(&output.stderr).trim()
    );
    Ok(String::from_utf8_lossy(&output.stdout).trim().into())
}

/// A menu request targets this pane, never another dispatcher process.
fn take_view_request() -> Result<Option<View>> {
    let Ok(pane) = std::env::var("TMUX_PANE") else {
        return Ok(None);
    };
    let value = tmux(&[
        "show-options",
        "-p",
        "-qv",
        "-t",
        &pane,
        "@devagentics_board_view",
    ])?;
    if value.is_empty() {
        return Ok(None);
    }
    tmux(&[
        "set-option",
        "-p",
        "-u",
        "-t",
        &pane,
        "@devagentics_board_view",
    ])?;
    View::parse(&value)
        .map(Some)
        .ok_or_else(|| anyhow::anyhow!("unknown board view: {value}"))
}

pub fn run(task: &Task, devws: &dyn Devws, home: &Home, view: View) -> Result<()> {
    let stop = AtomicBool::new(false);
    let problem = Mutex::new(None);
    std::thread::scope(|scope| {
        scope.spawn(|| supervise(task, &stop, &problem));
        let result = show(task, devws, home, &problem, view);
        stop.store(true, Ordering::Relaxed);
        result
    })
}

#[derive(Debug, PartialEq)]
enum Action {
    None,
    Quit,
    Refresh,
    Zoom,
    Leader,
    Visit {
        pane: String,
        peek: bool,
    },
    /// Turn this account on or off for the task.
    ToggleAccount(String),
    /// The user gives this step one more attempt (`+` on a step).
    AllowAttempt(String),
    /// An account's switch for one worker group: `(group, account)`.
    ToggleGroupAccount(Group, String),
    /// Put this task's whole team on Codex, or take it off.
    ToggleCodexTeam,
    /// Turn "leader approves" on or off.
    ToggleLeaderApproves,
    /// The user agrees with the leader's approval.
    ApprovalOk(String),
    /// The user undoes the leader's approval, with their words.
    ApprovalUndo(String, Option<String>),
    /// The user approves the plan revision only they may approve.
    RevisionYes(String),
    /// The user does not approve the plan revision, with their words.
    RevisionNo(String, Option<String>),
    ToggleOpenCode(String),
    /// Open the model picker of a group's agents on an account.
    ChooseModel(Group, String),
    /// The model picked for a group's agents on an account, for this task;
    /// None: the default again.
    SetModel(Group, String, Option<String>),
    /// What the user wrote to the leader in a dialog, about a step or not.
    TellLeader {
        about: crate::leader::About,
        text: String,
    },
    /// Open the answer menu of a step's waiting references.
    AnswerReferences(String),
    /// Open a slice's start or check menu.
    OpenSlice(String),
    /// The user's start choice for a slice, with their note.
    SliceStart(String, crate::slices::Choice, Option<String>),
    /// The user's verdict on a slice's check card, with their note.
    SliceVerdict(String, crate::slices::Verdict, Option<String>),
    /// Draw an image full screen with chafa, until a key.
    ViewImage(std::path::PathBuf, String),
    /// The user's answer to a step's references, every one of them.
    /// A step's answer: each image's verdict and comment, and the note on
    /// all of them.
    SendReferences(String, BTreeMap<String, ImageAnswer>, Option<String>),
    /// Copy the references page's address to the user's clipboard.
    /// The team's page, or a step's images to approve on it.
    CopyPageAddress(Option<String>),
    /// The text of the open dialog, to the user's clipboard.
    CopyText(String),
    /// Open the list of every reference to draw in the terminal, a step's
    /// first.
    BrowseImages(Option<String>),
    /// Open the menu of a set of previews (`P3`).
    OpenPreviews(String),
    /// The user's notes on a set of previews: by image, and a general one.
    SendPreviewNotes(String, BTreeMap<String, String>, String),
    /// Copy the browser address of a set of previews.
    CopyPreviewsAddress(String),
}

/// Every reference in a list, each drawn in the terminal on Enter: for a
/// user who cannot open the page (no browser, over SSH).
#[derive(Debug, PartialEq)]
struct ImagesMenu {
    items: Vec<crate::references::GalleryItem>,
    index: usize,
    note: Option<String>,
}

/// The keys of the menus of images.
const IMAGES_KEYS: &str = "↑↓ move · Enter: open it · y: copy the browser link · Esc: close";
const ANSWER_KEYS: &str = "↑↓ · Enter: open · a/r · c: comment · n: note · s: send · y: link · Esc";

/// One image's row in a menu: the mark of the chosen one, its id, its note
/// cut to a phrase, and how it stands.
fn image_row(chosen: bool, id: &str, note: &str, status: Span<'static>) -> Line<'static> {
    let base = if chosen {
        Style::new().bg(Color::Indexed(238))
    } else {
        Style::new()
    };
    let mark = if chosen { "▸ " } else { "  " };
    Line::from(vec![
        Span::styled(mark, base.fg(Color::Yellow)),
        Span::styled(
            format!("{id:<6} "),
            base.fg(Color::Cyan).add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!("{:<44} ", board_view::short_note(note, 44)),
            base.fg(Color::White),
        ),
        status.patch_style(base),
    ])
}

/// The plain text of styled lines, for the tests.
#[cfg(test)]
fn plain_text(lines: &[Line]) -> String {
    lines
        .iter()
        .map(|line| {
            line.spans
                .iter()
                .map(|span| span.content.as_ref())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

impl ImagesMenu {
    fn key(&mut self, code: KeyCode) -> Option<Action> {
        let last = self.items.len().saturating_sub(1);
        match code {
            KeyCode::Char('k') | KeyCode::Up => self.index = self.index.saturating_sub(1),
            KeyCode::Char('j') | KeyCode::Down => self.index = (self.index + 1).min(last),
            KeyCode::Char('v') | KeyCode::Enter => {
                let item = self.items.get(self.index)?;
                if item.is_image {
                    return Some(Action::ViewImage(
                        item.file.clone(),
                        format!("{} · {}", item.id, item.note),
                    ));
                }
                self.note = Some(format!(
                    "{} is an HTML mockup: open it on the page (y copies its address)",
                    item.id
                ));
            }
            KeyCode::Char('y') => return Some(Action::CopyPageAddress(None)),
            KeyCode::Esc | KeyCode::Char('q') => return Some(Action::None),
            _ => {}
        }
        None
    }

    /// Its lines, and which one is chosen.
    fn lines(&self) -> (Vec<Line<'static>>, usize) {
        let mut lines = vec![Line::from(vec![Span::styled(
            "Every image of this team: Enter opens one, with its whole note.",
            Style::new().add_modifier(Modifier::BOLD),
        )])];
        lines.push(Line::styled(
            self.note.clone().unwrap_or_default(),
            Style::new().fg(Color::Yellow),
        ));
        let first = lines.len();
        for (index, item) in self.items.iter().enumerate() {
            let color = match item.status.as_str() {
                "waiting" => Color::Yellow,
                "approved" => Color::Green,
                "rejected" => Color::Red,
                _ => Color::DarkGray,
            };
            lines.push(image_row(
                index == self.index,
                &item.id,
                &item.note,
                Span::styled(item.status.clone(), Style::new().fg(color)),
            ));
        }
        (lines, first + self.index)
    }

    #[cfg(test)]
    fn content(&self) -> String {
        plain_text(&self.lines().0)
    }
}

/// Puts text on the user's clipboard the way the workspace copies: its
/// yank script (pbcopy, xclip, or OSC 52 through tmux, which reaches the
/// user's own computer over SSH), else tmux's buffer.
fn copy_text(text: &str) -> Result<()> {
    use std::io::Write;
    let yank = std::env::var_os("HOME")
        .map(|home| std::path::PathBuf::from(home).join(".tmux/yank.sh"))
        .filter(|path| path.is_file());
    let mut command = match yank {
        Some(script) => Command::new(script),
        None => {
            let program = std::env::var("DEVAGENTICS_TMUX").unwrap_or_else(|_| "tmux".to_string());
            let mut command = Command::new(program);
            command.args(["load-buffer", "-w", "-"]);
            command
        }
    };
    let mut child = command
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .context("copying to the clipboard")?;
    child
        .stdin
        .take()
        .context("copying to the clipboard")?
        .write_all(text.as_bytes())?;
    anyhow::ensure!(child.wait()?.success(), "the clipboard refused the copy");
    Ok(())
}

/// The step of a references row, or None for the page's own row; nothing
/// for any other row.
fn references_row(selected: Option<&str>) -> Option<Option<String>> {
    match selected? {
        "references-page" => Some(None),
        id => id
            .strip_prefix("references:")
            .map(|step| Some(step.to_string())),
    }
}

/// A slice's menu: how to start it (Grill me, Add a note, Go), or the
/// verdict on its check card (Yes, Change, No), with the note typed where
/// one is needed. No asks twice: it reverts the slice.
#[derive(Debug, PartialEq)]
struct SlicePicker {
    card: crate::slices::Card,
    /// The choice being typed for (`n` note or `c` change) and its text.
    typing: Option<(char, String)>,
    /// No was pressed once.
    confirm_no: bool,
}

impl SlicePicker {
    fn new(card: crate::slices::Card) -> Self {
        Self {
            card,
            typing: None,
            confirm_no: false,
        }
    }

    fn checking(&self) -> bool {
        self.card.kind == crate::slices::CardKind::Check
    }

    fn keys(&self) -> &'static str {
        match (&self.typing, self.checking()) {
            (Some(_), _) => "Enter: send · Alt+Enter: new line · Esc",
            (None, true) => "y: Yes · c: Change · n: No · Esc",
            (None, false) => "g: Grill me · n: Add a note · o: Go · Esc",
        }
    }

    /// Alt+Enter or Ctrl+J while a note is typed: Enter sends it. Terminals
    /// in tmux tell Shift+Enter from Enter only with extended keys.
    fn new_line(&mut self, key: &KeyEvent) -> bool {
        let Some((_, text)) = self.typing.as_mut() else {
            return false;
        };
        let is_new_line = match key.code {
            KeyCode::Enter => key.modifiers.contains(KeyModifiers::ALT),
            KeyCode::Char('j') => key.modifiers.contains(KeyModifiers::CONTROL),
            _ => false,
        };
        if is_new_line {
            text.push('\n');
        }
        is_new_line
    }

    /// A paste into the note keeps its lines; nothing is typed otherwise.
    fn paste(&mut self, pasted: &str) -> bool {
        let Some((_, text)) = self.typing.as_mut() else {
            return false;
        };
        text.push_str(&pasted.replace("\r\n", "\n").replace('\r', "\n"));
        true
    }

    fn key(&mut self, code: KeyCode) -> Option<Action> {
        use crate::slices::{Choice, Verdict};
        let id = self.card.id.clone();
        if let Some((choice, text)) = self.typing.as_mut() {
            match code {
                KeyCode::Char(character) => text.push(character),
                KeyCode::Backspace => {
                    text.pop();
                }
                KeyCode::Enter if !text.trim().is_empty() => {
                    let note = Some(text.trim().to_string());
                    return Some(match choice {
                        'c' => Action::SliceVerdict(id, Verdict::Change, note),
                        _ => Action::SliceStart(id, Choice::Note, note),
                    });
                }
                KeyCode::Esc => self.typing = None,
                _ => {}
            }
            return None;
        }
        match (code, self.checking()) {
            (KeyCode::Esc | KeyCode::Char('q'), _) => Some(Action::None),
            (KeyCode::Char('g'), false) => Some(Action::SliceStart(id, Choice::Grill, None)),
            (KeyCode::Char('o'), false) => Some(Action::SliceStart(id, Choice::Go, None)),
            (KeyCode::Char('n'), false) => {
                self.typing = Some(('n', String::new()));
                None
            }
            (KeyCode::Char('y'), true) => Some(Action::SliceVerdict(id, Verdict::Yes, None)),
            (KeyCode::Char('c'), true) => {
                self.typing = Some(('c', String::new()));
                None
            }
            (KeyCode::Char('n'), true) if self.confirm_no => {
                Some(Action::SliceVerdict(id, Verdict::No, None))
            }
            (KeyCode::Char('n'), true) => {
                self.confirm_no = true;
                None
            }
            _ => None,
        }
    }

    /// The menu's lines, each wrapped at `width`, the menu's text width:
    /// the menu draws its lines as given, and cut ones hid the card's text.
    fn lines(&self, width: u16) -> Vec<Line<'static>> {
        let width = usize::from(width.max(1));
        let bold = Style::new().add_modifier(Modifier::BOLD);
        let label = Style::new().fg(Color::DarkGray);
        let key = Style::new().fg(Color::Cyan);
        let mut lines = Vec::new();
        let mut push = |text: &str, style: Style, indent: &str| {
            for row in wrap_rows(text, width, indent) {
                lines.push(Line::styled(row, style));
            }
        };
        let sections = [
            ("Open", &self.card.open),
            ("Do", &self.card.steps),
            ("Expect", &self.card.expect),
            ("The leader assumed (look at these)", &self.card.assumed),
            ("Not verified by the checks", &self.card.unverified),
        ];
        for (title, items) in sections.into_iter().filter(|(_, items)| !items.is_empty()) {
            push(title, label, "");
            for item in items {
                push(&format!("  - {item}"), Style::new(), "    ");
            }
        }
        push("", Style::new(), "");
        let (question, choices): (&str, [&str; 3]) = if self.checking() {
            (
                "Its work passed its checks. Is it right?",
                [
                    "  y  Yes: what builds on it may start",
                    "  c  Change: your note becomes a small follow-up slice",
                    "  n  No: it is reverted and starts again",
                ],
            )
        } else {
            (
                "How do you want to start it?",
                [
                    "  g  Grill me: the leader asks its questions first, in its pane",
                    "  n  Add a note: a comment is enough",
                    "  o  Go: the leader goes on its recommendations",
                ],
            )
        };
        push(question, bold, "");
        for choice in choices {
            push(choice, key, "     ");
        }
        if self.confirm_no && self.typing.is_none() {
            push(
                "Press n again to revert this slice's work; Esc keeps it.",
                Style::new().fg(Color::Yellow),
                "",
            );
        }
        if let Some((choice, text)) = &self.typing {
            push(
                if *choice == 'c' {
                    "What to change"
                } else {
                    "Your note"
                },
                label,
                "",
            );
            push(
                &format!("{text}█"),
                Style::new().fg(Color::White).bg(Color::Indexed(238)),
                "",
            );
        }
        lines
    }
}

/// `text` in rows of at most `width` characters, broken between words; a
/// word longer than a row is cut. Each of its lines starts a row, an empty
/// one too, keeping its leading spaces, and a row that continues a line
/// starts with `indent`.
fn wrap_rows(text: &str, width: usize, indent: &str) -> Vec<String> {
    let indent = if indent.chars().count() < width {
        indent
    } else {
        ""
    };
    let mut rows = Vec::new();
    for line in text.split('\n') {
        let words = line.trim_start_matches(' ');
        let mut row = line[..line.len() - words.len()].to_string();
        let mut used = row.chars().count();
        let mut first = true;
        for word in words.split(' ') {
            let length = word.chars().count();
            if !first && used + 1 + length > width {
                rows.push(std::mem::replace(&mut row, indent.to_string()));
                used = indent.chars().count();
            } else if !first {
                row.push(' ');
                used += 1;
            }
            first = false;
            for character in word.chars() {
                if used >= width {
                    rows.push(std::mem::replace(&mut row, indent.to_string()));
                    used = indent.chars().count();
                }
                row.push(character);
                used += 1;
            }
        }
        rows.push(row);
    }
    rows
}

/// The menu where a step's images are answered without the browser: each
/// one approved or rejected, with a comment if the user wants, a note on
/// all of them, then sent. An image opens over the panels.
#[derive(Debug, PartialEq)]
struct ReferencesPicker {
    row: crate::board::ReferencesRow,
    verdicts: BTreeMap<String, crate::references::Verdict>,
    comments: BTreeMap<String, String>,
    /// The note on the whole round.
    round_note: String,
    index: usize,
    /// What is being typed: a comment on an image (its id), or the round's
    /// note (None).
    typing: Option<(Option<String>, String)>,
    note: Option<String>,
}

/// An image's answer as the menu sends it: its verdict and comment.
pub type ImageAnswer = (crate::references::Verdict, Option<String>);

impl ReferencesPicker {
    fn new(row: crate::board::ReferencesRow) -> Self {
        Self {
            row,
            verdicts: BTreeMap::new(),
            comments: BTreeMap::new(),
            round_note: String::new(),
            index: 0,
            typing: None,
            note: None,
        }
    }

    /// While a comment is typed every key is text, but Enter (keep it) and
    /// Esc (drop it).
    fn type_key(&mut self, code: KeyCode) {
        let Some((target, text)) = self.typing.as_mut() else {
            return;
        };
        match code {
            KeyCode::Char(character) => text.push(character),
            KeyCode::Backspace => {
                text.pop();
            }
            KeyCode::Enter => {
                let text = text.trim().to_string();
                match target.take() {
                    Some(id) if text.is_empty() => {
                        self.comments.remove(&id);
                    }
                    Some(id) => {
                        self.comments.insert(id, text);
                    }
                    None => self.round_note = text,
                }
                self.typing = None;
            }
            KeyCode::Esc => self.typing = None,
            _ => {}
        }
    }

    fn key(&mut self, code: KeyCode) -> Option<Action> {
        use crate::references::Verdict;
        if self.typing.is_some() {
            self.type_key(code);
            return None;
        }
        let count = self.row.items.len();
        let item = self.row.items.get(self.index)?.clone();
        self.note = None;
        match code {
            KeyCode::Char('k') | KeyCode::Up => self.index = self.index.saturating_sub(1),
            KeyCode::Char('j') | KeyCode::Down => self.index = (self.index + 1).min(count - 1),
            KeyCode::Char('a') => {
                self.verdicts.insert(item.id, Verdict::Approved);
            }
            KeyCode::Char('r') => {
                self.verdicts.insert(item.id, Verdict::Rejected);
            }
            KeyCode::Char('c') => {
                let text = self.comments.get(&item.id).cloned().unwrap_or_default();
                self.typing = Some((Some(item.id), text));
            }
            KeyCode::Char('n') => self.typing = Some((None, self.round_note.clone())),
            KeyCode::Char('v') | KeyCode::Enter if item.is_image => {
                return Some(Action::ViewImage(
                    item.file,
                    format!("{} · {}", item.id, item.note),
                ));
            }
            KeyCode::Char('v') | KeyCode::Enter => {
                self.note = Some(format!(
                    "{} is an HTML mockup: open it in the browser (y copies the link)",
                    item.id
                ));
            }
            KeyCode::Char('s') if self.row.direct => {
                // A designer's round takes any answer: the tries the user
                // marked, and their words; a comment on an unmarked try
                // goes in the note, named by its letter.
                let mut words: Vec<String> = Vec::new();
                if !self.round_note.is_empty() {
                    words.push(self.round_note.clone());
                }
                for item in &self.row.items {
                    if let Some(comment) = self.comments.get(&item.id)
                        && !self.verdicts.contains_key(&item.id)
                    {
                        words.push(format!("{}: {comment}", item.id));
                    }
                }
                if self.verdicts.is_empty() && words.is_empty() {
                    self.note = Some(
                        "Say something first: a: approve the one you take, n: a note for the next round."
                            .into(),
                    );
                    return None;
                }
                let answers = self
                    .verdicts
                    .iter()
                    .map(|(id, verdict)| (id.clone(), (*verdict, self.comments.get(id).cloned())))
                    .collect();
                let note = Some(words.join("\n")).filter(|note| !note.is_empty());
                return Some(Action::SendReferences(self.row.step.clone(), answers, note));
            }
            KeyCode::Char('s') if self.verdicts.len() == count => {
                let answers = self
                    .verdicts
                    .iter()
                    .map(|(id, verdict)| (id.clone(), (*verdict, self.comments.get(id).cloned())))
                    .collect();
                let note = Some(self.round_note.clone()).filter(|note| !note.is_empty());
                return Some(Action::SendReferences(self.row.step.clone(), answers, note));
            }
            KeyCode::Char('s') => {
                self.note = Some(format!(
                    "Approve or reject every image first: {} left.",
                    count - self.verdicts.len()
                ));
            }
            KeyCode::Char('y') => {
                return Some(Action::CopyPageAddress(Some(self.row.step.clone())));
            }
            KeyCode::Esc | KeyCode::Char('q') => return Some(Action::None),
            _ => {}
        }
        None
    }

    /// Its lines, and which one is chosen.
    fn lines(&self) -> (Vec<Line<'static>>, usize) {
        use crate::references::Verdict;
        let made_by = if self.row.agent == crate::state::LEADER {
            "The team"
        } else {
            self.row.agent.as_str()
        };
        let bold = Style::new().add_modifier(Modifier::BOLD);
        let label = Style::new().fg(Color::DarkGray);
        let key = Style::new().fg(Color::Cyan);
        let mut lines = vec![
            Line::styled(
                format!(
                    "{made_by} made {} for {}.",
                    crate::references::images(self.row.items.len()),
                    self.row.step
                ),
                bold,
            ),
            Line::styled(
                if self.row.direct {
                    "Approve the one you take, or just write a note: the designer starts the next round."
                } else {
                    "Nothing is planned until you approve them."
                },
                Style::new().fg(Color::Yellow),
            ),
            Line::raw(""),
        ];
        let first = lines.len();
        for (index, item) in self.row.items.iter().enumerate() {
            let mut status = match self.verdicts.get(&item.id) {
                Some(Verdict::Approved) => "✓ approve".to_string(),
                Some(Verdict::Rejected) => "✕ reject".to_string(),
                None => String::new(),
            };
            if self.comments.contains_key(&item.id) {
                status.push_str(" ✎");
            }
            let color = match self.verdicts.get(&item.id) {
                Some(Verdict::Approved) => Color::Green,
                Some(Verdict::Rejected) => Color::Red,
                None => Color::DarkGray,
            };
            lines.push(image_row(
                index == self.index,
                &item.id,
                &item.note,
                Span::styled(status, Style::new().fg(color)),
            ));
        }
        let typed = |target: Option<&str>| {
            self.typing
                .as_ref()
                .filter(|(typing, _)| typing.as_deref() == target)
                .map(|(_, text)| text.clone())
        };
        if let Some(item) = self.row.items.get(self.index) {
            lines.push(Line::raw(""));
            lines.push(Line::from(vec![
                Span::styled(format!("{} ", item.id), key.add_modifier(Modifier::BOLD)),
                Span::styled(board_view::short_note(&item.note, 70), bold),
            ]));
            let answer = match self.verdicts.get(&item.id) {
                Some(Verdict::Approved) => {
                    Span::styled("✓ approved", Style::new().fg(Color::Green))
                }
                Some(Verdict::Rejected) => Span::styled("✕ rejected", Style::new().fg(Color::Red)),
                None => Span::styled("not yet", Style::new().fg(Color::Yellow)),
            };
            lines.push(Line::from(vec![
                Span::styled("  Your answer   ", label),
                answer,
                Span::styled("     a: approve  r: reject", key),
            ]));
            lines.push(match typed(Some(&item.id)) {
                Some(text) => Line::from(vec![
                    Span::styled("  Your comment  ", label),
                    Span::styled(
                        format!("{text}█"),
                        Style::new().fg(Color::White).bg(Color::Indexed(238)),
                    ),
                    Span::styled("  Enter: keep  Esc: drop", key),
                ]),
                None => Line::from(vec![
                    Span::styled("  Your comment  ", label),
                    Span::raw(
                        self.comments
                            .get(&item.id)
                            .cloned()
                            .unwrap_or_else(|| "—".into()),
                    ),
                    Span::styled("     c: write", key),
                ]),
            });
        }
        lines.push(Line::raw(""));
        lines.push(match typed(None) {
            Some(text) => Line::from(vec![
                Span::styled("Note on all of them  ", label),
                Span::styled(
                    format!("{text}█"),
                    Style::new().fg(Color::White).bg(Color::Indexed(238)),
                ),
                Span::styled("  Enter: keep  Esc: drop", key),
            ]),
            None => Line::from(vec![
                Span::styled("Note on all of them  ", label),
                Span::raw(if self.round_note.is_empty() {
                    "—".to_string()
                } else {
                    self.round_note.clone()
                }),
                Span::styled("     n: write", key),
            ]),
        });
        let left = self.row.items.len() - self.verdicts.len();
        lines.push(if left == 0 {
            Line::styled(
                "Ready: s sends your answer to the leader.",
                Style::new().fg(Color::Green).add_modifier(Modifier::BOLD),
            )
        } else {
            Line::styled(
                format!("{left} still to approve or reject before you can send."),
                label,
            )
        });
        if let Some(note) = &self.note {
            lines.push(Line::styled(note.clone(), Style::new().fg(Color::Yellow)));
        }
        (lines, first + self.index)
    }

    #[cfg(test)]
    fn content(&self) -> String {
        plain_text(&self.lines().0)
    }
}

/// The keys of the previews' menu.
const PREVIEWS_KEYS: &str =
    "↑↓ · Enter: open · n: note · N: general note · s: send · y: link · Esc";

/// The menu of a set of previews: each image opens over the panels, takes a
/// note, and the notes go to the leader together. Nothing to approve.
#[derive(Debug, PartialEq)]
struct PreviewsPicker {
    row: crate::board::PreviewsRow,
    notes: BTreeMap<String, String>,
    general: String,
    index: usize,
    /// What is being typed: a note on an image (its id), or the general
    /// note (None).
    typing: Option<(Option<String>, String)>,
    note: Option<String>,
}

impl PreviewsPicker {
    fn new(row: crate::board::PreviewsRow) -> Self {
        Self {
            row,
            notes: BTreeMap::new(),
            general: String::new(),
            index: 0,
            typing: None,
            note: None,
        }
    }

    /// While a note is typed every key is text, but Enter (keep it) and Esc
    /// (drop it).
    fn type_key(&mut self, code: KeyCode) {
        let Some((target, text)) = self.typing.as_mut() else {
            return;
        };
        match code {
            KeyCode::Char(character) => text.push(character),
            KeyCode::Backspace => {
                text.pop();
            }
            KeyCode::Enter => {
                let text = text.trim().to_string();
                match target.take() {
                    Some(id) if text.is_empty() => {
                        self.notes.remove(&id);
                    }
                    Some(id) => {
                        self.notes.insert(id, text);
                    }
                    None => self.general = text,
                }
                self.typing = None;
            }
            KeyCode::Esc => self.typing = None,
            _ => {}
        }
    }

    fn key(&mut self, code: KeyCode) -> Option<Action> {
        if self.typing.is_some() {
            self.type_key(code);
            return None;
        }
        let last = self.row.items.len().saturating_sub(1);
        let item = self.row.items.get(self.index)?.clone();
        self.note = None;
        match code {
            KeyCode::Char('k') | KeyCode::Up => self.index = self.index.saturating_sub(1),
            KeyCode::Char('j') | KeyCode::Down => self.index = (self.index + 1).min(last),
            KeyCode::Char('v') | KeyCode::Enter => {
                return Some(Action::ViewImage(
                    item.file,
                    format!("{}/{} · {}", self.row.id, item.id, item.note),
                ));
            }
            KeyCode::Char('n') => {
                let text = self.notes.get(&item.id).cloned().unwrap_or_default();
                self.typing = Some((Some(item.id), text));
            }
            KeyCode::Char('N') => self.typing = Some((None, self.general.clone())),
            KeyCode::Char('s') if self.notes.is_empty() && self.general.is_empty() => {
                self.note = Some("Write a note first: n on an image, N on all of them.".into());
            }
            KeyCode::Char('s') => {
                return Some(Action::SendPreviewNotes(
                    self.row.id.clone(),
                    self.notes.clone(),
                    self.general.clone(),
                ));
            }
            KeyCode::Char('y') => return Some(Action::CopyPreviewsAddress(self.row.id.clone())),
            KeyCode::Esc | KeyCode::Char('q') => return Some(Action::None),
            _ => {}
        }
        None
    }

    /// Its lines, and which one is chosen.
    fn lines(&self) -> (Vec<Line<'static>>, usize) {
        let bold = Style::new().add_modifier(Modifier::BOLD);
        let label = Style::new().fg(Color::DarkGray);
        let key = Style::new().fg(Color::Cyan);
        let mut lines = vec![
            Line::styled(
                format!(
                    "{} captured {} of {}.",
                    self.row.agent,
                    crate::references::images(self.row.items.len()),
                    self.row.step
                ),
                bold,
            ),
            Line::styled(
                "Nothing waits on you: add notes where something looks wrong.",
                Style::new().fg(Color::Cyan),
            ),
            Line::raw(""),
        ];
        let first = lines.len();
        for (index, item) in self.row.items.iter().enumerate() {
            let status = if self.notes.contains_key(&item.id) {
                "✎ note"
            } else {
                ""
            };
            lines.push(image_row(
                index == self.index,
                &item.id,
                &item.note,
                Span::styled(status, Style::new().fg(Color::Yellow)),
            ));
        }
        let typed = |target: Option<&str>| {
            self.typing
                .as_ref()
                .filter(|(typing, _)| typing.as_deref() == target)
                .map(|(_, text)| text.clone())
        };
        let field = |name: &'static str, typing: Option<String>, kept: &str, hint: &'static str| {
            match typing {
                Some(text) => Line::from(vec![
                    Span::styled(name, label),
                    Span::styled(
                        format!("{text}█"),
                        Style::new().fg(Color::White).bg(Color::Indexed(238)),
                    ),
                    Span::styled("  Enter: keep  Esc: drop", key),
                ]),
                None => Line::from(vec![
                    Span::styled(name, label),
                    Span::raw(if kept.is_empty() {
                        "—".to_string()
                    } else {
                        kept.to_string()
                    }),
                    Span::styled(hint, key),
                ]),
            }
        };
        if let Some(item) = self.row.items.get(self.index) {
            lines.push(Line::raw(""));
            lines.push(Line::from(vec![
                Span::styled(format!("{} ", item.id), key.add_modifier(Modifier::BOLD)),
                Span::styled(board_view::short_note(&item.note, 70), bold),
            ]));
            lines.push(field(
                "  Your note  ",
                typed(Some(&item.id)),
                self.notes.get(&item.id).map(String::as_str).unwrap_or(""),
                "     n: write",
            ));
        }
        lines.push(Line::raw(""));
        lines.push(field(
            "Note on all of them  ",
            typed(None),
            &self.general,
            "     N: write",
        ));
        lines.push(if self.notes.is_empty() && self.general.is_empty() {
            Line::styled("No notes yet.", label)
        } else {
            Line::styled(
                "s sends your notes to the leader, together.",
                Style::new().fg(Color::Green).add_modifier(Modifier::BOLD),
            )
        });
        if let Some(note) = &self.note {
            lines.push(Line::styled(note.clone(), Style::new().fg(Color::Yellow)));
        }
        (lines, first + self.index)
    }

    #[cfg(test)]
    fn content(&self) -> String {
        plain_text(&self.lines().0)
    }
}

/// The list a group's model on an account is picked from, under its row: the
/// default, the models known for the account's program (for opencode, what
/// `opencode models` lists), then one typed by hand.
#[derive(Debug, PartialEq)]
struct ModelPicker {
    group: Group,
    account: String,
    /// What the default is: each role's own model, or the home-wide OpenCode one.
    default: String,
    models: Vec<String>,
    /// The one picked for this task; None: the default.
    current: Option<String>,
    index: usize,
    /// The model being typed, after "Type a model…".
    typing: Option<String>,
    /// Why the list may be short: listing the account's models failed.
    note: Option<String>,
}

/// The lines above the choices in the picker.
const PICKER_HEADER: u16 = 3;

impl ModelPicker {
    fn new(
        group: Group,
        account: &str,
        default: String,
        models: Vec<String>,
        current: Option<String>,
    ) -> Self {
        // On the current choice: the default, a listed model, or the typed one.
        let index = match &current {
            None => 0,
            Some(model) => models
                .iter()
                .position(|listed| listed == model)
                .map_or(models.len() + 1, |position| position + 1),
        };
        Self {
            group,
            account: account.to_string(),
            default,
            models,
            current,
            index,
            typing: None,
            note: None,
        }
    }

    /// The default, the models, then "Type a model…".
    fn choices(&self) -> usize {
        self.models.len() + 2
    }

    fn is_typing_choice(&self) -> bool {
        self.index == self.choices() - 1
    }

    /// A key while the picker is open: the action, or None to keep it open.
    fn key(&mut self, code: KeyCode) -> Option<Action> {
        if let Some(text) = self.typing.as_mut() {
            match code {
                KeyCode::Char(character) => text.push(character),
                KeyCode::Backspace => {
                    text.pop();
                }
                KeyCode::Esc => self.typing = None,
                KeyCode::Enter if !text.trim().is_empty() => {
                    let model = text.trim().to_string();
                    return Some(self.set(Some(model)));
                }
                _ => {}
            }
            return None;
        }
        match code {
            KeyCode::Char('k') | KeyCode::Up => self.index = self.index.saturating_sub(1),
            KeyCode::Char('j') | KeyCode::Down => {
                self.index = (self.index + 1).min(self.choices() - 1)
            }
            KeyCode::Enter if self.is_typing_choice() => {
                self.typing = Some(self.current.clone().unwrap_or_default());
            }
            KeyCode::Enter => {
                let model = self
                    .index
                    .checked_sub(1)
                    .map(|index| self.models[index].clone());
                return Some(self.set(model));
            }
            KeyCode::Esc | KeyCode::Char('q') => return Some(Action::None),
            _ => {}
        }
        None
    }

    fn set(&self, model: Option<String>) -> Action {
        Action::SetModel(self.group, self.account.clone(), model)
    }

    fn content(&self) -> String {
        let mut text = format!(
            "The model {} agents start on {} with, for this task.",
            self.group.name(),
            self.account
        );
        if let Some(note) = &self.note {
            text.push_str(&format!(" {note}"));
        }
        text.push_str(if self.typing.is_some() {
            "\nType it below · Enter: choose · Esc: back to the list\n"
        } else {
            "\nj/k: move · Enter: choose · Esc: cancel\n"
        });
        let default = format!("Default: {}", self.default);
        let typed = match self.current.as_ref() {
            Some(model) if !self.models.contains(model) => format!("Type a model… ({model})"),
            _ => "Type a model…".to_string(),
        };
        let choices = std::iter::once(default.as_str())
            .chain(self.models.iter().map(String::as_str))
            .chain([typed.as_str()]);
        for (index, choice) in choices.enumerate() {
            let mark = if index == self.index { "▸" } else { " " };
            let is_current = match &self.current {
                None => index == 0,
                Some(model) => match index
                    .checked_sub(1)
                    .and_then(|index| self.models.get(index))
                {
                    Some(listed) => listed == model,
                    None => index > 0 && !self.models.contains(model),
                },
            };
            let now = if is_current { "  ✓ now" } else { "" };
            text.push_str(&format!("\n{mark} {choice}{now}"));
        }
        text
    }
}

/// The group and account of a LEADER/SENIOR/FLOOR ACCOUNTS row
/// (`group:floor:codex`).
fn group_row(id: &str) -> Option<(Group, &str)> {
    let (group, account) = id.strip_prefix("group:")?.split_once(':')?;
    crate::accounts::GROUPS
        .into_iter()
        .find(|worker_group| worker_group.name() == group)
        .map(|group| (group, account))
}

struct Interaction {
    nav: Navigation,
    peeking: bool,
    help: bool,
    /// The open model picker, over everything else.
    picker: Option<ModelPicker>,
    /// The open references menu, over everything else.
    references: Option<ReferencesPicker>,
    /// The open start or check menu of a slice.
    slice: Option<SlicePicker>,
    /// The open menu of a set of previews.
    previews: Option<PreviewsPicker>,
    /// The open list of images to draw in the terminal.
    images: Option<ImagesMenu>,
    /// What the last drawn screen had where, for clicks.
    map: ScreenMap,
}

const HELP: &str = "Board navigation\n\nTab / Shift-Tab: next / previous view\nj/k or arrows: select row; scroll details\nPgUp/PgDn: move a page\ng/G or Home/End: first / last\nOn a references line (DESIGN REFERENCES, or one in NEEDS YOU): y copies the page's address to your clipboard (over SSH too); i lists every image, Enter draws one in this terminal\nIn a dialog (details, help) the mouse selects text, as anywhere in tmux, and copies it; y copies all of it\nEnter: full details (JSON laid out, lists one item per line); a NEEDS YOU row you opened turns grey, one you answered shows ✉\nIn the details of a NEEDS YOU row, a step or the leader: Enter, m, a click in its box or a paste starts a message to the leader (Enter sends it, nothing when empty; Esc cancels)\n+ on a step: allow it one more attempt (the expert gets it once the floor failed 3 times); the leader is told\nSpace on an account: turn it on/off for this task (ACCOUNTS) or for a group (SENIOR/FLOOR ACCOUNTS); on Codex team (LEADER ACCOUNTS): put the whole team on Codex or take it off\nSpace on Leader approves (overview): the leader settles what would wait for you, and lists it; on a row of that list, y: OK, x: Undo (Enter undoes, with your words if any)\nEnter on an account under SENIOR/FLOOR ACCOUNTS (opencode too): choose the model the group runs on it for this task, or type one\nClick: select a row; click it again for details\nClick a view's name: show that view\nEsc or q: close details\nEsc: close details or cancel peek\no: go to selected agent\nv: peek selected agent\n1–9: go to numbered agent\np then 1–9: peek numbered agent\nL: return to leader\nl: toggle Activity\nc: toggle completed steps or inactive role catalog\nr: refresh\nz: zoom\n?: help\nq: close details, or quit board (dispatcher stops)";

impl Interaction {
    /// One event from the terminal: a key, or the wheel, which moves `WHEEL`
    /// rows a turn.
    /// The board takes the mouse for its clicks and wheel, except while a
    /// dialog of text is open: then the terminal (tmux) has it, so the text
    /// can be selected and copied as anywhere else.
    fn wants_mouse(&self) -> bool {
        !(self.nav.detail || self.help)
    }

    fn apply(
        &mut self,
        event: Event,
        board: &Board,
        entries: &[board_view::Entry],
        size: Rect,
    ) -> Action {
        self.clamp_scroll(entries, size);
        let page = if let Some(content) = self.dialog_content(entries) {
            board_view::dialog_body(content, size.width, size.height, self.dialog_input(entries))
                .height
        } else {
            size.height.saturating_sub(
                board_view::header_rows(board, &self.nav, size.width, size.height) + 1,
            )
        }
        .max(1);
        let action = match event {
            Event::Key(key)
                if key.kind == KeyEventKind::Press
                    && self.slice.as_mut().is_some_and(|menu| menu.new_line(&key)) =>
            {
                Action::None
            }
            Event::Key(key) if key.kind == KeyEventKind::Press => {
                self.key(key.code, board, entries, page)
            }
            Event::Paste(text) if self.slice.as_mut().is_some_and(|menu| menu.paste(&text)) => {
                Action::None
            }
            Event::Paste(text) => {
                self.paste(&text, entries);
                Action::None
            }
            Event::Mouse(mouse) if mouse.kind == MouseEventKind::Down(MouseButton::Left) => {
                self.click(mouse.column, mouse.row, entries);
                Action::None
            }
            Event::Mouse(mouse) => {
                let code = match mouse.kind {
                    MouseEventKind::ScrollUp => KeyCode::Up,
                    MouseEventKind::ScrollDown => KeyCode::Down,
                    _ => return Action::None,
                };
                for _ in 0..WHEEL {
                    self.key(code, board, entries, page);
                }
                Action::None
            }
            _ => Action::None,
        };
        self.clamp_scroll(entries, size);
        action
    }

    /// What the open dialog shows: the help, or the selected row's details.
    /// Whether the open dialog has the input box: the details of a row a
    /// message to the leader can be about.
    fn dialog_input(&self, entries: &[board_view::Entry]) -> bool {
        !self.help
            && self.nav.detail
            && entries
                .get(self.nav.index)
                .is_some_and(|entry| crate::leader::About::from_id(&entry.id).is_some())
    }

    fn dialog_content<'a>(&self, entries: &'a [board_view::Entry]) -> Option<&'a str> {
        if self.help {
            Some(HELP)
        } else if self.nav.detail {
            entries
                .get(self.nav.index)
                .map(|entry| entry.detail.as_str())
        } else {
            None
        }
    }

    /// A left click: outside an open dialog closes it; on a view's name
    /// shows that view; on a row selects it, and on the selected row opens
    /// its details, as Enter does. Anything else does nothing.
    /// Whether the open details are of a row the user can write about.
    fn takes_message(&self, entries: &[board_view::Entry]) -> bool {
        self.nav.detail
            && !self.help
            && entries
                .get(self.nav.index)
                .is_some_and(|entry| crate::leader::About::from_id(&entry.id).is_some())
    }

    /// Pasted text goes into the message, which it starts when none is open.
    fn paste(&mut self, text: &str, entries: &[board_view::Entry]) {
        if self.nav.compose.is_none() && !self.takes_message(entries) {
            return;
        }
        let message = self.nav.compose.get_or_insert_with(String::new);
        // One line: the box sends on Enter, so line breaks become spaces.
        message.push_str(&text.replace(['\r', '\n'], " "));
    }

    fn click(&mut self, column: u16, row: u16, entries: &[board_view::Entry]) {
        let position = ratatui::layout::Position::new(column, row);
        if self.picker.is_some() {
            if !self.map.dialog.is_some_and(|area| area.contains(position)) {
                self.picker = None;
            }
            return;
        }
        if self.map.input.is_some_and(|area| area.contains(position)) && self.takes_message(entries)
        {
            self.nav.compose.get_or_insert_with(String::new);
            return;
        }
        if self.help || self.nav.detail {
            let inside = self
                .map
                .dialog
                .is_some_and(|area| area.contains(ratatui::layout::Position::new(column, row)));
            if !inside {
                self.help = false;
                self.nav.detail = false;
                self.nav.detail_scroll = 0;
            }
            return;
        }
        self.peeking = false;
        if let Some(view) = self.map.view_at(column, row) {
            self.nav.change_view(view);
            return;
        }
        let Some(index) = self.map.entry_at(row) else {
            return;
        };
        if self.nav.selected.is_some() && self.nav.index == index {
            self.nav.detail = true;
            self.nav.detail_scroll = 0;
        } else {
            self.nav.select_row(entries, index);
        }
    }

    fn clamp_scroll(&mut self, entries: &[board_view::Entry], size: Rect) {
        if let Some(content) = self.dialog_content(entries) {
            self.nav.detail_scroll = self.nav.detail_scroll.min(board_view::dialog_scroll_max(
                content,
                size.width,
                size.height,
                self.dialog_input(entries),
            ));
        }
    }

    fn screen(
        &self,
        board: &Board,
        entries: &[board_view::Entry],
        width: u16,
        height: u16,
        notice: Option<&str>,
    ) -> (ratatui::buffer::Buffer, ScreenMap) {
        let (mut screen, mut map) =
            board_view::screen_map(board, &self.nav, entries, width, height, notice);
        if self.help {
            map.dialog = Some(board_view::draw_dialog(
                &mut screen,
                "Help",
                HELP,
                self.nav.detail_scroll,
                None,
                board_view::Message::None,
            ));
        }
        // A menu drops down under the row it is for.
        let anchor = map
            .rows
            .iter()
            .find(|(_, index)| *index == self.nav.index)
            .map(|(row, _)| *row);
        if let Some(menu) = &self.previews {
            let (lines, focus) = menu.lines();
            map.dialog = Some(board_view::draw_menu(
                &mut screen,
                &format!("Previews {} · {}", menu.row.id, menu.row.step),
                lines,
                focus,
                PREVIEWS_KEYS,
                anchor,
            ));
        }
        if let Some(menu) = &self.slice {
            let lines = menu.lines(board_view::menu_text_width(
                screen.area.width,
                screen.area.height,
            ));
            // A note longer than the dialog keeps its end, where the cursor is.
            let focus = if menu.typing.is_some() {
                lines.len().saturating_sub(1)
            } else {
                0
            };
            map.dialog = Some(board_view::draw_menu(
                &mut screen,
                &format!("Slice {} · {}", menu.card.id, menu.card.title),
                lines,
                focus,
                menu.keys(),
                anchor,
            ));
        }
        if let Some(menu) = &self.references {
            let (lines, focus) = menu.lines();
            map.dialog = Some(board_view::draw_menu(
                &mut screen,
                &format!("Images to approve · {}", menu.row.step),
                lines,
                focus,
                ANSWER_KEYS,
                anchor,
            ));
        }
        if let Some(menu) = &self.images {
            let (lines, focus) = menu.lines();
            map.dialog = Some(board_view::draw_menu(
                &mut screen,
                &format!("Images · {}", menu.items.len()),
                lines,
                focus,
                IMAGES_KEYS,
                anchor,
            ));
        }
        if let Some(picker) = &self.picker {
            let content = picker.content();
            let typing = picker.typing.is_some();
            let body = board_view::dialog_body(&content, width, height, typing).height;
            // Scrolled so the chosen line stays in sight.
            let scroll = (PICKER_HEADER + picker.index as u16 + 1).saturating_sub(body.max(1));
            // It drops down under the row it is for.
            let anchor = map
                .rows
                .iter()
                .find(|(_, index)| *index == self.nav.index)
                .map(|(row, _)| *row);
            let message = match &picker.typing {
                Some(text) => board_view::Message::Field {
                    title: "Model",
                    text,
                },
                None => board_view::Message::None,
            };
            let area = board_view::draw_dialog(
                &mut screen,
                &format!("{} model · {}", picker.group.label(), picker.account),
                &content,
                scroll,
                anchor,
                message,
            );
            map.dialog = Some(area);
        }
        (screen, map)
    }

    fn new(view: View) -> Self {
        Self {
            nav: Navigation::new(view),
            peeking: false,
            help: false,
            picker: None,
            references: None,
            slice: None,
            previews: None,
            images: None,
            map: ScreenMap::default(),
        }
    }

    fn key(
        &mut self,
        code: KeyCode,
        board: &Board,
        entries: &[board_view::Entry],
        page: u16,
    ) -> Action {
        self.nav.sent = false;
        if let Some(menu) = self.previews.as_mut() {
            let Some(action) = menu.key(code) else {
                return Action::None;
            };
            if !matches!(
                action,
                Action::ViewImage(..) | Action::CopyPreviewsAddress(_)
            ) {
                self.previews = None;
            }
            return action;
        }
        if let Some(menu) = self.slice.as_mut() {
            let Some(action) = menu.key(code) else {
                return Action::None;
            };
            self.slice = None;
            return action;
        }
        if let Some(menu) = self.references.as_mut() {
            let Some(action) = menu.key(code) else {
                return Action::None;
            };
            if !matches!(action, Action::ViewImage(..) | Action::CopyPageAddress(_)) {
                self.references = None;
            }
            return action;
        }
        if let Some(menu) = self.images.as_mut() {
            let Some(action) = menu.key(code) else {
                return Action::None;
            };
            if matches!(action, Action::None) {
                self.images = None;
            }
            return action;
        }
        if let Some(picker) = self.picker.as_mut() {
            let Some(action) = picker.key(code) else {
                return Action::None;
            };
            self.picker = None;
            return action;
        }
        if let Some(text) = self.nav.compose.as_mut() {
            // Writing to the leader: every key is text, but these.
            match code {
                KeyCode::Char(character) => text.push(character),
                KeyCode::Backspace => {
                    text.pop();
                }
                KeyCode::Esc => {
                    self.nav.compose = None;
                    self.nav.undoing = None;
                    self.nav.declining = None;
                }
                // Saying no takes Enter with nothing written too.
                KeyCode::Enter if self.nav.declining.is_some() => {
                    let note = text.trim().to_string();
                    self.nav.compose = None;
                    let revision = self.nav.declining.take().expect("checked above");
                    return Action::RevisionNo(revision, (!note.is_empty()).then_some(note));
                }
                // Undoing takes Enter with nothing written too.
                KeyCode::Enter if self.nav.undoing.is_some() => {
                    let note = text.trim().to_string();
                    self.nav.compose = None;
                    let id = self.nav.undoing.take().expect("checked above");
                    return Action::ApprovalUndo(id, (!note.is_empty()).then_some(note));
                }
                KeyCode::Enter if !text.trim().is_empty() => {
                    let text = text.trim().to_string();
                    self.nav.compose = None;
                    let about = entries
                        .get(self.nav.index)
                        .and_then(|entry| crate::leader::About::from_id(&entry.id))
                        .unwrap_or(crate::leader::About::General);
                    return Action::TellLeader { about, text };
                }
                _ => {}
            }
            return Action::None;
        }
        match code {
            // In details that take a message, Enter (or m) starts writing it;
            // the next Enter sends it.
            KeyCode::Char('m') | KeyCode::Enter if self.takes_message(entries) => {
                self.nav.compose = Some(String::new());
            }
            KeyCode::Esc | KeyCode::Char('q') if self.help || self.nav.detail => {
                self.help = false;
                self.nav.detail = false;
                self.nav.detail_scroll = 0;
            }
            KeyCode::Esc if self.peeking => self.peeking = false,
            KeyCode::Char('q') => return Action::Quit,
            KeyCode::Esc => {}
            KeyCode::Char('?') => {
                self.help = !self.help;
                self.nav.detail = false;
                self.nav.detail_scroll = 0;
            }
            KeyCode::Tab | KeyCode::BackTab => {
                self.nav
                    .change_view(self.nav.view.next(code == KeyCode::BackTab));
                self.help = false;
                self.peeking = false;
            }
            KeyCode::Char('l') => {
                self.nav.change_view(if self.nav.view == View::Activity {
                    View::Overview
                } else {
                    View::Activity
                });
                self.help = false;
            }
            KeyCode::Char('c') if matches!(self.nav.view, View::Steps | View::Agents) => {
                self.nav.expanded = !self.nav.expanded;
                self.nav.detail = false;
            }
            // A dialog's text cannot be selected (the board takes the mouse):
            // y copies all of it.
            KeyCode::Char('y') if self.help => return Action::CopyText(HELP.to_string()),
            // A revision is answered with y, its details open or not: its
            // text says so, and copying it there answered nothing.
            KeyCode::Char('y') if revision_row(self.nav.selected.as_deref()).is_some() => {
                let revision = revision_row(self.nav.selected.as_deref()).expect("checked above");
                return Action::RevisionYes(revision);
            }
            KeyCode::Char('x') if revision_row(self.nav.selected.as_deref()).is_some() => {
                self.nav.detail = true;
                self.nav.declining = revision_row(self.nav.selected.as_deref());
                self.nav.compose = Some(String::new());
            }
            KeyCode::Char('y') if self.nav.detail => {
                if let Some(entry) = selected_entry(&self.nav, entries) {
                    return Action::CopyText(entry.detail.clone());
                }
            }
            KeyCode::Char('y') if !self.help => {
                if let Some(id) = approval_row(self.nav.selected.as_deref()) {
                    return Action::ApprovalOk(id);
                }
                if let Some(step) = references_row(self.nav.selected.as_deref()) {
                    return Action::CopyPageAddress(step);
                }
            }
            KeyCode::Char('x') if !self.help => {
                if let Some(id) = approval_row(self.nav.selected.as_deref()) {
                    self.nav.detail = true;
                    self.nav.undoing = Some(id);
                    self.nav.compose = Some(String::new());
                }
            }
            KeyCode::Char('i') if !self.help => {
                if let Some(step) = references_row(self.nav.selected.as_deref()) {
                    self.nav.detail = false;
                    return Action::BrowseImages(step);
                }
            }
            KeyCode::Enter
                if !self.help
                    && self
                        .nav
                        .selected
                        .as_deref()
                        .is_some_and(|id| id.starts_with("previews:")) =>
            {
                let set = self.nav.selected.as_deref().unwrap()["previews:".len()..].to_string();
                self.nav.detail = false;
                return Action::OpenPreviews(set);
            }
            KeyCode::Enter
                if !self.help
                    && self
                        .nav
                        .selected
                        .as_deref()
                        .is_some_and(|id| id.starts_with("references:")) =>
            {
                let step = self.nav.selected.as_deref().unwrap()["references:".len()..].to_string();
                self.nav.detail = false;
                return Action::AnswerReferences(step);
            }
            KeyCode::Enter
                if !self.help
                    && self
                        .nav
                        .selected
                        .as_deref()
                        .is_some_and(|id| id.starts_with("slice:")) =>
            {
                let id = self.nav.selected.as_deref().unwrap()["slice:".len()..].to_string();
                self.nav.detail = false;
                return Action::OpenSlice(id);
            }
            KeyCode::Enter
                if !self.help
                    && !self.nav.detail
                    && self.nav.selected.as_deref() == Some("opencode:floor") =>
            {
                return Action::ChooseModel(Group::Floor, board.opencode.account.clone());
            }
            KeyCode::Enter
                if !self.help
                    && !self.nav.detail
                    && self.nav.selected.as_deref().and_then(group_row).is_some() =>
            {
                let (group, account) = self.nav.selected.as_deref().and_then(group_row).unwrap();
                return Action::ChooseModel(group, account.to_string());
            }
            KeyCode::Enter if !self.help && self.nav.selected.is_some() => {
                self.nav.detail = true;
                self.nav.detail_scroll = 0;
            }
            KeyCode::Char(' ') if !self.help && !self.nav.detail => {
                if let Some(account) = self
                    .nav
                    .selected
                    .as_deref()
                    .and_then(|id| id.strip_prefix("account:"))
                {
                    return Action::ToggleAccount(account.to_string());
                }
                if let Some((group, account)) = self.nav.selected.as_deref().and_then(group_row) {
                    // A Codex account offered to lead before the Codex team
                    // is on: its Space is that switch.
                    let needs_codex_team = group == Group::Cto
                        && board.switches.iter().any(|switch| {
                            switch.name == account
                                && switch.kind == crate::providers::Kind::Codex
                                && !switch.can_lead
                        });
                    if needs_codex_team {
                        return Action::ToggleCodexTeam;
                    }
                    return Action::ToggleGroupAccount(group, account.to_string());
                }
                if self.nav.selected.as_deref() == Some("codex-team") {
                    return Action::ToggleCodexTeam;
                }
                if self.nav.selected.as_deref() == Some("leader-approves") {
                    return Action::ToggleLeaderApproves;
                }
                if let Some(setting) = self
                    .nav
                    .selected
                    .as_deref()
                    .and_then(|id| id.strip_prefix("opencode:"))
                {
                    return Action::ToggleOpenCode(setting.to_string());
                }
                self.nav.move_by(entries, page as isize);
            }
            KeyCode::Char('+') if !self.help => {
                if let Some(step) = self
                    .nav
                    .selected
                    .as_deref()
                    .and_then(|id| id.strip_prefix("step:"))
                {
                    return Action::AllowAttempt(step.to_string());
                }
            }
            KeyCode::Char('p') => self.peeking = true,
            KeyCode::Char(digit @ '1'..='9') => {
                let peek = self.peeking;
                self.peeking = false;
                if let Some(pane) = pane_of(board, digit) {
                    return Action::Visit { pane, peek };
                }
            }
            KeyCode::Char('o') | KeyCode::Char('v') if !self.help => {
                if let Some(pane) = entries
                    .get(self.nav.index)
                    .and_then(|entry| entry.pane.clone())
                {
                    return Action::Visit {
                        pane,
                        peek: code == KeyCode::Char('v'),
                    };
                }
            }
            KeyCode::Char('L') => return Action::Leader,
            KeyCode::Char('z') => return Action::Zoom,
            KeyCode::Char('r') => return Action::Refresh,
            KeyCode::Char('g') | KeyCode::Home | KeyCode::Char('G') | KeyCode::End => {
                let end = matches!(code, KeyCode::Char('G') | KeyCode::End);
                if self.nav.detail || self.help {
                    self.nav.detail_scroll = if end { u16::MAX } else { 0 };
                } else {
                    self.nav
                        .move_by(entries, if end { isize::MAX } else { isize::MIN });
                }
            }
            code => {
                let amount = match code {
                    KeyCode::Char('k') | KeyCode::Up => -1,
                    KeyCode::Char('j') | KeyCode::Down => 1,
                    KeyCode::PageUp | KeyCode::Char('b') => -(page as isize),
                    KeyCode::PageDown | KeyCode::Char(' ') => page as isize,
                    _ => 0,
                };
                if self.nav.detail || self.help {
                    self.nav.detail_scroll = self.nav.detail_scroll.saturating_add_signed(
                        amount.clamp(i16::MIN as isize, i16::MAX as isize) as i16,
                    );
                } else {
                    self.nav.move_by(entries, amount);
                }
            }
        }
        Action::None
    }
}

/// How often the loader looks whether it is time to read, or to stop.
const LOADER_TICK: Duration = Duration::from_millis(50);

/// The board's reading, on a thread of its own: reading a team takes seconds
/// (each agent's usage, each account's limits), and the keys and the wheel
/// must not wait for it. The screen takes each new reading when it is ready.
struct Loader {
    fresh: Mutex<Option<Result<Board, String>>>,
    now: AtomicBool,
    stop: AtomicBool,
}

impl Loader {
    fn new() -> Self {
        Self {
            fresh: Mutex::new(None),
            now: AtomicBool::new(false),
            stop: AtomicBool::new(false),
        }
    }

    /// Reads with `read` every `every`, or at once when asked, until stopped.
    fn run(&self, every: Duration, mut read: impl FnMut() -> Result<Board>) {
        let mut last = Instant::now();
        while !self.stop.load(Ordering::Relaxed) {
            if last.elapsed() < every && !self.now.swap(false, Ordering::Relaxed) {
                std::thread::sleep(LOADER_TICK);
                continue;
            }
            last = Instant::now();
            let reading = read().map_err(|error| format!("Refresh failed: {error:#}"));
            if let Ok(mut fresh) = self.fresh.lock() {
                *fresh = Some(reading);
            }
        }
    }

    /// The reading that came since the last call, if one did.
    fn take(&self) -> Option<Result<Board, String>> {
        self.fresh.lock().ok()?.take()
    }

    fn refresh(&self) {
        self.now.store(true, Ordering::Relaxed);
    }

    fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// Unchanged histories are not read or reformatted on a board refresh.
#[derive(Default)]
struct ActivityReader {
    stamp: Option<(u64, std::time::SystemTime)>,
    loaded: bool,
    lines: Vec<String>,
}

impl ActivityReader {
    fn refresh(&mut self, task: &Task) -> Result<bool> {
        let stamp = match std::fs::metadata(task.dir().join("log.jsonl")) {
            Ok(meta) => Some((meta.len(), meta.modified()?)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => return Err(error.into()),
        };
        self.update(stamp, || task.log_lines())
    }

    fn update(
        &mut self,
        stamp: Option<(u64, std::time::SystemTime)>,
        read: impl FnOnce() -> Result<Vec<String>>,
    ) -> Result<bool> {
        if self.loaded && self.stamp == stamp {
            return Ok(false);
        }
        let lines = read()?;
        self.lines = lines;
        self.stamp = stamp;
        self.loaded = true;
        Ok(true)
    }
}

/// The contact sheets of designers' rounds not popped up yet, each once:
/// `seen` remembers the rounds already shown.
fn new_sheets(
    seen: &mut std::collections::BTreeSet<(String, u32)>,
    rows: &[crate::board::ReferencesRow],
) -> Vec<(std::path::PathBuf, String)> {
    rows.iter()
        .filter(|row| row.direct)
        .filter_map(|row| Some((row, row.sheet.clone()?)))
        .filter(|(row, _)| seen.insert((row.step.clone(), row.round)))
        .map(|(row, sheet)| {
            (
                sheet,
                format!(
                    "{}'s round {} for {}: answer it with i, then its row",
                    row.agent, row.round, row.step
                ),
            )
        })
        .collect()
}

fn show(
    task: &Task,
    devws: &dyn Devws,
    home: &Home,
    problem: &Mutex<Option<String>>,
    view: View,
) -> Result<()> {
    let mut usage = UsageReader::new(USAGE_EVERY);
    // The first reading before the screen opens, so it never starts empty;
    // the loader reads every one after it.
    let board = load(task, devws, home, &mut usage)?;
    let loader = Loader::new();
    std::thread::scope(|scope| {
        scope.spawn(|| loader.run(REFRESH, || load(task, devws, home, &mut usage)));
        let result = screen_loop(task, devws, home, problem, view, board, &loader);
        loader.stop();
        result
    })
}

/// The screen: draws the latest reading and answers keys and the wheel; it
/// never reads the team itself (Loader does).
/// Draws an image with chafa over the whole pane, until Enter. Text
/// characters only: enough to recognise a direction, not to judge it.
fn view_image(file: &std::path::Path) -> Result<()> {
    let (width, height) = ratatui::crossterm::terminal::size().unwrap_or((80, 24));
    let size = format!("{}x{}", width, height.saturating_sub(2).max(1));
    let drawn = std::process::Command::new("chafa")
        .args(["--size", &size, "--animate", "off"])
        .arg(file)
        .status();
    match drawn {
        Ok(status) if status.success() => {}
        Ok(status) => {
            println!("chafa could not draw it ({status}); open it on the references page.")
        }
        Err(_) => println!("chafa is not installed; open it on the references page."),
    }
    println!("Enter: back to the board");
    let mut line = String::new();
    std::io::stdin().read_line(&mut line)?;
    Ok(())
}

fn screen_loop(
    task: &Task,
    devws: &dyn Devws,
    home: &Home,
    problem: &Mutex<Option<String>>,
    view: View,
    mut board: Board,
    loader: &Loader,
) -> Result<()> {
    let mut refreshed = Instant::now();
    let mut ui = Interaction::new(view);
    let mut local_problem = None;
    let mut sheets_shown = std::collections::BTreeSet::new();
    let mut activity = ActivityReader::default();
    let mut entries = Vec::new();
    let mut entries_dirty = true;
    let mut entries_key = None;
    let mut marks = crate::seen::Marks::load(task.dir())?;
    let mut terminal = ratatui::init();
    let result = (|| -> Result<()> {
        execute!(std::io::stdout(), EnableMouseCapture, EnableBracketedPaste)?;
        let mut mouse_taken = true;
        // A pane left on the alternate screen (a board that was killed) keeps
        // its old text there; the first frame would draw only over its own
        // cells and leave the rest showing through.
        terminal.clear()?;
        loop {
            if ui.wants_mouse() != mouse_taken {
                mouse_taken = ui.wants_mouse();
                if mouse_taken {
                    execute!(std::io::stdout(), EnableMouseCapture)?;
                } else {
                    execute!(std::io::stdout(), DisableMouseCapture)?;
                }
            }
            match loader.take() {
                Some(Ok(fresh)) => {
                    if board != fresh && ui.nav.view != View::Activity {
                        entries_dirty = true;
                    }
                    board = fresh;
                    local_problem = None;
                    // A designer's round pops up once, over the panels.
                    if std::env::var_os("TMUX").is_some() {
                        for (sheet, caption) in new_sheets(&mut sheets_shown, &board.references) {
                            if let Err(error) = crate::terminal_image::show(&sheet, &caption) {
                                local_problem = Some(format!("{error:#}"));
                            }
                        }
                    }
                }
                Some(Err(failure)) => local_problem = Some(failure),
                None => {}
            }
            let refresh_due = refreshed.elapsed() >= REFRESH;
            if refresh_due {
                refreshed = Instant::now();
                match take_view_request() {
                    Ok(Some(view)) => {
                        ui.nav = Navigation::new(view);
                        ui.help = false;
                        ui.peeking = false;
                    }
                    Ok(None) => {}
                    Err(error) => local_problem = Some(format!("Menu request failed: {error:#}")),
                }
            }
            let entering_activity =
                ui.nav.view == View::Activity
                    && entries_key.as_ref().is_none_or(
                        |previous: &(View, bool, Option<String>)| previous.0 != View::Activity,
                    );
            if ui.nav.view == View::Activity && (refresh_due || entering_activity) {
                match activity.refresh(task) {
                    Ok(changed) => entries_dirty |= changed,
                    Err(error) => local_problem = Some(format!("Activity failed: {error:#}")),
                }
            }
            let dispatcher_problem = problem.lock().ok().and_then(|slot| slot.clone());
            let notice = local_problem.as_deref().or(dispatcher_problem.as_deref());
            let key = (ui.nav.view, ui.nav.expanded, notice.map(str::to_string));
            if entries_dirty || entries_key.as_ref() != Some(&key) {
                entries = board_view::entries(
                    &board,
                    ui.nav.view,
                    ui.nav.expanded,
                    &activity.lines,
                    notice,
                );
                marks.apply(&mut entries);
                entries_key = Some(key);
                entries_dirty = false;
            }
            ui.nav.reconcile(&entries);
            let size = terminal.size()?;
            ui.clamp_scroll(&entries, Rect::new(0, 0, size.width, size.height));
            let mut drawn = ScreenMap::default();
            terminal.draw(|frame| {
                let area = frame.area();
                let (screen, map) = ui.screen(&board, &entries, area.width, area.height, notice);
                *frame.buffer_mut() = screen;
                drawn = map;
                if ui.peeking && area.height > 0 {
                    use ratatui::widgets::Widget;
                    ratatui::text::Line::raw("Peek: choose 1–9 · Esc cancel").render(
                        ratatui::layout::Rect::new(0, area.height - 1, area.width, 1),
                        frame.buffer_mut(),
                    );
                }
            })?;
            ui.map = drawn;
            if !event::poll(KEY_WAIT)? {
                continue;
            }
            // Every event already waiting, then one draw: a fast wheel turn
            // sends many, and drawing between each made it lag behind.
            let mut actions = Vec::new();
            loop {
                let action = ui.apply(
                    event::read()?,
                    &board,
                    &entries,
                    Rect::new(0, 0, size.width, size.height),
                );
                if action != Action::None {
                    actions.push(action);
                }
                if !event::poll(Duration::ZERO)? {
                    break;
                }
            }
            for action in actions {
                let outcome = match action {
                    Action::None => Ok(()),
                    Action::Quit => return Ok(()),
                    Action::Refresh => {
                        loader.refresh();
                        refreshed = Instant::now() - REFRESH;
                        Ok(())
                    }
                    Action::Zoom => tmux(&["resize-pane", "-Z"]).map(|_| ()),
                    Action::Leader => board
                        .leader_pane
                        .as_deref()
                        .ok_or_else(|| anyhow::anyhow!("Leader pane is unavailable"))
                        .and_then(|pane| devws.go(pane)),
                    Action::Visit { pane, peek } => {
                        if peek {
                            devws.peek(&pane)
                        } else {
                            devws.go(&pane)
                        }
                    }
                    Action::TellLeader { about, text } => crate::leader::tell(task, &about, &text)
                        .and_then(|()| {
                            ui.nav.sent = true;
                            match selected_entry(&ui.nav, &entries) {
                                Some(entry) => {
                                    marks.told(entry).map(|added| entries_dirty |= added)
                                }
                                None => Ok(()),
                            }
                        }),
                    Action::AllowAttempt(step) => {
                        crate::orders::allow_one_more(task, &step).map(|limit| {
                            local_problem = Some(format!(
                                "{step} may have {limit} attempts now; the leader was told."
                            ));
                            entries_dirty = true;
                            loader.refresh();
                            refreshed = Instant::now() - REFRESH;
                        })
                    }
                    Action::ToggleAccount(account) => toggle_account(task, &mut board, &account)
                        .map(|()| {
                            entries_dirty = true;
                            loader.refresh();
                            refreshed = Instant::now() - REFRESH;
                        }),
                    Action::ToggleGroupAccount(group, account) => toggle_group_account(
                        home, task, devws, &mut board, group, &account,
                    )
                    .map(|()| {
                        entries_dirty = true;
                        loader.refresh();
                        refreshed = Instant::now() - REFRESH;
                    }),
                    // The refresh lists or drops the Codex accounts under
                    // LEADER ACCOUNTS (`can_lead`).
                    Action::ToggleCodexTeam => toggle_codex_team(task, &mut board).map(|()| {
                        entries_dirty = true;
                        loader.refresh();
                        refreshed = Instant::now() - REFRESH;
                    }),
                    Action::ToggleLeaderApproves => {
                        crate::approvals::set_enabled(task, !board.leader_approves).map(|()| {
                            board.leader_approves = !board.leader_approves;
                            entries_dirty = true;
                            loader.refresh();
                            refreshed = Instant::now() - REFRESH;
                        })
                    }
                    Action::ApprovalOk(id) => crate::approvals::ok(task, &id).map(|()| {
                        board.approvals.retain(|approval| approval.id != id);
                        entries_dirty = true;
                        loader.refresh();
                    }),
                    Action::ApprovalUndo(id, note) => {
                        crate::approvals::undo(task, &id, note).map(|_| {
                            board.approvals.retain(|approval| approval.id != id);
                            ui.nav.detail = false;
                            entries_dirty = true;
                            loader.refresh();
                        })
                    }
                    Action::RevisionYes(revision) => crate::needs_you::answer(
                        task,
                        &format!("approval:{revision}"),
                        Some("approve"),
                        "",
                    )
                    .map(|()| {
                        ui.nav.sent = true;
                        loader.refresh();
                    }),
                    Action::RevisionNo(revision, note) => crate::needs_you::answer(
                        task,
                        &format!("approval:{revision}"),
                        Some("reject"),
                        note.as_deref().unwrap_or_default(),
                    )
                    .map(|()| {
                        ui.nav.sent = true;
                        loader.refresh();
                    }),
                    Action::OpenSlice(id) => match board.slices.iter().find(|card| card.id == id) {
                        Some(card)
                            if !matches!(card.kind, crate::slices::CardKind::Questions(_)) =>
                        {
                            ui.slice = Some(SlicePicker::new(card.clone()));
                            Ok(())
                        }
                        Some(_) => Err(anyhow::anyhow!(
                            "answer the leader's questions on slice {id} in its pane"
                        )),
                        None => Err(anyhow::anyhow!("slice {id} waits for nothing from you now")),
                    },
                    Action::SliceStart(id, choice, note) => {
                        crate::slices::start(task, &id, choice, note).map(|()| {
                            local_problem =
                                Some(format!("Slice {id} started: the leader is told."));
                            entries_dirty = true;
                            loader.refresh();
                            refreshed = Instant::now() - REFRESH;
                        })
                    }
                    Action::SliceVerdict(id, verdict, note) => {
                        crate::slices::verdict(task, &id, verdict, note).map(|()| {
                            local_problem =
                                Some(format!("Your verdict on slice {id} went to the leader."));
                            entries_dirty = true;
                            loader.refresh();
                            refreshed = Instant::now() - REFRESH;
                        })
                    }
                    Action::AnswerReferences(step) => {
                        match board.references.iter().find(|row| row.step == step) {
                            Some(row) => {
                                ui.references = Some(ReferencesPicker::new(row.clone()));
                                Ok(())
                            }
                            None => {
                                Err(anyhow::anyhow!("{step}'s references were answered already"))
                            }
                        }
                    }
                    Action::ViewImage(file, caption) if std::env::var_os("TMUX").is_some() => {
                        crate::terminal_image::show(&file, &caption)
                    }
                    Action::ViewImage(file, _) => {
                        ratatui::restore();
                        let shown = view_image(&file);
                        terminal = ratatui::init();
                        execute!(std::io::stdout(), EnableMouseCapture, EnableBracketedPaste)?;
                        mouse_taken = true;
                        terminal.clear()?;
                        shown
                    }
                    Action::CopyPageAddress(step) => task
                        .config()
                        .map(|config| match &step {
                            Some(step) => crate::web::review_url(&config.id, step),
                            None => crate::web::team_url(&config.id),
                        })
                        .and_then(|url| copy_text(&url).map(|()| url))
                        .map(|url| {
                            local_problem =
                                Some(format!("Copied {url}: paste it in your browser."));
                        }),
                    Action::CopyText(text) => copy_text(&text).map(|()| {
                        local_problem = Some(format!(
                            "Copied the dialog ({} lines): paste it anywhere.",
                            text.lines().count()
                        ));
                    }),
                    Action::BrowseImages(step) => task.state().and_then(|state| {
                        let items = crate::references::gallery(task, &state, step.as_deref());
                        anyhow::ensure!(
                            !items.is_empty(),
                            "no images yet: give some on the references page"
                        );
                        ui.images = Some(ImagesMenu {
                            items,
                            index: 0,
                            note: None,
                        });
                        Ok(())
                    }),
                    Action::OpenPreviews(set) => {
                        match board.previews.iter().find(|row| row.id == set) {
                            Some(row) => {
                                ui.previews = Some(PreviewsPicker::new(row.clone()));
                                Ok(())
                            }
                            None => Err(anyhow::anyhow!("previews {set} are no longer listed")),
                        }
                    }
                    Action::SendPreviewNotes(set, notes, general) => {
                        crate::previews::send_notes(task, &set, &general, &notes).map(|()| {
                            local_problem =
                                Some(format!("Your notes on {set} went to the leader."));
                            entries_dirty = true;
                            loader.refresh();
                            refreshed = Instant::now() - REFRESH;
                        })
                    }
                    Action::CopyPreviewsAddress(set) => task
                        .config()
                        .map(|config| crate::web::previews_url(&config.id, &set))
                        .and_then(|url| copy_text(&url).map(|()| url))
                        .map(|url| {
                            local_problem =
                                Some(format!("Copied {url}: paste it in your browser."));
                        }),
                    Action::SendReferences(step, answers, round_note) => {
                        let answers = answers
                            .into_iter()
                            .map(|(id, (verdict, comment))| {
                                (
                                    id,
                                    crate::references::Answer {
                                        verdict,
                                        comment,
                                        example: None,
                                    },
                                )
                            })
                            .collect();
                        let to = if crate::references::is_direct(task, &step) {
                            "the designer"
                        } else {
                            "the leader"
                        };
                        crate::references::answer(task, &step, &answers, round_note.as_deref()).map(
                            |_| {
                                local_problem =
                                    Some(format!("Your answer on {step} went to {to}."));
                                entries_dirty = true;
                                loader.refresh();
                                refreshed = Instant::now() - REFRESH;
                            },
                        )
                    }
                    Action::ChooseModel(group, account) => devws.agent_kind(&account).map(|kind| {
                        ui.picker = Some(model_picker(&board, devws, group, &account, kind));
                    }),
                    Action::SetModel(group, account, model) => {
                        crate::accounts::set_group_model(
                            task,
                            devws,
                            &account,
                            group,
                            model.clone(),
                        )
                        .map(|()| {
                            // Shown at once, as the switches.
                            let models = board.group_models.entry(group).or_default();
                            match model {
                                Some(model) => {
                                    models.insert(account, model.trim().to_string());
                                }
                                None => {
                                    models.remove(&account);
                                }
                            }
                            entries_dirty = true;
                            loader.refresh();
                            refreshed = Instant::now() - REFRESH;
                        })
                    }
                    Action::ToggleOpenCode(setting) => {
                        let home = Home::from_env()?;
                        let mut settings = crate::opencode::OpencodeSettings::load(&home)?;
                        match setting.as_str() {
                            "global" => settings.enabled = !settings.enabled,
                            // The senior switch stays in the devws menu: the
                            // board offers OpenCode to the floor only.
                            "floor" => settings.floor.enabled = !settings.floor.enabled,
                            _ => anyhow::bail!("unknown OpenCode switch: {setting}"),
                        }
                        settings.save(&home)?;
                        board.opencode = settings;
                        entries_dirty = true;
                        loader.refresh();
                        refreshed = Instant::now() - REFRESH;
                        Ok(())
                    }
                };
                if let Err(error) = outcome {
                    local_problem = Some(format!("Board action failed: {error:#}"));
                }
            }
            // Opening a NEEDS YOU row's details is reading it.
            if ui.nav.detail {
                if let Some(entry) = selected_entry(&ui.nav, &entries) {
                    match marks.opened(entry) {
                        Ok(added) => entries_dirty |= added,
                        Err(error) => {
                            local_problem = Some(format!("Board action failed: {error:#}"))
                        }
                    }
                }
            }
        }
    })();
    let mouse_result = execute!(
        std::io::stdout(),
        DisableMouseCapture,
        DisableBracketedPaste
    );
    ratatui::restore();
    result?;
    mouse_result?;
    Ok(())
}

/// The picker for `group`'s model on `account`: the models devws knows for
/// its program; an opencode account's are what `opencode models` lists.
fn model_picker(
    board: &Board,
    devws: &dyn Devws,
    group: Group,
    account: &str,
    kind: crate::providers::Kind,
) -> ModelPicker {
    let known = || -> Vec<String> {
        crate::roles::Setting::Model
            .choices(kind)
            .iter()
            .map(|model| model.to_string())
            .collect()
    };
    let current = board_view::group_model(board, group, account).map(str::to_string);
    // "sonnet* (each role's own)": what Default starts the group's agents on.
    let role_defaults = || -> String {
        let defaults = board_view::default_models(board, group, account);
        if defaults.is_empty() {
            "each role's own model".into()
        } else {
            let models: Vec<_> = defaults.iter().map(|model| format!("{model}*")).collect();
            format!("{} (each role's own)", models.join(", "))
        }
    };
    let listed = |default: String| match devws.models(account) {
        Ok(models) if !models.is_empty() => {
            ModelPicker::new(group, account, default, models, current.clone())
        }
        Ok(_) => ModelPicker::new(group, account, default, known(), current.clone()),
        Err(error) => {
            let mut picker = ModelPicker::new(group, account, default, known(), current.clone());
            picker.note = Some(format!("Listing its models failed: {error:#}."));
            picker
        }
    };
    let provider = kind.provider();
    if !provider.lists_models() {
        return ModelPicker::new(group, account, role_defaults(), known(), current);
    }
    // Its account lists its models; one on its own switches defaults to the
    // devws menu's model.
    if !provider.own_switches() {
        return listed(role_defaults());
    }
    let default = match board
        .opencode
        .group(group)
        .and_then(|settings| settings.model.as_deref())
    {
        Some(model) => format!("{model} (devws menu, every task)"),
        None => "none set in the devws menu".into(),
    };
    listed(default)
}

/// The row the selection is on.
fn selected_entry<'a>(
    nav: &Navigation,
    entries: &'a [board_view::Entry],
) -> Option<&'a board_view::Entry> {
    let id = nav.selected.as_deref()?;
    entries.iter().find(|entry| entry.id == id)
}

fn pane_of(board: &Board, digit: char) -> Option<String> {
    let number = digit.to_digit(10)? as u8;
    board
        .roles
        .iter()
        .flat_map(|row| &row.agents)
        .find(|agent| agent.number == Some(number) && agent.state != crate::devws::PaneState::Gone)
        .map(|agent| agent.pane.clone())
}

/// The accounts the board shows: a press asks devws nothing.
fn shown_accounts(board: &Board) -> Vec<String> {
    board
        .switches
        .iter()
        .map(|switch| switch.name.clone())
        .collect()
}

/// Space on a global switch: the task's state, and the board at once. The
/// reload after it asks every account for its limits; a switch that waited
/// for it got pressed twice.
/// Space on the Codex team row, shown at once.
/// The leader's approval a row is of (`approval:<id>`).
fn approval_row(selected: Option<&str>) -> Option<String> {
    selected?.strip_prefix("approval:").map(str::to_string)
}

/// The plan revision a row waits on your answer for (`revision:<number>`).
fn revision_row(selected: Option<&str>) -> Option<String> {
    selected?.strip_prefix("revision:").map(str::to_string)
}

fn toggle_codex_team(task: &Task, board: &mut Board) -> Result<()> {
    crate::accounts::set_codex_team(task, !board.codex_team)?;
    board.codex_team = !board.codex_team;
    Ok(())
}

fn toggle_account(task: &Task, board: &mut Board, account: &str) -> Result<()> {
    let enabled = board
        .switches
        .iter()
        .any(|switch| switch.name == account && switch.enabled);
    crate::accounts::set_enabled_among(task, &shown_accounts(board), account, !enabled)?;
    if let Some(switch) = board
        .switches
        .iter_mut()
        .find(|switch| switch.name == account)
    {
        switch.enabled = !enabled;
    }
    Ok(())
}

/// Space on a group's switch, shown at once as the global one.
/// The leader's: among the accounts that can lead, and off for the one it
/// leads on, it moves once its turn is over (`leader::set_leader_account`).
fn toggle_group_account(
    home: &Home,
    task: &Task,
    devws: &dyn Devws,
    board: &mut Board,
    group: Group,
    account: &str,
) -> Result<()> {
    let on = !board
        .switches
        .iter()
        .any(|switch| switch.name == account && switch.group_on(group));
    match group {
        Group::Cto => {
            let leading: Vec<String> = board
                .switches
                .iter()
                .filter(|switch| switch.can_lead)
                .map(|switch| switch.name.clone())
                .collect();
            crate::leader::set_leader_account(home, task, devws, &leading, account, on)?;
        }
        _ => crate::accounts::set_group_enabled_among(
            task,
            &shown_accounts(board),
            account,
            group,
            on,
        )?,
    }
    if let Some(switch) = board
        .switches
        .iter_mut()
        .find(|switch| switch.name == account)
    {
        switch.set_group_on(group, on);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    // A press shows at once, from the board's own accounts: before, the global
    // switch waited for a reload that asks every account for its limits.
    #[test]
    fn a_switch_shows_its_new_state_at_once_without_asking_devws() {
        use crate::board::AccountSwitch;
        let dir = tempfile::TempDir::new().unwrap();
        let (_home, devws, task, _repo) = crate::board::tests::started(&dir);
        let switch = |name: &str| AccountSwitch {
            name: name.into(),
            enabled: true,
            five_hour: None,
            week: None,
            leader_on: false,
            leader: true,
            senior: true,
            floor: true,
            can_lead: true,
            kind: crate::providers::Kind::Claude,
        };
        let mut board = crate::board_view::tests::board();
        board.switches = vec![switch("claude"), switch("codex")];
        let asked = devws.calls().len();

        toggle_group_account(&_home, &task, &devws, &mut board, Group::Floor, "claude").unwrap();
        assert!(!board.switches[0].floor);
        assert!(!crate::accounts::is_group_switch_on(
            &task.state().unwrap(),
            "claude",
            Group::Floor
        ));
        toggle_account(&task, &mut board, "codex").unwrap();
        assert!(!board.switches[1].enabled, "the board shows it off at once");
        assert!(!crate::accounts::is_enabled(
            &task.state().unwrap(),
            "codex"
        ));
        assert_eq!(devws.calls().len(), asked, "a press asks devws nothing");

        let error = toggle_account(&task, &mut board, "claude")
            .unwrap_err()
            .to_string();
        assert!(error.contains("last account that is on"), "{error}");
        assert!(
            board.switches[0].enabled,
            "a refused press leaves the board as it was"
        );
    }

    #[test]
    fn help_is_a_dialog_over_the_real_board_and_closes_without_moving_selection() {
        let dir = tempfile::TempDir::new().unwrap();
        let (home, devws, task, _repo) = crate::board::tests::started(&dir);
        let board = load(&task, &devws, &home, &mut UsageReader::new(Duration::ZERO)).unwrap();
        let entries = board_view::entries(&board, View::Overview, false, &[], None);
        let mut ui = Interaction::new(View::Overview);
        ui.nav.reconcile(&entries);
        let selected = ui.nav.selected.clone();
        let (background, _) = ui.screen(&board, &entries, 84, 30, None);
        ui.key(KeyCode::Char('?'), &board, &entries, 10);
        let (rendered, _) = ui.screen(&board, &entries, 84, 30, None);
        let text = board_view::plain(&rendered);
        assert!(text.contains("Help"), "{text}");
        assert!(text.contains("Board navigation"), "{text}");
        assert!(text.contains("Esc/q close"), "{text}");
        for row in 0..30 {
            assert_eq!(rendered[(0, row)], background[(0, row)]);
        }
        assert_eq!(
            ui.key(KeyCode::Char('q'), &board, &entries, 10),
            Action::None
        );
        assert!(!ui.help);
        assert_eq!(ui.nav.selected, selected);
        assert_eq!(ui.nav.view, View::Overview);
    }

    #[test]
    fn dialog_input_uses_its_body_and_clamps_each_event_including_the_wheel() {
        use ratatui::crossterm::event::{KeyEvent, KeyModifiers, MouseEvent};
        use ratatui::layout::Rect;
        let dir = tempfile::TempDir::new().unwrap();
        let (home, devws, task, _repo) = crate::board::tests::started(&dir);
        let board = load(&task, &devws, &home, &mut UsageReader::new(Duration::ZERO)).unwrap();
        let entries = vec![board_view::Entry::text(
            "long".into(),
            "Long details".into(),
            "content wraps ".repeat(300),
            false,
        )];
        let mut ui = Interaction::new(View::Activity);
        ui.nav.reconcile(&entries);
        let size = Rect::new(0, 0, 30, 16);
        let key = |code| Event::Key(KeyEvent::new(code, KeyModifiers::NONE));
        ui.apply(key(KeyCode::Enter), &board, &entries, size);
        ui.apply(key(KeyCode::PageDown), &board, &entries, size);
        assert_eq!(
            ui.nav.detail_scroll,
            board_view::dialog_body(&entries[0].detail, 30, 16, false).height
        );
        ui.apply(key(KeyCode::End), &board, &entries, size);
        let maximum = board_view::dialog_scroll_max(&entries[0].detail, 30, 16, false);
        assert_eq!(ui.nav.detail_scroll, maximum);
        ui.apply(key(KeyCode::Up), &board, &entries, size);
        assert_eq!(
            ui.nav.detail_scroll,
            maximum - 1,
            "Up works immediately after End"
        );
        ui.apply(
            Event::Mouse(MouseEvent {
                kind: MouseEventKind::ScrollUp,
                column: 5,
                row: 5,
                modifiers: KeyModifiers::NONE,
            }),
            &board,
            &entries,
            size,
        );
        assert_eq!(ui.nav.detail_scroll, maximum - 1 - WHEEL);
        ui.apply(key(KeyCode::Home), &board, &entries, size);
        assert_eq!(ui.nav.detail_scroll, 0);
        ui.apply(key(KeyCode::Char('j')), &board, &entries, size);
        assert_eq!(ui.nav.detail_scroll, 1);
        ui.apply(key(KeyCode::Char('k')), &board, &entries, size);
        assert_eq!(ui.nav.detail_scroll, 0);
        ui.apply(key(KeyCode::Esc), &board, &entries, size);
        assert!(!ui.nav.detail);
        assert_eq!(ui.nav.selected.as_deref(), Some("long"));
    }

    #[test]
    fn m_in_a_steps_details_writes_to_the_leader_and_keys_become_text() {
        let dir = tempfile::TempDir::new().unwrap();
        let (home, devws, task, _repo) = crate::board::tests::started(&dir);
        let board = load(&task, &devws, &home, &mut UsageReader::new(Duration::ZERO)).unwrap();
        let row = |id: &str| board_view::Entry::text(id.into(), id.into(), "details".into(), true);
        let entries = vec![row("step:B1-1-AT"), row("agent:hammer-3")];
        let mut ui = Interaction::new(View::Overview);
        ui.nav.reconcile(&entries);
        let press = |ui: &mut Interaction, code| ui.key(code, &board, &entries, 10);

        press(&mut ui, KeyCode::Enter);
        press(&mut ui, KeyCode::Char('m'));
        assert_eq!(ui.nav.compose.as_deref(), Some(""));
        for character in "ok qj".chars() {
            press(&mut ui, KeyCode::Char(character));
        }
        press(&mut ui, KeyCode::Backspace);
        assert_eq!(
            ui.nav.compose.as_deref(),
            Some("ok q"),
            "q and j are text while writing"
        );
        assert!(ui.nav.detail, "q did not close the details");
        assert_eq!(
            press(&mut ui, KeyCode::Enter),
            Action::TellLeader {
                about: crate::leader::About::Step("B1-1-AT".into()),
                text: "ok q".into()
            }
        );
        assert_eq!(ui.nav.compose, None);
        assert!(ui.nav.detail, "the details stay open");

        press(&mut ui, KeyCode::Char('m'));
        press(&mut ui, KeyCode::Char('x'));
        press(&mut ui, KeyCode::Esc);
        assert_eq!(ui.nav.compose, None);
        assert!(ui.nav.detail, "Esc cancels the message only");

        press(&mut ui, KeyCode::Esc);
        press(&mut ui, KeyCode::Char('j'));
        press(&mut ui, KeyCode::Enter);
        press(&mut ui, KeyCode::Char('m'));
        assert_eq!(ui.nav.compose, None, "an agent's details take no message");
    }

    #[test]
    fn enter_a_click_or_a_paste_starts_the_message_and_an_empty_one_is_never_sent() {
        let dir = tempfile::TempDir::new().unwrap();
        let (home, devws, task, _repo) = crate::board::tests::started(&dir);
        let board = load(&task, &devws, &home, &mut UsageReader::new(Duration::ZERO)).unwrap();
        let row = |id: &str| board_view::Entry::text(id.into(), id.into(), "details".into(), true);
        let entries = vec![row("leader-asks")];
        let mut ui = Interaction::new(View::Overview);
        ui.nav.reconcile(&entries);
        let press = |ui: &mut Interaction, code| ui.key(code, &board, &entries, 10);

        press(&mut ui, KeyCode::Enter);
        assert!(ui.nav.detail);
        press(&mut ui, KeyCode::Enter);
        assert_eq!(ui.nav.compose.as_deref(), Some(""), "Enter starts writing");
        assert_eq!(
            press(&mut ui, KeyCode::Enter),
            Action::None,
            "nothing written, nothing sent"
        );
        press(&mut ui, KeyCode::Char(' '));
        assert_eq!(
            press(&mut ui, KeyCode::Enter),
            Action::None,
            "blanks are nothing"
        );
        assert_eq!(ui.nav.compose.as_deref(), Some(" "), "still writing");
        press(&mut ui, KeyCode::Esc);

        ui.paste("yes to 1\nand 3", &entries);
        assert_eq!(
            ui.nav.compose.as_deref(),
            Some("yes to 1 and 3"),
            "a paste starts it"
        );
        assert_eq!(
            press(&mut ui, KeyCode::Enter),
            Action::TellLeader {
                about: crate::leader::About::General,
                text: "yes to 1 and 3".into()
            }
        );

        let size = Rect::new(0, 0, 80, 30);
        let drawn = ui.screen(&board, &entries, size.width, size.height, None).1;
        ui.map = drawn;
        let input = ui.map.input.expect("the dialog has its message box");
        ui.click(input.x + 1, input.y + 1, &entries);
        assert_eq!(
            ui.nav.compose.as_deref(),
            Some(""),
            "a click in the box starts writing"
        );
        assert!(ui.nav.detail, "and keeps the details open");
    }

    #[test]
    fn an_antigravity_account_s_picker_offers_gemini_models_when_agy_lists_none() {
        let dir = tempfile::TempDir::new().unwrap();
        let (home, devws, task, _repo) = crate::board::tests::started(&dir);
        let board = load(&task, &devws, &home, &mut UsageReader::new(Duration::ZERO)).unwrap();
        let picker = model_picker(
            &board,
            &devws,
            Group::Floor,
            "gemini",
            crate::providers::Kind::Antigravity,
        );
        let content = picker.content();
        assert!(
            content.contains("Default: each role's own model"),
            "{content}"
        );
        assert!(content.contains("  gemini-3.8-flash-medium"), "{content}");
        assert!(
            devws.calls().contains(&"models gemini".to_string()),
            "agy's own list is asked first"
        );
    }

    #[test]
    fn enter_on_a_group_account_row_picks_its_model_from_the_known_or_a_typed_one() {
        let dir = tempfile::TempDir::new().unwrap();
        let (home, devws, task, _repo) = crate::board::tests::started(&dir);
        let board = load(&task, &devws, &home, &mut UsageReader::new(Duration::ZERO)).unwrap();
        let row = |id: &str| board_view::Entry::text(id.into(), id.into(), String::new(), false);
        let entries = vec![row("group:floor:codex"), row("opencode:floor")];
        let mut ui = Interaction::new(View::Overview);
        ui.nav.reconcile(&entries);
        assert_eq!(
            ui.key(KeyCode::Enter, &board, &entries, 10),
            Action::ChooseModel(Group::Floor, "codex".into())
        );
        ui.key(KeyCode::Char('j'), &board, &entries, 10);
        assert_eq!(
            ui.key(KeyCode::Enter, &board, &entries, 10),
            Action::ChooseModel(Group::Floor, board.opencode.account.clone())
        );

        let picker = model_picker(
            &board,
            &devws,
            Group::Floor,
            "codex",
            crate::providers::Kind::Codex,
        );
        let content = picker.content();
        assert!(
            content.contains("▸ Default: each role's own model  ✓ now"),
            "{content}"
        );
        assert!(
            content.contains("  gpt-6-luna"),
            "the known ones: {content}"
        );
        assert!(content.contains("  Type a model…"), "{content}");
        ui.picker = Some(picker);
        ui.key(KeyCode::Char('j'), &board, &entries, 10);
        assert_eq!(
            ui.key(KeyCode::Enter, &board, &entries, 10),
            Action::SetModel(Group::Floor, "codex".into(), Some("gpt-6.1-sol".into()))
        );
        assert_eq!(ui.picker, None, "choosing closes it");

        let mut picker = ModelPicker::new(
            Group::Senior,
            "claude",
            "each role's own model".into(),
            vec!["claude-opus-5-5".into()],
            Some("claude-custom".into()),
        );
        assert!(
            picker
                .content()
                .contains("▸ Type a model… (claude-custom)  ✓ now"),
            "a typed one is the current: {}",
            picker.content()
        );
        assert_eq!(picker.key(KeyCode::Enter), None, "it starts typing");
        assert_eq!(picker.typing.as_deref(), Some("claude-custom"));
        for _ in 0.."custom".len() {
            picker.key(KeyCode::Backspace);
        }
        for character in "next".chars() {
            picker.key(KeyCode::Char(character));
        }
        assert_eq!(
            picker.key(KeyCode::Enter),
            Some(Action::SetModel(
                Group::Senior,
                "claude".into(),
                Some("claude-next".into())
            ))
        );
        picker.typing = None;
        picker.index = 0;
        assert_eq!(
            picker.key(KeyCode::Enter),
            Some(Action::SetModel(Group::Senior, "claude".into(), None)),
            "the default clears it"
        );
        assert_eq!(picker.key(KeyCode::Esc), Some(Action::None), "Esc cancels");

        let mut board = board;
        let opencode_default = |board: &Board| {
            model_picker(
                board,
                &devws,
                Group::Floor,
                "opencode",
                crate::providers::Kind::Opencode,
            )
            .content()
        };
        board.opencode.floor.model = None;
        assert!(opencode_default(&board).contains("Default: none set in the devws menu"));
        board.opencode.floor.model = Some("deepseek/deepseek-flash".into());
        assert!(
            opencode_default(&board)
                .contains("Default: deepseek/deepseek-flash (devws menu, every task)")
        );
    }

    #[test]
    fn space_switches_an_account_for_the_selected_group() {
        let dir = tempfile::TempDir::new().unwrap();
        let (home, devws, task, _repo) = crate::board::tests::started(&dir);
        let board = load(&task, &devws, &home, &mut UsageReader::new(Duration::ZERO)).unwrap();
        let row = |id: &str| board_view::Entry::text(id.into(), id.into(), String::new(), false);
        let entries = vec![
            row("group:senior:codex"),
            row("group:floor:claude"),
            row("group:cto:claude"),
        ];
        let mut ui = Interaction::new(View::Overview);
        ui.nav.reconcile(&entries);
        assert_eq!(
            ui.key(KeyCode::Char(' '), &board, &entries, 10),
            Action::ToggleGroupAccount(Group::Senior, "codex".into())
        );
        ui.key(KeyCode::Char('j'), &board, &entries, 10);
        assert_eq!(
            ui.key(KeyCode::Char(' '), &board, &entries, 10),
            Action::ToggleGroupAccount(Group::Floor, "claude".into())
        );
        ui.key(KeyCode::Char('j'), &board, &entries, 10);
        assert_eq!(
            ui.key(KeyCode::Char(' '), &board, &entries, 1),
            Action::ToggleGroupAccount(Group::Cto, "claude".into()),
            "the leader has its own switch"
        );
    }

    #[test]
    fn space_switches_the_codex_team_and_the_board_shows_it_at_once() {
        let dir = tempfile::TempDir::new().unwrap();
        let (home, devws, task, _repo) = crate::board::tests::started(&dir);
        let mut board = load(&task, &devws, &home, &mut UsageReader::new(Duration::ZERO)).unwrap();
        let entries = vec![board_view::Entry::text(
            "codex-team".into(),
            "codex-team".into(),
            String::new(),
            false,
        )];
        let mut ui = Interaction::new(View::Overview);
        ui.nav.reconcile(&entries);
        assert_eq!(
            ui.key(KeyCode::Char(' '), &board, &entries, 10),
            Action::ToggleCodexTeam
        );

        toggle_codex_team(&task, &mut board).unwrap();
        assert!(board.codex_team, "the board shows it on at once");
        assert!(task.state().unwrap().codex_team);
        toggle_codex_team(&task, &mut board).unwrap();
        assert!(!board.codex_team);
        assert!(!task.state().unwrap().codex_team);
    }

    #[test]
    fn the_overview_has_the_leader_approves_switch_and_its_list_with_ok_and_undo() {
        let dir = tempfile::TempDir::new().unwrap();
        let (home, devws, task, _repo) = crate::board::tests::started(&dir);
        crate::approvals::set_enabled(&task, true).unwrap();
        let id = task
            .transaction(|tx| {
                Ok(crate::approvals::record(
                    &mut tx.state,
                    crate::approvals::Kind::Question,
                    crate::approvals::Decision {
                        subject: "question".into(),
                        title: "How long is history kept?".into(),
                        decision: "24 h".into(),
                        reason: "as the old app".into(),
                        evidence: vec![],
                        before: None,
                    },
                    1,
                ))
            })
            .unwrap();
        let board = load(&task, &devws, &home, &mut UsageReader::new(Duration::ZERO)).unwrap();
        assert!(board.leader_approves);
        let entries = board_view::entries(&board, View::Overview, false, &[], None);
        let row = |id: &str| entries.iter().position(|entry| entry.id == id);
        let switch = row("leader-approves").expect("the switch is on the overview");
        let listed = row(&format!("approval:{id}")).expect("its decision is listed");
        assert!(listed > switch);
        assert!(
            entries[switch].label.contains("1 to check"),
            "{}",
            entries[switch].label
        );

        let mut ui = Interaction::new(View::Overview);
        ui.nav.reconcile(&entries);
        ui.nav.selected = Some("leader-approves".into());
        ui.nav.index = switch;
        assert_eq!(
            ui.key(KeyCode::Char(' '), &board, &entries, 10),
            Action::ToggleLeaderApproves
        );
        ui.nav.selected = Some(format!("approval:{id}"));
        ui.nav.index = listed;
        assert_eq!(
            ui.key(KeyCode::Char('y'), &board, &entries, 10),
            Action::ApprovalOk(id.clone())
        );
        assert_eq!(
            ui.key(KeyCode::Char('x'), &board, &entries, 10),
            Action::None
        );
        assert!(ui.nav.detail, "its details open with the box for the note");
        for character in "7 days".chars() {
            ui.key(KeyCode::Char(character), &board, &entries, 10);
        }
        assert_eq!(
            ui.key(KeyCode::Enter, &board, &entries, 10),
            Action::ApprovalUndo(id.clone(), Some("7 days".into()))
        );
        ui.key(KeyCode::Char('x'), &board, &entries, 10);
        assert_eq!(
            ui.key(KeyCode::Enter, &board, &entries, 10),
            Action::ApprovalUndo(id, None),
            "Enter undoes with nothing written"
        );
    }

    #[test]
    fn space_on_a_codex_leader_that_cannot_lead_yet_turns_the_codex_team_on() {
        let dir = tempfile::TempDir::new().unwrap();
        let (home, devws, task, _repo) = crate::board::tests::started(&dir);
        let mut board = load(&task, &devws, &home, &mut UsageReader::new(Duration::ZERO)).unwrap();
        board.switches = vec![crate::board::AccountSwitch {
            name: "codex".into(),
            enabled: true,
            five_hour: None,
            week: None,
            leader_on: false,
            leader: true,
            senior: true,
            floor: true,
            can_lead: false,
            kind: crate::providers::Kind::Codex,
        }];
        let entries = vec![board_view::Entry::text(
            "group:cto:codex".into(),
            "codex".into(),
            String::new(),
            false,
        )];
        let mut ui = Interaction::new(View::Overview);
        ui.nav.reconcile(&entries);
        assert_eq!(
            ui.key(KeyCode::Char(' '), &board, &entries, 10),
            Action::ToggleCodexTeam,
            "one Space lets Codex lead"
        );
        board.switches[0].can_lead = true;
        assert_eq!(
            ui.key(KeyCode::Char(' '), &board, &entries, 10),
            Action::ToggleGroupAccount(Group::Cto, "codex".into()),
            "once it can lead, its own switch"
        );
    }

    #[test]
    fn the_slice_menu_starts_a_slice_or_takes_a_verdict_with_its_note() {
        use crate::slices::{Card, CardKind, Choice, Verdict};
        let card = |kind| Card {
            id: "M01".into(),
            title: "Device list".into(),
            kind,
            open: vec![],
            steps: vec![],
            expect: vec!["the mock board is listed".into()],
            assumed: vec![],
            unverified: vec![],
        };
        let mut start = SlicePicker::new(card(CardKind::Start));
        assert_eq!(
            start.key(KeyCode::Char('g')),
            Some(Action::SliceStart("M01".into(), Choice::Grill, None))
        );
        assert_eq!(start.key(KeyCode::Char('n')), None, "a note is typed");
        assert_eq!(start.key(KeyCode::Enter), None, "an empty note is not sent");
        for character in "battery %".chars() {
            start.key(KeyCode::Char(character));
        }
        assert_eq!(
            start.key(KeyCode::Enter),
            Some(Action::SliceStart(
                "M01".into(),
                Choice::Note,
                Some("battery %".into())
            ))
        );

        let mut check = SlicePicker::new(card(CardKind::Check));
        assert_eq!(
            check.key(KeyCode::Char('g')),
            None,
            "no start keys on a check"
        );
        assert_eq!(check.key(KeyCode::Char('n')), None, "No asks twice");
        assert_eq!(
            check.key(KeyCode::Char('n')),
            Some(Action::SliceVerdict("M01".into(), Verdict::No, None))
        );
        let mut change = SlicePicker::new(card(CardKind::Check));
        change.key(KeyCode::Char('c'));
        change.key(KeyCode::Char('x'));
        assert_eq!(
            change.key(KeyCode::Enter),
            Some(Action::SliceVerdict(
                "M01".into(),
                Verdict::Change,
                Some("x".into())
            ))
        );
        assert_eq!(
            SlicePicker::new(card(CardKind::Check)).key(KeyCode::Char('y')),
            Some(Action::SliceVerdict("M01".into(), Verdict::Yes, None))
        );
    }

    // A long note sat on one line and ran out of the dialog, and a note could
    // not have a second line.
    #[test]
    fn a_slice_note_takes_several_lines_and_shows_them_all() {
        use crate::slices::{Card, CardKind, Choice};
        use ratatui::crossterm::event::{KeyEvent, KeyModifiers};
        use ratatui::layout::Rect;
        let dir = tempfile::TempDir::new().unwrap();
        let (home, devws, task, _repo) = crate::board::tests::started(&dir);
        let board = load(&task, &devws, &home, &mut UsageReader::new(Duration::ZERO)).unwrap();
        let card = Card {
            id: "M01".into(),
            title: "Device list".into(),
            kind: CardKind::Start,
            open: vec![],
            steps: vec![],
            expect: vec![],
            assumed: vec![],
            unverified: vec![],
        };
        let mut ui = Interaction::new(View::Overview);
        ui.slice = Some(SlicePicker::new(card));
        let size = Rect::new(0, 0, 40, 30);
        let key = |code, modifiers| Event::Key(KeyEvent::new(code, modifiers));
        let mut send = |event| ui.apply(event, &board, &[], size);
        send(key(KeyCode::Char('n'), KeyModifiers::NONE));
        for character in "first".chars() {
            send(key(KeyCode::Char(character), KeyModifiers::NONE));
        }
        assert_eq!(
            send(key(KeyCode::Enter, KeyModifiers::ALT)),
            Action::None,
            "Alt+Enter starts a new line"
        );
        send(key(KeyCode::Char('j'), KeyModifiers::CONTROL));
        send(Event::Paste("pasted\r\nlines".into()));
        assert_eq!(
            send(key(KeyCode::Enter, KeyModifiers::NONE)),
            Action::SliceStart(
                "M01".into(),
                Choice::Note,
                Some("first\n\npasted\nlines".into())
            ),
            "Ctrl+J is a new line too, and a paste keeps its lines"
        );

        let mut menu = SlicePicker::new(Card {
            id: "M01".into(),
            title: "Device list".into(),
            kind: CardKind::Check,
            open: vec![],
            steps: vec!["Click a bar near the left of Activity, then one on the right".into()],
            expect: vec![],
            assumed: vec![],
            unverified: vec![],
        });
        menu.key(KeyCode::Char('c'));
        menu.paste("the battery percentage must show on every device row\nsecond line");
        let shown: Vec<String> = menu.lines(20).iter().map(|line| line.to_string()).collect();
        assert!(
            shown.iter().all(|line| line.chars().count() <= 20),
            "every line of the dialog fits, the card's too: {shown:#?}"
        );
        let words =
            |text: &str| -> Vec<String> { text.split_whitespace().map(str::to_string).collect() };
        let all_words: Vec<String> = shown.iter().flat_map(|line| words(line)).collect();
        for word in words(
            "Click a bar near the left of Activity, then one on the right \
             the battery percentage must show on every device row second line█",
        ) {
            assert!(
                all_words.contains(&word),
                "{word:?} shows whole: {shown:#?}"
            );
        }
        assert!(
            shown.iter().any(|line| line.starts_with("  - Click")),
            "an item keeps its own indent: {shown:#?}"
        );
        assert!(
            shown.iter().any(|line| line.starts_with("    ")),
            "a wrapped item keeps its indent: {shown:#?}"
        );
        assert_eq!(
            wrap_rows("ab  cd", 3, ""),
            ["ab ", "cd"],
            "spaces at a row's end never pass the width"
        );
    }

    #[test]
    fn plus_on_a_step_gives_it_one_more_attempt_and_nothing_elsewhere() {
        let dir = tempfile::TempDir::new().unwrap();
        let (home, devws, task, _repo) = crate::board::tests::started(&dir);
        let board = load(&task, &devws, &home, &mut UsageReader::new(Duration::ZERO)).unwrap();
        let row = |id: &str| board_view::Entry::text(id.into(), id.into(), String::new(), false);
        let entries = vec![row("step:FX-B8"), row("agent:1")];
        let mut ui = Interaction::new(View::Steps);
        ui.nav.reconcile(&entries);
        assert_eq!(
            ui.key(KeyCode::Char('+'), &board, &entries, 10),
            Action::AllowAttempt("FX-B8".into())
        );
        ui.key(KeyCode::Char('j'), &board, &entries, 10);
        assert_eq!(
            ui.key(KeyCode::Char('+'), &board, &entries, 10),
            Action::None
        );
    }

    #[test]
    fn space_switches_the_selected_account_and_pages_anywhere_else() {
        let dir = tempfile::TempDir::new().unwrap();
        let (home, devws, task, _repo) = crate::board::tests::started(&dir);
        let board = load(&task, &devws, &home, &mut UsageReader::new(Duration::ZERO)).unwrap();
        let row = |id: &str| board_view::Entry::text(id.into(), id.into(), String::new(), false);
        let entries = vec![row("leader"), row("account:claude"), row("agent:1")];
        let mut ui = Interaction::new(View::Overview);
        ui.nav.reconcile(&entries);
        ui.key(KeyCode::Char('j'), &board, &entries, 10);
        assert_eq!(ui.nav.selected.as_deref(), Some("account:claude"));
        assert_eq!(
            ui.key(KeyCode::Char(' '), &board, &entries, 10),
            Action::ToggleAccount("claude".into())
        );
        assert_eq!(
            ui.nav.selected.as_deref(),
            Some("account:claude"),
            "it stays put"
        );
        ui.key(KeyCode::Char('k'), &board, &entries, 10);
        assert_eq!(
            ui.key(KeyCode::Char(' '), &board, &entries, 1),
            Action::None
        );
        assert_ne!(
            ui.nav.selected.as_deref(),
            Some("leader"),
            "Space still pages"
        );
    }

    #[test]
    fn keys_open_details_and_navigate_without_a_nine_agent_limit() {
        let dir = tempfile::TempDir::new().unwrap();
        let (home, devws, task, _repo) = crate::board::tests::started(&dir);
        let board = load(&task, &devws, &home, &mut UsageReader::new(Duration::ZERO)).unwrap();
        let entries: Vec<_> = (0..15)
            .map(|index| board_view::Entry {
                id: format!("agent:{index}"),
                label: index.to_string(),
                detail: "full text".into(),
                pane: Some(format!("%{index}")),
                attention: false,
                kind: board_view::Kind::Row,
                parts: Vec::new(),
                tail: String::new(),
                seen: board_view::Seen::New,
            })
            .collect();
        let mut ui = Interaction::new(View::Agents);
        ui.nav.reconcile(&entries);
        ui.key(KeyCode::End, &board, &entries, 5);
        assert_eq!(
            ui.key(KeyCode::Char('o'), &board, &entries, 5),
            Action::Visit {
                pane: "%14".into(),
                peek: false
            }
        );
        ui.key(KeyCode::Enter, &board, &entries, 5);
        assert!(ui.nav.detail);
        ui.key(KeyCode::Esc, &board, &entries, 5);
        assert!(!ui.nav.detail);
        ui.key(KeyCode::Tab, &board, &entries, 5);
        assert_eq!(ui.nav.view, View::Plan);
        ui.key(KeyCode::Tab, &board, &entries, 5);
        assert_eq!(ui.nav.view, View::Steps);
        ui.key(KeyCode::BackTab, &board, &entries, 5);
        ui.key(KeyCode::BackTab, &board, &entries, 5);
        assert_eq!(ui.nav.view, View::Agents);
        assert_eq!(
            ui.key(KeyCode::Char('L'), &board, &entries, 5),
            Action::Leader
        );
    }
    #[test]
    fn a_fast_wheel_turn_moves_by_every_notch() {
        use ratatui::crossterm::event::{KeyModifiers, MouseEvent};
        let dir = tempfile::TempDir::new().unwrap();
        let (home, devws, task, _repo) = crate::board::tests::started(&dir);
        let board = load(&task, &devws, &home, &mut UsageReader::new(Duration::ZERO)).unwrap();
        let entries: Vec<_> = (0..40)
            .map(|index| board_view::Entry {
                id: format!("step:{index}"),
                label: index.to_string(),
                detail: String::new(),
                pane: None,
                attention: false,
                kind: board_view::Kind::Row,
                parts: Vec::new(),
                tail: String::new(),
                seen: board_view::Seen::New,
            })
            .collect();
        let mut ui = Interaction::new(View::Steps);
        ui.nav.reconcile(&entries);
        let notch = |kind| {
            Event::Mouse(MouseEvent {
                kind,
                column: 0,
                row: 0,
                modifiers: KeyModifiers::NONE,
            })
        };
        for _ in 0..6 {
            ui.apply(
                notch(MouseEventKind::ScrollDown),
                &board,
                &entries,
                Rect::new(0, 0, 84, 16),
            );
        }
        assert_eq!(ui.nav.index, 6 * WHEEL as usize);
        ui.apply(
            notch(MouseEventKind::ScrollUp),
            &board,
            &entries,
            Rect::new(0, 0, 84, 16),
        );
        assert_eq!(ui.nav.index, 5 * WHEEL as usize);
    }

    #[test]
    fn a_slow_reading_never_holds_the_screen_and_a_failed_one_keeps_the_last() {
        let dir = tempfile::TempDir::new().unwrap();
        let (home, devws, task, _repo) = crate::board::tests::started(&dir);
        let board = || load(&task, &devws, &home, &mut UsageReader::new(Duration::ZERO));
        let loader = Loader::new();
        let mut readings = 0;
        std::thread::scope(|scope| {
            scope.spawn(|| {
                loader.run(Duration::from_secs(3600), || {
                    readings += 1;
                    // As slow as one agent's usage with a long conversation.
                    std::thread::sleep(Duration::from_millis(600));
                    if readings == 2 {
                        anyhow::bail!("devws is gone");
                    }
                    board()
                })
            });
            loader.refresh();
            let asked = Instant::now();
            assert!(loader.take().is_none(), "no reading is ready yet");
            assert!(
                asked.elapsed() < Duration::from_millis(100),
                "taking a reading waited for it"
            );
            let wait_for = |loader: &Loader| loop {
                if let Some(reading) = loader.take() {
                    return reading;
                }
                std::thread::sleep(Duration::from_millis(20));
            };
            assert!(wait_for(&loader).is_ok());
            loader.refresh();
            let failed = wait_for(&loader).err().unwrap();
            assert!(failed.contains("devws is gone"), "{failed}");
            loader.stop();
        });
    }

    #[test]
    fn unchanged_activity_does_not_read_history_and_failures_are_retried() {
        let mut reader = ActivityReader::default();
        let stamp = Some((12, std::time::SystemTime::UNIX_EPOCH));
        assert!(reader.update(stamp, || Ok(vec!["first".into()])).unwrap());
        assert!(
            !reader
                .update(stamp, || panic!("unchanged log must not be read"))
                .unwrap()
        );
        let next = Some((20, std::time::SystemTime::UNIX_EPOCH));
        assert!(
            reader
                .update(next, || anyhow::bail!("read failed"))
                .is_err()
        );
        assert_eq!(reader.lines, ["first"]);
        assert!(reader.update(next, || Ok(vec!["replaced".into()])).unwrap());
        assert_eq!(reader.lines, ["replaced"]);
        assert!(reader.update(None, || Ok(Vec::new())).unwrap());
        assert!(reader.lines.is_empty());
    }

    #[test]
    fn the_images_menu_opens_right_under_its_needs_you_line() {
        let mut board = board_view::tests::board();
        let row = crate::board::ReferencesRow {
            step: "G9".into(),
            agent: "designer-1".into(),
            round: 1,
            items: vec![crate::board::ReferenceItem {
                id: "r1".into(),
                note: "Live view, current agents only (1200 wide). Look at: the chart column"
                    .into(),
                file: "/x/r1.png".into(),
                is_image: true,
            }],
            direct: false,
            sheet: None,
        };
        board.references = vec![row.clone()];
        let entries = board_view::entries(&board, View::Overview, false, &[], None);
        let mut ui = Interaction::new(View::Overview);
        ui.nav.reconcile(&entries);
        ui.nav.index = entries
            .iter()
            .position(|entry| entry.id == "references:G9")
            .unwrap();
        ui.nav.selected = Some("references:G9".into());
        ui.references = Some(ReferencesPicker::new(row));
        let (screen, map) = ui.screen(&board, &entries, 100, 60, None);
        let line = map
            .rows
            .iter()
            .find(|(_, index)| entries[*index].id == "references:G9")
            .map(|(y, _)| *y)
            .unwrap();
        let text = board_view::plain(&screen);
        let lines: Vec<&str> = text.lines().collect();
        assert!(
            lines[usize::from(line) + 1].contains("Images to approve · G9"),
            "the menu's top is the next row:\n{text}"
        );
        let image = lines.iter().find(|row| row.contains("r1 ")).unwrap();
        assert!(image.contains("Live view, current agents only"), "{image}");
        assert!(
            !image.contains("Look at"),
            "the whole note waits for the image: {image}"
        );
    }

    #[test]
    fn a_click_selects_a_row_opens_it_shows_a_view_and_closes_the_dialog() {
        use ratatui::crossterm::event::{KeyModifiers, MouseEvent};
        let board = board_view::tests::board();
        let entries = board_view::entries(&board, View::Overview, false, &[], None);
        let mut ui = Interaction::new(View::Overview);
        ui.nav.reconcile(&entries);
        let size = Rect::new(0, 0, 84, 60);
        let draw = |ui: &mut Interaction| {
            ui.map = ui.screen(&board, &entries, 84, 60, None).1;
        };
        let click = |ui: &mut Interaction, column: u16, row: u16| {
            let event = Event::Mouse(MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column,
                row,
                modifiers: KeyModifiers::NONE,
            });
            ui.apply(event, &board, &entries, size)
        };
        let row_of = |ui: &Interaction, id: &str| {
            ui.map
                .rows
                .iter()
                .find(|(_, index)| entries[*index].id == id)
                .map(|(y, _)| *y)
                .unwrap_or_else(|| panic!("{id} is not drawn"))
        };
        draw(&mut ui);
        assert_ne!(ui.nav.selected.as_deref(), Some("leader"));

        let leader = row_of(&ui, "leader");
        assert_eq!(click(&mut ui, 10, leader), Action::None);
        assert_eq!(
            ui.nav.selected.as_deref(),
            Some("leader"),
            "a click selects"
        );
        assert!(!ui.nav.detail);
        draw(&mut ui);
        click(&mut ui, 10, leader);
        assert!(ui.nav.detail, "a second click opens its details");

        draw(&mut ui);
        let dialog = ui.map.dialog.expect("the dialog is drawn");
        click(&mut ui, dialog.x + 3, dialog.y + 1);
        assert!(ui.nav.detail, "a click inside keeps it open");
        click(&mut ui, 0, 0);
        assert!(!ui.nav.detail, "a click outside closes it");
        assert_eq!(
            ui.nav.selected.as_deref(),
            Some("leader"),
            "and keeps the row"
        );

        // The second line of an agent and the headings are not rows.
        draw(&mut ui);
        let note = row_of(&ui, "agent:executor-1") + 1;
        click(&mut ui, 10, note);
        assert_eq!(ui.nav.selected.as_deref(), Some("leader"));

        let (row, columns, _) = ui
            .map
            .tabs
            .iter()
            .find(|(_, _, view)| *view == View::Agents)
            .cloned()
            .expect("the agents tab is drawn");
        click(&mut ui, columns.start + 1, row);
        assert_eq!(
            ui.nav.view,
            View::Agents,
            "a click on a view's name shows it"
        );
    }

    #[test]
    fn a_references_line_copies_the_address_and_lists_the_images() {
        assert_eq!(references_row(Some("references-page")), Some(None));
        assert_eq!(
            references_row(Some("references:G9")),
            Some(Some("G9".to_string()))
        );
        assert_eq!(references_row(Some("leader")), None);
        assert_eq!(references_row(None), None);

        let item = |id: &str, is_image| crate::references::GalleryItem {
            id: id.into(),
            status: "waiting".into(),
            note: "x".into(),
            file: format!("/x/{id}").into(),
            is_image,
        };
        let mut menu = ImagesMenu {
            items: vec![item("u1", true), item("G9/1/r2", false)],
            index: 0,
            note: None,
        };
        assert_eq!(
            menu.key(KeyCode::Enter),
            Some(Action::ViewImage("/x/u1".into(), "u1 · x".into()))
        );
        assert_eq!(menu.key(KeyCode::Char('j')), None);
        assert_eq!(menu.key(KeyCode::Char('j')), None, "it stops at the last");
        assert_eq!(menu.key(KeyCode::Enter), None);
        assert!(menu.content().contains("▸ G9/1/r2"), "{}", menu.content());
        assert!(menu.content().contains("open it on the page"));
        assert_eq!(
            menu.key(KeyCode::Char('y')),
            Some(Action::CopyPageAddress(None))
        );
        assert_eq!(menu.key(KeyCode::Esc), Some(Action::None));
    }

    #[test]
    fn a_dialog_of_text_leaves_the_mouse_to_the_terminal_to_select_it() {
        let mut ui = Interaction::new(View::Overview);
        assert!(ui.wants_mouse(), "the board's clicks and wheel");
        ui.nav.detail = true;
        assert!(!ui.wants_mouse(), "details: select their text");
        ui.nav.detail = false;
        ui.help = true;
        assert!(!ui.wants_mouse(), "help: select its text");
    }

    #[test]
    fn y_copies_the_open_dialog() {
        let board = board_view::tests::board();
        let entries = board_view::entries(&board, View::Overview, false, &[], None);
        let mut ui = Interaction::new(View::Overview);
        ui.nav.reconcile(&entries);
        let leader = entries
            .iter()
            .position(|entry| entry.id == "leader")
            .unwrap();
        ui.nav.index = leader;
        ui.nav.selected = Some("leader".into());
        ui.nav.detail = true;
        assert_eq!(
            ui.key(KeyCode::Char('y'), &board, &entries, 10),
            Action::CopyText(entries[leader].detail.clone())
        );
        ui.nav.detail = false;
        ui.help = true;
        assert_eq!(
            ui.key(KeyCode::Char('y'), &board, &entries, 10),
            Action::CopyText(HELP.to_string())
        );
    }

    #[test]
    fn y_and_x_answer_a_plan_revision_open_or_not() {
        let mut board = board_view::tests::board();
        board.approval = Some(crate::board::Approval {
            revision: 1,
            why: "it is the first baseline".into(),
            changes: vec!["Adds the menu-bar shell".into()],
        });
        let entries = board_view::entries(&board, View::Overview, false, &[], None);
        let mut ui = Interaction::new(View::Overview);
        ui.nav.reconcile(&entries);
        let row = entries
            .iter()
            .position(|entry| entry.id == "revision:1")
            .expect("the revision is listed under its own id");
        ui.nav.index = row;
        ui.nav.selected = Some("revision:1".into());
        assert_eq!(
            ui.key(KeyCode::Char('y'), &board, &entries, 10),
            Action::RevisionYes("1".into())
        );
        ui.nav.detail = true;
        assert_eq!(
            ui.key(KeyCode::Char('y'), &board, &entries, 10),
            Action::RevisionYes("1".into()),
            "y answers it with its details open too"
        );
        ui.key(KeyCode::Char('x'), &board, &entries, 10);
        for character in "drop M7".chars() {
            ui.key(KeyCode::Char(character), &board, &entries, 10);
        }
        assert_eq!(
            ui.key(KeyCode::Enter, &board, &entries, 10),
            Action::RevisionNo("1".into(), Some("drop M7".into()))
        );
        ui.key(KeyCode::Char('x'), &board, &entries, 10);
        assert_eq!(
            ui.key(KeyCode::Enter, &board, &entries, 10),
            Action::RevisionNo("1".into(), None),
            "Enter says no with nothing written"
        );
    }

    fn previews_row() -> crate::board::PreviewsRow {
        crate::board::PreviewsRow {
            id: "P3".into(),
            step: "FR-SHOTS".into(),
            agent: "hammer-1".into(),
            captured_at: crate::log::now(),
            summary: "the live pages".into(),
            notes_sent: 0,
            items: ["/live · 1440×900", "/history · 1280×720"]
                .iter()
                .enumerate()
                .map(|(index, caption)| crate::board::ReferenceItem {
                    id: format!("p{}", index + 1),
                    note: caption.to_string(),
                    file: format!("/x/p{}.png", index + 1).into(),
                    is_image: true,
                })
                .collect(),
        }
    }

    #[test]
    fn a_previews_line_opens_a_menu_of_notes_with_nothing_to_approve() {
        let mut board = board_view::tests::board();
        board.previews = vec![previews_row()];
        let entries = board_view::entries(&board, View::Overview, false, &[], None);
        let line = entries
            .iter()
            .find(|entry| entry.id == "previews:P3")
            .expect("a PREVIEWS line");
        assert!(
            line.label.contains("P3 · FR-SHOTS · 2 images"),
            "{}",
            line.label
        );
        assert!(!line.attention, "nothing waits on the user");
        let mut ui = Interaction::new(View::Overview);
        ui.nav.reconcile(&entries);
        ui.nav.index = entries
            .iter()
            .position(|entry| entry.id == "previews:P3")
            .unwrap();
        ui.nav.selected = Some("previews:P3".into());
        assert_eq!(
            ui.key(KeyCode::Enter, &board, &entries, 10),
            Action::OpenPreviews("P3".into())
        );

        let mut menu = PreviewsPicker::new(previews_row());
        let content = menu.content();
        assert!(content.contains("Nothing waits on you"), "{content}");
        assert!(!content.contains("approve"), "{content}");
        assert_eq!(
            menu.key(KeyCode::Char('s')),
            None,
            "nothing to send before a note"
        );
        assert!(menu.content().contains("Write a note first"));
        assert_eq!(
            menu.key(KeyCode::Enter),
            Some(Action::ViewImage(
                "/x/p1.png".into(),
                "P3/p1 · /live · 1440×900".into()
            ))
        );
        menu.key(KeyCode::Down);
        menu.key(KeyCode::Char('n'));
        for character in "empty table".chars() {
            menu.key(KeyCode::Char(character));
        }
        menu.key(KeyCode::Enter);
        menu.key(KeyCode::Char('N'));
        menu.key(KeyCode::Char('x'));
        menu.key(KeyCode::Enter);
        assert!(menu.content().contains("✎ note"));
        assert_eq!(
            menu.key(KeyCode::Char('y')),
            Some(Action::CopyPreviewsAddress("P3".into()))
        );
        assert_eq!(
            menu.key(KeyCode::Char('s')),
            Some(Action::SendPreviewNotes(
                "P3".into(),
                BTreeMap::from([("p2".to_string(), "empty table".to_string())]),
                "x".into()
            ))
        );
    }

    #[test]
    fn a_designers_round_pops_its_sheet_up_once() {
        let row = |round: u32, direct: bool| crate::board::ReferencesRow {
            step: "design-look".into(),
            agent: "designer-1".into(),
            round,
            items: Vec::new(),
            direct,
            sheet: Some(format!("/x/{round}/sheet.png").into()),
        };
        let mut seen = std::collections::BTreeSet::new();
        let shown = new_sheets(&mut seen, &[row(1, true)]);
        assert_eq!(shown.len(), 1);
        assert_eq!(shown[0].0, std::path::PathBuf::from("/x/1/sheet.png"));
        assert!(shown[0].1.contains("round 1 for design-look"));
        assert!(new_sheets(&mut seen, &[row(1, true)]).is_empty(), "once");
        assert_eq!(
            new_sheets(&mut seen, &[row(2, true)]).len(),
            1,
            "the next round"
        );
        assert!(
            new_sheets(&mut seen, &[row(3, false)]).is_empty(),
            "a planner's references do not pop up"
        );
    }

    #[test]
    fn a_designers_round_takes_any_answer_and_folds_loose_comments_into_the_note() {
        use crate::references::Verdict;
        let item = |id: &str| crate::board::ReferenceItem {
            id: id.into(),
            note: format!("try {id}"),
            file: format!("/x/{id}.png").into(),
            is_image: true,
        };
        let row = crate::board::ReferencesRow {
            step: "design-look".into(),
            agent: "designer-1".into(),
            round: 2,
            items: vec![item("K"), item("L"), item("M")],
            direct: true,
            sheet: Some("/x/sheet.png".into()),
        };
        let mut menu = ReferencesPicker::new(row);
        assert!(
            menu.content()
                .contains("the designer starts the next round"),
            "{}",
            menu.content()
        );
        assert_eq!(menu.key(KeyCode::Char('s')), None, "nothing said yet");
        assert!(menu.content().contains("Say something first"));

        // A comment on L alone, no verdict: it goes in the note.
        menu.key(KeyCode::Char('j'));
        menu.key(KeyCode::Char('c'));
        for character in "more like it".chars() {
            menu.key(KeyCode::Char(character));
        }
        menu.key(KeyCode::Enter);
        assert_eq!(
            menu.key(KeyCode::Char('s')),
            Some(Action::SendReferences(
                "design-look".into(),
                BTreeMap::new(),
                Some("L: more like it".into())
            ))
        );

        // Approving M takes it.
        menu.key(KeyCode::Char('j'));
        menu.key(KeyCode::Char('a'));
        assert_eq!(
            menu.key(KeyCode::Char('s')),
            Some(Action::SendReferences(
                "design-look".into(),
                BTreeMap::from([("M".into(), (Verdict::Approved, None))]),
                Some("L: more like it".into())
            ))
        );
    }

    #[test]
    fn the_answer_menu_takes_a_verdict_and_a_comment_per_image_and_a_note() {
        use crate::references::Verdict;
        let row = crate::board::ReferencesRow {
            step: "G9".into(),
            agent: "designer-1".into(),
            round: 1,
            items: vec![
                crate::board::ReferenceItem {
                    id: "r1".into(),
                    note: "dense".into(),
                    file: "/x/r1.png".into(),
                    is_image: true,
                },
                crate::board::ReferenceItem {
                    id: "r2".into(),
                    note: "cards".into(),
                    file: "/x/r2.html".into(),
                    is_image: false,
                },
            ],
            direct: false,
            sheet: None,
        };
        let mut menu = ReferencesPicker::new(row);
        let content = menu.content();
        assert!(
            content.contains("Your answer   not yet     a: approve  r: reject"),
            "{content}"
        );
        assert!(
            content.contains("Your comment  —     c: write"),
            "{content}"
        );
        assert!(
            content.contains("Note on all of them  —     n: write"),
            "{content}"
        );
        assert!(
            content.contains("2 still to approve or reject"),
            "{content}"
        );
        assert_eq!(
            menu.key(KeyCode::Char('v')),
            Some(Action::ViewImage("/x/r1.png".into(), "r1 · dense".into()))
        );

        assert_eq!(menu.key(KeyCode::Char('a')), None);
        assert_eq!(menu.key(KeyCode::Char('c')), None);
        for character in "keep the grid, sorry".chars() {
            assert_eq!(
                menu.key(KeyCode::Char(character)),
                None,
                "every key is text"
            );
        }
        for _ in 0..7 {
            menu.key(KeyCode::Backspace);
        }
        assert!(
            menu.content().contains("keep the grid█"),
            "{}",
            menu.content()
        );
        menu.key(KeyCode::Enter);
        let content = menu.content();
        assert!(content.contains("Your answer   ✓ approved"), "{content}");
        assert!(content.contains("Your comment  keep the grid"), "{content}");
        let row = content
            .lines()
            .find(|line| line.trim_start_matches(['▸', ' ']).starts_with("r1"))
            .unwrap();
        assert!(row.ends_with("✓ approve ✎"), "{row}");
        assert!(
            !content.contains('•') && !content.contains(" - "),
            "no bullets: {content}"
        );

        assert_eq!(menu.key(KeyCode::Char('j')), None);
        assert_eq!(
            menu.key(KeyCode::Char('v')),
            None,
            "an HTML mockup is not drawn here"
        );
        assert!(menu.content().contains("open it in the browser"));
        assert_eq!(menu.key(KeyCode::Char('s')), None, "r2 has no answer yet");
        assert!(menu.content().contains("1 left"), "{}", menu.content());
        menu.key(KeyCode::Char('r'));
        menu.key(KeyCode::Char('n'));
        for character in "calmer".chars() {
            menu.key(KeyCode::Char(character));
        }
        menu.key(KeyCode::Enter);
        assert!(
            menu.content().contains("Ready: s sends your answer"),
            "{}",
            menu.content()
        );
        assert_eq!(
            menu.key(KeyCode::Char('s')),
            Some(Action::SendReferences(
                "G9".into(),
                BTreeMap::from([
                    (
                        "r1".into(),
                        (Verdict::Approved, Some("keep the grid".into()))
                    ),
                    ("r2".into(), (Verdict::Rejected, None))
                ]),
                Some("calmer".into())
            ))
        );
        menu.key(KeyCode::Char('c'));
        assert_eq!(
            menu.key(KeyCode::Esc),
            None,
            "Esc drops the comment being typed"
        );
        assert_eq!(menu.key(KeyCode::Esc), Some(Action::None), "then closes");
    }
}
