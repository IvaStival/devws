//! Pure board navigation and rendering. Stable row identities keep a refresh
//! from moving the user's focus to a different agent or task.

use crate::board::{
    AgentRow, Board, PermissionRow, Progress, RoleRow, SpecRow, StaleReview, StepRow,
};
use crate::devws::{PaneState, Usage};
use crate::roles::Group;
use crate::state::StepStatus;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Block, BorderType, Clear, Paragraph, Widget, Wrap};

const TITLE: Style = Style::new().fg(Color::Cyan).add_modifier(Modifier::BOLD);
const DIM: Style = Style::new().fg(Color::DarkGray);
/// A NEEDS YOU row the user already opened or answered.
const SEEN: Style = Style::new().fg(Color::Indexed(245));
const BOLD: Style = Style::new().add_modifier(Modifier::BOLD);
const HEADING: Style = Style::new().fg(Color::Magenta).add_modifier(Modifier::BOLD);
/// Every Overview card is drawn in one color, so the sections read as one
/// board rather than competing for attention.
const CARD: Style = Style::new().fg(Color::Indexed(110));
const CARD_TITLE: Style = Style::new()
    .fg(Color::Indexed(110))
    .add_modifier(Modifier::BOLD);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, clap::ValueEnum)]
pub enum View {
    #[default]
    Overview,
    Agents,
    /// The plan's parts and items in plain words (board_plan.rs).
    Plan,
    Steps,
    Activity,
    Usage,
}

impl View {
    pub const ALL: [Self; 6] = [
        Self::Overview,
        Self::Agents,
        Self::Plan,
        Self::Steps,
        Self::Activity,
        Self::Usage,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Overview => "overview",
            Self::Agents => "agents",
            Self::Plan => "plan",
            Self::Steps => "steps",
            Self::Activity => "activity",
            Self::Usage => "usage",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|view| view.name() == text.trim())
    }

    pub fn next(self, backwards: bool) -> Self {
        let index = Self::ALL.iter().position(|view| *view == self).unwrap_or(0);
        let count = Self::ALL.len();
        Self::ALL[(index + if backwards { count - 1 } else { 1 }) % count]
    }
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub id: String,
    pub label: String,
    pub detail: String,
    pub pane: Option<String>,
    pub attention: bool,
    pub kind: Kind,
    /// What the row ends with, at the right edge: its state (`✓ done`).
    pub tail: String,
    /// How the label is colored: consecutive runs of its characters, each in
    /// a tone. Empty means the whole label in the row's style.
    pub parts: Vec<(usize, Tone)>,
    /// For a NEEDS YOU row: whether the user already opened or answered it.
    pub seen: Seen,
}

/// What the user did with a NEEDS YOU row (`seen.rs` keeps it).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Seen {
    #[default]
    New,
    /// Its details were opened.
    Opened,
    /// The user wrote to the leader from it.
    Told,
}

/// The color of a run of a row's label, laid over the row's own style so a
/// selected row keeps its background.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tone {
    Plain,
    /// A name: the agent, the leader.
    Strong,
    /// What qualifies the name: a number, an id, a program.
    Muted,
    /// A state mark (`✓`, `⠋`, `⚠`), in the color of what it says.
    Mark,
    /// Something that is on: an account's switch.
    On,
    /// Something the user opens: a page, images to look at.
    Link,
}

impl Entry {
    pub fn text(id: String, label: String, detail: String, attention: bool) -> Self {
        Self {
            id,
            label,
            detail,
            pane: None,
            attention,
            kind: Kind::Row,
            tail: String::new(),
            parts: Vec::new(),
            seen: Seen::New,
        }
    }

    fn shown(kind: Kind, id: String, label: String) -> Self {
        Self {
            id,
            label,
            detail: String::new(),
            pane: None,
            attention: false,
            kind,
            tail: String::new(),
            parts: Vec::new(),
            seen: Seen::New,
        }
    }

    /// Sets the label from runs of text, each in its tone.
    fn toned(mut self, runs: Vec<(String, Tone)>) -> Self {
        self.label = runs.iter().map(|(text, _)| text.as_str()).collect();
        self.parts = runs
            .iter()
            .map(|(text, tone)| (text.chars().count(), *tone))
            .collect();
        self
    }

    /// A section's title, `NAME · count`; its id keeps the name alone, so it
    /// stays the same when the count changes.
    pub fn section(name: &str, count: Option<usize>) -> Self {
        let label = count.map_or_else(|| name.to_string(), |count| format!("{name} · {count}"));
        Self::shown(Kind::Heading, format!("heading:{name}"), label)
    }

    /// The dim line under the row `of`.
    pub fn note(of: &str, text: &str) -> Self {
        Self::shown(Kind::Note, format!("note:{of}"), text.to_string())
    }

    /// An empty line; `name` keeps its id apart from the others.
    pub fn gap(name: &str) -> Self {
        Self::shown(Kind::Gap, format!("gap:{name}"), String::new())
    }

    fn with_tail(mut self, tail: impl Into<String>) -> Self {
        self.tail = tail.into();
        self
    }
}

/// What a line of the list is: only a `Row` can be selected; the others are
/// shown around the rows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Row,
    /// A section's title.
    Heading,
    /// A dim line under a row: an agent's current step and counts.
    Note,
    /// An empty line between sections.
    Gap,
}

/// What a drawn screen has where, so a click finds it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScreenMap {
    /// Each selectable row drawn: its screen row and its entry.
    pub rows: Vec<(u16, usize)>,
    /// Each view's name in the header: its screen row, its columns and the view.
    pub tabs: Vec<(u16, std::ops::Range<u16>, View)>,
    /// The open dialog's area.
    pub dialog: Option<Rect>,
    /// Its "To the leader" box, when it takes a message: a click there
    /// starts writing.
    pub input: Option<Rect>,
}

impl ScreenMap {
    /// The selectable entry drawn on screen row `y`.
    pub fn entry_at(&self, y: u16) -> Option<usize> {
        self.rows
            .iter()
            .find(|(row, _)| *row == y)
            .map(|(_, index)| *index)
    }

    /// The view whose name is at `x`, `y`.
    pub fn view_at(&self, x: u16, y: u16) -> Option<View> {
        self.tabs
            .iter()
            .find(|(row, columns, _)| *row == y && columns.contains(&x))
            .map(|(_, _, view)| *view)
    }
}

/// The rows the selection can be on: every one but the headings, notes and
/// gaps.
fn selectable(entries: &[Entry]) -> Vec<usize> {
    entries
        .iter()
        .enumerate()
        .filter(|(_, entry)| entry.kind == Kind::Row)
        .map(|(index, _)| index)
        .collect()
}

#[derive(Debug)]
pub struct Navigation {
    pub view: View,
    pub selected: Option<String>,
    pub index: usize,
    pub detail: bool,
    pub detail_scroll: u16,
    pub expanded: bool,
    /// What the user is writing to the leader in the open details.
    pub compose: Option<String>,
    /// The leader's approval the user is undoing: what they write is their
    /// note with it, and Enter undoes it, even with nothing written.
    pub undoing: Option<String>,
    /// The plan revision the user is saying no to: what they write goes to
    /// the leader with it, and Enter sends it, even with nothing written.
    pub declining: Option<String>,
    /// The last one was sent: the details say so until the next key.
    pub sent: bool,
}

impl Navigation {
    pub fn new(view: View) -> Self {
        Self {
            view,
            selected: None,
            index: 0,
            detail: false,
            detail_scroll: 0,
            expanded: false,
            compose: None,
            undoing: None,
            declining: None,
            sent: false,
        }
    }

    pub fn change_view(&mut self, view: View) {
        if self.view != view {
            *self = Self::new(view);
        }
    }

    pub fn reconcile(&mut self, entries: &[Entry]) {
        if self.detail
            && self
                .selected
                .as_ref()
                .is_some_and(|selected| !entries.iter().any(|entry| &entry.id == selected))
        {
            // A removed row must not turn an open dialog into another item's details.
            self.detail = false;
            self.detail_scroll = 0;
        }
        let wanted = self
            .selected
            .as_ref()
            .and_then(|id| entries.iter().position(|entry| &entry.id == id))
            .unwrap_or(self.index);
        // On a heading, or past the end: the next row below, else above.
        let rows = selectable(entries);
        let index = rows
            .iter()
            .find(|&&row| row >= wanted)
            .or_else(|| rows.last())
            .copied();
        self.select(entries, index);
    }

    /// Moves by `amount` rows, headings not counted.
    pub fn move_by(&mut self, entries: &[Entry], amount: isize) {
        let rows = selectable(entries);
        let place = rows
            .iter()
            .position(|&row| row >= self.index)
            .unwrap_or(rows.len().saturating_sub(1));
        let target = place
            .saturating_add_signed(amount)
            .min(rows.len().saturating_sub(1));
        self.select(entries, rows.get(target).copied());
        self.detail_scroll = 0;
    }

    /// Selects the row at `index`, as a click on it does.
    pub fn select_row(&mut self, entries: &[Entry], index: usize) {
        if entries
            .get(index)
            .is_some_and(|entry| entry.kind == Kind::Row)
        {
            self.select(entries, Some(index));
            self.detail_scroll = 0;
        }
    }

    fn select(&mut self, entries: &[Entry], index: Option<usize>) {
        self.index = index.unwrap_or(0);
        self.selected = index.map(|index| entries[index].id.clone());
        if self.selected.is_none() {
            self.detail = false;
        }
    }
}

fn state_word(state: PaneState) -> &'static str {
    match state {
        PaneState::Working => "working",
        PaneState::Waiting => "needs you",
        PaneState::Done => "done",
        PaneState::Idle => "idle",
        PaneState::Gone => "gone",
    }
}

fn step_word(status: StepStatus) -> &'static str {
    match status {
        StepStatus::Ordered => "ordered",
        StepStatus::Reported => "waiting for review",
        StepStatus::Failed => "check failed",
        StepStatus::Blocked => "blocked",
        StepStatus::Rejected => "sent back",
        StepStatus::Accepted => "accepted",
        StepStatus::Exhausted => "failed",
        StepStatus::Closed => "closed, no code",
    }
}

/// A step's mark: done, at work, waiting for the leader's review, or stuck.
fn step_mark(status: StepStatus) -> char {
    match status {
        StepStatus::Accepted => '✓',
        StepStatus::Ordered => '⠋',
        StepStatus::Reported => '●',
        StepStatus::Failed | StepStatus::Blocked | StepStatus::Rejected => '⚠',
        StepStatus::Exhausted => '✕',
        StepStatus::Closed => '–',
    }
}

/// A plan item's state in words: `accepted`, `waiting` before it starts,
/// `ordered · hammer-36` while someone works on it.
fn item_state(status: Option<StepStatus>, agent: Option<&str>) -> String {
    let word = status.map_or("waiting", step_word);
    match agent {
        Some(agent) => format!("{word} · {agent}"),
        None => word.to_string(),
    }
}

/// An item's row, and under it what serves it now (its plan, the agent on
/// it) and, until it is done, its tests.
fn item_rows(
    part: &crate::board_plan::PlanPart,
    item: &crate::board_plan::PlanItem,
    width: usize,
) -> Vec<Entry> {
    let mut rows = vec![plan_item_entry(part, item, width)];
    for helper in &item.helpers {
        let who = helper
            .agent
            .as_deref()
            .map_or_else(String::new, |agent| format!(" · {agent}"));
        rows.push(Entry::note(
            &format!("{}:{}", item.id, helper.step),
            &format!("   now: {}{who}", helper.step),
        ));
    }
    if let Some(tests) = &item.tests
        && !item.is_done()
    {
        rows.push(Entry::note(
            &format!("{}:{}", item.id, tests.id),
            &format!(
                "   tests first: {} · {}",
                tests.id,
                item_state(tests.status, tests.agent.as_deref())
            ),
        ));
    }
    rows
}

/// The overview's BUILDING card: the first part of the plan not done yet,
/// with its items still to do, so the overview says what the team builds.
fn building_entries(board: &Board) -> Vec<Entry> {
    let Some(part) = board
        .plan
        .iter()
        .find(|part| part.items.iter().any(|item| !item.is_done()))
    else {
        return Vec::new();
    };
    let (done, total) = part.progress();
    let width = part
        .items
        .iter()
        .filter(|item| !item.is_done())
        .map(|item| item.id.chars().count())
        .max()
        .unwrap_or(0);
    // The progress before the title: a narrow board cuts the title's end.
    // A short title: the milestone's name is its first row, which opens on
    // what it builds; the steps follow under a line of their own.
    let title = format!("BUILDING · {} {done}/{total}", part.id);
    let mut entries = vec![
        Entry::section(&title, None),
        building_about(part, done, total),
        Entry::note(&format!("{}:steps", part.id), "  ── steps still to do ──"),
    ];
    for item in part.items.iter().filter(|item| !item.is_done()) {
        entries.extend(item_rows(part, item, width));
    }
    entries
}

/// The first row of BUILDING: what the milestone delivers, in the plan's
/// words, or else what its steps build; Enter shows all of it.
fn building_about(part: &crate::board_plan::PlanPart, done: usize, total: usize) -> Entry {
    let steps: Vec<&str> = part.items.iter().map(|item| item.title.as_str()).collect();
    let summary = match &part.description {
        Some(description) => description.clone(),
        None => format!("It builds: {}.", steps.join("; ")),
    };
    let not_verified = if part.unverified.is_empty() {
        String::new()
    } else {
        format!("\n\nNot verified: {}", part.unverified.join("; "))
    };
    let mut detail = format!(
        "{} · {}\n\n{summary}{not_verified}\n\n{done} of {total} steps done:\n",
        part.id, part.title
    );
    for item in &part.items {
        let mark = if item.is_done() { "✓" } else { "·" };
        detail.push_str(&format!("\n{mark} {}: {}\n", item.id, item.title));
        if let Some(what) = item.behavior.first() {
            detail.push_str(&format!("  What: {what}\n"));
        }
        if !item.files.is_empty() {
            let shown: Vec<&str> = item.files.iter().take(4).map(String::as_str).collect();
            let more = item.files.len().saturating_sub(4);
            let more = if more > 0 {
                format!(" and {more} more")
            } else {
                String::new()
            };
            detail.push_str(&format!("  Files: {}{more}\n", shown.join(", ")));
        }
        if let Some(agent) = &item.agent {
            detail.push_str(&format!("  Now: {agent}\n"));
        }
    }
    detail.push_str("\nEnter on a step below shows all of it: its files, the code it builds on, when it is done, and the latest from its agent.");
    Entry::text(format!("about:{}", part.id), String::new(), detail, false)
        .toned(vec![
            ("◆ ".into(), Tone::Mark),
            (part.title.clone(), Tone::Link),
        ])
        .with_tail("Enter: about")
}

