use super::*;
use crate::board::{Account, AgentRow, PermissionRow, QueueRow, RoleRow, SpecRow, StaleReview};
use crate::roles::Group;
use crate::state::Effect;
pub(crate) fn board() -> Board {
    Board {
        task: "feat-x".into(),
        branch: "feat/x".into(),
        leader: "claude · high".into(),
        leader_pane: Some("%2".into()),
        leader_state: Some(PaneState::Working),
        leader_usage: None,
        leader_permissions: "read-only · provider-managed · default".into(),
        leader_fallback: Some("codex · gpt-5.5 · standby".into()),
        approved: true,
        paused: false,
        permissions: vec![],
        steps: vec![],
        plan: vec![],
        preview: None,
        approval: None,
        references: Vec::new(),
        references_page: None,
        given_references: 0,
        previews: Vec::new(),
        details: Default::default(),
        step_next: Default::default(),
        step_tries: Default::default(),
        phase: "Approved".into(),
        summary: "Plan approved. 1 working.".into(),
        accounts: vec![Account {
            name: "claude".into(),
            five_hour: Some(40),
            week: None,
            credit: None,
        }],
        switches: vec![],
        host_busy: None,
        slices: vec![],
        team_history: None,
        reviewed: false,
        codex_team: false,
        leader_approves: false,
        approvals: vec![],
        opencode: Default::default(),
        group_models: Default::default(),
        default_models: Default::default(),
        roles: vec![
            RoleRow {
                name: "executor".into(),
                group: Group::Floor,
                permissions: "order-scoped write · workspace-write · acceptEdits".into(),
                program: "claude".into(),
                description: Some("Does one order".into()),
                agents: vec![AgentRow {
                    number: Some(1),
                    id: "executor-1".into(),
                    pane: "%8".into(),
                    program: "claude".into(),
                    lane: None,
                    state: PaneState::Working,
                    now: Some("s1 add a file".into()),
                    next: vec!["s2 add a test".into()],
                    usage: None,
                    accepted: 0,
                    retries: 0,
                }],
            },
            RoleRow {
                name: "tester".into(),
                group: Group::Senior,
                permissions: "read-only · read-only · on-request".into(),
                program: "codex · high".into(),
                description: Some("Runs the tests".into()),
                agents: vec![],
            },
        ],
        leader_review: vec![],
        stale_review: vec![StaleReview {
            step: StepRow {
                id: "s0".into(),
                title: "set up".into(),
                status: StepStatus::Failed,
                attempts: 2,
            },
            waiting: Some(2 * 3600 + 5 * 60),
        }],
        queue: vec![QueueRow {
            id: "o2".into(),
            label: "s2 add a test  for executor-1".into(),
        }],
        questions: vec!["q9 executor-1 → tester: which file?".into()],
        leader_question: Some("A or B for the runner?".into()),
        done: vec![],
        progress: crate::board::Progress::default(),
        done_specs: vec![],
        usage: vec![
            (
                "leader".into(),
                Usage {
                    input: 1200,
                    output: 3400,
                    cache: 2_500_000,
                    cost: 1.234,
                    unpriced: false,
                },
            ),
            (
                "executor-1".into(),
                Usage {
                    input: 800,
                    output: 900,
                    cache: 90_000,
                    cost: 12.0,
                    unpriced: true,
                },
            ),
        ],
    }
}

#[test]
fn overview_prioritizes_attention_and_keeps_it_visible_in_short_panes() {
    let board = board();
    let mut nav = Navigation::new(View::Overview);
    let entries = entries(&board, nav.view, false, &[], Some("cannot deliver"));
    nav.reconcile(&entries);
    let text = plain(&screen(
        &board,
        &nav,
        &entries,
        85,
        12,
        Some("cannot deliver"),
    ));
    assert!(
        text.contains("● 2 need you"),
        "the leader's and the dispatcher's, not an agent's question: {text}"
    );
    assert!(text.contains("cannot deliver"), "{text}");
    assert!(!text.contains("cache 2.5M"), "{text}");
    let taller = plain(&screen(
        &board,
        &nav,
        &entries,
        85,
        20,
        Some("cannot deliver"),
    ));
    assert!(
        taller.contains("L  leader") && taller.contains("claude · high"),
        "the leader is the team's first row: {taller}"
    );
    assert!(
        entries
            .iter()
            .position(|entry| entry.id == "step:s0")
            .unwrap()
            < entries
                .iter()
                .position(|entry| entry.id == "agent:executor-1")
                .unwrap()
    );
}

#[test]
fn selection_survives_insertions_and_falls_back_when_removed() {
    let board = board();
    let mut rows = entries(&board, View::Agents, false, &[], None);
    let mut nav = Navigation::new(View::Agents);
    nav.reconcile(&rows);
    let selected = nav.selected.clone();
    let mut extra = rows[0].clone();
    extra.id = "agent:earlier".into();
    rows.insert(0, extra);
    nav.reconcile(&rows);
    assert_eq!(nav.selected, selected);
    assert_eq!(nav.index, 1);
    rows.remove(1);
    nav.reconcile(&rows);
    assert_eq!(nav.index, 0);
    assert_eq!(nav.selected.as_deref(), Some("agent:earlier"));
}

#[test]
fn every_agent_is_reachable_and_small_panes_scroll_to_selection() {
    let mut board = board();
    for number in 2..=15 {
        let mut agent = board.roles[0].agents[0].clone();
        agent.id = format!("executor-{number}");
        agent.number = None;
        board.roles[0].agents.push(agent);
    }
    let rows = entries(&board, View::Agents, false, &[], None);
    let mut nav = Navigation::new(View::Agents);
    nav.reconcile(&rows);
    nav.move_by(&rows, 14);
    assert_eq!(nav.selected.as_deref(), Some("agent:executor-15"));
    let text = plain(&screen(&board, &nav, &rows, 38, 8, None));
    assert!(text.contains("executor-15"), "{text}");
    assert!(!text.contains("executor-1 ·"), "{text}");
}

/// The test board with a long history: 99 of 101 steps accepted, the 99th
/// after a retry.
fn board_with_history() -> Board {
    let mut board = board();
    board.steps = (1..=101)
        .map(|number| StepRow {
            id: format!("p{number}"),
            title: format!("step number {number}"),
            status: if number <= 99 {
                StepStatus::Accepted
            } else {
                StepStatus::Ordered
            },
            attempts: if number == 99 { 2 } else { 1 },
        })
        .collect();
    board.done = board
        .steps
        .iter()
        .rev()
        .filter(|step| step.status == StepStatus::Accepted)
        .map(|step| StepRow {
            id: step.id.clone(),
            title: step.title.clone(),
            status: step.status,
            attempts: step.attempts,
        })
        .collect();
    board.progress = crate::board::Progress {
        done: 99,
        total: 101,
        helpers: 0,
    };
    board.done_specs = board
        .done
        .iter()
        .map(|step| SpecRow {
            id: step.id.clone(),
            version: format!("1.{}.0", &step.id[1..]),
            title: step.title.clone(),
            steps: vec![StepRow {
                id: step.id.clone(),
                title: step.title.clone(),
                status: step.status,
                attempts: step.attempts,
            }],
        })
        .collect();
    board
}

/// `input`/`output` tokens at `cost`.
fn used(input: u64, output: u64, cost: f64) -> Usage {
    Usage {
        input,
        output,
        cache: 0,
        cost,
        unpriced: false,
    }
}

#[test]
fn the_overview_groups_the_team_with_what_each_agent_costs() {
    let mut board = board_with_history();
    board.leader_usage = Some(used(1_500_000, 600_000, 12.1));
    let first = &mut board.roles[0].agents[0];
    first.usage = Some(used(600_000, 300_000, 6.2));
    first.accepted = 31;
    first.retries = 4;
    let mut second = first.clone();
    second.id = "executor-2".into();
    second.number = Some(2);
    second.state = PaneState::Done;
    second.now = None;
    second.usage = Some(used(400_000, 100_000, 4.8));
    second.accepted = 0;
    second.retries = 0;
    board.roles[0].agents.push(second);
    let rows = entries(&board, View::Overview, false, &[], None);

    let headings: Vec<_> = rows
        .iter()
        .filter(|entry| entry.kind == Kind::Heading)
        .map(|entry| entry.label.as_str())
        .collect();
    assert_eq!(
        headings,
        [
            "NEEDS YOU · 1",
            "LEADER APPROVES",
            "CTO",
            "QUESTIONS FOR THE LEADER · 1",
            "LEADER BACKLOG · 1",
            "FLOOR · 2",
            "QUEUE · 1",
            "USAGE",
            "DONE · 99"
        ]
    );
    let ids: Vec<_> = rows.iter().map(|entry| entry.id.as_str()).collect();
    let place = |id: &str| {
        ids.iter()
            .position(|row| *row == id)
            .unwrap_or_else(|| panic!("no {id} in {ids:?}"))
    };
    for section in ["CTO", "FLOOR", "QUEUE", "USAGE", "DONE"] {
        assert_eq!(
            rows[place(&format!("heading:{section}")) - 1].kind,
            Kind::Gap,
            "a blank line before {section}"
        );
    }
    assert!(
        place("heading:QUESTIONS FOR THE LEADER") < place("question:q9"),
        "an agent's question is the leader's, under the leader"
    );
    assert!(place("heading:CTO") < place("heading:QUESTIONS FOR THE LEADER"));
    assert_eq!(ids[place("heading:CTO") + 1], "leader");
    assert!(place("heading:FLOOR") < place("agent:executor-1"));
    assert!(place("agent:executor-2") < place("queue:o2"));
    assert!(place("queue:o2") < place("heading:USAGE"));
    assert!(place("heading:USAGE") < place("heading:DONE"));
    assert_eq!(ids[place("heading:DONE") + 1], "spec:p99", "newest first");
    assert_eq!(*ids.last().unwrap(), "spec:p1");

    let leader = &rows[place("leader")];
    assert!(leader.label.starts_with("L  leader"), "{}", leader.label);
    assert!(leader.label.contains("claude · high"), "{}", leader.label);
    assert_eq!(leader.tail, "⠋ working");
    assert_eq!(leader.pane.as_deref(), Some("%2"));
    let agent = &rows[place("agent:executor-1")];
    assert!(agent.label.starts_with("1  executor-1"), "{}", agent.label);
    assert!(agent.label.contains("claude"), "{}", agent.label);
    assert_eq!(agent.tail, "⠋ working");
    let note = &rows[place("note:agent:executor-1")];
    assert_eq!(note.label, "└ now s1 add a file");
    assert_eq!(note.tail, "31 accepted · 4 retries");
    assert!(
        !ids.contains(&"note:agent:executor-2"),
        "nothing to say, no second line"
    );
    assert!(rows[place("queue:o2")].label.contains("s2 add a test"));
    assert_eq!(
        rows[place("spec:p99")].tail,
        "1 step · 1 retry",
        "retries end the row"
    );
    assert!(rows[place("spec:p99")].label.starts_with("✓ 1.99.0"));
    assert_eq!(rows[place("spec:p98")].tail, "1 step");

    // The USAGE card: each agent's tokens and cost, then the team's total.
    assert!(place("heading:USAGE") < place("usage:leader"));
    assert_eq!(ids[place("heading:DONE") - 2], "usage:team");
    let team = &rows[place("usage:team")];
    assert!(team.label.starts_with("team"), "{}", team.label);
    assert_eq!(team.tail, "$13+");
    assert!(
        rows[place("usage:leader")].detail.contains("Cache: 2.5M"),
        "the cache is in the details"
    );

    let mut nav = Navigation::new(View::Overview);
    nav.reconcile(&rows);
    let text = plain(&screen(&board, &nav, &rows, 84, 60, None));
    let line = |text: &str, id: &str| {
        text.lines()
            .find(|line| line.contains(id))
            .unwrap_or_else(|| panic!("no {id}: {text}"))
            .to_string()
    };
    // Every section is a card, its count in the top edge.
    for top in [
        "╭─ NEEDS YOU · 1 ─",
        "╭─ CTO ─",
        "╭─ QUESTIONS FOR THE LEADER · 1 ─",
        "╭─ FLOOR · 2 ─",
        "╭─ USAGE ─",
    ] {
        assert!(text.contains(top), "no {top}: {text}");
    }
    let first = line(&text, "1  executor-1");
    let second = line(&text, "2  executor-2");
    assert!(
        first.starts_with("│ ") && first.ends_with(" │"),
        "{first:?}"
    );
    assert!(
        first.trim_end_matches(" │").ends_with("⠋ working"),
        "{first:?}"
    );
    assert_eq!(
        first.find("⠋ working").map(|at| at + "⠋ working".len()),
        second.find("✓ done").map(|at| at + "✓ done".len()),
        "states end at the same edge"
    );
    assert_eq!(first.chars().count(), 84);
    assert!(line(&text, "╭─ DONE · 99 ─").ends_with("newest first ─╮"));

    // Only DONE scrolls: the wheel reaches the oldest step and the cards
    // above it stay where they were.
    nav.move_by(&rows, isize::MAX);
    assert_eq!(nav.selected.as_deref(), Some("spec:p1"));
    let scrolled = plain(&screen(&board, &nav, &rows, 84, 60, None));
    assert!(scrolled.contains("1.1.0  step number 1"), "{scrolled}");
    assert!(!scrolled.contains("1.99.0  "), "{scrolled}");
    // The same lines, but for the selection marker, which moved to DONE.
    let above = |text: &str| {
        text.lines()
            .take_while(|line| !line.contains("DONE"))
            .map(|line| line.replace('▸', " "))
            .collect::<Vec<_>>()
    };
    assert_eq!(above(&text), above(&scrolled), "the fixed cards stay");
    assert!(scrolled.contains(" of 99 ─╯"), "{scrolled}");
    let narrow = plain(&screen(&board, &nav, &rows, 50, 60, None));
    let first = line(&narrow, "1  executor-1");
    assert!(
        first.trim_end_matches(" │").ends_with("⠋ working"),
        "narrow keeps the state: {first:?}"
    );
    assert!(first.chars().count() <= 50);
}