/// The PLAN view: each part with its progress, each of its items in plain
/// words, and under an item what serves it now: its plan, its tests.
fn plan_entries(board: &Board) -> Vec<Entry> {
    let mut entries = Vec::new();
    // One column for the ids, as wide as the longest: `B1-2-HTTP`.
    let width = board
        .plan
        .iter()
        .flat_map(|part| part.items.iter())
        .map(|item| item.id.chars().count())
        .max()
        .unwrap_or(0);
    for part in &board.plan {
        let (done, total) = part.progress();
        if !entries.is_empty() {
            entries.push(Entry::gap(&part.id));
        }
        let heading = match &part.slice {
            // A slice says what it is and where it stands; its mark leads, so
            // a narrow pane keeps it when the end is cut.
            Some(slice) => format!(
                "{} {}  {} · {} · {}",
                slice.status.mark(),
                part.id,
                part.title,
                if slice.internal { "internal" } else { "slice" },
                slice_status_words(&slice.status)
            ),
            None => format!("{}  {} · {}", part.id, part.title, part.version),
        };
        entries.push(Entry::section(&heading, None));
        entries
            .last_mut()
            .expect("just pushed")
            .label
            .push_str(&format!("  {done}/{total}"));
        if let Some(slice) = &part.slice {
            entries.extend(slice_rows(part, slice));
        }
        if !part.unverified.is_empty() {
            let notes = part.unverified.join("; ");
            entries.push(Entry::text(
                format!("unverified:{}", part.id),
                format!("! not verified: {notes}"),
                format!(
                    "{} · {}: what its checks did not verify, so passing checks are not read as more than they are:\n\n- {}",
                    part.id,
                    part.title,
                    part.unverified.join("\n- ")
                ),
                false,
            ));
        }
        for item in &part.items {
            entries.extend(item_rows(part, item, width));
        }
    }
    entries
}

/// A slice's status in a few words; an internal slice's progress is the
/// part's own count, so it is left out there.
fn slice_status_words(status: &crate::slices::Status) -> String {
    match status {
        crate::slices::Status::Internal { .. } => "checked by the team".into(),
        crate::slices::Status::InProgress { .. } => "in progress".into(),
        other => other.label(),
    }
}

/// Under a slice's heading: why it waits, and its check card.
fn slice_rows(
    part: &crate::board_plan::PlanPart,
    slice: &crate::board_plan::SliceView,
) -> Vec<Entry> {
    let mut rows = Vec::new();
    if let Some(why) = &slice.waits {
        rows.push(Entry::text(
            format!("slice-waits:{}", part.id),
            format!("  waits: {why}"),
            format!("{} · {}\n\nIt waits: {why}", part.id, part.title),
            false,
        ));
    }
    if !slice.internal {
        let first = slice
            .check
            .steps
            .first()
            .or(slice.check.expect.first())
            .cloned()
            .unwrap_or_default();
        rows.push(Entry::text(
            format!("slice-card:{}", part.id),
            format!("  Check card: {first}"),
            slice_detail(part, slice),
            false,
        ));
    }
    rows
}

/// Everything about a slice: its status, its check card, what the leader
/// went on, the user's answers, what was not verified and the verdicts.
fn slice_detail(
    part: &crate::board_plan::PlanPart,
    slice: &crate::board_plan::SliceView,
) -> String {
    let mut detail = format!(
        "{} · {}\n\n{}: {}",
        part.id,
        part.title,
        if slice.internal {
            "Internal slice"
        } else {
            "Slice"
        },
        slice.status.label()
    );
    if let Some(why) = &slice.waits {
        detail.push_str(&format!("\nIt waits: {why}"));
    }
    let check = &slice.check;
    if !check.open.is_empty() || !check.steps.is_empty() || !check.expect.is_empty() {
        detail.push_str("\n\nCheck card");
        if !check.open.is_empty() {
            detail.push_str(&format!("\nOpen: {}", check.open.join(", ")));
        }
        for (number, step) in check.steps.iter().enumerate() {
            detail.push_str(&format!("\n{}. {step}", number + 1));
        }
        if !check.expect.is_empty() {
            detail.push_str("\nYou should see:");
            for expected in &check.expect {
                detail.push_str(&format!("\n- {expected}"));
            }
        }
    }
    if !slice.assumed.is_empty() {
        detail.push_str("\n\nThe leader went on these recommendations:");
        for assumed in &slice.assumed {
            detail.push_str(&format!("\n- {assumed}"));
        }
    }
    let answered: Vec<String> = slice
        .questions
        .iter()
        .filter_map(|question| {
            question.answer.as_ref().map(|answer| {
                format!(
                    "- {} → {answer} (recommended: {})",
                    question.question, question.recommendation
                )
            })
        })
        .collect();
    if !answered.is_empty() {
        detail.push_str(&format!("\n\nYour answers:\n{}", answered.join("\n")));
    }
    if !part.unverified.is_empty() {
        detail.push_str(&format!(
            "\n\nNot verified:\n- {}",
            part.unverified.join("\n- ")
        ));
    }
    if !slice.verdicts.is_empty() {
        detail.push_str("\n\nYour verdicts:");
        for verdict in &slice.verdicts {
            let said = match verdict.verdict {
                crate::slices::Verdict::Yes => "Yes",
                crate::slices::Verdict::Change => "Change",
                crate::slices::Verdict::No => "No",
            };
            let note = verdict
                .note
                .as_ref()
                .map(|note| format!(": {note}"))
                .unwrap_or_default();
            detail.push_str(&format!("\n- round {}: {said}{note}", verdict.round));
        }
    }
    detail
}

fn plan_item_entry(
    part: &crate::board_plan::PlanPart,
    item: &crate::board_plan::PlanItem,
    width: usize,
) -> Entry {
    let mark = item.status.map_or('·', step_mark);
    let list = |title: &str, lines: &[String]| {
        if lines.is_empty() {
            return String::new();
        }
        let lines: Vec<String> = lines.iter().map(|line| format!("- {line}")).collect();
        format!("\n\n{title}\n{}", lines.join("\n"))
    };
    let tests = item.tests.as_ref().map_or_else(String::new, |tests| {
        format!(
            "\nTests first: {} ({}), written before the item and protected from it",
            tests.id,
            item_state(tests.status, tests.agent.as_deref())
        )
    });
    let helpers: Vec<String> = item
        .helpers
        .iter()
        .map(|helper| {
            let who = helper
                .agent
                .as_deref()
                .map_or_else(String::new, |agent| format!(" ({agent})"));
            format!("- {}{who}: {}", helper.step, helper.title)
        })
        .collect();
    let helpers = if helpers.is_empty() {
        String::new()
    } else {
        format!("\n\nBeing done for it now\n{}", helpers.join("\n"))
    };
    let needs = if item.dependencies.is_empty() {
        String::new()
    } else {
        format!("\nNeeds first: {}", item.dependencies.join(", "))
    };
    let who = match (&item.agent, item.lane.as_str()) {
        (Some(agent), "") => format!("{agent} ({})", item.role),
        (Some(agent), lane) => format!("{agent} ({}, {lane} lane)", item.role),
        (None, "") => format!("a {} (not started)", item.role),
        (None, lane) => format!("a {} in the {lane} lane (not started)", item.role),
    };
    let latest = item.latest.as_ref().map_or_else(String::new, |latest| {
        format!(
            "\n\nLatest from {} ({})\n{}",
            latest.agent,
            ago(latest.at),
            paragraphs(&cut_text(&latest.text, 1200))
        )
    });
    let detail = format!(
        "{} · {}\nMilestone {} · {} · {}\nWho: {who} · State: {}{tests}{needs}{}{}{}{}{}{}{}{}{helpers}{latest}",
        item.id,
        item.title,
        part.id,
        part.title,
        part.version,
        item_state(item.status, item.agent.as_deref()),
        list("What it does", &item.behavior),
        list("Files it changes", &item.files),
        list("Files it reads, without changing them", &item.reads),
        list("Code it builds on", &item.reuse),
        list("Interfaces it serves", &item.interfaces),
        list("Errors it handles", &item.errors),
        list("Not part of it", &item.non_goals),
        list("Done when", &item.acceptance),
    );
    Entry::text(format!("item:{}", item.id), String::new(), detail, false)
        .toned(vec![
            (format!("{mark} "), Tone::Mark),
            (format!("{:<width$}  ", item.id), Tone::Muted),
            (item.title.clone(), Tone::Plain),
        ])
        .with_tail(item_state(item.status, item.agent.as_deref()))
}

/// The steps tab: grouped by what each state means, each group with a line
/// that says it in plain words (short: a note is one line, and the board is
/// often narrow), the ones that need someone first. A narrow board cuts a
/// row's end, where its state is: the heading says it instead.
/// The done ones and the leader's closed side jobs (plans, checks, answers
/// to workers: no code) wait behind `c`.
fn steps_entries(board: &Board, expanded: bool) -> Vec<Entry> {
    use StepStatus::*;
    let groups: [(&str, &[StepStatus], &str, bool); 5] = [
        (
            "WAITING FOR REVIEW",
            &[Reported],
            "A worker finished; the leader checks, then accepts.",
            true,
        ),
        (
            "NEEDS ATTENTION",
            &[Failed, Blocked, Rejected, Exhausted],
            "Tests failed, worker stuck, or sent back to redo.",
            true,
        ),
        (
            "BEING WORKED ON",
            &[Ordered],
            "A worker is doing it now.",
            true,
        ),
        (
            "DONE",
            &[Accepted],
            "Checked and joined into the team's code.",
            expanded,
        ),
        (
            "SIDE JOBS, CLOSED",
            &[Closed],
            "Leader's helpers (plans, checks): no code changed.",
            expanded,
        ),
    ];
    let mut entries = Vec::new();
    for (name, statuses, meaning, shown) in groups {
        let steps: Vec<&StepRow> = board
            .steps
            .iter()
            .filter(|step| statuses.contains(&step.status))
            .collect();
        if steps.is_empty() || !shown {
            continue;
        }
        entries.push(Entry::section(name, Some(steps.len())));
        entries.push(Entry::note(&format!("steps:{name}"), meaning));
        entries.extend(steps.into_iter().map(|step| step_entry(board, step)));
    }
    if !expanded {
        let count = |status| {
            board
                .steps
                .iter()
                .filter(|step| step.status == status)
                .count()
        };
        let (done, closed) = (count(Accepted), count(Closed));
        if done + closed > 0 {
            entries.push(Entry::note(
                "steps:hidden",
                &format!("c: also show {done} done and {closed} closed side jobs"),
            ));
        }
    }
    entries
}

fn step_entry(board: &Board, step: &StepRow) -> Entry {
    let id = format!("step:{}", step.id);
    let detail = board.details.get(&id).cloned().unwrap_or_else(|| {
        format!(
            "{} {}: {}\nAttempts: {}",
            step.id,
            step.title,
            step_word(step.status),
            step.attempts
        )
    });
    Entry::text(
        id,
        String::new(),
        detail,
        step.status != StepStatus::Ordered && step.status != StepStatus::Accepted,
    )
    .toned(vec![
        (format!("{} ", step_mark(step.status)), Tone::Mark),
        (format!("{}  ", step.id), Tone::Muted),
        (
            board
                .step_tries
                .get(&step.id)
                .map_or(String::new(), |(failed, allowed)| {
                    format!("{failed}/{allowed}  ")
                }),
            Tone::Muted,
        ),
        (step.title.clone(), Tone::Plain),
    ])
    .with_tail(match board.step_next.get(&step.id).copied() {
        Some(crate::failures::PAIR) => "needs you: pair with the leader",
        Some("pairing") => "pairing with you",
        Some("expert") if step.status != StepStatus::Ordered => "next: the expert",
        _ => step_word(step.status),
    })
}

/// A review the leader left, in LEADER BACKLOG: how long it has waited when
/// that is known, its state otherwise.
fn stale_entry(board: &Board, review: &StaleReview) -> Entry {
    let step = &review.step;
    let entry = step_entry(board, step).toned(vec![
        (format!("{} ", step_mark(step.status)), Tone::Mark),
        (format!("{}  ", step.id), Tone::Muted),
        (step.title.clone(), Tone::Plain),
    ]);
    match review.waiting {
        Some(seconds) => entry.with_tail(waited(seconds)),
        None => entry,
    }
}

/// `45m`, `2h 5m`, `3d 4h`: how long something has waited.
fn waited(seconds: u64) -> String {
    let minutes = seconds / 60;
    let (days, hours) = (minutes / (24 * 60), minutes / 60 % 24);
    if days > 0 {
        format!("{days}d {hours}h")
    } else if hours > 0 {
        format!("{hours}h {}m", minutes % 60)
    } else {
        format!("{minutes}m")
    }
}