#[test]
fn the_done_card_scrolls_with_a_bar_and_too_short_a_pane_scrolls_its_cards() {
    let board = board_with_history();
    let rows = entries(&board, View::Overview, false, &[], None);
    let mut nav = Navigation::new(View::Overview);
    nav.reconcile(&rows);
    let text = plain(&screen(&board, &nav, &rows, 70, 40, None));
    let done: Vec<_> = text
        .lines()
        .skip_while(|line| !line.contains("DONE"))
        .collect();
    let bottom = done.iter().find(|line| line.starts_with('╰')).unwrap();
    let shown = done.iter().filter(|line| line.contains("✓ 1.")).count();
    assert!(shown >= MIN_SCROLL_ROWS, "{text}");
    assert!(bottom.contains(&format!(" 1–{shown} of 99 ")), "{bottom:?}");
    assert_eq!(
        done.iter().filter(|line| line.ends_with("█ │")).count(),
        1.max(shown * shown / 99),
        "the thumb is as long as the part shown: {text}"
    );
    assert!(
        done[1].ends_with("█ │"),
        "the thumb starts at the top: {text}"
    );

    // Not enough room for the fixed cards and a few done steps: the cards
    // stay whole, on a page scrolled to the selection.
    let short = plain(&screen(&board, &nav, &rows, 70, 16, None));
    assert!(short.contains("╭─ NEEDS YOU · 1"), "{short}");
    assert!(!short.contains("▌NEEDS YOU"), "{short}");
    assert_eq!(
        list_rows(&rows),
        rows.iter().filter(|row| row.kind != Kind::Gap).count() + 9 - (99 - DONE_ROWS),
        "DONE counts its fixed height"
    );
}

#[test]
fn a_prepaid_account_shows_its_credit_left_instead_of_limit_bars() {
    let mut board = board_with_history();
    board.accounts.push(crate::board::Account {
        name: "opencode".into(),
        five_hour: None,
        week: None,
        credit: Some(crate::devws::Credit {
            balance: 20.0,
            used: 7.5,
        }),
    });
    let rows = entries(&board, View::Overview, false, &[], None);
    let mut nav = Navigation::new(View::Overview);
    nav.reconcile(&rows);
    let text = plain(&screen(&board, &nav, &rows, 84, 40, None));
    let line = text
        .lines()
        .find(|line| line.contains("opencode"))
        .unwrap_or_else(|| panic!("no opencode line: {text}"));
    assert!(line.contains("$12.50 left of $20.00"), "{line}");
    assert!(!line.contains("5h"), "{line}");
}

#[test]
fn the_header_has_the_count_the_tabs_the_progress_and_limit_bars() {
    let mut board = board_with_history();
    board.accounts.push(crate::board::Account {
        name: "codex".into(),
        five_hour: Some(9),
        week: Some(87),
        credit: None,
    });
    let rows = entries(&board, View::Overview, false, &[], None);
    let mut nav = Navigation::new(View::Overview);
    nav.reconcile(&rows);
    board.usage = vec![
        ("leader".into(), used(3_500_000, 1_100_000, 20.0)),
        ("executor".into(), used(1_000_000, 0, 11.4)),
    ];
    board.usage[1].1.cache = 474_000_000;
    let buffer = screen(&board, &nav, &rows, 84, 40, None);
    let text = plain(&buffer);
    let lines: Vec<&str> = text.lines().collect();
    // A rounded frame: the task and what needs you in its top edge.
    assert!(
        lines[0].starts_with("╭─ feat-x · feat/x "),
        "{:?}",
        lines[0]
    );
    assert!(lines[0].ends_with("● 1 need you ─╮"), "{:?}", lines[0]);
    let inside = lines
        .iter()
        .skip(1)
        .take_while(|line| line.starts_with('│'))
        .copied()
        .collect::<Vec<_>>();
    assert!(inside.iter().all(|line| line.ends_with('│')), "{inside:?}");
    let bottom = lines[inside.len() + 1];
    assert!(
        bottom.starts_with('╰') && bottom.ends_with('╯'),
        "{bottom:?}"
    );
    let row = |word: &str| {
        inside
            .iter()
            .find(|line| line.contains(word))
            .unwrap_or_else(|| panic!("no {word}: {inside:?}"))
            .to_string()
    };
    assert!(row("[overview]").contains("usage"));
    let progress = row("PROGRESS");
    assert!(progress.contains("99/101 · 98%"), "{progress:?}");
    assert!(!progress.contains("helper"), "{progress:?}");
    board.progress = crate::board::Progress {
        done: 4,
        total: 56,
        helpers: 24,
    };
    let reviewed = plain(&screen(&board, &nav, &rows, 84, 40, None));
    assert!(
        reviewed.contains("4/56 · 7% · +24 helper steps"),
        "baseline items, helpers apart: {reviewed}"
    );
    assert!(
        progress.contains('⣿') && progress.contains('⣀'),
        "dots: {progress:?}"
    );
    // What the team used is the USAGE card's, not the header's.
    assert!(
        !inside.iter().any(|line| line.contains("COST")),
        "{inside:?}"
    );
    let usage = entries(&board, View::Overview, false, &[], None);
    let team = usage.iter().find(|entry| entry.id == "usage:team").unwrap();
    assert_eq!(team.tail, "$31");
    assert!(team.label.contains("4.5M in    1.1M out"), "{}", team.label);
    let claude = row("claude ");
    assert!(claude.contains("5h ▓▓▓▓░░░░░░  40%"), "{claude:?}");
    assert!(claude.contains("wk ░░░░░░░░░░    —"), "{claude:?}");
    let codex_row = lines
        .iter()
        .position(|line| line.contains("codex "))
        .unwrap();
    let codex = lines[codex_row];
    assert!(codex.contains("5h ▓░░░░░░░░░   9%"), "{codex:?}");
    assert!(codex.contains("wk ▓▓▓▓▓▓▓▓▓░  87%"), "{codex:?}");
    // 87 % used is red, 9 % green, as the devws header colors them.
    let column = |at: usize| codex[..at].chars().count() as u16;
    let week_bar = column(codex.find("wk ▓").unwrap() + 3);
    let five_hour_bar = column(codex.find("5h ▓").unwrap() + 3);
    let color = |x: u16| buffer[(x, codex_row as u16)].fg;
    assert_eq!(color(week_bar), Color::Red);
    assert_eq!(color(five_hour_bar), Color::Green);
    assert!(!text.contains("Leader:"), "{text}");
    assert!(!text.contains("Plan approved"), "{text}");

    let narrow = plain(&screen(&board, &nav, &rows, 40, 40, None));
    for line in narrow.lines() {
        assert!(line.chars().count() <= 40, "{line:?}");
    }
    assert!(
        narrow.lines().next().unwrap().contains("1 need you"),
        "{narrow}"
    );
    // Too short for the frame: the task and what needs you still show.
    let short = plain(&screen(&board, &nav, &rows, 84, 4, None));
    assert!(
        short.lines().next().unwrap().contains("1 need you"),
        "{short}"
    );
    assert!(!narrow.contains("wk "), "the week bar goes first: {narrow}");

    board.questions.clear();
    board.leader_question = None;
    let calm = plain(&screen(&board, &nav, &rows, 84, 40, None));
    assert!(!calm.lines().next().unwrap().contains("need you"), "{calm}");
}