/// A team row: `1  executor-1       claude`, the name standing out from its
/// number and program.
/// The ACCOUNTS card: a global switch for each registered account, Space on
/// its row turns it on or off for this task; then each worker group's own.
fn account_entries(board: &Board) -> Vec<Entry> {
    if board.switches.is_empty() {
        return Vec::new();
    }
    let mut entries = vec![
        Entry::gap("accounts"),
        Entry::section("ACCOUNTS", None).with_tail("space on/off"),
    ];
    for switch in &board.switches {
        let (pill, tone, name_tone, word) = if switch.enabled {
            ("[━━● on ]", Tone::On, Tone::Strong, "on")
        } else {
            ("[○━━ off]", Tone::Muted, Tone::Muted, "off")
        };
        let percent =
            |used: Option<u32>| used.map_or("  -".to_string(), |used| format!("{used:>2}%"));
        let usage = format!(
            "5h {}  wk {}",
            percent(switch.five_hour),
            percent(switch.week)
        );
        let detail = format!(
            "{} is {word} for this task: {}\nSpace turns it {}.",
            switch.name,
            if switch.enabled {
                "new agents may start on it."
            } else {
                "no new agent starts on it; agents already on it keep running."
            },
            if switch.enabled { "off" } else { "on" }
        );
        let entry = Entry::text(
            format!("account:{}", switch.name),
            String::new(),
            detail,
            false,
        )
        .toned(vec![
            (format!("{pill}  "), tone),
            (format!("{:<13}", switch.name), name_tone),
            (usage, Tone::Muted),
        ]);
        entries.push(if switch.leader_on && !switch.enabled {
            entry.with_tail("leader still on it")
        } else {
            entry
        });
    }
    entries.push(opencode_entry(
        "global",
        board.opencode.enabled,
        board.opencode.enabled,
        if board.opencode.enabled { "on" } else { "off" },
        "OpenCode global switch (every task, as in the devws menu)",
    ));
    for group in crate::accounts::GROUPS {
        entries.extend(group_account_entries(board, group));
    }
    entries
}

/// The `[━━● on ]` pill, and its tone.
fn switch_pill(on: bool) -> (&'static str, Tone) {
    if on {
        ("[━━● on ]", Tone::On)
    } else {
        ("[○━━ off]", Tone::Muted)
    }
}

/// An OpenCode switch row (`opencode:global`, `opencode:floor`): kept in the
/// home-wide OpenCode settings, so it holds for every task.
fn opencode_entry(key: &str, effective: bool, enabled: bool, status: &str, what: &str) -> Entry {
    let (pill, tone) = switch_pill(effective);
    Entry::text(
        format!("opencode:{key}"),
        String::new(),
        format!(
            "{what} is {status}.\nSpace turns it {}.",
            if enabled { "off" } else { "on" }
        ),
        false,
    )
    .toned(vec![
        (format!("{pill}  "), tone),
        (format!("{:<13}", "opencode"), Tone::Strong),
        (status.to_string(), Tone::Muted),
    ])
}

/// A Codex account under LEADER ACCOUNTS while the Codex team is off: Space
/// turns the team on, and then the account is an ordinary leader switch.
fn codex_needs_team_entry(account: &str) -> Entry {
    let (pill, tone) = switch_pill(false);
    Entry::text(
        format!("group:cto:{account}"),
        String::new(),
        format!(
            "{account} may not lead this task yet: Codex leads a reviewed task only with the Codex team on.\nCodex cannot turn its shell off. A worker's writes stay in its snapshot and nothing has network, but its shell can read host files.\nSpace turns the Codex team on (its writers and reviewers may run on Codex too); the Codex team row below turns it off. The leader moves to Codex when it restarts."
        ),
        false,
    )
    .toned(vec![
        (format!("{pill}  "), tone),
        (format!("{account:<13}"), Tone::Muted),
        ("off · needs the Codex team".to_string(), Tone::Muted),
    ])
    .with_tail("space: allow")
}

/// The "leader approves" switch: Space turns it on or off.
fn leader_approves_entry(on: bool, to_check: usize) -> Entry {
    let (pill, tone) = switch_pill(on);
    let status = match (on, to_check) {
        (true, 0) => "on · the leader settles what would wait for you".to_string(),
        (true, count) => format!("on · {count} to check below"),
        (false, 0) => "off · the leader asks you".to_string(),
        (false, count) => format!("off · {count} still to check below"),
    };
    Entry::text(
        "leader-approves".into(),
        String::new(),
        format!(
            "Leader approves is {}.\n\nWhile it is on, the leader settles itself, without waiting for you:\n- slice starts (Go) and checks (it opens the preview and checks each Expect line itself)\n- routine permissions: previews, scratch disk and longer runs, image builds with another team's files, reference repos\n- plan revisions that need your approval\n- questions it has a recommendation for\n\nIt still asks you for pushes and pull requests, another Docker daemon, provisioning roles and anything hard to undo.\n\nEach decision goes on the list below: y marks it OK, x undoes it.\nSpace turns it {} (like `devagentics task leader-approves <task> {}`).",
            if on { "on" } else { "off" },
            if on { "off" } else { "on" },
            if on { "off" } else { "on" },
        ),
        false,
    )
    .toned(vec![
        (format!("{pill}  "), tone),
        (
            format!("{:<16}", "Leader approves"),
            if on { Tone::Strong } else { Tone::Muted },
        ),
        (status, Tone::Muted),
    ])
    .with_tail("space")
}

/// A decision the leader made in the user's place, to check.
fn approval_row(approval: &crate::approvals::Approval) -> Entry {
    let evidence = if approval.evidence.is_empty() {
        String::new()
    } else {
        format!("\nWhat it looked at: {}", approval.evidence.join(", "))
    };
    let reason = if approval.reason.is_empty() {
        String::new()
    } else {
        format!("\nWhy: {}", approval.reason)
    };
    let undo = match approval.kind {
        crate::approvals::Kind::Slice => {
            "the slice is reverted, with the slices that started on it, and done again"
        }
        crate::approvals::Kind::Permission => {
            "a preview stops, a runner change goes back, anything else the leader takes back"
        }
        _ => "it goes back to the leader with your words",
    };
    Entry::text(
        format!("approval:{}", approval.id),
        String::new(),
        format!(
            "{} {} · {}\n\nThe leader decided: {}{reason}{evidence}\nAt {}\n\ny: OK, it leaves the list\nx: Undo ({undo}), with your words for the leader if you like",
            approval.id,
            approval.kind.label(),
            approval.title,
            approval.decision,
            crate::watch::clock(approval.at),
        ),
        true,
    )
    .toned(vec![
        (format!("{:<11}", approval.kind.label()), Tone::Mark),
        (approval.title.clone(), Tone::Plain),
        (format!("  → {}", approval.decision), Tone::Muted),
    ])
    .with_tail("y ok · x undo")
}

/// The Codex team switch under LEADER ACCOUNTS: in a reviewed task Codex
/// leads and writes only with it on (`devagentics task codex-team`).
fn codex_team_entry(on: bool) -> Entry {
    let (pill, tone) = switch_pill(on);
    let status = if on {
        "on · leader and writers may run on Codex"
    } else {
        "off · Codex may not lead or write here"
    };
    Entry::text(
        "codex-team".into(),
        String::new(),
        format!(
            "The Codex team is {}: {}\nCodex cannot turn its shell off. A worker's writes stay in its snapshot and nothing has network, but its shell can read host files.\nThe leader moves to Codex only when a Codex account is on for the leader and the leader restarts.\nSpace turns it {} (like `devagentics task codex-team <task> {}`).",
            if on { "on" } else { "off" },
            if on {
                "Codex accounts may lead this task and run its writers; Codex reviewers are on too."
            } else {
                "Codex accounts may not lead this task or run its writers, so none is listed above."
            },
            if on { "off" } else { "on" },
            if on { "off" } else { "on" },
        ),
        false,
    )
    .toned(vec![
        (format!("{pill}  "), tone),
        (
            format!("{:<13}", "Codex team"),
            if on { Tone::Strong } else { Tone::Muted },
        ),
        (status.to_string(), Tone::Muted),
    ])
    .with_tail("space: switch")
}

/// A group's card under ACCOUNTS (`LEADER ACCOUNTS`, `SENIOR ACCOUNTS`):
/// each account's switch for that group; the floor's also has OpenCode's.
/// The leader's lists the accounts that can lead this task.
fn group_account_entries(board: &Board, group: Group) -> Vec<Entry> {
    let name = group.name();
    let title = match group {
        Group::Cto => "LEADER ACCOUNTS".to_string(),
        _ => format!("{} ACCOUNTS", name.to_uppercase()),
    };
    let words = crate::accounts::group_words(group);
    let mut entries = vec![
        Entry::gap(&format!("accounts-{name}")),
        Entry::section(&title, None),
    ];
    // A program on its own switches (OpenCode) is offered to the floor only,
    // through those, below.
    // Codex is offered to lead a reviewed task even before its Codex team is
    // on: the row says what turning it on takes, where the user looks.
    let needs_codex_team = |switch: &crate::board::AccountSwitch| {
        group == Group::Cto
            && board.reviewed
            && !switch.can_lead
            && switch.kind == crate::providers::Kind::Codex
    };
    for switch in board.switches.iter().filter(|switch| {
        !switch.kind.provider().own_switches()
            && (group != Group::Cto || switch.can_lead || needs_codex_team(switch))
    }) {
        if needs_codex_team(switch) {
            entries.push(codex_needs_team_entry(&switch.name));
            continue;
        }
        let group_on = switch.group_on(group);
        let (pill, tone) = switch_pill(group_on && switch.enabled);
        let status = match (group_on, switch.enabled) {
            (true, true) => "on",
            (true, false) => "on · off in ACCOUNTS above",
            (false, _) => "off",
        };
        let model = model_label(board, group, &switch.name);
        entries.push(
            Entry::text(
                format!("group:{name}:{}", switch.name),
                String::new(),
                format!(
                    "{} is {status} for {words} of this task: {}\nModel: {model}{}.\nSpace turns it {}; Enter chooses the model.",
                    switch.name,
                    match (group, group_on && switch.enabled) {
                        (Group::Cto, true) => "the leader may lead on it.",
                        (Group::Cto, false) => "the leader never leads on it; turned off while it leads there, it moves once its turn is over.",
                        (_, true) => "new agents of the group may start on it.",
                        (_, false) => "no new agent of the group starts on it; agents already on it keep running.",
                    },
                    if model.ends_with('*') {
                        " (* the default: none picked for this task)"
                    } else {
                        ""
                    },
                    if group_on { "off" } else { "on" }
                ),
                false,
            )
            .toned(vec![
                (format!("{pill}  "), tone),
                (
                    format!("{:<13}", switch.name),
                    if group_on && switch.enabled {
                        Tone::Strong
                    } else {
                        Tone::Muted
                    },
                ),
                (format!("{status} · {model}"), Tone::Muted),
            ])
            .with_tail("enter: model"),
        );
    }
    if group == Group::Cto
        && board.reviewed
        && board
            .switches
            .iter()
            .any(|switch| switch.kind == crate::providers::Kind::Codex)
    {
        entries.push(codex_team_entry(board.codex_team));
    }
    if group == Group::Floor {
        let floor = &board.opencode.floor;
        let model = match (
            group_model(board, group, &board.opencode.account),
            floor.model.as_deref(),
        ) {
            (Some(picked), _) => picked.to_string(),
            (None, Some(menu)) => format!("{menu}*"),
            (None, None) => "no model chosen".to_string(),
        };
        let status = match (floor.enabled, board.opencode.enabled) {
            (true, true) => format!("on · {model}"),
            (true, false) => format!("on · off in ACCOUNTS above · {model}"),
            (false, _) => format!("off · {model}"),
        };
        entries.push(
            opencode_entry(
                "floor",
                floor.enabled && board.opencode.enabled,
                floor.enabled,
                &status,
                "OpenCode for the floor (every task, as in the devws menu)",
            )
            .with_tail("enter: model"),
        );
    }
    entries
}

/// The model `group`'s agents start with on `account`: the one picked on the
/// board, else the defaults (each role's, or the program's own), each marked
/// `*`.
pub fn model_label(board: &Board, group: Group, account: &str) -> String {
    if let Some(picked) = group_model(board, group, account) {
        return picked.to_string();
    }
    let defaults = default_models(board, group, account);
    if defaults.is_empty() {
        return "program default*".to_string();
    }
    defaults
        .iter()
        .map(|model| format!("{model}*"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// What `group`'s agents start with on `account` when nothing is picked.
pub fn default_models<'a>(board: &'a Board, group: Group, account: &str) -> &'a [String] {
    board
        .default_models
        .get(&group)
        .and_then(|accounts| accounts.get(account))
        .map_or(&[], Vec::as_slice)
}

/// The model the user picked on the board for `group`'s agents on `account`.
pub fn group_model<'a>(board: &'a Board, group: Group, account: &str) -> Option<&'a str> {
    board
        .group_models
        .get(&group)
        .and_then(|models| models.get(account))
        .map(String::as_str)
}

fn member_label(mark: &str, name: &str, program: &str) -> Vec<(String, Tone)> {
    vec![
        (format!("{mark}  "), Tone::Muted),
        (format!("{name:<16} "), Tone::Strong),
        (program.to_string(), Tone::Muted),
    ]
}

/// An agent's row, with its full details for Enter and its pane for `o`/`v`.
fn agent_entry(board: &Board, role: &RoleRow, agent: &AgentRow, label: String) -> Entry {
    let id = format!("agent:{}", agent.id);
    let detail = format!(
        "{}\nGroup: {} · {}\nPermission ceiling: {}\nPane activity: {}\nCurrent: {}\nNext: {}",
        board
            .details
            .get(&id)
            .cloned()
            .unwrap_or_else(|| agent.id.clone()),
        role.group.label(),
        agent.program,
        role.permissions,
        state_word(agent.state),
        agent.now.as_deref().unwrap_or("No delivered order"),
        agent.next.join("\n")
    );
    Entry {
        id,
        label,
        detail,
        pane: (agent.state != PaneState::Gone).then(|| agent.pane.clone()),
        attention: matches!(agent.state, PaneState::Waiting | PaneState::Gone),
        kind: Kind::Row,
        tail: String::new(),
        parts: Vec::new(),
        seen: Seen::New,
    }
}

/// A pane's state as the row's right edge shows it.
fn state_mark(state: PaneState) -> &'static str {
    match state {
        PaneState::Working => "⠋ working",
        PaneState::Waiting => "● needs you",
        PaneState::Done => "✓ done",
        PaneState::Idle => "· idle",
        PaneState::Gone => "✕ gone",
    }
}

/// `×3` for a step that took three attempts; nothing for one.
fn attempts(step: &StepRow) -> String {
    if step.attempts > 1 {
        format!("×{}", step.attempts)
    } else {
        String::new()
    }
}

/// The USAGE card: a row per agent with its tokens in and out and its cost,
/// then the team's total. The cache, far larger and rarely acted on, stays in
/// each row's details and in the Usage view.
fn usage_card(board: &Board, entries: &mut Vec<Entry>) {
    if board.usage.is_empty() {
        return;
    }
    let name_width = board
        .usage
        .iter()
        .map(|(name, _)| name.chars().count())
        .max()
        .unwrap_or(0)
        .max("team".len())
        + 2;
    let row = |id: String, name: &str, usage: &Usage, tone: Tone| {
        let detail = format!(
            "{name}\nInput: {}\nOutput: {}\nCache: {}\nCost: {} at API prices",
            human(usage.input),
            human(usage.output),
            human(usage.cache),
            dollars(usage)
        );
        Entry::text(id, String::new(), detail, false)
            .toned(vec![
                (format!("{name:<name_width$}"), tone),
                (
                    format!(
                        "{:>6} in  {:>6} out",
                        human(usage.input),
                        human(usage.output)
                    ),
                    tone,
                ),
            ])
            .with_tail(dollars(usage))
    };
    entries.push(Entry::gap("usage"));
    entries.push(Entry::section("USAGE", None).with_tail("cost at API prices"));
    for (name, usage) in &board.usage {
        entries.push(row(format!("usage:{name}"), name, usage, Tone::Plain));
    }
    if board.usage.len() > 1 {
        let total = crate::board_usage::total(&board.usage);
        entries.push(row("usage:team".into(), "team", &total, Tone::Strong));
    }
}

/// An agent's second line: its current step, the steps it got accepted and
/// its retries; none when there is nothing to say.
fn agent_note(agent: &AgentRow) -> Option<Entry> {
    let mut counts = Vec::new();
    if agent.accepted > 0 {
        counts.push(format!("{} accepted", agent.accepted));
    }
    if agent.retries > 0 {
        counts.push(format!(
            "{} retr{}",
            agent.retries,
            if agent.retries == 1 { "y" } else { "ies" }
        ));
    }
    let of = format!("agent:{}", agent.id);
    let counts = counts.join(" · ");
    match &agent.now {
        Some(now) => Some(Entry::note(&of, &format!("└ now {now}")).with_tail(counts)),
        // Nothing at work: the counts on the left, where the step would be,
        // not alone at the far edge.
        None if !counts.is_empty() => Some(Entry::note(&of, &format!("└ {counts}"))),
        None => None,
    }
}

/// A leader call held for your approval: its id, tool and effect, then the
/// exact arguments, since you approve that one call and nothing else.
fn permission_entry(permission: &PermissionRow) -> Entry {
    let call = format!(
        "{} {} · {} · {}",
        permission.id,
        permission.tool,
        permission.effect.name(),
        permission.arguments
    );
    let detail = format!(
        "Permission {} waits for your approval.\nTool: {}\nEffect: {}\nArguments: {}\n\nThe approval covers this exact call only. Answer the leader in its pane.",
        permission.id,
        permission.tool,
        permission.effect.name(),
        permission.arguments
    );
    Entry::text(
        format!("permission:{}", permission.id),
        String::new(),
        detail,
        true,
    )
    .toned(vec![("⚠ ".into(), Tone::Mark), (call, Tone::Plain)])
}

/// What Enter on the leader's row shows: how it runs, what it may do, where
/// the task stands and which of its calls wait for you.
/// `codex on · claude off`, or how to see them when devws listed none.
fn account_summary(board: &Board) -> String {
    if board.switches.is_empty() {
        return "none registered in devws".into();
    }
    board
        .switches
        .iter()
        .map(|switch| {
            format!(
                "{} {}",
                switch.name,
                if switch.enabled { "on" } else { "off" }
            )
        })
        .collect::<Vec<_>>()
        .join(" · ")
        + " (switch them in the ACCOUNTS card)"
}

fn leader_detail(board: &Board) -> String {
    let pane = match (&board.leader_pane, board.leader_state) {
        (Some(pane), Some(state)) => format!("{pane} · {}", state_word(state)),
        (Some(pane), None) => pane.clone(),
        (None, _) => "none".into(),
    };
    let yes_no = |value: bool| if value { "yes" } else { "no" };
    let mut text = format!(
        "The leader: {}\nYou talk to it in its pane.\n\nPane: {pane}\nPermissions: {}\nFallback: {}\nAccounts: {}\nPlan approved: {}\nPaused: {}\nPending permissions: ",
        board.leader,
        board.leader_permissions,
        board.leader_fallback.as_deref().unwrap_or("none"),
        account_summary(board),
        yes_no(board.approved),
        yes_no(board.paused),
    );
    if board.permissions.is_empty() {
        text.push_str("none");
    } else {
        text.push_str(&board.permissions.len().to_string());
        for permission in &board.permissions {
            text.push_str(&format!(
                "\n  {} {} · {} · {}",
                permission.id,
                permission.tool,
                permission.effect.name(),
                permission.arguments
            ));
        }
    }
    if let Some(workflow) = board.details.get("workflow") {
        text.push_str("\n\nReviewed execution, readiness and measurements:\n");
        text.push_str(workflow);
    }
    text
}

/// The revision only you may approve: its details are what it changes, from
/// devAgentics, not the leader's words.
fn approval_entry(approval: &crate::board::Approval) -> Entry {
    let label = format!(
        "revision {} waits for your yes or no ({} changes)",
        approval.revision,
        approval.changes.len()
    );
    let mut detail = format!(
        "Revision {} needs you: {}.\n\nWhat it changes:\n",
        approval.revision, approval.why
    );
    for change in &approval.changes {
        detail.push_str(&format!("- {change}\n"));
    }
    detail.push_str(
        "\ny: yes, approve it\nx: no, with your words for the leader if you like\nAsk the leader in its pane anything you need explained.",
    );
    // Its own prefix: `approval:<id>` is a decision the leader made, and
    // `y` there means OK, which a revision number does not name.
    Entry::text(
        format!("revision:{}", approval.revision),
        String::new(),
        detail,
        true,
    )
    .toned(vec![("◆ ".into(), Tone::Mark), (label, Tone::Plain)])
}

/// An agent's open question, `q9 executor-1 → tester: text`, as a row: who
/// asks whom, and the question laid out in paragraphs.
fn question_entry(question: &str) -> Entry {
    let (head, text) = question.split_once(": ").unwrap_or(("", question));
    let mut words = head.split_whitespace();
    let id = words.next().unwrap_or(question).to_string();
    let from = words.next().unwrap_or("").to_string();
    let to = words.nth(1).unwrap_or("").to_string();
    let detail = format!(
        "{from} asks {} ({id}). The leader answers it; nothing is needed from you.\n\n{}",
        if to == crate::state::LEADER {
            "the leader".to_string()
        } else {
            to.clone()
        },
        paragraphs(text)
    );
    Entry::text(format!("question:{id}"), String::new(), detail, false).toned(vec![
        ("? ".into(), Tone::Mark),
        (format!("{from} → {to}: "), Tone::Muted),
        (text.to_string(), Tone::Plain),
    ])
}

/// How long ago `at` was, in words: "12 min ago".
fn ago(at: u64) -> String {
    let seconds = crate::log::now().saturating_sub(at);
    match seconds {
        0..60 => "just now".to_string(),
        60..3600 => format!("{} min ago", seconds / 60),
        3600..86400 => format!("{} h ago", seconds / 3600),
        _ => format!("{} days ago", seconds / 86400),
    }
}

/// At most `most` characters, with "…" when cut.
fn cut_text(text: &str, most: usize) -> String {
    match text.char_indices().nth(most) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_string(),
    }
}

/// A long message split where it lists things: before `(A)`, `(B)`, `(1)`…
/// and before "My proposal", so each point reads on its own.
pub fn paragraphs(text: &str) -> String {
    let mut out = String::new();
    let characters: Vec<char> = text.chars().collect();
    let mut index = 0;
    while index < characters.len() {
        let rest: String = characters[index..].iter().take(12).collect();
        let marker = characters[index] == '('
            && characters.get(index + 2) == Some(&')')
            && characters
                .get(index + 1)
                .is_some_and(|mark| mark.is_ascii_uppercase() || mark.is_ascii_digit());
        if (marker || rest.starts_with("My proposal")) && !out.trim_end().is_empty() {
            while out.ends_with(' ') {
                out.pop();
            }
            out.push_str("\n\n");
        }
        out.push(characters[index]);
        index += 1;
    }
    out
}

/// A designer's references waiting for you: where to see them, and what
/// each one is.
fn references_entry(row: &crate::board::ReferencesRow, page: Option<&str>) -> Entry {
    let label = format!(
        "{} TO APPROVE · {}",
        crate::references::images(row.items.len()).to_uppercase(),
        row.step
    );
    let made_by = if row.agent == crate::state::LEADER {
        "The team"
    } else {
        row.agent.as_str()
    };
    let mut detail = format!(
        "{made_by} made {} for {}. Nothing is planned until you approve them.\n\nEnter: see them here, one by one, and approve or reject each.\nIn the browser, with a comment on each: {}review/{}\n\n",
        crate::references::images(row.items.len()),
        row.step,
        page.unwrap_or(""),
        row.step,
    );
    for item in &row.items {
        let what = if item.is_image {
            "image"
        } else {
            "HTML mockup"
        };
        detail.push_str(&format!("- {} ({what}): {}\n", item.id, item.note));
    }
    detail.push_str("\ny: copy the browser link · i: every image, to look at");
    Entry::text(
        format!("references:{}", row.step),
        String::new(),
        detail,
        true,
    )
    .toned(vec![
        ("▣ ".into(), Tone::Mark),
        (label, Tone::Link),
        ("  ▸ Enter: see them".into(), Tone::Muted),
    ])
}

/// A slice waiting for the user: to start, their answers in the leader's
/// pane, or its check card.
fn slice_entry(card: &crate::slices::Card) -> Entry {
    use crate::slices::CardKind;
    let list = |title: &str, lines: &[String]| {
        if lines.is_empty() {
            String::new()
        } else {
            format!(
                "\n{title}\n{}\n",
                lines
                    .iter()
                    .map(|line| format!("- {line}"))
                    .collect::<Vec<_>>()
                    .join("\n")
            )
        }
    };
    let card_text = format!(
        "{}{}{}{}{}",
        list("Open", &card.open),
        list("Do", &card.steps),
        list("Expect", &card.expect),
        list("The leader assumed (look at these)", &card.assumed),
        list("Not verified by the checks", &card.unverified),
    );
    let (label, hint, detail) = match card.kind {
        CardKind::Start => (
            format!("slice {} is next: {}", card.id, card.title),
            "  ▸ Enter: start it",
            format!(
                "Slice {} · {}\n\nHow do you want to start it?\n- Grill me: the leader asks its questions first, in its pane\n- Add a note: a comment is enough\n- Go: the leader goes on its recommendations, listed on the check card\n\nWhen it is done you will check:{card_text}\nEnter: choose · or `devagentics slice start <task> {} --grill | --note \"…\" | --go`",
                card.id, card.title, card.id
            ),
        ),
        CardKind::Questions(open) => (
            format!(
                "the leader is grilling you on slice {}: {open} questions",
                card.id
            ),
            "  ▸ answer in the leader's pane",
            format!(
                "Slice {} · {}\n\nYou asked to be grilled: {open} of the leader's questions wait for your answer in its pane. The slice starts once all are answered.",
                card.id, card.title
            ),
        ),
        CardKind::Check => (
            format!("check slice {}: {}", card.id, card.title),
            "  ▸ Enter: Yes, Change or No",
            format!(
                "Slice {} · {}\n\nIts work passed its checks. Check it yourself, in five minutes:{card_text}\nYes: what builds on it may start · Change: your note becomes a small follow-up slice · No: it is reverted and starts again\nEnter: answer · or `devagentics slice verdict <task> {} yes|change|no [--note \"…\"]`",
                card.id, card.title, card.id
            ),
        ),
    };
    Entry::text(format!("slice:{}", card.id), String::new(), detail, true).toned(vec![
        ("◆ ".into(), Tone::Mark),
        (label, Tone::Link),
        (hint.into(), Tone::Muted),
    ])
}

fn previews_entry(row: &crate::board::PreviewsRow, page: Option<&str>) -> Entry {
    let mut detail = format!(
        "{} captured {} of {} ({}). Nothing waits on you: look, and add notes where something looks wrong.\n\n{}\n\nEnter: see them here, one by one, with a note on each.\nIn the browser: {}previews/{}\n\n",
        row.agent,
        crate::references::images(row.items.len()),
        row.step,
        ago(row.captured_at),
        row.summary,
        page.unwrap_or(""),
        row.id,
    );
    for item in &row.items {
        detail.push_str(&format!("- {}: {}\n", item.id, item.note));
    }
    let notes = match row.notes_sent {
        0 => String::new(),
        _ => " · notes sent".to_string(),
    };
    Entry::text(format!("previews:{}", row.id), String::new(), detail, false).toned(vec![
        ("◆ ".into(), Tone::Mark),
        (format!("{} · {}", row.id, row.step), Tone::Link),
        (
            format!(
                " · {} · {}{notes}",
                crate::references::images(row.items.len()),
                ago(row.captured_at)
            ),
            Tone::Muted,
        ),
        ("  ▸ Enter: see them".into(), Tone::Muted),
    ])
}