#[test]
fn every_step_row_starts_with_its_mark_and_ends_with_its_state() {
    let mut board = board();
    let step = |id: &str, status| StepRow {
        id: id.into(),
        title: format!("title of {id}"),
        status,
        attempts: 1,
    };
    board.steps = vec![
        step("a", StepStatus::Accepted),
        step("o", StepStatus::Ordered),
        step("r", StepStatus::Reported),
        step("f", StepStatus::Failed),
        step("b", StepStatus::Blocked),
        step("x", StepStatus::Rejected),
    ];
    board.steps.push(step("c", StepStatus::Closed));
    let rows = entries(&board, View::Steps, true, &[], None);
    let shown: Vec<(&str, &str)> = rows
        .iter()
        .filter(|entry| entry.kind != crate::board_view::Kind::Note)
        .map(|entry| (entry.label.as_str(), entry.tail.as_str()))
        .collect();
    assert_eq!(
        shown,
        [
            ("WAITING FOR REVIEW · 1", ""),
            ("● r  title of r", "waiting for review"),
            ("NEEDS ATTENTION · 3", ""),
            ("⚠ f  title of f", "check failed"),
            ("⚠ b  title of b", "blocked"),
            ("⚠ x  title of x", "sent back"),
            ("BEING WORKED ON · 1", ""),
            ("⠋ o  title of o", "ordered"),
            ("DONE · 1", ""),
            ("✓ a  title of a", "accepted"),
            ("SIDE JOBS, CLOSED · 1", ""),
            ("– c  title of c", "closed, no code"),
        ],
        "grouped by what the state means, the ones that need someone first"
    );
    assert!(
        rows.iter().any(|entry| entry
            .label
            .contains("A worker finished; the leader checks, then accepts.")),
        "each group says what it means"
    );
    let quiet: Vec<String> = entries(&board, View::Steps, false, &[], None)
        .into_iter()
        .map(|entry| entry.label)
        .collect();
    assert!(
        !quiet
            .iter()
            .any(|label| label.starts_with("DONE") || label.starts_with("SIDE JOBS")),
        "c still hides the done and the closed: {quiet:?}"
    );
    assert_eq!(
        quiet.last().unwrap(),
        "c: also show 1 done and 1 closed side jobs"
    );
}

#[test]
fn a_step_past_the_floor_says_who_takes_it_next() {
    let mut board = board();
    let step = |id: &str, status| StepRow {
        id: id.into(),
        title: format!("title of {id}"),
        status,
        attempts: 3,
    };
    board.steps = vec![
        step("f", StepStatus::Failed),
        step("x", StepStatus::Rejected),
        step("o", StepStatus::Ordered),
        step("p", StepStatus::Ordered),
    ];
    board.step_next.insert("p".into(), "pairing");
    board.step_next.insert("f".into(), "expert");
    board.step_tries.insert("f".into(), (2, 5));
    board.step_next.insert("x".into(), crate::failures::PAIR);
    board.step_next.insert("o".into(), "expert");
    let rows = entries(&board, View::Steps, true, &[], None);
    let tail = |label: &str| {
        rows.iter()
            .find(|entry| entry.label.contains(label))
            .map(|entry| entry.tail.clone())
            .unwrap()
    };
    assert_eq!(tail("title of f"), "next: the expert");
    assert!(
        rows.iter()
            .any(|entry| entry.label.contains("f  2/5  title of f")),
        "a row shows its failed and allowed tries"
    );
    assert_eq!(tail("title of x"), "needs you: pair with the leader");
    assert_eq!(tail("title of o"), "ordered", "the expert is on it already");
    assert_eq!(tail("title of p"), "pairing with you");
}

#[test]
fn quiet_sections_are_left_out() {
    let mut board = board();
    board.questions.clear();
    board.leader_question = None;
    board.queue.clear();
    let rows = entries(&board, View::Overview, false, &[], None);
    assert!(!rows.iter().any(|entry| entry.id == "heading:NEEDS YOU"));
    assert!(!rows.iter().any(|entry| entry.id == "queue"));
    assert!(!rows.iter().any(|entry| entry.id == "heading:DONE"));
    assert!(
        !rows.iter().any(|entry| entry.id == "heading:SENIORS"),
        "no agents, no section"
    );
    assert!(rows.iter().any(|entry| entry.id == "heading:CTO"));
}

#[test]
fn the_selection_steps_over_section_headings() {
    let row = |id: &str| Entry::text(id.into(), id.into(), String::new(), false);
    let rows = vec![
        Entry::section("NEEDS YOU", None),
        row("a"),
        Entry::section("TEAM", None),
        Entry::section("QUEUED", None),
        row("b"),
        row("c"),
        Entry::section("DONE", None),
    ];
    let mut nav = Navigation::new(View::Overview);
    nav.reconcile(&rows);
    assert_eq!(
        nav.selected.as_deref(),
        Some("a"),
        "the first row, not a heading"
    );
    nav.move_by(&rows, 1);
    assert_eq!(
        nav.selected.as_deref(),
        Some("b"),
        "down skips both headings"
    );
    nav.move_by(&rows, -1);
    assert_eq!(nav.selected.as_deref(), Some("a"), "up skips them too");
    nav.move_by(&rows, -1);
    assert_eq!(
        nav.selected.as_deref(),
        Some("a"),
        "nothing above the first row"
    );
    nav.move_by(&rows, isize::MAX);
    assert_eq!(
        nav.selected.as_deref(),
        Some("c"),
        "the end is the last row, not DONE"
    );
    nav.move_by(&rows, isize::MIN);
    assert_eq!(nav.selected.as_deref(), Some("a"));
    nav.move_by(&rows, 2);
    assert_eq!(
        nav.selected.as_deref(),
        Some("c"),
        "a page counts rows, not headings"
    );

    let only_headings = vec![Entry::section("TEAM", None)];
    let mut nav = Navigation::new(View::Overview);
    nav.reconcile(&only_headings);
    assert_eq!(nav.selected, None);
    nav.move_by(&only_headings, 1);
    assert_eq!(nav.selected, None);
}

#[test]
fn an_agents_second_line_and_the_gaps_are_never_selected() {
    let row = |id: &str| Entry::text(id.into(), id.into(), String::new(), false);
    let rows = vec![
        Entry::gap("top"),
        Entry::section("FLOOR", None),
        row("agent:a"),
        Entry::note("agent:a", "└ now s1"),
        Entry::gap("floor"),
        row("agent:b"),
        Entry::note("agent:b", "└ 3 accepted"),
    ];
    let mut nav = Navigation::new(View::Overview);
    nav.reconcile(&rows);
    assert_eq!(nav.selected.as_deref(), Some("agent:a"));
    nav.move_by(&rows, 1);
    assert_eq!(
        nav.selected.as_deref(),
        Some("agent:b"),
        "its note and the gap are skipped"
    );
    nav.move_by(&rows, isize::MAX);
    assert_eq!(
        nav.selected.as_deref(),
        Some("agent:b"),
        "the last note is not the end"
    );
    assert!(
        rows.iter()
            .map(|entry| &entry.id)
            .collect::<std::collections::HashSet<_>>()
            .len()
            == rows.len(),
        "ids stay unique"
    );
}

#[test]
fn card_frames_use_the_menu_accent_and_success_marks_stay_green() {
    let board = board_with_history();
    let rows = entries(&board, View::Overview, false, &[], None);
    let mut nav = Navigation::new(View::Overview);
    nav.reconcile(&rows);
    let rendered = screen(&board, &nav, &rows, 84, 60, None);
    assert!(
        rendered
            .content
            .iter()
            .any(|cell| { cell.symbol() == "╭" && cell.fg == Color::Indexed(110) }),
        "card frames must match the menu accent"
    );
    assert!(
        !rendered.content.iter().any(|cell| {
            matches!(cell.symbol(), "╭" | "╰" | "─" | "│") && cell.fg == Color::Green
        }),
        "green is reserved for status"
    );
    assert!(
        rendered
            .content
            .iter()
            .any(|cell| { cell.symbol() == "✓" && cell.fg == Color::Green }),
        "successful steps keep their status color"
    );
}

#[test]
fn details_open_in_a_titled_dialog_over_the_existing_board() {
    let board = board();
    let mut rows = entries(&board, View::Overview, false, &[], None);
    let mut nav = Navigation::new(View::Overview);
    nav.reconcile(&rows);
    rows[nav.index].label = "Selected question".into();
    rows[nav.index].detail = "Complete question context".into();
    let background = screen(&board, &nav, &rows, 84, 40, None);
    nav.detail = true;
    let rendered = screen(&board, &nav, &rows, 84, 40, None);
    let text = plain(&rendered);
    assert!(text.contains("Selected question"), "{text}");
    assert!(text.contains("Complete question context"), "{text}");
    assert!(text.contains("Esc/q close"), "{text}");
    for row in 0..40 {
        assert_eq!(
            rendered[(0, row)],
            background[(0, row)],
            "board behind the dialog"
        );
        assert_eq!(
            rendered[(83, row)],
            background[(83, row)],
            "board behind the dialog"
        );
    }
}

#[test]
fn a_refresh_keeps_the_detail_target_or_closes_it_if_removed() {
    let mut rows = vec![
        Entry::text("first".into(), "First".into(), "One".into(), false),
        Entry::text("second".into(), "Second".into(), "Two".into(), false),
    ];
    let mut nav = Navigation::new(View::Activity);
    nav.reconcile(&rows);
    nav.detail = true;
    nav.detail_scroll = 12;
    rows.swap(0, 1);
    nav.reconcile(&rows);
    assert_eq!(nav.selected.as_deref(), Some("first"));
    assert_eq!(nav.index, 1);
    assert!(nav.detail);
    assert_eq!(nav.detail_scroll, 12, "refresh preserves scrolling");
    rows.pop();
    nav.reconcile(&rows);
    assert!(
        !nav.detail,
        "never show a different entry in the open dialog"
    );
    assert_eq!(nav.detail_scroll, 0);
}

/// The text area of the details dialog as `screen` draws it: next to the
/// selected row when it shows.
fn drawn_body(
    board: &Board,
    nav: &mut Navigation,
    rows: &[Entry],
    width: u16,
    height: u16,
) -> Rect {
    let open = std::mem::replace(&mut nav.detail, false);
    let buffer = screen(board, nav, rows, width, height, None);
    nav.detail = open;
    let anchor = (0..height).find(|&y| {
        (0..width)
            .map(|x| buffer[(x, y)].symbol())
            .collect::<String>()
            .contains('▸')
    });
    dialog_body_of(
        dialog_area(&rows[nav.index].detail, width, height, anchor, false),
        false,
    )
}

#[test]
fn dialog_wrapping_and_end_scrolling_reach_the_last_line_after_resize() {
    let board = board();
    let mut rows = entries(&board, View::Agents, false, &[], None);
    let mut nav = Navigation::new(View::Agents);
    nav.reconcile(&rows);
    nav.detail = true;
    rows[nav.index].detail = format!("{}\nFINAL LINE", "wide context ".repeat(80));
    for (width, height) in [(84, 30), (24, 12), (12, 8), (5, 5), (84, 30)] {
        nav.detail_scroll = dialog_scroll_max(&rows[nav.index].detail, width, height, false);
        let rendered = screen(&board, &nav, &rows, width, height, None);
        let body = drawn_body(&board, &mut nav, &rows, width, height);
        let text = (body.y..body.bottom())
            .map(|row| {
                (body.x..body.right())
                    .map(|column| rendered[(column, row)].symbol())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("");
        // The narrowest panes split words over multiple lines.
        assert!(
            text.ends_with("FINAL LINE") || text.trim_end().ends_with("LINE"),
            "{width}x{height}: {text}"
        );
    }
}

#[test]
fn details_wrap_without_losing_text_and_tiny_sizes_do_not_panic() {
    let mut board = board();
    board
        .details
        .insert("agent:executor-1".into(), "full context ".repeat(80));
    let rows = entries(&board, View::Agents, false, &[], None);
    let mut nav = Navigation::new(View::Agents);
    nav.reconcile(&rows);
    nav.detail = true;
    for width in [0, 1, 12, 38, 85] {
        for height in [0, 1, 3, 8, 59] {
            let rendered = screen(&board, &nav, &rows, width, height, None);
            assert_eq!(rendered.area.width, width);
            assert_eq!(rendered.area.height, height);
        }
    }
    assert!(rows[0].detail.contains(&"full context ".repeat(80)));
}

#[test]
fn steps_filter_history_and_role_catalog_is_secondary() {
    let mut board = board();
    board.steps = vec![StepRow {
        id: "done".into(),
        title: "finished".into(),
        status: StepStatus::Accepted,
        attempts: 1,
    }];
    let quiet = entries(&board, View::Steps, false, &[], None);
    assert!(
        !quiet.iter().any(|entry| entry.id.starts_with("step:")),
        "a done step waits behind c"
    );
    assert!(
        entries(&board, View::Steps, true, &[], None)
            .iter()
            .any(|entry| entry.id == "step:done")
    );
    let active = entries(&board, View::Agents, false, &[], None);
    assert!(!active.iter().any(|entry| entry.id == "role:tester"));
    assert!(
        entries(&board, View::Agents, true, &[], None)
            .iter()
            .any(|entry| entry.id == "role:tester")
    );
}

#[test]
fn the_shortest_layout_prioritizes_attention_counts() {
    let board = board();
    let nav = Navigation::new(View::Overview);
    let entries = entries(&board, nav.view, false, &[], None);
    for height in [1, 2, 3, 4, 7] {
        let text = plain(&screen(&board, &nav, &entries, 38, height, None));
        assert!(text.contains("1 need you"), "height {height}: {text}");
    }
}

#[test]
fn activity_details_preserve_multiline_event_text() {
    let full = format!("{}\nsecond line of the report", "x".repeat(300));
    let log = vec![serde_json::json!({"kind":"report", "at":1, "text":full}).to_string()];
    let entries = entries(&board(), View::Activity, false, &log, None);
    assert!(entries[0].detail.contains(&full));
    assert!(!entries[0].label.contains("second line"));
}

#[test]
fn shortcut_hints_fit_the_available_width() {
    let board = board();
    let nav = Navigation::new(View::Agents);
    let entries = entries(&board, nav.view, false, &[], None);
    for width in [6, 12, 38, 65, 85, 100, 130] {
        let text = plain(&screen(&board, &nav, &entries, width, 8, None));
        let footer = text.lines().last().unwrap();
        assert!(footer.contains('?'), "width {width}: {footer}");
        assert!(
            footer.chars().count() <= width as usize,
            "width {width}: {footer}"
        );
    }
}

#[test]
fn the_leaders_details_show_how_it_runs_and_what_waits_for_you() {
    let rows = entries(&board(), View::Overview, false, &[], None);
    let leader = rows.iter().find(|row| row.id == "leader").unwrap();
    for line in [
        "The leader: claude · high",
        "Pane: %2 · working",
        "Permissions: read-only · provider-managed · default",
        "Fallback: codex · gpt-5.5 · standby",
        "Plan approved: yes",
        "Paused: no",
        "Pending permissions: none",
    ] {
        assert!(leader.detail.contains(line), "{line}\n{}", leader.detail);
    }
    assert!(
        !rows.iter().any(|row| row.id.starts_with("permission:")),
        "nothing to approve, no row"
    );
}

#[test]
fn a_pending_leader_call_needs_you_with_its_exact_arguments() {
    let mut board = board();
    board.paused = true;
    board.permissions = vec![PermissionRow {
        id: "p7".into(),
        tool: "stop_agent".into(),
        effect: Effect::Destructive,
        arguments: r#"{"agent":"executor-1"}"#.into(),
    }];
    let quiet = attention(&self::board(), None);
    assert_eq!(attention(&board, None), quiet + 1);

    let rows = entries(&board, View::Overview, false, &[], None);
    let place = |id: &str| rows.iter().position(|row| row.id == id).unwrap();
    assert!(place("heading:NEEDS YOU") < place("permission:p7"));
    assert!(place("permission:p7") < place("heading:CTO"));
    let request = &rows[place("permission:p7")];
    assert!(request.attention);
    assert_eq!(
        request.label,
        r#"⚠ p7 stop_agent · destructive · {"agent":"executor-1"}"#
    );
    assert!(request.detail.contains("Effect: destructive"));
    assert!(
        request
            .detail
            .contains(r#"Arguments: {"agent":"executor-1"}"#)
    );

    let leader = &rows[place("leader")];
    assert!(leader.detail.contains("Paused: yes"), "{}", leader.detail);
    assert!(
        leader.detail.contains(
            "Pending permissions: 1\n  p7 stop_agent · destructive · {\"agent\":\"executor-1\"}"
        ),
        "{}",
        leader.detail
    );
}

#[test]
fn the_done_card_keeps_its_fixed_height_in_a_tall_pane() {
    let board = board_with_history();
    let rows = entries(&board, View::Overview, false, &[], None);
    let mut nav = Navigation::new(View::Overview);
    nav.reconcile(&rows);
    let text = plain(&screen(&board, &nav, &rows, 84, 200, None));
    let done: Vec<_> = text
        .lines()
        .skip_while(|line| !line.contains("╭─ DONE"))
        .take_while(|line| !line.starts_with('╰'))
        .collect();
    assert_eq!(done.len() - 1, DONE_ROWS, "{text}");
    assert!(text.contains(&format!(" 1–{DONE_ROWS} of 99 ─╯")), "{text}");
}

#[test]
fn a_finished_spec_is_one_row_and_its_details_list_its_steps() {
    let mut board = board();
    let step = |id: &str, attempts| StepRow {
        id: id.into(),
        title: format!("title {id}"),
        status: StepStatus::Accepted,
        attempts,
    };
    board.done_specs = vec![SpecRow {
        id: "H2f".into(),
        version: "1.78.0".into(),
        title: "Plan H2f replay".into(),
        steps: vec![step("H2f-execution", 1), step("H2f.1", 3), step("H2f.2", 1)],
    }];
    let rows = entries(&board, View::Overview, false, &[], None);
    let heading = rows.iter().find(|row| row.id == "heading:DONE").unwrap();
    assert_eq!(heading.label, "DONE · 1");
    assert_eq!(heading.tail, "3 steps · newest first");
    let spec = rows.iter().find(|row| row.id == "spec:H2f").unwrap();
    assert_eq!(spec.label, "✓ 1.78.0  Plan H2f replay");
    assert_eq!(spec.tail, "3 steps · 2 retries");
    for line in [
        "1.78.0 Plan H2f replay (H2f)",
        "✓ 1.78.1  title H2f-execution (H2f-execution)",
        "✓ 1.78.2  title H2f.1 ×3 (H2f.1)",
    ] {
        assert!(spec.detail.contains(line), "{line}\n{}", spec.detail);
    }
    assert!(
        !rows.iter().any(|row| row.id.starts_with("step:H2f")),
        "its steps are not rows of their own"
    );
}

#[test]
fn a_dialog_is_as_tall_as_its_content_and_opens_next_to_its_row() {
    let row_of = |buffer: &Buffer, y: u16| {
        (0..buffer.area.width)
            .map(|x| buffer[(x, y)].symbol())
            .collect::<String>()
    };
    let selected_y = |buffer: &Buffer| {
        (0..buffer.area.height)
            .find(|&y| row_of(buffer, y).contains('▸'))
            .unwrap()
    };
    let (width, height) = (84, 60);

    // A row near the top: the details open just below it.
    let board = board();
    let mut rows = entries(&board, View::Agents, false, &[], None);
    let mut nav = Navigation::new(View::Agents);
    nav.reconcile(&rows);
    rows[nav.index].detail = "first line\nsecond line".into();
    let row = selected_y(&screen(&board, &nav, &rows, width, height, None));
    nav.detail = true;
    let rendered = screen(&board, &nav, &rows, width, height, None);
    assert!(
        row_of(&rendered, row).contains('▸'),
        "the row stays in sight"
    );
    assert!(row_of(&rendered, row + 1).trim_start().starts_with('╭'));
    assert!(row_of(&rendered, row + 2).contains("first line"));
    assert!(row_of(&rendered, row + 3).contains("second line"));
    assert!(
        row_of(&rendered, row + 4).contains("Esc/q close"),
        "the hint row"
    );
    assert!(
        row_of(&rendered, row + 5).trim_start().starts_with('╰'),
        "as tall as its content"
    );
    assert_eq!(
        dialog_body(&rows[nav.index].detail, width, height, false).height,
        2
    );

    // The last done spec, at the bottom of a pane it fills: the details open
    // above it.
    let height = 40;
    let board = board_with_history();
    let rows = entries(&board, View::Overview, false, &[], None);
    let mut nav = Navigation::new(View::Overview);
    nav.reconcile(&rows);
    nav.move_by(&rows, isize::MAX);
    let row = selected_y(&screen(&board, &nav, &rows, width, height, None));
    nav.detail = true;
    let rendered = screen(&board, &nav, &rows, width, height, None);
    assert!(
        row_of(&rendered, row).contains('▸'),
        "the row stays in sight"
    );
    assert!(
        row_of(&rendered, row - 1).chars().nth(2) == Some('╰'),
        "row {row}:\n{}",
        plain(&rendered)
    );

    let long = "line\n".repeat(200);
    assert_eq!(
        dialog_body(&long, width, height, false).height,
        height - 2 - 2 - 1,
        "long details still take the pane less its margin, borders and hints"
    );
}

#[test]
fn an_idle_agent_shows_its_counts_where_its_step_would_be() {
    let mut board = board();
    let idle = &mut board.roles[0].agents[0];
    idle.now = None;
    idle.accepted = 11;
    idle.retries = 3;
    let rows = entries(&board, View::Overview, false, &[], None);
    let note = rows
        .iter()
        .find(|row| row.id == "note:agent:executor-1")
        .unwrap();
    assert_eq!(note.label, "└ 11 accepted · 3 retries");
    assert_eq!(note.tail, "", "nothing left alone at the far edge");
}

#[test]
fn a_review_the_leader_left_is_in_its_backlog_not_under_needs_you() {
    let board = board();
    let rows = entries(&board, View::Overview, false, &[], None);
    let position = |id: &str| rows.iter().position(|entry| entry.id == id);
    let backlog = position("heading:LEADER BACKLOG").expect("a LEADER BACKLOG card");
    assert_eq!(rows[backlog].label, "LEADER BACKLOG · 1");
    let stale = position("step:s0").unwrap();
    assert_eq!(stale, backlog + 1);
    assert_eq!(rows[stale].label, "⚠ s0  set up");
    assert_eq!(rows[stale].tail, "2h 5m");
    assert!(
        position("heading:CTO").unwrap() < backlog,
        "it follows the leader's card"
    );
    let needs_you: Vec<&str> = rows
        .iter()
        .skip(position("heading:NEEDS YOU").unwrap() + 1)
        .take_while(|entry| !entry.id.starts_with("gap:") && !entry.id.starts_with("heading:"))
        .map(|entry| entry.id.as_str())
        .collect();
    assert!(!needs_you.contains(&"step:s0"), "{needs_you:?}");
    assert_eq!(
        crate::leader::About::from_id("step:s0"),
        Some(crate::leader::About::Step("s0".into()))
    );

    let mut unknown = board;
    unknown.stale_review[0].waiting = None;
    let rows = entries(&unknown, View::Overview, false, &[], None);
    let stale = rows.iter().find(|entry| entry.id == "step:s0").unwrap();
    assert_eq!(
        stale.tail, "check failed",
        "no time known: its state instead"
    );
}

#[test]
fn the_leader_question_to_you_comes_first_under_needs_you() {
    let board = board();
    let rows = entries(&board, View::Overview, false, &[], Some("cannot deliver"));
    let needs_you = rows
        .iter()
        .position(|entry| entry.id == "heading:NEEDS YOU")
        .unwrap();
    assert_eq!(rows[needs_you + 1].id, "dispatcher");
    let asks = &rows[needs_you + 2];
    assert_eq!(asks.id, "leader-asks");
    assert_eq!(asks.label, "● leader asks: A or B for the runner?");
    assert!(
        asks.detail.contains("A or B for the runner?"),
        "{}",
        asks.detail
    );
    assert_eq!(
        crate::leader::About::from_id("leader-asks"),
        Some(crate::leader::About::General)
    );

    let mut answered = board;
    answered.leader_question = None;
    let rows = entries(&answered, View::Overview, false, &[], None);
    assert!(!rows.iter().any(|entry| entry.id == "leader-asks"));
}

#[test]
fn what_the_leader_is_reviewing_has_its_own_card_and_does_not_need_you() {
    let mut board = board();
    board.questions.clear();
    board.leader_question = None;
    board.leader_review = vec![StepRow {
        id: "s5".into(),
        title: "add login".into(),
        status: StepStatus::Reported,
        attempts: 1,
    }];
    let rows = entries(&board, View::Overview, false, &[], None);
    assert!(
        !rows.iter().any(|entry| entry.id == "heading:NEEDS YOU"),
        "nothing needs you"
    );
    let heading = rows
        .iter()
        .position(|entry| entry.id == "heading:LEADER REVIEWING")
        .expect("a LEADER REVIEWING card");
    assert_eq!(rows[heading].label, "LEADER REVIEWING · 1");
    assert_eq!(rows[heading + 1].id, "step:s5");
    let cto = rows
        .iter()
        .position(|entry| entry.id == "heading:CTO")
        .unwrap();
    let floor = rows
        .iter()
        .position(|entry| entry.id == "heading:FLOOR")
        .unwrap();
    assert!(
        cto < heading && heading < floor,
        "it follows the leader's card"
    );
    let nav = Navigation::new(View::Overview);
    let text = plain(&screen(&board, &nav, &rows, 84, 40, None));
    assert!(!text.lines().next().unwrap().contains("need you"), "{text}");
}

// A step that used every attempt is the leader's to settle (more attempts,
// another approach, or closing it), not a question for the user.
#[test]
fn a_step_that_failed_for_good_is_the_leaders_with_a_red_cross() {
    let mut board = board();
    let before = attention(&board, None);
    board.steps.push(StepRow {
        id: "B1-1-AT".into(),
        title: "Registry tests".into(),
        status: StepStatus::Exhausted,
        attempts: 6,
    });
    let rows = entries(&board, View::Overview, false, &[], None);
    assert!(
        !rows.iter().any(|entry| entry.id == "failed:B1-1-AT"),
        "the failed step is not under NEEDS YOU"
    );
    assert_eq!(
        attention(&board, None),
        before,
        "it adds nothing for the user"
    );
    assert!(StepStatus::Exhausted.waits_for_leader());
    assert_eq!(step_mark(StepStatus::Exhausted), '✕');
    assert_eq!(mark_color(Some('✕')), Some(Color::Red));
    assert_eq!(step_word(StepStatus::Exhausted), "failed");
    assert_ne!(
        step_word(StepStatus::Failed),
        "failed",
        "two statuses, one word"
    );
}

#[test]
fn the_accounts_card_sits_under_the_leader_with_a_switch_for_each() {
    use crate::board::AccountSwitch;
    let mut board = board();
    board.switches = vec![
        AccountSwitch {
            name: "codex".into(),
            enabled: true,
            five_hour: Some(19),
            week: Some(41),
            leader_on: true,
            leader: true,
            senior: true,
            floor: true,
            can_lead: true,
            kind: crate::providers::Kind::Claude,
        },
        AccountSwitch {
            name: "claude".into(),
            enabled: false,
            five_hour: Some(40),
            week: Some(22),
            leader_on: false,
            leader: true,
            senior: true,
            floor: false,
            can_lead: true,
            kind: crate::providers::Kind::Claude,
        },
        AccountSwitch {
            name: "claude_work".into(),
            enabled: false,
            five_hour: None,
            week: None,
            leader_on: true,
            leader: true,
            senior: true,
            floor: true,
            can_lead: true,
            kind: crate::providers::Kind::Claude,
        },
    ];
    let rows = entries(&board, View::Overview, false, &[], None);
    let place = |id: &str| {
        rows.iter()
            .position(|entry| entry.id == id)
            .unwrap_or_else(|| panic!("no {id}"))
    };
    assert!(place("leader") < place("heading:ACCOUNTS"));
    assert!(place("heading:ACCOUNTS") < place("account:codex"));
    assert_eq!(rows[place("heading:ACCOUNTS")].tail, "space on/off");

    let text = |id: &str| rows[place(id)].label.clone();
    assert!(
        text("account:codex").starts_with("[━━● on ]  codex"),
        "{}",
        text("account:codex")
    );
    assert!(
        text("account:codex").contains("5h 19%  wk 41%"),
        "{}",
        text("account:codex")
    );
    assert!(
        text("account:claude").starts_with("[○━━ off]  claude"),
        "{}",
        text("account:claude")
    );
    assert_eq!(rows[place("account:codex")].parts[0].1, Tone::On);
    assert_eq!(rows[place("account:claude")].parts[0].1, Tone::Muted);
    assert_eq!(
        rows[place("account:claude_work")].tail,
        "leader still on it"
    );
    assert_eq!(
        rows[place("account:codex")].tail,
        "",
        "on, and the leader on it: nothing to say"
    );
    assert!(
        leader_detail(&board).contains("codex on · claude off · claude_work off"),
        "{}",
        leader_detail(&board)
    );
}

#[test]
fn the_usage_view_shows_the_whole_teams_use_first() {
    let mut board = board();
    let rows = |board: &Board| entries(board, View::Usage, false, &[], None);
    assert!(
        !rows(&board)
            .iter()
            .any(|row| row.id.starts_with("history:")),
        "nothing until devws answers"
    );
    board.team_history = Some(crate::board_usage::TeamHistory::parse(
        "total\tteam\ttoday\t1500000\t3.20\t0\ntotal\tteam\tall\t746000000\t812.40\t1\n\
         agent\tleader\tall\t467000000\t500.00\t0\nagent\texecutor-32\tall\t42000000\t40.00\t0\n\
         model\tgpt-6.1-sol\tall\t32000000\t0.00\t1\n",
    ));
    let rows = rows(&board);
    let first = rows
        .iter()
        .position(|row| row.id == "heading:TEAM USAGE")
        .expect("a TEAM USAGE card");
    let accounts = rows
        .iter()
        .position(|row| row.id.starts_with("account:"))
        .unwrap();
    assert!(first < accounts, "the team's use comes first");
    let label = |id: &str| {
        rows.iter()
            .find(|row| row.id == id)
            .unwrap_or_else(|| panic!("no {id}"))
            .label
            .clone()
    };
    let total = label("history:total:team");
    assert!(
        total.contains("$3.20 1.5M") && total.contains("$812+ 746.0M"),
        "{total}"
    );
    let agents: Vec<_> = rows
        .iter()
        .filter(|row| row.id.starts_with("history:agent:"))
        .map(|row| row.id.as_str())
        .collect();
    assert_eq!(
        agents,
        ["history:agent:leader", "history:agent:executor-32"],
        "most used first"
    );
    assert!(
        label("history:model:gpt-6.1-sol").contains("$0.00+"),
        "an unpriced model is marked"
    );
}

#[test]
fn slices_waiting_for_the_user_are_under_needs_you() {
    use crate::slices::{Card, CardKind};
    let mut board = board();
    let card = |id: &str, kind| Card {
        id: id.into(),
        title: format!("Slice {id}"),
        kind,
        open: vec!["apps/desktop/dev.sh".into()],
        steps: vec!["Add 127.0.0.1:8080".into()],
        expect: vec!["The mock board is listed".into()],
        assumed: vec!["Units → percent".into()],
        unverified: vec![],
    };
    board.slices = vec![
        card("M01", CardKind::Check),
        card("M02", CardKind::Start),
        card("M03", CardKind::Questions(2)),
    ];
    board.references_page = Some("http://127.0.0.1:13100/team/t/".into());
    let rows = entries(&board, View::Overview, false, &[], None);
    let row = |id: &str| {
        rows.iter()
            .find(|row| row.id == id)
            .unwrap_or_else(|| panic!("no {id}"))
    };
    assert!(
        row("slice:M01")
            .detail
            .contains("http://127.0.0.1:13100/team/t/check/M01"),
        "a slice to check names its whole document: {}",
        row("slice:M01").detail
    );
    assert!(
        !row("slice:M02").detail.contains("/check/"),
        "a slice to start has no document yet"
    );
    assert!(
        row("slice:M01").label.contains("check slice M01"),
        "{}",
        row("slice:M01").label
    );
    let detail = &row("slice:M01").detail;
    for wanted in [
        "Open\n- apps/desktop/dev.sh",
        "Expect\n- The mock board is listed",
        "The leader assumed (look at these)\n- Units → percent",
    ] {
        assert!(detail.contains(wanted), "{wanted:?} in {detail}");
    }
    assert!(row("slice:M02").label.contains("slice M02 is next"));
    assert!(
        row("slice:M03")
            .label
            .contains("grilling you on slice M03: 2 questions")
    );
    let needs_you = rows
        .iter()
        .position(|row| row.id == "heading:NEEDS YOU")
        .unwrap();
    assert!(rows.iter().position(|row| row.id == "slice:M01").unwrap() > needs_you);
}

#[test]
fn a_busy_machine_shows_why_new_agents_wait() {
    let mut board = board();
    let find = |board: &Board| {
        entries(board, View::Overview, false, &[], None)
            .into_iter()
            .find(|entry| entry.id == "host")
    };
    assert!(find(&board).is_none(), "no card while the machine has room");
    board.host_busy = Some("this machine is busy: load 2.3 per CPU (limit 1.5)".into());
    let card = find(&board).expect("a HOST card");
    assert!(card.label.contains("new agents wait"), "{}", card.label);
    assert!(card.detail.contains("load 2.3 per CPU"), "{}", card.detail);
}

#[test]
fn the_leader_accounts_switch_the_codex_team_of_a_reviewed_task() {
    use crate::board::AccountSwitch;
    let switch = |name: &str, kind, can_lead| AccountSwitch {
        name: name.into(),
        enabled: true,
        five_hour: None,
        week: None,
        leader_on: false,
        leader: true,
        can_lead,
        senior: true,
        floor: true,
        kind,
    };
    let rows_of = |board: &Board| entries(board, View::Overview, false, &[], None);
    let find = |rows: &[Entry], id: &str| rows.iter().position(|entry| entry.id == id);
    let mut board = board();
    board.reviewed = true;
    board.switches = vec![
        switch("claude", crate::providers::Kind::Claude, true),
        switch("codex", crate::providers::Kind::Codex, false),
    ];

    let rows = rows_of(&board);
    let row = &rows[find(&rows, "codex-team").expect("a Codex team row")];
    assert!(
        row.label.starts_with("[○━━ off]  Codex team"),
        "{}",
        row.label
    );
    assert!(
        row.label.contains("Codex may not lead or write here"),
        "{}",
        row.label
    );
    assert!(
        row.detail.contains("read host files") && row.detail.contains("restart"),
        "{}",
        row.detail
    );
    // Codex is listed to lead even before the Codex team is on: its row says
    // what turning it on takes, so the switch is where the user looks.
    let codex = &rows[find(&rows, "group:cto:codex").expect("Codex is offered to lead")];
    assert!(
        codex.label.contains("off · needs the Codex team"),
        "{}",
        codex.label
    );
    assert!(codex.detail.contains("read host files"), "{}", codex.detail);
    assert!(find(&rows, "heading:LEADER ACCOUNTS") < find(&rows, "codex-team"));
    assert!(find(&rows, "codex-team") < find(&rows, "heading:SENIOR ACCOUNTS"));

    board.codex_team = true;
    board.switches[1].can_lead = true;
    let rows = rows_of(&board);
    let row = &rows[find(&rows, "codex-team").unwrap()];
    assert!(
        row.label.starts_with("[━━● on ]  Codex team"),
        "{}",
        row.label
    );
    assert!(
        row.label.contains("leader and writers may run on Codex"),
        "{}",
        row.label
    );
    assert!(find(&rows, "group:cto:codex").is_some());

    board.reviewed = false;
    assert_eq!(
        find(&rows_of(&board), "codex-team"),
        None,
        "a legacy task has no Codex team"
    );
    board.reviewed = true;
    board.switches.truncate(1);
    assert_eq!(
        find(&rows_of(&board), "codex-team"),
        None,
        "no account runs Codex"
    );
}

#[test]
fn each_worker_group_has_its_own_account_switches_and_opencode_is_floor_only() {
    use crate::board::AccountSwitch;
    let mut board = board();
    let switch =
        |name: &str, enabled: bool, senior: bool, floor: bool, is_opencode: bool| AccountSwitch {
            name: name.into(),
            enabled,
            five_hour: None,
            week: None,
            leader_on: false,
            leader: true,
            can_lead: !is_opencode,
            senior,
            floor,
            kind: if is_opencode {
                crate::providers::Kind::Opencode
            } else {
                crate::providers::Kind::Claude
            },
        };
    board.switches = vec![
        switch("codex", true, true, false, false),
        switch("claude", false, true, true, false),
        switch("zen", true, true, true, true),
    ];
    board.opencode.enabled = true;
    board.opencode.floor.enabled = true;
    board.opencode.floor.model = Some("opencode/deepseek-v4.1-flash".into());
    let rows = entries(&board, View::Overview, false, &[], None);
    let place = |id: &str| rows.iter().position(|entry| entry.id == id);
    let label = |id: &str| {
        rows[place(id).unwrap_or_else(|| panic!("no {id}"))]
            .label
            .clone()
    };

    assert!(place("heading:ACCOUNTS") < place("opencode:global"));
    assert!(place("opencode:global") < place("heading:LEADER ACCOUNTS"));
    assert!(place("heading:LEADER ACCOUNTS") < place("group:cto:codex"));
    assert!(place("group:cto:codex") < place("heading:SENIOR ACCOUNTS"));
    assert_eq!(place("group:cto:zen"), None, "only accounts that can lead");
    let leader_row = &rows[place("group:cto:codex").unwrap()];
    assert!(
        leader_row.label.starts_with("[━━● on ]  codex"),
        "{}",
        leader_row.label
    );
    assert!(
        leader_row
            .detail
            .contains("codex is on for the leader of this task: the leader may lead on it."),
        "{}",
        leader_row.detail
    );
    assert!(place("heading:SENIOR ACCOUNTS") < place("group:senior:codex"));
    assert!(place("group:senior:codex") < place("heading:FLOOR ACCOUNTS"));
    assert!(place("heading:FLOOR ACCOUNTS") < place("group:floor:codex"));
    assert!(place("group:floor:codex") < place("opencode:floor"));
    assert_eq!(
        place("opencode:senior"),
        None,
        "OpenCode is offered to the floor only"
    );
    assert_eq!(
        place("group:senior:zen"),
        None,
        "an opencode account is not a senior's"
    );
    assert_eq!(
        place("group:floor:zen"),
        None,
        "the OpenCode floor switch stands for it"
    );
    assert!(place("account:zen").is_some(), "its global switch stays");

    assert!(label("group:senior:codex").starts_with("[━━● on ]  codex"));
    assert!(label("group:floor:codex").starts_with("[○━━ off]  codex"));
    assert!(
        label("group:senior:claude").contains("off in ACCOUNTS above"),
        "{}",
        label("group:senior:claude")
    );
    assert!(label("group:senior:claude").starts_with("[○━━ off]"));
    assert!(
        label("opencode:floor").starts_with("[━━● on ]  opencode")
            && label("opencode:floor").contains("opencode/deepseek-v4.1-flash"),
        "{}",
        label("opencode:floor")
    );
    board.opencode.enabled = false;
    let rows = entries(&board, View::Overview, false, &[], None);
    let floor = rows
        .iter()
        .find(|entry| entry.id == "opencode:floor")
        .unwrap();
    assert!(floor.label.starts_with("[○━━ off]") && floor.label.contains("off in ACCOUNTS above"));
}

#[test]
fn a_group_account_row_shows_the_model_picked_for_the_task() {
    use crate::board::AccountSwitch;
    let mut board = board();
    board.switches = vec![AccountSwitch {
        name: "codex".into(),
        enabled: true,
        five_hour: None,
        week: None,
        leader_on: false,
        leader: true,
        senior: true,
        floor: true,
        can_lead: true,
        kind: crate::providers::Kind::Codex,
    }];
    board.opencode.floor.model = Some("opencode/glm-5.3-flash-free".into());
    board.group_models.insert(
        Group::Floor,
        [
            ("codex".to_string(), "gpt-6-luna".to_string()),
            (
                "opencode".to_string(),
                "deepseek/deepseek-flash".to_string(),
            ),
        ]
        .into(),
    );
    board.default_models.insert(
        Group::Senior,
        [(
            "codex".to_string(),
            vec!["gpt-6.2-sol".to_string(), "gpt-6.1-sol".to_string()],
        )]
        .into(),
    );
    let rows = entries(&board, View::Overview, false, &[], None);
    let row = |id: &str| rows.iter().find(|entry| entry.id == id).unwrap();
    assert!(
        row("group:floor:codex").label.ends_with("on · gpt-6-luna"),
        "a pick shows without a mark"
    );
    assert_eq!(row("group:floor:codex").tail, "enter: model");
    assert!(
        row("group:senior:codex")
            .label
            .ends_with("on · gpt-6.2-sol*, gpt-6.1-sol*"),
        "the defaults, each marked: {}",
        row("group:senior:codex").label
    );
    assert!(row("group:senior:codex").detail.contains("* the default"));
    assert!(
        row("opencode:floor")
            .label
            .contains("deepseek/deepseek-flash"),
        "the task's pick over the devws menu's: {}",
        row("opencode:floor").label
    );
    board.group_models.clear();
    let rows = entries(&board, View::Overview, false, &[], None);
    let label = &rows
        .iter()
        .find(|entry| entry.id == "opencode:floor")
        .unwrap()
        .label;
    assert!(
        label.contains("opencode/glm-5.3-flash-free*"),
        "the devws menu's model is OpenCode's default: {label}"
    );
}

#[test]
fn a_dialog_that_takes_a_message_has_an_input_box() {
    let mut buffer = Buffer::empty(Rect::new(0, 0, 60, 16));
    draw_dialog(
        &mut buffer,
        "B1-1-AT",
        "Blocked.",
        0,
        None,
        Message::Offered,
    );
    let text = plain(&buffer);
    assert!(
        text.contains("To the leader"),
        "the box is there before writing: {text}"
    );
    assert!(text.contains("Enter, m or a click to write"), "{text}");

    let mut buffer = Buffer::empty(Rect::new(0, 0, 60, 16));
    let long = "accept it if the checkpoint passed and then send the docs lane its order";
    draw_dialog(
        &mut buffer,
        "B1-1-AT",
        "Blocked.",
        0,
        None,
        Message::Writing(long),
    );
    let text = plain(&buffer);
    assert!(
        text.contains("its order▏"),
        "the end of a long text shows: {text}"
    );
    assert!(text.contains("Enter send · Esc cancel"), "{text}");

    let mut buffer = Buffer::empty(Rect::new(0, 0, 60, 16));
    draw_dialog(&mut buffer, "B1-1-AT", "Blocked.", 0, None, Message::Sent);
    assert!(
        plain(&buffer).contains("Sent to the leader ✓"),
        "{}",
        plain(&buffer)
    );

    let mut buffer = Buffer::empty(Rect::new(0, 0, 60, 16));
    draw_dialog(&mut buffer, "agent", "Details.", 0, None, Message::None);
    assert!(
        !plain(&buffer).contains("To the leader"),
        "no box where no message goes"
    );
}

#[test]
fn every_needs_you_row_takes_a_message_about_itself() {
    use crate::leader::About;
    assert_eq!(
        crate::leader::About::from_id("permission:p32"),
        Some(About::Permission("p32".into()))
    );
    assert_eq!(
        crate::leader::About::from_id("question:q7"),
        Some(About::Question("q7".into()))
    );
    assert_eq!(
        crate::leader::About::from_id("attention:hammer-5"),
        Some(About::Agent("hammer-5".into()))
    );
    assert_eq!(
        crate::leader::About::from_id("step:B1-1-AT"),
        Some(About::Step("B1-1-AT".into()))
    );
    assert_eq!(
        crate::leader::About::from_id("failed:B1-1-AT"),
        Some(About::Step("B1-1-AT".into()))
    );
    assert_eq!(
        crate::leader::About::from_id("leader"),
        Some(About::General)
    );
    assert_eq!(crate::leader::About::from_id("agent:hammer-5"), None);
    assert_eq!(crate::leader::About::from_id("account:codex"), None);
}

#[test]
fn a_needs_you_row_already_opened_or_answered_no_longer_calls() {
    let draw = |seen: Seen| {
        let mut entry = Entry::text(
            "permission:p1".into(),
            "⚠ p1 runner".into(),
            "x".into(),
            true,
        );
        entry.seen = seen;
        let area = Rect::new(0, 0, 30, 1);
        let mut buffer = Buffer::empty(area);
        entry_line(&entry, false, area, &mut buffer);
        let text: String = (0..30)
            .map(|x| buffer[(x, 0)].symbol().to_string())
            .collect();
        (text, buffer[(4, 0)].fg)
    };
    let (_, new) = draw(Seen::New);
    assert_eq!(new, Color::Yellow, "a new one calls");
    let (_, opened) = draw(Seen::Opened);
    assert_eq!(opened, SEEN.fg.unwrap(), "an opened one is grey");
    let (told, color) = draw(Seen::Told);
    assert_eq!(color, SEEN.fg.unwrap());
    assert!(told.trim_end().ends_with("✉ told"), "{told:?}");
}

#[test]
fn a_milestone_shows_what_it_did_not_verify() {
    use crate::board_plan::PlanPart;
    let mut board = board();
    board.plan = vec![PlanPart {
        id: "m1".into(),
        version: "1.0.0".into(),
        title: "Desktop app".into(),
        description: None,
        unverified: vec![
            "not run on macOS".into(),
            "mock firmware stays 1.0.0".into(),
        ],
        items: vec![],
        slice: None,
    }];
    let rows = entries(&board, View::Plan, false, &[], None);
    let row = rows
        .iter()
        .find(|row| row.id == "unverified:m1")
        .expect("a not-verified row under the milestone");
    assert!(
        row.label
            .contains("not verified: not run on macOS; mock firmware stays 1.0.0"),
        "{}",
        row.label
    );
    board.plan[0].unverified.clear();
    let rows = entries(&board, View::Plan, false, &[], None);
    assert!(!rows.iter().any(|row| row.id == "unverified:m1"));
}

#[test]
fn the_plan_view_says_what_each_code_builds_and_what_serves_it_now() {
    use crate::board_plan::{Helper, PlanItem, PlanPart, PlanTests};
    let mut board = board();
    let item = |id: &str, title: &str, status| PlanItem {
        id: id.into(),
        title: title.into(),
        status,
        agent: None,
        behavior: vec![format!("{title}, as the plan says")],
        acceptance: vec!["Protected tests pass unchanged".into()],
        dependencies: vec![],
        role: "hammer".into(),
        lane: "front".into(),
        files: vec!["web/src/components/**".into()],
        reads: vec![],
        reuse: vec!["the existing SystemFlowStage".into()],
        interfaces: vec![],
        errors: vec![],
        non_goals: vec![],
        latest: None,
        tests: None,
        helpers: vec![],
    };
    let mut d4 = item(
        "D4",
        "Move evidence inspectors, add system side panel",
        None,
    );
    d4.dependencies = vec!["D3".into(), "D4-AT".into()];
    d4.tests = Some(PlanTests {
        id: "D4-AT".into(),
        status: None,
        agent: None,
    });
    d4.helpers = vec![Helper {
        step: "D4-invariants-plan".into(),
        title: "D4-AT and D4, the complete invariants".into(),
        agent: Some("planner-20".into()),
    }];
    board.plan = vec![PlanPart {
        id: "D".into(),
        version: "1.134.0".into(),
        title: "Ledger Live/History workspaces".into(),
        description: None,
        unverified: vec![],
        slice: None,
        items: vec![
            item(
                "D3",
                "SystemFlowStage, node, legend",
                Some(StepStatus::Accepted),
            ),
            d4,
        ],
    }];

    let rows = entries(&board, View::Plan, false, &[], None);
    let labels: Vec<_> = rows.iter().map(|row| row.label.as_str()).collect();
    assert_eq!(
        labels,
        [
            "D  Ledger Live/History workspaces · 1.134.0  1/2",
            "✓ D3  SystemFlowStage, node, legend",
            "· D4  Move evidence inspectors, add system side panel",
            "   now: D4-invariants-plan · planner-20",
            "   tests first: D4-AT · waiting",
        ]
    );
    assert_eq!(rows[1].tail, "accepted");
    assert_eq!(rows[2].tail, "waiting");
    let detail = &rows[2].detail;
    for wanted in [
        "D4 · Move evidence inspectors, add system side panel",
        "Milestone D · Ledger Live/History workspaces · 1.134.0",
        "What it does\n- Move evidence inspectors, add system side panel, as the plan says",
        "Done when\n- Protected tests pass unchanged",
        "Tests first: D4-AT (waiting)",
        "Needs first: D3, D4-AT",
        "- D4-invariants-plan (planner-20): D4-AT and D4, the complete invariants",
    ] {
        assert!(
            detail.contains(wanted),
            "{wanted:?} missing from:\n{detail}"
        );
    }
}

#[test]
fn the_overview_says_what_is_being_built_now_in_plain_words() {
    use crate::board_plan::{Helper, PlanItem, PlanPart};
    let mut board = board();
    let item = |id: &str, title: &str, status| PlanItem {
        id: id.into(),
        title: title.into(),
        status,
        agent: None,
        behavior: vec![],
        acceptance: vec![],
        dependencies: vec![],
        role: "hammer".into(),
        lane: "front".into(),
        files: vec!["web/src/components/**".into()],
        reads: vec![],
        reuse: vec!["the existing SystemFlowStage".into()],
        interfaces: vec![],
        errors: vec![],
        non_goals: vec![],
        latest: None,
        tests: None,
        helpers: vec![],
    };
    let mut e1 = item("E1", "Remove legacy observations UI", None);
    e1.helpers = vec![Helper {
        step: "E1-plan-refresh".into(),
        title: "Re-check the E1 plan".into(),
        agent: Some("planner-20".into()),
    }];
    board.plan = vec![
        PlanPart {
            id: "D".into(),
            version: "1.134.0".into(),
            title: "Ledger workspaces".into(),
            description: None,
            unverified: vec![],
            slice: None,
            items: vec![item("D6", "Ledger runbook", Some(StepStatus::Accepted))],
        },
        PlanPart {
            id: "E".into(),
            version: "1.135.0".into(),
            title: "Retire observations UI".into(),
            description: Some(
                "The old observations screens go; their reads move to the new pages.".into(),
            ),
            unverified: vec![],
            slice: None,
            items: vec![
                item("E0", "Already done", Some(StepStatus::Accepted)),
                e1,
                item("E2", "Remove dead read APIs", None),
            ],
        },
    ];

    let rows = entries(&board, View::Overview, false, &[], None);
    let labels: Vec<_> = rows.iter().map(|row| row.label.as_str()).collect();
    let card = labels
        .iter()
        .position(|label| label.starts_with("BUILDING"))
        .expect("a BUILDING card");
    assert_eq!(
        &labels[card..card + 6],
        [
            "BUILDING · E 1/3",
            "◆ Retire observations UI",
            "  ── steps still to do ──",
            "· E1  Remove legacy observations UI",
            "   now: E1-plan-refresh · planner-20",
            "· E2  Remove dead read APIs",
        ],
        "the first unfinished part, its unfinished items only"
    );
}

#[test]
fn a_narrow_header_still_names_every_view() {
    let board = board();
    let nav = Navigation::new(View::Overview);
    let text: String = header(&board, &nav, 63, None)
        .iter()
        .flat_map(|line| line.spans.iter().map(|span| span.content.to_string()))
        .collect();
    for view in View::ALL {
        assert!(
            text.contains(view.name()),
            "{} missing from {text:?}",
            view.name()
        );
    }
}
#[test]
fn a_revision_waiting_for_you_shows_what_it_changes() {
    let mut board = board();
    board.approval = Some(crate::board::Approval {
        revision: 49,
        why: "it changes the plan (goal, non-goals, decisions or scopes)".into(),
        changes: vec![
            "Adds R10 (back lane, bugfix, strict): Every event key is on its graph. May change: backend/app/Flow/**".into(),
            "Changes the goal to: Watch every system".into(),
        ],
    });
    let rows = entries(&board, View::Overview, false, &[], None);
    let row = rows.iter().find(|entry| entry.id == "approval:49").unwrap();
    assert_eq!(
        row.label,
        "◆ revision 49 waits for your yes or no (2 changes)"
    );
    assert!(
        row.detail
            .contains("Revision 49 needs you: it changes the plan"),
        "{}",
        row.detail
    );
    assert!(
        row.detail
            .contains("- Adds R10 (back lane, bugfix, strict)"),
        "{}",
        row.detail
    );
    assert!(
        row.detail
            .contains("- Changes the goal to: Watch every system"),
        "{}",
        row.detail
    );
    let heading = rows
        .iter()
        .position(|entry| entry.id == "heading:NEEDS YOU")
        .unwrap();
    let at = rows
        .iter()
        .position(|entry| entry.id == "approval:49")
        .unwrap();
    assert!(heading < at, "it is under NEEDS YOU");
}

#[test]
fn the_overview_says_where_to_open_the_preview() {
    let quiet = board();
    let mut board = board();
    board.preview = Some("http://127.0.0.1:13000 · 3h40 left".into());
    let rows = entries(&board, View::Overview, false, &[], None);
    assert!(rows.iter().any(|entry| entry.id == "heading:PREVIEW"));
    let preview = rows.iter().find(|entry| entry.id == "preview").unwrap();
    assert_eq!(preview.label, "◆ http://127.0.0.1:13000 · 3h40 left");
    assert!(
        !entries(&quiet, View::Overview, false, &[], None)
            .iter()
            .any(|entry| entry.id == "heading:PREVIEW"),
        "no preview, no section"
    );
}

#[test]
fn references_waiting_for_you_say_where_to_see_them() {
    let mut board = board();
    board.references = vec![crate::board::ReferencesRow {
        step: "G9".into(),
        agent: "designer-10".into(),
        round: 2,
        items: vec![
            crate::board::ReferenceItem {
                id: "r1".into(),
                note: "dense table".into(),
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
    }];
    board.references_page = Some("http://127.0.0.1:13100/team/t/".into());
    let rows = entries(&board, View::Overview, false, &[], None);
    let row = rows
        .iter()
        .find(|entry| entry.id == "references:G9")
        .unwrap();
    assert_eq!(row.label, "▣ 2 IMAGES TO APPROVE · G9  ▸ Enter: see them");
    assert_eq!(
        row.parts[1],
        ("2 IMAGES TO APPROVE · G9".chars().count(), Tone::Link),
        "it looks like something to open"
    );
    assert!(
        row.detail.starts_with(
            "designer-10 made 2 images for G9. Nothing is planned until you approve them."
        ),
        "{}",
        row.detail
    );
    assert!(
        row.detail
            .contains("http://127.0.0.1:13100/team/t/review/G9"),
        "{}",
        row.detail
    );
    assert!(
        row.detail.contains("- r1 (image): dense table"),
        "{}",
        row.detail
    );
    assert!(
        row.detail.contains("- r2 (HTML mockup): cards"),
        "{}",
        row.detail
    );
    let heading = rows
        .iter()
        .position(|entry| entry.id == "heading:NEEDS YOU")
        .unwrap();
    let at = rows
        .iter()
        .position(|entry| entry.id == "references:G9")
        .unwrap();
    assert_eq!(at, heading + 1, "first under NEEDS YOU");
}

#[test]
fn the_overview_always_says_where_to_give_images() {
    let mut board = board();
    board.references_page = Some("http://127.0.0.1:13100/team/t/".into());
    board.given_references = 2;
    let rows = entries(&board, View::Overview, false, &[], None);
    let row = rows
        .iter()
        .find(|entry| entry.id == "references-page")
        .unwrap();
    assert_eq!(
        row.label,
        "◆ http://127.0.0.1:13100/team/t/ · 2 images of yours · y: copy link · i: images"
    );
    assert_eq!(row.parts[1].1, Tone::Link);
    assert!(
        row.detail.contains("drop or paste examples"),
        "{}",
        row.detail
    );
}

#[test]
fn cards_keep_their_frames_when_one_is_too_tall_and_it_scrolls() {
    let mut entries = vec![Entry::section("NEEDS YOU", None)];
    entries.push(Entry::text("a".into(), "a".into(), String::new(), false));
    entries.push(Entry::section("BUILDING", None));
    for row in 0..30 {
        entries.push(Entry::text(
            format!("b{row}"),
            "b".into(),
            String::new(),
            false,
        ));
    }
    entries.push(Entry::section("CTO", None));
    entries.push(Entry::text(
        "leader".into(),
        "leader".into(),
        String::new(),
        false,
    ));
    let cards = cards(&entries).unwrap();
    // 3 + 32 + 3 rows do not fit in 20: BUILDING scrolls in what is left.
    assert_eq!(card_heights(&cards, 20), Some(vec![1, 12, 1]));
    assert_eq!(
        card_heights(&cards, 40),
        Some(vec![1, 30, 1]),
        "all of it when it fits"
    );
    assert_eq!(card_heights(&cards, 8), None, "too short even to scroll");
}

#[test]
fn cards_too_many_for_the_pane_keep_their_frames_and_follow_the_selection() {
    let mut board = board();
    for number in 0..40 {
        board
            .questions
            .push(format!("q{number} what about {number}?"));
    }
    let rows = entries(&board, View::Overview, false, &[], None);
    let mut nav = Navigation::new(View::Overview);
    nav.reconcile(&rows);
    let last = rows
        .iter()
        .rposition(|entry| entry.kind == Kind::Row)
        .unwrap();
    nav.index = last;
    nav.selected = Some(rows[last].id.clone());
    let (screen, map) = screen_map(&board, &nav, &rows, 84, 30, None);
    let text = plain(&screen);
    assert!(text.contains("╭─"), "the cards keep their frames:\n{text}");
    assert!(!text.contains(" ▌"), "no plain list:\n{text}");
    assert!(
        map.rows.iter().any(|(_, index)| *index == last),
        "the selected row is in sight:\n{text}"
    );
}

#[test]
fn a_long_question_reads_point_by_point() {
    let text = "the code contradicts four points. (A) coverage: inside data? (B) Team without run: 422? My proposal if you say ok: A data.";
    assert_eq!(
        paragraphs(text),
        "the code contradicts four points.\n\n(A) coverage: inside data?\n\n(B) Team without run: 422?\n\nMy proposal if you say ok: A data."
    );
    assert_eq!(
        paragraphs("a plain (sentence) stays"),
        "a plain (sentence) stays"
    );
}

#[test]
fn a_step_tells_what_it_does_which_files_and_the_latest_from_its_agent() {
    use crate::board_plan::{Latest, PlanItem, PlanPart};
    let mut board = board();
    board.plan = vec![PlanPart {
        id: "FR-M1".into(),
        version: "1.2.0".into(),
        title: "Refactor foundation".into(),
        description: None,
        unverified: vec![],
        slice: None,
        items: vec![PlanItem {
            id: "FR-METRICS".into(),
            title: "Serve KPI tiles per system".into(),
            status: Some(StepStatus::Ordered),
            agent: Some("hammer-74".into()),
            behavior: vec!["GET /systems/{key}/metrics returns the tiles".into()],
            acceptance: vec!["The metrics tests pass".into()],
            dependencies: vec!["FR-METRICS-AT".into()],
            role: "hammer".into(),
            lane: "back".into(),
            files: vec!["backend/app/Metrics/**".into()],
            reads: vec!["backend/app/Systems/Registry.php".into()],
            reuse: vec!["the existing ObservationPageResource".into()],
            interfaces: vec!["GET /systems/{key}/metrics".into()],
            errors: vec!["404 for an unknown system".into()],
            non_goals: vec!["No caching".into()],
            latest: Some(Latest {
                agent: "hammer-74".into(),
                at: crate::log::now() - 600,
                text: "Done: the route and the resource. (A) tiles (B) totals".into(),
            }),
            tests: None,
            helpers: vec![],
        }],
    }];
    let rows = entries(&board, View::Overview, false, &[], None);
    let about = rows.iter().find(|row| row.id == "about:FR-M1").unwrap();
    assert_eq!(about.label, "◆ Refactor foundation", "the milestone, short");
    assert!(
        about
            .detail
            .contains("It builds: Serve KPI tiles per system."),
        "without a description, what its steps build: {}",
        about.detail
    );
    assert!(
        about.detail.contains("Files: backend/app/Metrics/**"),
        "{}",
        about.detail
    );
    let step = rows.iter().find(|row| row.id == "item:FR-METRICS").unwrap();
    for part in [
        "Who: hammer-74 (hammer, back lane)",
        "What it does\n- GET /systems/{key}/metrics returns the tiles",
        "Files it changes\n- backend/app/Metrics/**",
        "Files it reads, without changing them\n- backend/app/Systems/Registry.php",
        "Code it builds on\n- the existing ObservationPageResource",
        "Interfaces it serves",
        "Errors it handles\n- 404 for an unknown system",
        "Not part of it\n- No caching",
        "Done when\n- The metrics tests pass",
        "Latest from hammer-74 (10 min ago)",
        "\n\n(B) totals",
    ] {
        assert!(
            step.detail.contains(part),
            "no {part:?} in:\n{}",
            step.detail
        );
    }
}

/// A plan part that is a slice, with `status`.
fn slice_part(id: &str, title: &str, status: crate::slices::Status) -> crate::board_plan::PlanPart {
    crate::board_plan::PlanPart {
        id: id.into(),
        version: "1.1.0".into(),
        title: title.into(),
        description: None,
        items: vec![],
        unverified: vec!["not run on the phone".into()],
        slice: Some(crate::board_plan::SliceView {
            status,
            internal: false,
            check: crate::execution::CheckCard {
                open: vec!["apps/desktop/dev.sh".into()],
                steps: vec!["Open the login screen".into()],
                expect: vec!["The form shows".into()],
            },
            assumed: vec![],
            questions: vec![crate::slices::Question {
                id: "q1".into(),
                question: "Remember me?".into(),
                recommendation: "no".into(),
                answer: Some("yes, for 30 days".into()),
            }],
            verdicts: vec![],
            waits: None,
        }),
    }
}

#[test]
fn the_plan_marks_each_slice_with_its_status_and_its_check_card() {
    use crate::slices::Status;
    let mut board = board();
    let mut queued = slice_part(
        "S2",
        "Profile page",
        Status::Queued {
            why: "S2-B1 waits for the user's check of slice S1 (Login form), which slice S2 builds on".into(),
        },
    );
    queued.slice.as_mut().unwrap().waits = Some(
        "S2-B1 waits for the user's check of slice S1 (Login form), which slice S2 builds on"
            .into(),
    );
    board.plan = vec![
        slice_part("S1", "Login form", Status::WaitsForCheck),
        queued,
    ];
    let rows = entries(&board, View::Plan, false, &[], None);
    let labels: Vec<&str> = rows.iter().map(|row| row.label.as_str()).collect();
    assert!(
        labels.contains(&"● S1  Login form · slice · waits for your check  0/0"),
        "{labels:#?}"
    );
    assert!(
        labels.contains(&"○ S2  Profile page · slice · queued  0/0"),
        "{labels:#?}"
    );
    let waits = rows.iter().find(|row| row.id == "slice-waits:S2").unwrap();
    assert!(
        waits
            .label
            .contains("waits for the user's check of slice S1"),
        "{}",
        waits.label
    );
    let card = rows.iter().find(|row| row.id == "slice-card:S1").unwrap();
    assert_eq!(card.label, "  Check card: Open the login screen");
    for part in [
        "Open: apps/desktop/dev.sh",
        "1. Open the login screen",
        "- The form shows",
        "Remember me? → yes, for 30 days (recommended: no)",
        "Not verified:\n- not run on the phone",
    ] {
        assert!(card.detail.contains(part), "{part}: {}", card.detail);
    }
}

#[test]
fn a_plan_without_slices_has_no_slice_rows() {
    let board = board();
    let rows = entries(&board, View::Plan, false, &[], None);
    assert!(
        rows.iter().all(|row| !row.id.starts_with("slice")),
        "{:?}",
        rows.iter().map(|row| &row.id).collect::<Vec<_>>()
    );
}

#[test]
fn the_overview_shows_the_slice_map_with_how_many_are_checked() {
    use crate::slices::Status;
    let mut board = board();
    board.plan = vec![
        slice_part("S1", "Login form", Status::Yes),
        slice_part(
            "S2",
            "Profile page",
            Status::InProgress { done: 1, total: 3 },
        ),
        slice_part("S3", "Settings", Status::WaitsForStart),
    ];
    let rows = entries(&board, View::Overview, false, &[], None);
    let heading = rows
        .iter()
        .position(|row| row.label == "SLICES · 1 of 3 checked")
        .expect("the SLICES card");
    let map: Vec<&str> = rows[heading + 1..heading + 4]
        .iter()
        .map(|row| row.label.as_str())
        .collect();
    assert_eq!(
        map,
        [
            "✓ S1  Login form · Yes: checked",
            "◐ S2  Profile page · in progress · 1/3 done",
            "● S3  Settings · waits for you to start it",
        ]
    );
    let row = &rows[heading + 1];
    assert_eq!(row.id, "slice-map:S1");
    assert!(row.detail.contains("Check card"), "{}", row.detail);
}

#[test]
fn no_slices_no_slice_card_and_no_slice_count() {
    let board = board();
    let rows = entries(&board, View::Overview, false, &[], None);
    assert!(rows.iter().all(|row| !row.label.starts_with("SLICES")));
    assert_eq!(slice_count(&board), None);
}

#[test]
fn progress_counts_the_checked_slices() {
    use crate::slices::Status;
    let mut board = board();
    board.plan = vec![
        slice_part("S1", "Login form", Status::Change { follow_up: None }),
        slice_part("S2", "Profile page", Status::WaitsForCheck),
    ];
    assert_eq!(slice_count(&board), Some((1, 2)));
    let summary = progress_summary(&board);
    assert!(summary.contains(" · slices 1/2 checked · "), "{summary}");
    board.plan.clear();
    assert!(!progress_summary(&board).contains("slices"));
}