/// The Overview: only what needs looking at, as sections the selection moves
/// through: what needs you, the team (the leader first), the queue's size and
/// the steps done, newest first. A section with nothing in it is left out.
fn overview(board: &Board, problem: Option<&str>) -> Vec<Entry> {
    let mut needs_you = Vec::new();
    if let Some(problem) = problem {
        needs_you.push(Entry::text(
            "dispatcher".into(),
            format!("✕ Dispatcher: {problem}"),
            problem.into(),
            true,
        ));
    }
    // A slice to start or check holds the team's next work.
    needs_you.extend(board.slices.iter().map(slice_entry));
    // Images to approve come first: nothing is planned until they are answered.
    needs_you.extend(
        board
            .references
            .iter()
            .map(|row| references_entry(row, board.references_page.as_deref())),
    );
    if let Some(question) = &board.leader_question {
        let first = question.lines().next().unwrap_or(question);
        let label = format!("leader asks: {first}");
        needs_you.push(
            Entry::text("leader-asks".into(), String::new(), question.clone(), true)
                .toned(vec![("● ".into(), Tone::Mark), (label, Tone::Plain)]),
        );
    }
    if let Some(approval) = &board.approval {
        needs_you.push(approval_entry(approval));
    }
    needs_you.extend(board.permissions.iter().map(permission_entry));
    let agents = board
        .roles
        .iter()
        .flat_map(|role| role.agents.iter().map(move |agent| (role, agent)));
    for (role, agent) in agents.clone() {
        if matches!(agent.state, PaneState::Waiting | PaneState::Gone) {
            let mut entry = agent_entry(board, role, agent, format!("● {}", agent.id));
            entry.id = format!("attention:{}", agent.id);
            needs_you.push(entry.with_tail(state_mark(agent.state)));
        }
    }

    let mut entries = Vec::new();
    if !needs_you.is_empty() {
        entries.push(Entry::section("NEEDS YOU", Some(needs_you.len())));
        entries.append(&mut needs_you);
    }
    entries.push(Entry::section(
        "LEADER APPROVES",
        (!board.approvals.is_empty()).then_some(board.approvals.len()),
    ));
    entries.push(leader_approves_entry(
        board.leader_approves,
        board.approvals.len(),
    ));
    entries.extend(board.approvals.iter().map(approval_row));
    if let Some(reason) = &board.host_busy {
        entries.push(Entry::section("HOST", None));
        entries.push(Entry::text(
            "host".into(),
            "● this machine is busy: new agents wait".into(),
            reason.clone(),
            true,
        ));
    }
    entries.extend(slice_map_entries(board));
    entries.extend(building_entries(board));
    if !board.previews.is_empty() {
        entries.push(Entry::section("PREVIEWS", Some(board.previews.len())));
        entries.extend(
            board
                .previews
                .iter()
                .map(|row| previews_entry(row, board.references_page.as_deref())),
        );
    }
    if let Some(page) = &board.references_page {
        entries.push(Entry::section("DEVWS PAGE", None));
        let images = match board.given_references {
            0 => "no images of yours yet".to_string(),
            1 => "1 image of yours".to_string(),
            count => format!("{count} images of yours"),
        };
        entries.push(
            Entry::text(
                "references-page".into(),
                String::new(),
                format!("This team's page: {page}\n\nThe team and what each agent does, the images waiting for your approval, and your own reference images: drop or paste examples of what you like there, with a note on each, for the leader and the designers. It answers only your own user on this machine; over SSH, forward its port: ssh -N -L 13100:127.0.0.1:13100 <host>.\n\ny: copy the link · i: every image, to look at here\nWithout a browser: devagentics references give <task> <image> --note \"…\""),
                false,
            )
            .toned(vec![
                ("◆ ".into(), Tone::Mark),
                (page.clone(), Tone::Link),
                (format!(" · {images} · y: copy link · i: images"), Tone::Muted),
            ]),
        );
    }
    if let Some(preview) = &board.preview {
        entries.push(Entry::section("PREVIEW", None));
        entries.push(Entry::text(
            "preview".into(),
            format!("◆ {preview}"),
            format!("The app the team started for you to look at: {preview}. Open it in your browser; it listens on this machine only (127.0.0.1)."),
            false,
        ));
    }

    // The CTO (the leader, and any agent of its group), then the seniors and
    // the floor, each a card of its own. What they cost is in the USAGE card.
    for group in [Group::Cto, Group::Senior, Group::Floor] {
        let members: Vec<_> = agents
            .clone()
            .filter(|(role, _)| role.group == group)
            .collect();
        if group != Group::Cto && members.is_empty() {
            continue;
        }
        entries.push(Entry::gap(group.name()));
        let name = group.workspace().to_uppercase();
        let count = (group != Group::Cto).then_some(members.len());
        entries.push(Entry::section(&name, count));
        if group == Group::Cto {
            let mut leader =
                Entry::text("leader".into(), String::new(), leader_detail(board), false)
                    .toned(member_label("L", "leader", &board.leader));
            leader.pane = board.leader_pane.clone();
            entries.push(leader.with_tail(board.leader_state.map_or("", state_mark)));
        }
        for (role, agent) in members {
            let number = agent
                .number
                .map_or_else(|| " ".to_string(), |number| number.to_string());
            let program = match &agent.lane {
                Some(lane) => format!("{} · {lane}", agent.program),
                None => agent.program.clone(),
            };
            let row = agent_entry(board, role, agent, String::new())
                .toned(member_label(&number, &agent.id, &program));
            entries.push(row.with_tail(state_mark(agent.state)));
            if let Some(note) = agent_note(agent) {
                entries.push(note);
            }
        }
        // What the leader is reviewing follows the leader: its work, not yours.
        if group == Group::Cto && !board.leader_review.is_empty() {
            entries.push(Entry::gap("leader-review"));
            entries.push(Entry::section(
                "LEADER REVIEWING",
                Some(board.leader_review.len()),
            ));
            for step in &board.leader_review {
                entries.push(step_entry(board, step));
            }
        }
        // An agent's question is the leader's to answer, not the user's:
        // under the leader, out of NEEDS YOU.
        if group == Group::Cto && !board.questions.is_empty() {
            entries.push(Entry::gap("questions"));
            entries.push(Entry::section(
                "QUESTIONS FOR THE LEADER",
                Some(board.questions.len()),
            ));
            for question in &board.questions {
                entries.push(question_entry(question));
            }
        }
        // What the leader left: still its work, so out of NEEDS YOU; a
        // message from its details reminds the leader.
        if group == Group::Cto && !board.stale_review.is_empty() {
            entries.push(Entry::gap("leader-backlog"));
            entries.push(Entry::section(
                "LEADER BACKLOG",
                Some(board.stale_review.len()),
            ));
            for review in &board.stale_review {
                entries.push(stale_entry(board, review));
            }
        }
        if group == Group::Cto {
            entries.extend(account_entries(board));
        }
    }
    if !board.queue.is_empty() {
        entries.push(Entry::gap("queue"));
        entries.push(Entry::section("QUEUE", Some(board.queue.len())));
        for order in &board.queue {
            entries.push(
                Entry::text(
                    format!("queue:{}", order.id),
                    String::new(),
                    order.label.clone(),
                    false,
                )
                .toned(vec![
                    ("⋯ ".into(), Tone::Muted),
                    (order.label.clone(), Tone::Plain),
                ]),
            );
        }
    }
    usage_card(board, &mut entries);
    if !board.done_specs.is_empty() {
        let steps: usize = board.done_specs.iter().map(|spec| spec.steps.len()).sum();
        entries.push(Entry::gap("done"));
        entries.push(
            Entry::section(DONE, Some(board.done_specs.len())).with_tail(format!(
                "{} · newest first",
                counted(steps, "step", "steps")
            )),
        );
        entries.extend(board.done_specs.iter().map(spec_entry));
    }
    entries
}

/// `1 step`, `7 steps`.
fn counted(count: usize, one: &str, many: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { many })
}

/// A finished spec, as finished work is read: one row for all its steps, by
/// its version, ending with how many there were and their retries. Enter
/// lists them as `1.78.1`, `1.78.2`…, with the leader's names.
fn spec_entry(spec: &SpecRow) -> Entry {
    let mut tail = counted(spec.steps.len(), "step", "steps");
    let retries = spec.retries() as usize;
    if retries > 0 {
        tail.push_str(&format!(" · {}", counted(retries, "retry", "retries")));
    }
    // The leader's own names stay in the details, where they are looked up.
    let named = |version: &str, name: &str| {
        if version == name {
            String::new()
        } else {
            format!(" ({name})")
        }
    };
    let mut detail = format!(
        "{} {}{}\nDone: {tail}\n",
        spec.version,
        spec.title,
        named(&spec.version, &spec.id)
    );
    for (place, step) in spec.steps.iter().enumerate() {
        let version = crate::specs::step_version(&spec.version, place + 1);
        detail.push_str(&format!("\n✓ {version}  {}", step.title));
        let retried = attempts(step);
        if !retried.is_empty() {
            detail.push_str(&format!(" {retried}"));
        }
        detail.push_str(&named(&version, &step.id));
    }
    Entry::text(
        format!("spec:{}", spec.id),
        String::new(),
        detail.trim_end().to_string(),
        false,
    )
    .toned(vec![
        ("✓ ".into(), Tone::Mark),
        (format!("{}  ", spec.version), Tone::Muted),
        (spec.title.clone(), Tone::Plain),
    ])
    .with_tail(tail)
}

/// The one Overview card that scrolls, within its fixed height.
const DONE: &str = "DONE";

/// The most rows DONE shows; it scrolls through the rest.
pub const DONE_ROWS: usize = 15;

pub fn entries(
    board: &Board,
    view: View,
    expanded: bool,
    log: &[String],
    problem: Option<&str>,
) -> Vec<Entry> {
    if view == View::Overview {
        return overview(board, problem);
    }
    let mut entries = Vec::new();
    if view == View::Agents {
        for role in &board.roles {
            for agent in &role.agents {
                let number = agent
                    .number
                    .map_or_else(String::new, |number| format!("{number} "));
                let label = format!(
                    "{number}● {} · {}{} · [{}]",
                    agent.id,
                    state_word(agent.state),
                    agent
                        .now
                        .as_ref()
                        .map_or_else(String::new, |now| format!(" · {now}")),
                    role.group.workspace()
                );
                entries.push(agent_entry(board, role, agent, label));
            }
            if view == View::Agents && expanded && role.agents.is_empty() {
                let label = format!("{} · not running · {}", role.name, role.program);
                entries.push(Entry::text(
                    format!("role:{}", role.name),
                    label.clone(),
                    format!(
                        "{label}\n{}\nPermissions: {}\n{}",
                        role.group.label(),
                        role.permissions,
                        role.description.as_deref().unwrap_or("")
                    ),
                    false,
                ));
            }
        }
    }
    if view == View::Plan {
        entries.extend(plan_entries(board));
    }
    if view == View::Steps {
        entries.extend(steps_entries(board, expanded));
    }
    if view == View::Activity {
        entries.extend(log.iter().enumerate().rev().map(|(index, line)| {
            let text = crate::watch::format_line(line);
            let detail = serde_json::from_str::<serde_json::Value>(line)
                .ok()
                .and_then(|entry| {
                    entry
                        .get("text")
                        .and_then(|text| text.as_str())
                        .map(str::to_string)
                })
                .map_or_else(|| line.clone(), |full| format!("{text}\n\n{full}"));
            Entry::text(format!("event:{index}"), text, detail, false)
        }));
    }
    if view == View::Usage {
        entries.extend(team_history_entries(board));
        let mut ids: Vec<String> = if board.accounts.is_empty() {
            vec!["account:none".into()]
        } else {
            board
                .accounts
                .iter()
                .map(|account| format!("account:{}", account.name))
                .collect()
        };
        if board.usage.is_empty() {
            ids.push("usage:none".into());
        } else {
            ids.extend(board.usage.iter().map(|(name, _)| format!("usage:{name}")));
            if board.usage.len() > 1 {
                ids.push("usage:team".into());
            }
            ids.push("usage:pricing-note".into());
        }
        for (id, line) in ids
            .into_iter()
            .zip(account_lines(board).into_iter().chain(usage_lines(board)))
        {
            let text = line.to_string();
            entries.push(Entry::text(id, text.clone(), text, false));
        }
    }
    entries
}

/// The PROGRESS line's words: items done, helpers, the slices checked when
/// the plan has slices, and the phase.
fn progress_summary(board: &Board) -> String {
    let Progress {
        done,
        total,
        helpers,
    } = board.progress;
    let percent = (done * 100).checked_div(total).unwrap_or(0);
    let helpers = if helpers > 0 {
        format!(" · +{helpers} helper steps")
    } else {
        String::new()
    };
    let slices = slice_count(board)
        .map(|(checked, all)| format!(" · slices {checked}/{all} checked"))
        .unwrap_or_default();
    format!(
        " {done}/{total} · {percent}%{helpers}{slices} · {}",
        board.phase
    )
}

/// The slices checked, and all of them; None when the plan has no slices.
fn slice_count(board: &Board) -> Option<(usize, usize)> {
    let statuses: Vec<&crate::slices::Status> = board
        .plan
        .iter()
        .filter_map(|part| part.slice.as_ref().map(|slice| &slice.status))
        .collect();
    if statuses.is_empty() {
        return None;
    }
    let checked = statuses.iter().filter(|status| status.is_checked()).count();
    Some((checked, statuses.len()))
}

/// The SLICES card: the slice map, one row per slice in plan order.
fn slice_map_entries(board: &Board) -> Vec<Entry> {
    let Some((checked, all)) = slice_count(board) else {
        return Vec::new();
    };
    let mut entries = vec![Entry::section(
        &format!("SLICES · {checked} of {all} checked"),
        None,
    )];
    for part in &board.plan {
        let Some(slice) = &part.slice else { continue };
        entries.push(Entry::text(
            format!("slice-map:{}", part.id),
            format!(
                "{} {}  {} · {}",
                slice.status.mark(),
                part.id,
                part.title,
                slice.status.label()
            ),
            slice_detail(part, slice),
            false,
        ));
    }
    entries
}

fn percent(value: Option<u32>) -> String {
    value.map_or_else(|| "—".to_string(), |value| format!("{value}%"))
}

/// A prepaid account has no limits: what it has left. Zen has no balance
/// API: the balance is the one the user entered (the opencode module's credit.sh).
fn credit_left(credit: &crate::devws::Credit) -> String {
    format!(
        "${:.2} left of ${:.2} (estimated)",
        credit.left(),
        credit.balance
    )
}

fn account_lines(board: &Board) -> Vec<Line<'static>> {
    if board.accounts.is_empty() {
        return vec![Line::styled("No agent is running.", DIM)];
    }
    board
        .accounts
        .iter()
        .map(|account| {
            Line::from(vec![
                Span::styled(format!("{:<14}", account.name), BOLD),
                Span::raw(match &account.credit {
                    Some(credit) => credit_left(credit),
                    None => format!(
                        "5 h {:<5} week {}",
                        percent(account.five_hour),
                        percent(account.week)
                    ),
                }),
            ])
        })
        .collect()
}

/// 980, 12k, 1.2M.
fn human(count: u64) -> String {
    match count {
        0..1_000 => count.to_string(),
        1_000..1_000_000 => format!("{}k", count / 1_000),
        _ => format!("{:.1}M", count as f64 / 1_000_000.0),
    }
}

fn dollars(usage: &Usage) -> String {
    money(usage.cost, usage.unpriced)
}

fn usage_line(name: &str, usage: &Usage, name_width: usize, style: Style) -> Line<'static> {
    Line::from(vec![
        Span::styled(format!("{name:<name_width$}"), style),
        Span::raw(format!(
            "in {:<6} out {:<6} cache {:<6} {}",
            human(usage.input),
            human(usage.output),
            human(usage.cache),
            dollars(usage)
        )),
    ])
}

/// $1.23 below $10, then whole dollars; `+` when a model had no price.
fn money(cost: f64, unpriced: bool) -> String {
    let sign = if unpriced { "+" } else { "" };
    if cost < 10.0 {
        format!("${cost:.2}{sign}")
    } else {
        format!("${cost:.0}{sign}")
    }
}

/// TEAM USAGE: the team's whole use from every log, the workers' too, by
/// period: in all, per agent (most used first) and per model. Nothing until
/// devws has answered.
fn team_history_entries(board: &Board) -> Vec<Entry> {
    use crate::board_usage::PERIODS;
    let Some(history) = &board.team_history else {
        return Vec::new();
    };
    let mut entries = vec![Entry::section("TEAM USAGE", None)];
    let agents = history.names("agent");
    let models = history.names("model");
    let width = agents
        .iter()
        .chain(&models)
        .map(|name| name.chars().count())
        .max()
        .unwrap_or(0)
        .max(12)
        + 2;
    let header: String = PERIODS
        .iter()
        .map(|(_, title)| format!("{title:<16}"))
        .collect();
    entries.push(Entry::text(
        "history:periods".into(),
        format!("{:width$}{header}", ""),
        String::new(),
        false,
    ));
    let row = |section: &str, name: &str, label: &str| {
        let cells: String = PERIODS
            .iter()
            .map(|(period, _)| match history.get(section, name, period) {
                Some(row) if row.tokens > 0 => {
                    format!(
                        "{:<16}",
                        format!("{} {}", money(row.cost, row.unpriced), human(row.tokens))
                    )
                }
                _ => format!("{:<16}", "·"),
            })
            .collect();
        let text = format!("{label:<width$}{cells}");
        Entry::text(
            format!("history:{section}:{name}"),
            text.clone(),
            text,
            false,
        )
    };
    entries.push(row("total", "team", "whole team"));
    entries.push(Entry::text(
        "history:agents".into(),
        "per agent".into(),
        String::new(),
        false,
    ));
    entries.extend(
        agents
            .iter()
            .map(|agent| row("agent", agent, &format!("  {agent}"))),
    );
    entries.push(Entry::text(
        "history:models".into(),
        "per model".into(),
        String::new(),
        false,
    ));
    entries.extend(
        models
            .iter()
            .map(|model| row("model", model, &format!("  {model}"))),
    );
    entries.push(Entry::text(
        "history:note".into(),
        "every log of the leader and the workers, at API prices (+: a model without a price)"
            .into(),
        String::new(),
        false,
    ));
    entries
}

fn usage_lines(board: &Board) -> Vec<Line<'static>> {
    if board.usage.is_empty() {
        return vec![Line::styled("Nothing read yet.", DIM)];
    }
    let name_width = board
        .usage
        .iter()
        .map(|(name, _)| name.len())
        .max()
        .unwrap_or(0)
        .max("team".len())
        + 2;
    let mut lines: Vec<_> = board
        .usage
        .iter()
        .map(|(name, usage)| usage_line(name, usage, name_width, BOLD))
        .collect();
    if board.usage.len() > 1 {
        let total = crate::board_usage::total(&board.usage);
        lines.push(usage_line("team", &total, name_width, TITLE));
    }
    lines.push(Line::styled(
        "tokens read from each agent's log; cost at API prices",
        DIM,
    ));
    lines
}

fn text_line(text: impl Into<String>, style: Style, y: u16, width: u16, buffer: &mut Buffer) {
    Line::styled(text.into(), style).render(Rect::new(0, y, width, 1), buffer);
}

/// The color a state mark says: at work, waiting on you, done, broken.
fn mark_color(mark: Option<char>) -> Option<Color> {
    match mark? {
        '⠋' => Some(Color::Cyan),
        '●' | '?' | '×' | '▣' => Some(Color::Yellow),
        '✓' => Some(Color::Green),
        '✕' | '⚠' => Some(Color::Red),
        'L' => Some(Color::Magenta),
        _ => None,
    }
}

fn tone_style(tone: Tone, text: &str) -> Style {
    match tone {
        Tone::Plain => Style::new(),
        Tone::Strong => BOLD,
        Tone::Muted => DIM,
        Tone::Mark => {
            mark_color(text.chars().next()).map_or(Style::new(), |color| Style::new().fg(color))
        }
        Tone::On => BOLD.fg(Color::Green),
        Tone::Link => BOLD.fg(Color::Cyan).add_modifier(Modifier::UNDERLINED),
    }
}

/// `text` split into the runs `parts` names, each in its tone over `style`;
/// what is past the runs keeps `style`.
fn toned_spans(text: &str, parts: &[(usize, Tone)], style: Style) -> Vec<Span<'static>> {
    let mut spans = Vec::new();
    let mut rest = text.chars();
    for &(length, tone) in parts {
        let run: String = rest.by_ref().take(length).collect();
        if run.is_empty() {
            break;
        }
        let toned = style.patch(tone_style(tone, &run));
        spans.push(Span::styled(run, toned));
    }
    let left: String = rest.collect();
    if !left.is_empty() {
        spans.push(Span::styled(left, style));
    }
    spans
}

/// A row: `prefix` and its label, the label in its tones and cut with `…`
/// where it would reach the tail at the right edge (a state, in its mark's
/// color unless `tail_style` says otherwise).
fn row_line(
    prefix: &str,
    entry: &Entry,
    style: Style,
    tail_style: Option<Style>,
    area: Rect,
    buffer: &mut Buffer,
) {
    let width = area.width as usize;
    let tail = entry.tail.as_str();
    let right_width = Line::raw(tail).width();
    let room = if right_width == 0 {
        width
    } else {
        width.saturating_sub(right_width + 1)
    };
    let label = format!("{prefix}{}", entry.label);
    let mut text: String = label.chars().take(room).collect();
    if text.chars().count() < label.chars().count() && room > 0 {
        text = text.chars().take(room - 1).collect::<String>() + "…";
    }
    let mut parts = vec![(prefix.chars().count(), Tone::Plain)];
    parts.extend_from_slice(&entry.parts);
    let padding = width.saturating_sub(Line::raw(text.as_str()).width() + right_width);
    let mut spans = toned_spans(&text, &parts, style);
    spans.push(Span::styled(" ".repeat(padding), style));
    if !tail.is_empty() {
        let tail_style = tail_style.unwrap_or_else(|| {
            mark_color(tail.chars().next())
                .map_or(style.add_modifier(Modifier::DIM), |color| style.fg(color))
        });
        spans.push(Span::styled(tail.to_string(), tail_style));
    }
    Line::from(spans).render(area, buffer);
}

/// A selectable row, or the dim line under one, as the list and the cards
/// both draw them.
fn entry_line(entry: &Entry, selected: bool, area: Rect, buffer: &mut Buffer) {
    if entry.kind == Kind::Note {
        row_line("     ", entry, DIM, Some(DIM), area, buffer);
        return;
    }
    let style = if selected {
        Style::new()
            .bg(Color::DarkGray)
            .add_modifier(Modifier::BOLD)
    } else if entry.attention && entry.seen == Seen::New {
        Style::new().fg(Color::Yellow)
    } else if entry.attention {
        // Already opened or answered: still there, no longer calling.
        SEEN
    } else {
        Style::default()
    };
    let prefix = if selected { "▸ " } else { "  " };
    if entry.seen == Seen::Told {
        let mut told = entry.clone();
        told.tail = match entry.tail.as_str() {
            "" => "✉ told".into(),
            tail => format!("✉ {tail}"),
        };
        row_line(prefix, &told, style, None, area, buffer);
        return;
    }
    row_line(prefix, entry, style, None, area, buffer);
}

/// A card of the Overview: a section's heading and the rows under it, until
/// the next heading.
struct Card<'a> {
    heading: &'a Entry,
    rows: Vec<usize>,
}

impl Card<'_> {
    fn scrolls(&self) -> bool {
        self.heading.id == format!("heading:{DONE}")
    }
}

/// The Overview's cards; none for a list that is not made of sections (the
/// other views), or has a row before its first heading.
fn cards(entries: &[Entry]) -> Option<Vec<Card<'_>>> {
    let mut cards: Vec<Card> = Vec::new();
    for (index, entry) in entries.iter().enumerate() {
        match entry.kind {
            Kind::Gap => {}
            Kind::Heading => cards.push(Card {
                heading: entry,
                rows: Vec::new(),
            }),
            Kind::Row | Kind::Note => cards.last_mut()?.rows.push(index),
        }
    }
    (!cards.is_empty()).then_some(cards)
}

/// The fewest rows the scrolling card shows before the board falls back to
/// a plain list: fewer would hide more than they show.
const MIN_SCROLL_ROWS: usize = 3;

/// How many rows each card shows inside its frame in `body` rows: every card
/// all of its rows, but the scrolling one, which takes what is left up to
/// `DONE_ROWS`. When they do not fit, the tallest card scrolls too, so the
/// frames stay. None only when even that does not fit.
fn card_heights(cards: &[Card], body: usize) -> Option<Vec<usize>> {
    fit_cards(cards, body, None).or_else(|| {
        let tallest = cards
            .iter()
            .enumerate()
            .filter(|(_, card)| !card.scrolls())
            .max_by_key(|(_, card)| card.rows.len())
            .map(|(index, _)| index)?;
        fit_cards(cards, body, Some(tallest))
    })
}

/// The heights when the scrolling card, and `shrinks` if any, take what is
/// left: each first its smallest useful height, then `shrinks` all it can,
/// then the scrolling one up to `DONE_ROWS`.
fn fit_cards(cards: &[Card], body: usize, shrinks: Option<usize>) -> Option<Vec<usize>> {
    let flexible = |index: usize, card: &Card| card.scrolls() || Some(index) == shrinks;
    let least = |card: &Card| card.rows.len().min(MIN_SCROLL_ROWS);
    let mut room = body;
    let mut heights = Vec::new();
    for (index, card) in cards.iter().enumerate() {
        let height = if flexible(index, card) {
            least(card)
        } else {
            card.rows.len()
        };
        room = room.checked_sub(height + 2)?;
        heights.push(height);
    }
    let mut order: Vec<usize> = (0..cards.len())
        .filter(|&index| flexible(index, &cards[index]))
        .collect();
    // The card that shrinks gets the room first: it is the one being read.
    order.sort_by_key(|&index| cards[index].scrolls());
    for index in order {
        let most = if cards[index].scrolls() {
            cards[index].rows.len().min(DONE_ROWS)
        } else {
            cards[index].rows.len()
        };
        let more = most.saturating_sub(heights[index]).min(room);
        heights[index] += more;
        room -= more;
    }
    Some(heights)
}

/// How many rows the list takes to show every row: the Overview's cards with
/// their frames, else one a row.
pub fn list_rows(entries: &[Entry]) -> usize {
    cards(entries).map_or(entries.len(), |cards| {
        cards
            .iter()
            .map(|card| {
                let rows = card.rows.len();
                2 + if card.scrolls() {
                    rows.min(DONE_ROWS)
                } else {
                    rows
                }
            })
            .sum()
    })
}

/// A card's top edge: `╭─ TITLE · 3 ─────── tail ─╮`, the tail left out when
/// the pane is too narrow for it.
fn card_top(heading: &Entry, y: u16, width: u16, buffer: &mut Buffer) {
    let width = width as usize;
    let title: String = format!(" {} ", heading.label)
        .chars()
        .take(width.saturating_sub(4))
        .collect();
    let title_width = title.chars().count();
    let tail = format!(" {} ", heading.tail);
    let tail_width = tail.chars().count();
    let show_tail = !heading.tail.is_empty() && title_width + tail_width + 5 <= width;
    let fill = width.saturating_sub(4 + title_width + if show_tail { tail_width } else { 0 });
    let mut spans = vec![
        Span::styled("╭─", CARD),
        Span::styled(title, CARD_TITLE),
        Span::styled("─".repeat(fill), CARD),
    ];
    if show_tail {
        spans.push(Span::styled(tail, DIM));
    }
    spans.push(Span::styled("─╮", CARD));
    Line::from(spans).render(Rect::new(0, y, width as u16, 1), buffer);
}

/// A card's bottom edge, with `1–20 of 99` when it shows only some rows.
fn card_bottom(position: Option<String>, y: u16, width: u16, buffer: &mut Buffer) {
    let width = width as usize;
    let position = position
        .map(|text| format!(" {text} "))
        .filter(|text| text.chars().count() + 6 <= width)
        .unwrap_or_default();
    let fill = width.saturating_sub(3 + position.chars().count());
    Line::from(vec![
        Span::styled(format!("╰{}", "─".repeat(fill)), CARD),
        Span::styled(position, DIM),
        Span::styled("─╯", CARD),
    ])
    .render(Rect::new(0, y, width as u16, 1), buffer);
}

/// Where the thumb of a scrollbar sits, and how long it is, for a card that
/// shows `height` of its `total` rows from `top`.
fn thumb(height: usize, total: usize, top: usize) -> (usize, usize) {
    let length = (height * height)
        .checked_div(total)
        .unwrap_or(height)
        .clamp(1, height.max(1));
    let travel = height.saturating_sub(length);
    let start = (top * travel)
        .checked_div(total.saturating_sub(height))
        .unwrap_or(0)
        .min(travel);
    (start, length)
}

/// One card at `y`, `inside` rows tall; the scrolling one keeps the selection
/// in view and has a scrollbar when it shows only some of its rows. Its
/// selectable rows go in `drawn`. Returns the row below it.
#[allow(clippy::too_many_arguments)]
fn draw_card(
    card: &Card,
    entries: &[Entry],
    nav: &Navigation,
    inside: usize,
    y: u16,
    width: u16,
    buffer: &mut Buffer,
    drawn: &mut Vec<(u16, usize)>,
) -> u16 {
    card_top(card.heading, y, width, buffer);
    let total = card.rows.len();
    let overflows = inside < total;
    let place = card
        .rows
        .iter()
        .position(|&row| row == nav.index && nav.selected.is_some());
    let top = place.map_or(0, |place| place.saturating_sub(inside.saturating_sub(1)));
    // A scrollbar takes the column before the right edge, a space apart from
    // the rows' tails.
    let content = width.saturating_sub(if overflows { 6 } else { 4 });
    let (thumb_start, thumb_length) = thumb(inside, total, top);
    for offset in 0..inside {
        let row_y = y + 1 + offset as u16;
        let index = card.rows[top + offset];
        let selected = index == nav.index && nav.selected.is_some();
        if entries[index].kind == Kind::Row {
            drawn.push((row_y, index));
        }
        Span::styled("│ ", CARD).render(Rect::new(0, row_y, 2, 1), buffer);
        entry_line(
            &entries[index],
            selected,
            Rect::new(2, row_y, content, 1),
            buffer,
        );
        if overflows {
            let on_thumb = (thumb_start..thumb_start + thumb_length).contains(&offset);
            let (symbol, style) = if on_thumb {
                ("█", CARD)
            } else {
                ("│", DIM)
            };
            Span::styled(symbol, style).render(Rect::new(width - 3, row_y, 1, 1), buffer);
        }
        Span::styled(" │", CARD).render(Rect::new(width - 2, row_y, 2, 1), buffer);
    }
    let bottom = y + 1 + inside as u16;
    let position = overflows.then(|| format!("{}–{} of {total}", top + 1, top + inside));
    card_bottom(position, bottom, width, buffer);
    bottom + 1
}

/// The Overview as cards in `body` rows from `y`, their selectable rows in
/// `drawn`; false when they do not fit and the board falls back to a plain
/// list.
fn draw_cards(
    entries: &[Entry],
    nav: &Navigation,
    y: u16,
    body: u16,
    width: u16,
    buffer: &mut Buffer,
    drawn: &mut Vec<(u16, usize)>,
) -> bool {
    if width < FRAME_WIDTH {
        return false;
    }
    let Some(cards) = cards(entries) else {
        return false;
    };
    if let Some(heights) = card_heights(&cards, body as usize) {
        let mut y = y;
        for (card, inside) in cards.iter().zip(heights) {
            y = draw_card(card, entries, nav, inside, y, width, buffer, drawn);
        }
        return true;
    }
    draw_card_page(&cards, entries, nav, y, body, width, buffer, drawn);
    true
}

/// Cards that do not fit the pane even scrolling: each whole (the done card
/// up to `DONE_ROWS`), on a page the pane is a window onto, which follows
/// the selection. The frames stay, however many cards there are.
#[allow(clippy::too_many_arguments)]
fn draw_card_page(
    cards: &[Card],
    entries: &[Entry],
    nav: &Navigation,
    y: u16,
    body: u16,
    width: u16,
    buffer: &mut Buffer,
    drawn: &mut Vec<(u16, usize)>,
) {
    let heights: Vec<usize> = cards
        .iter()
        .map(|card| {
            if card.scrolls() {
                card.rows.len().min(DONE_ROWS)
            } else {
                card.rows.len()
            }
        })
        .collect();
    let total = heights.iter().map(|height| height + 2).sum::<usize>() as u16;
    let mut page = Buffer::empty(Rect::new(0, 0, width, total));
    let mut rows = Vec::new();
    let mut top = 0;
    for (card, inside) in cards.iter().zip(heights) {
        top = draw_card(card, entries, nav, inside, top, width, &mut page, &mut rows);
    }
    // The selected row stays in sight, with its card's edge under it.
    let selected = rows
        .iter()
        .find(|(_, index)| *index == nav.index)
        .map_or(0, |(row, _)| *row);
    let offset = (selected + 2)
        .saturating_sub(body)
        .min(total.saturating_sub(body));
    for line in 0..body.min(total) {
        for x in 0..width {
            buffer[(x, y + line)] = page[(x, offset + line)].clone();
        }
    }
    drawn.extend(
        rows.into_iter()
            .filter(|(row, _)| *row >= offset && *row < offset + body)
            .map(|(row, index)| (y + row - offset, index)),
    );
}

/// Cells of a limit bar, as in the devws header.
const LIMIT_CELLS: usize = 10;

/// The level color of something `percent` used: green, yellow from 60 %, red
/// from 85 % (the devws header's levels).
fn level(percent: u32) -> Color {
    if percent >= 85 {
        Color::Red
    } else if percent >= 60 {
        Color::Yellow
    } else {
        Color::Green
    }
}

/// `cells` cells, `▓` for the part filled and `░` for the rest.
fn bar(filled: u32, total: u32, cells: usize) -> String {
    let full = if total == 0 {
        0
    } else {
        ((filled as usize * cells + total as usize / 2) / total as usize).min(cells)
    };
    "▓".repeat(full) + &"░".repeat(cells - full)
}

/// `5h ▓▓▓▓░░░░░░  42%`, in its level's color; empty and `—` when unknown.
fn limit(label: &str, used: Option<u32>) -> Vec<Span<'static>> {
    let color = used.map_or(Color::DarkGray, level);
    vec![
        Span::styled(format!("{label} "), DIM),
        Span::styled(
            bar(used.unwrap_or(0), 100, LIMIT_CELLS),
            Style::new().fg(color),
        ),
        Span::raw(used.map_or_else(|| "    —".to_string(), |used| format!(" {used:>3}%"))),
    ]
}

/// What needs you, the rows of NEEDS YOU: the leader's question and the
/// agents', leader calls to approve, failed steps, agents waiting or gone,
/// and a dispatcher that cannot work.
fn attention(board: &Board, problem: Option<&str>) -> usize {
    usize::from(board.leader_question.is_some())
        + board.permissions.len()
        + board
            .roles
            .iter()
            .flat_map(|role| &role.agents)
            .filter(|agent| matches!(agent.state, PaneState::Waiting | PaneState::Gone))
            .count()
        + usize::from(problem.is_some())
}

/// The rows above every view, most important first, so a short pane keeps
/// the first ones: the task with what needs you, the views, the progress, a
/// limit row per account, and for views but the Overview what `c` does.
fn header(
    board: &Board,
    nav: &Navigation,
    width: u16,
    problem: Option<&str>,
) -> Vec<Line<'static>> {
    let width = width as usize;
    let mut rows = Vec::new();

    let title = format!(" {} · {}", board.task, board.branch);
    let count = attention(board, problem);
    let mut first = vec![Span::styled(title.clone(), TITLE)];
    if count > 0 {
        let alert = format!("● {count} need you");
        let room = width.saturating_sub(Line::raw(title.as_str()).width() + alert.chars().count());
        first.push(Span::raw(" ".repeat(room.max(1))));
        first.push(Span::styled(
            alert,
            Style::new().fg(Color::Yellow).add_modifier(Modifier::BOLD),
        ));
    }
    rows.push(Line::from(first));

    // Every view's name when they fit: the narrow board beside the leader
    // hid them, so the views past the first went unseen.
    let names: usize = View::ALL
        .iter()
        .map(|view| view.name().chars().count() + 2)
        .sum::<usize>()
        + 2;
    let tabs: Vec<Span> = if width >= names {
        View::ALL
            .iter()
            .flat_map(|view| {
                let span = if *view == nav.view {
                    Span::styled(format!("[{}]", view.name()), TITLE)
                } else {
                    Span::styled(view.name().to_string(), DIM)
                };
                [Span::raw(" "), span, Span::raw(" ")]
            })
            .collect()
    } else {
        vec![
            Span::raw(" "),
            Span::styled(format!("[{}]", nav.view.name()), TITLE),
            Span::styled("  Tab views", DIM),
        ]
    };
    rows.push(Line::from(tabs));

    let Progress { done, total, .. } = board.progress;
    let summary = progress_summary(board);
    let cells = width
        .saturating_sub(11 + summary.chars().count())
        .clamp(4, 40);
    rows.push(Line::from(vec![
        Span::styled(" PROGRESS  ", DIM),
        Span::styled(
            dots(done, total, cells),
            Style::new().fg(if total > 0 && done == total {
                Color::Green
            } else {
                Color::Cyan
            }),
        ),
        Span::raw(summary),
    ]));

    let name_width = board
        .accounts
        .iter()
        .map(|account| account.name.chars().count())
        .max()
        .unwrap_or(0);
    for account in &board.accounts {
        let mut spans = vec![Span::raw(format!(" {:<name_width$}  ", account.name))];
        if let Some(credit) = &account.credit {
            spans.push(Span::raw(credit_left(credit)));
            rows.push(Line::from(spans));
            continue;
        }
        spans.extend(limit("5h", account.five_hour));
        // Narrow panes keep the 5-hour window: it runs out first.
        if width >= 60 {
            spans.push(Span::raw("   "));
            spans.extend(limit("wk", account.week));
        }
        rows.push(Line::from(spans));
    }

    let caption = match nav.view {
        View::Overview => None,
        View::Agents => Some(format!(
            "Agents by group · c {} role catalog",
            if nav.expanded { "hide" } else { "show" }
        )),
        View::Steps => Some(format!(
            "Steps by state · 3/9: failed of allowed tries · + one more · c {} done",
            if nav.expanded { "hide" } else { "show" }
        )),
        View::Plan => Some("The plan by part · Enter: what an item does".into()),
        View::Activity => Some("Activity · newest first".into()),
        View::Usage => Some("Accounts and usage · cost at API prices".into()),
    };
    if let Some(caption) = caption {
        rows.push(Line::styled(format!(" {caption}"), DIM));
    }
    rows
}

/// `cells` braille cells, `⣿` for the part done and `⣀` for the rest: dots
/// every terminal draws, where shade blocks may come out as flat tints.
fn dots(filled: u32, total: u32, cells: usize) -> String {
    bar(filled, total, cells)
        .replace('▓', "⣿")
        .replace('░', "⣀")
}

/// Panes narrower than this have no frame around the header.
const FRAME_WIDTH: u16 = 30;

/// Whether the header is drawn in its frame: wide enough, and tall enough to
/// keep a row of the list and the keys below it.
fn framed(board: &Board, nav: &Navigation, width: u16, height: u16) -> bool {
    // The frame's top edge carries the first row (the task and what needs you).
    let inside = header(board, nav, u16::MAX, None).len() as u16 - 1;
    width >= FRAME_WIDTH && height >= inside + 2 + 2
}

/// How many rows the header takes in a pane of `width` × `height`: the frame
/// and what is in it, else as many plain rows as leave three for the list
/// and the keys, at least the first (the task and what needs you).
pub fn header_rows(board: &Board, nav: &Navigation, width: u16, height: u16) -> u16 {
    let full = header(board, nav, u16::MAX, None).len() as u16;
    if framed(board, nav, width, height) {
        return full - 1 + 2;
    }
    full.min(height.saturating_sub(3).max(1))
}

/// The header in its rounded frame: the task, branch and what needs you in
/// the top edge, the other rows inside.
fn draw_framed(
    board: &Board,
    nav: &Navigation,
    width: u16,
    problem: Option<&str>,
    buffer: &mut Buffer,
) -> u16 {
    let border = DIM;
    let inner = width - 4;
    let rows = header(board, nav, inner, problem);
    let count = attention(board, problem);
    let alert = (count > 0).then(|| format!(" ● {count} need you "));
    let alert_width = alert.as_ref().map_or(0, |alert| alert.chars().count());
    let room = (width as usize).saturating_sub(6 + alert_width);
    let title: String = format!(" {} · {} ", board.task, board.branch)
        .chars()
        .take(room)
        .collect();
    let fill = (width as usize).saturating_sub(4 + title.chars().count() + alert_width);
    let mut top = vec![
        Span::styled("╭─", border),
        Span::styled(title, TITLE),
        Span::styled("─".repeat(fill), border),
    ];
    if let Some(alert) = alert {
        top.push(Span::styled(
            alert,
            Style::new().fg(Color::Yellow).add_modifier(Modifier::BOLD),
        ));
    }
    top.push(Span::styled("─╮", border));
    Line::from(top).render(Rect::new(0, 0, width, 1), buffer);
    let mut y = 1;
    for row in rows.into_iter().skip(1) {
        Span::styled("│ ", border).render(Rect::new(0, y, 2, 1), buffer);
        row.render(Rect::new(2, y, inner, 1), buffer);
        Span::styled(" │", border).render(Rect::new(width - 2, y, 2, 1), buffer);
        y += 1;
    }
    Line::styled(format!("╰{}╯", "─".repeat(width as usize - 2)), border)
        .render(Rect::new(0, y, width, 1), buffer);
    y + 1
}

pub fn screen(
    board: &Board,
    nav: &Navigation,
    entries: &[Entry],
    width: u16,
    height: u16,
    problem: Option<&str>,
) -> Buffer {
    screen_map(board, nav, entries, width, height, problem).0
}

/// The view names on the header's tab row, where they were drawn.
fn tab_places(buffer: &Buffer, y: u16) -> Vec<(u16, std::ops::Range<u16>, View)> {
    if y >= buffer.area.height {
        return Vec::new();
    }
    let cells: Vec<&str> = (0..buffer.area.width)
        .map(|x| buffer[(x, y)].symbol())
        .collect();
    View::ALL
        .iter()
        .filter_map(|view| {
            let name: Vec<String> = view.name().chars().map(String::from).collect();
            let start = cells
                .windows(name.len())
                .position(|window| window.iter().zip(&name).all(|(cell, char)| cell == char))?;
            Some((y, start as u16..(start + name.len()) as u16, *view))
        })
        .collect()
}

/// The board, and what it has where for the mouse.
pub fn screen_map(
    board: &Board,
    nav: &Navigation,
    entries: &[Entry],
    width: u16,
    height: u16,
    problem: Option<&str>,
) -> (Buffer, ScreenMap) {
    let mut buffer = Buffer::empty(Rect::new(0, 0, width, height));
    let mut map = ScreenMap::default();
    if width == 0 || height == 0 {
        return (buffer, map);
    }
    let header_rows = header_rows(board, nav, width, height);
    if framed(board, nav, width, height) {
        draw_framed(board, nav, width, problem, &mut buffer);
    } else {
        let rows = header(board, nav, width, problem);
        for (y, row) in rows.into_iter().take(header_rows as usize).enumerate() {
            row.render(Rect::new(0, y as u16, width, 1), &mut buffer);
        }
    }
    // The tabs are the header's second row, when it has one.
    if header_rows >= 2 {
        map.tabs = tab_places(&buffer, 1);
    }
    if height == 1 {
        return (buffer, map);
    }
    let body = height.saturating_sub(header_rows + 1);
    if entries.is_empty() {
        if body > 0 {
            text_line("Nothing here yet.", DIM, header_rows, width, &mut buffer);
        }
    } else if !draw_cards(
        entries,
        nav,
        header_rows,
        body,
        width,
        &mut buffer,
        &mut map.rows,
    ) {
        let top = nav.index.saturating_sub(body.saturating_sub(1) as usize);
        for (offset, entry) in entries.iter().skip(top).take(body as usize).enumerate() {
            let area = Rect::new(0, header_rows + offset as u16, width, 1);
            match entry.kind {
                Kind::Heading => {
                    row_line(" ▌", entry, HEADING, Some(DIM), area, &mut buffer);
                }
                Kind::Gap => {}
                Kind::Row | Kind::Note => {
                    let selected = top + offset == nav.index && nav.selected.is_some();
                    if entry.kind == Kind::Row {
                        map.rows.push((area.y, top + offset));
                    }
                    entry_line(entry, selected, area, &mut buffer);
                }
            }
        }
    }
    let hints = [
        "↑↓ select · Enter details · o go · v peek · Tab views · ? help",
        "↑↓ select · Enter details · Tab views · ? help",
        "Enter details · ? help",
        "? help",
        "?",
    ];
    let footer = hints
        .iter()
        .find(|hint| Line::raw(**hint).width() <= width as usize)
        .copied()
        .unwrap_or("");
    text_line(footer, DIM, height - 1, width, &mut buffer);
    if nav.detail {
        if let Some(entry) = entries.get(nav.index) {
            // The details open next to the row they are of.
            let selected_y = nav
                .selected
                .is_some()
                .then(|| map.rows.iter().find(|(_, index)| *index == nav.index))
                .flatten()
                .map(|(y, _)| *y);
            let message = match (&nav.compose, crate::leader::About::from_id(&entry.id)) {
                (Some(text), _) if nav.declining.is_some() => Message::Field {
                    title: "No: your words for the leader (Enter sends · Esc cancels)",
                    text,
                },
                (Some(text), _) if nav.undoing.is_some() => Message::Field {
                    title: "Undo: your words for the leader (Enter undoes · Esc cancels)",
                    text,
                },
                (Some(text), Some(_)) => Message::Writing(text),
                (None, Some(_)) if nav.sent => Message::Sent,
                (None, Some(_)) => Message::Offered,
                (_, None) => Message::None,
            };
            let area = draw_dialog(
                &mut buffer,
                &entry.label,
                &entry.detail,
                nav.detail_scroll,
                selected_y,
                message,
            );
            map.dialog = Some(area);
            map.input = input_area(area, message != Message::None);
        }
    }
    (buffer, map)
}

/// What the user may write to the leader from a dialog, and how far along.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Message<'a> {
    /// The dialog takes no message.
    None,
    /// It takes one: `m` starts it.
    Offered,
    Writing(&'a str),
    Sent,
    /// A value typed into the dialog itself (a model), its box titled.
    Field {
        title: &'a str,
        text: &'a str,
    },
}

/// The rows a dialog's input box takes: its two borders and its line.
const INPUT_ROWS: u16 = 3;

/// The dialog's last row: what to press.
fn hint_line(message: Message, width: usize) -> Line<'static> {
    const PLAIN: [&str; 5] = [
        "Esc/q close · y copy · ↑↓ scroll · PgUp/PgDn page · Home/End",
        "Esc/q close · y copy · ↑↓ scroll · PgUp/PgDn",
        "Esc/q close · y copy · ↑↓ scroll",
        "Esc/q close · y copy",
        "Esc/q",
    ];
    let fitting = |hints: &[&str]| {
        hints
            .iter()
            .find(|hint| Line::raw(**hint).width() <= width)
            .copied()
            .unwrap_or("")
            .to_string()
    };
    match message {
        Message::Writing(_) => {
            Line::styled(fitting(&["Enter send · Esc cancel", "Enter · Esc"]), DIM)
        }
        Message::Field { .. } => {
            Line::styled(fitting(&["Enter choose · Esc back", "Enter · Esc"]), DIM)
        }
        Message::Sent => Line::from(vec![
            Span::styled("Sent to the leader ✓", Style::new().fg(Color::Green)),
            Span::styled(" · Esc/q close", DIM),
        ]),
        Message::None | Message::Offered => Line::styled(fitting(&PLAIN), DIM),
    }
}

/// The input box over the hint row: the message being written, its end and
/// the cursor in view, or how to start one.
fn draw_input(buffer: &mut Buffer, area: Rect, message: Message) {
    let writing = matches!(message, Message::Writing(_) | Message::Field { .. });
    let title = match message {
        Message::Field { title, .. } => format!(" {title} "),
        _ => " To the leader ".to_string(),
    };
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(if writing {
            Style::new().fg(Color::Cyan)
        } else {
            DIM
        })
        .title(Line::styled(title, if writing { BOLD } else { DIM }));
    let inner = block.inner(area);
    block.render(area, buffer);
    let room = usize::from(inner.width).saturating_sub(1);
    let line = match message {
        Message::Writing(text) | Message::Field { text, .. } => {
            let skip = text.chars().count().saturating_sub(room);
            Line::from(vec![
                Span::raw(text.chars().skip(skip).collect::<String>()),
                Span::styled("▏", BOLD),
            ])
        }
        _ => Line::styled("Enter, m or a click to write · Enter sends it", DIM),
    };
    line.render(inner, buffer);
}

/// The most a dialog takes: the pane less a margin.
fn dialog_bounds(width: u16, height: u16) -> Rect {
    let horizontal_margin = if width >= 12 { 2 } else { 0 };
    let vertical_margin = if height >= 8 { 1 } else { 0 };
    Rect::new(
        horizontal_margin,
        vertical_margin,
        width.saturating_sub(horizontal_margin * 2),
        height.saturating_sub(vertical_margin * 2),
    )
}

/// The text inside a dialog's frame, one column in from each border when
/// there is room.
fn dialog_text_area(inner: Rect) -> Rect {
    let padding = u16::from(inner.width >= 6);
    Rect::new(
        inner.x + padding,
        inner.y,
        inner.width.saturating_sub(padding * 2),
        inner.height,
    )
}

/// A dialog as tall as its content wrapped, with its frame and hint row, up
/// to the pane less a margin. It opens just below the row at `anchor`, or
/// above it when there is no room below, so the details show where you
/// looked; without a row (the help) it is centered.
fn dialog_area(content: &str, width: u16, height: u16, anchor: Option<u16>, input: bool) -> Rect {
    let bounds = dialog_bounds(width, height);
    let text_width = dialog_text_area(Block::bordered().inner(bounds)).width;
    if text_width == 0 {
        return bounds;
    }
    let lines = Paragraph::new(crate::details_view::text(content))
        .wrap(Wrap { trim: false })
        .line_count(text_width)
        .max(1);
    // Two borders and the hint row, and the input box when there is one.
    let input_rows = if input { usize::from(INPUT_ROWS) } else { 0 };
    let wanted = (lines + 3 + input_rows).min(bounds.height as usize) as u16;
    placed(bounds, wanted, anchor)
}

/// A dialog `wanted` rows tall in `bounds`: just below the row at `anchor`,
/// or above it when there is no room below; centered without a row.
fn placed(bounds: Rect, wanted: u16, anchor: Option<u16>) -> Rect {
    let y = match anchor {
        Some(row) if row + 1 + wanted <= bounds.bottom() => row + 1,
        Some(row) if row >= bounds.y + wanted => row - wanted,
        // Neither side has room: the side with more of it, up to the edge.
        Some(row) if row - bounds.y.min(row) < bounds.height / 2 => bounds.bottom() - wanted,
        Some(_) => bounds.y,
        None => bounds.y + (bounds.height - wanted) / 2,
    };
    Rect::new(bounds.x, y, bounds.width, wanted)
}

/// How wide a menu's text is on a `width` × `height` pane: what a line it
/// wraps itself (`draw_menu` never rewraps) may take.
pub fn menu_text_width(width: u16, height: u16) -> u16 {
    dialog_text_area(Block::bordered().inner(dialog_bounds(width, height))).width
}

/// A menu drawn as given: its own coloured lines, one per row, never
/// rewrapped, just below the row at `anchor`, scrolled so line `focus`
/// shows, and its keys on the bottom row.
pub fn draw_menu(
    buffer: &mut Buffer,
    title: &str,
    lines: Vec<Line<'static>>,
    focus: usize,
    keys: &str,
    anchor: Option<u16>,
) -> Rect {
    let bounds = dialog_bounds(buffer.area.width, buffer.area.height);
    let wanted = (lines.len() + 3).min(bounds.height as usize) as u16;
    let area = placed(bounds, wanted, anchor);
    if area.is_empty() {
        return area;
    }
    Clear.render(area, buffer);
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(CARD)
        .style(Style::new().bg(Color::Indexed(234)))
        .title(Line::styled(format!(" {title} "), TITLE));
    let inner = block.inner(area);
    block.render(area, buffer);
    let body = dialog_body_of(area, false);
    let scroll = (focus + 1).saturating_sub(body.height as usize) as u16;
    Paragraph::new(Text::from(lines))
        .scroll((scroll, 0))
        .render(body, buffer);
    if inner.height >= 2 {
        Line::styled(keys.to_string(), DIM)
            .render(Rect::new(body.x, inner.bottom() - 1, body.width, 1), buffer);
    }
    area
}

/// A note shortened to its first phrase, for a menu row: the whole note is
/// shown with the image.
pub fn short_note(note: &str, most: usize) -> String {
    let cut = [". ", ": ", " (", "; ", " — "]
        .iter()
        .filter_map(|mark| note.find(mark))
        .min()
        .unwrap_or(note.len());
    let first = note[..cut].trim_end_matches('.').trim();
    if first.chars().count() <= most {
        first.to_string()
    } else {
        format!("{}…", first.chars().take(most - 1).collect::<String>())
    }
}

/// The text area of a dialog at `area`, less the hint row when there is room
/// for text too.
fn dialog_body_of(area: Rect, input: bool) -> Rect {
    let text = dialog_text_area(Block::bordered().inner(area));
    let hint = u16::from(text.height >= 2);
    let input = if input && text.height > INPUT_ROWS + hint {
        INPUT_ROWS
    } else {
        0
    };
    Rect {
        height: text.height.saturating_sub(hint + input),
        ..text
    }
}

/// Shared by rendering and input so wrapping, page movement and End agree,
/// including after a resize. Leave a hint row when there is room for text too.
/// Its height does not depend on where the dialog opens.
pub fn dialog_body(content: &str, width: u16, height: u16, input: bool) -> Rect {
    dialog_body_of(dialog_area(content, width, height, None, input), input)
}

pub fn dialog_scroll_max(content: &str, width: u16, height: u16, input: bool) -> u16 {
    let body = dialog_body(content, width, height, input);
    if body.width == 0 || body.height == 0 {
        return 0;
    }
    Paragraph::new(crate::details_view::text(content))
        .wrap(Wrap { trim: false })
        .line_count(body.width)
        .saturating_sub(body.height as usize)
        .min(u16::MAX as usize) as u16
}

/// Draw into the board's buffer: tmux popups would cover neighboring panes.
/// `anchor` is the screen row the details are of. Returns where it is.
pub fn draw_dialog(
    buffer: &mut Buffer,
    title: &str,
    content: &str,
    scroll: u16,
    anchor: Option<u16>,
    message: Message,
) -> Rect {
    let width = buffer.area.width;
    let height = buffer.area.height;
    let input = message != Message::None;
    let area = dialog_area(content, width, height, anchor, input);
    if area.is_empty() {
        return area;
    }
    Clear.render(area, buffer);
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(CARD)
        .style(Style::new().bg(Color::Indexed(234)))
        .title(Line::styled(format!(" {title} "), TITLE));
    let inner = block.inner(area);
    block.render(area, buffer);
    let body = dialog_body_of(area, input);
    if !body.is_empty() {
        Paragraph::new(crate::details_view::text(content))
            .wrap(Wrap { trim: false })
            .scroll((
                scroll.min(dialog_scroll_max(content, width, height, input)),
                0,
            ))
            .render(body, buffer);
    }
    if inner.height >= 2 {
        hint_line(message, body.width as usize)
            .render(Rect::new(body.x, inner.bottom() - 1, body.width, 1), buffer);
        if let Some(box_area) = input_area(area, input) {
            draw_input(buffer, box_area, message);
        }
    }
    area
}

/// Where a dialog at `area` draws its "To the leader" box; None when it takes
/// no message or has no room for it.
pub fn input_area(area: Rect, input: bool) -> Option<Rect> {
    let inner = Block::bordered().inner(area);
    let body = dialog_body_of(area, input);
    (input && inner.height >= 2 && body.bottom() + INPUT_ROWS < inner.bottom()).then(|| {
        Rect::new(
            body.x,
            inner.bottom() - 1 - INPUT_ROWS,
            body.width,
            INPUT_ROWS,
        )
    })
}

pub fn plain(buffer: &Buffer) -> String {
    let area = buffer.area;
    (0..area.height)
        .map(|y| {
            (0..area.width)
                .map(|x| buffer[(x, y)].symbol())
                .collect::<String>()
                .trim_end()
                .to_string()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
#[path = "board_view_tests.rs"]
pub(crate) mod tests;
