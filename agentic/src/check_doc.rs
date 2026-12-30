//! The check document of a slice the user checks: the builders' test guides,
//! one per step, committed with the work as `docs/checks/<slice>/<step>.md`
//! (two steps never write the same file), and the document
//! devAgentics assembles from it and its own records when the slice's check
//! card goes to the user. A check card written in the plan, before the work
//! exists, cannot say what was built, where it is or what was proven.

use anyhow::{Result, bail};
use std::path::Path;

/// Where the builder of `step` commits its test guide for slice `slice`.
pub fn guide_path(slice: &str, step: &str) -> String {
    format!("docs/checks/{slice}/{step}.md")
}

/// The headings a guide must have, in its order.
pub const HEADINGS: [&str; 4] = ["What it does", "Before you start", "Steps", "Limits"];

/// The builder's test guide for the user.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Guide {
    pub does: String,
    pub before: String,
    pub steps: Vec<GuideStep>,
    pub limits: String,
}

/// One step of a guide: what to do, and what the user should see.
#[derive(Clone, Debug, PartialEq)]
pub struct GuideStep {
    pub action: String,
    pub expect: String,
}

/// A guide the builder can copy, for a report refused without one.
pub fn template(slice: &str, step: &str) -> String {
    format!(
        "# Check: {slice} · {step}\n\n## What it does\nTwo or three plain sentences for the user.\n\n\
         ## Before you start\nWhat to install or run first, from which folder, and how long it takes. \"Nothing\" if nothing.\n\n\
         ## Steps\n1. The exact action: a command (with the folder it runs in) or what to click.\n   → What the user should see.\n\n\
         ## Limits\nWhat does not work yet, or only in part. \"None known\" if none.\n"
    )
}

/// Reads a guide. A missing heading, an empty Steps list or a step without
/// its `→` expectation is an error that names it.
pub fn parse(markdown: &str) -> Result<Guide> {
    let mut sections: Vec<(String, Vec<&str>)> = Vec::new();
    for line in markdown.lines() {
        if let Some(heading) = line.strip_prefix("## ") {
            sections.push((heading.trim().to_string(), Vec::new()));
        } else if let Some((_, body)) = sections.last_mut() {
            body.push(line);
        }
    }
    let section = |name: &str| {
        sections
            .iter()
            .find(|(heading, _)| heading.eq_ignore_ascii_case(name))
            .map(|(_, body)| body.join("\n").trim().to_string())
    };
    let missing: Vec<&str> = HEADINGS
        .iter()
        .copied()
        .filter(|heading| section(heading).is_none_or(|body| body.is_empty()))
        .collect();
    if !missing.is_empty() {
        bail!(
            "the test guide has no (or an empty) {}",
            missing
                .iter()
                .map(|heading| format!("\"## {heading}\""))
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
    let steps = steps(&section("Steps").unwrap_or_default())?;
    Ok(Guide {
        does: section("What it does").unwrap_or_default(),
        before: section("Before you start").unwrap_or_default(),
        steps,
        limits: section("Limits").unwrap_or_default(),
    })
}

/// The numbered items of a Steps section, each split at its `→`.
fn steps(body: &str) -> Result<Vec<GuideStep>> {
    let mut items: Vec<String> = Vec::new();
    for line in body.lines() {
        let trimmed = line.trim();
        let numbered = trimmed
            .split_once(". ")
            .filter(|(number, _)| !number.is_empty() && number.chars().all(|c| c.is_ascii_digit()));
        match (numbered, items.last_mut()) {
            (Some((_, text)), _) => items.push(text.to_string()),
            (None, Some(item)) if !trimmed.is_empty() => {
                item.push('\n');
                item.push_str(trimmed);
            }
            _ => {}
        }
    }
    if items.is_empty() {
        bail!("the test guide's \"## Steps\" has no numbered step (\"1. …\")");
    }
    items
        .iter()
        .enumerate()
        .map(|(index, item)| {
            let Some((action, expect)) = item.split_once('→') else {
                bail!(
                    "step {} of the test guide says what to do but not what the user should see: add \"→ …\"",
                    index + 1
                );
            };
            let (action, expect) = (action.trim(), expect.trim());
            if action.is_empty() || expect.is_empty() {
                bail!("step {} of the test guide needs both an action and \"→ what you see\"", index + 1);
            }
            Ok(GuideStep {
                action: action.to_string(),
                expect: expect.to_string(),
            })
        })
        .collect()
}

/// The guide of `step` in slice `slice` at `commit` in `worktree`; None
/// when the commit has no such file.
pub fn read(worktree: &Path, commit: &str, slice: &str, step: &str) -> Result<Option<Guide>> {
    let path = guide_path(slice, step);
    let listed = crate::checks::git(worktree, &["ls-tree", "--name-only", commit, "--", &path])?;
    if listed.trim().is_empty() {
        return Ok(None);
    }
    let text = crate::checks::git(worktree, &["show", &format!("{commit}:{path}")])?;
    parse(&text).map(Some)
}

/// One line of a document section.
#[derive(Clone, Debug, PartialEq)]
pub enum Line {
    Text(String),
    Item(String),
    /// A command or path, shown as code.
    Code(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    pub heading: String,
    pub lines: Vec<Line>,
}

/// The whole check document of one slice.
#[derive(Clone, Debug, PartialEq)]
pub struct Document {
    pub slice: String,
    pub title: String,
    pub sections: Vec<Section>,
}

/// The section headings, in their order.
pub const SECTIONS: [&str; 8] = [
    "What this slice is",
    "What the team made",
    "Where it is",
    "How to test it",
    "What was already proven",
    "What nobody verified",
    "What the leader assumed for you",
    "How to answer",
];

/// Where the assembled document of slice `slice` is kept for Telegram.
pub fn kept_path(task: &crate::task::Task, slice: &str) -> std::path::PathBuf {
    task.dir().join("checks").join(format!("{slice}.md"))
}

/// The check document of slice `slice`, from the task's own records: its
/// plan, the builders' last reports, the merges and their files, the guides
/// at the task branch, the checks and the reviews.
pub fn assemble(
    task: &crate::task::Task,
    state: &crate::state::State,
    slice: &str,
) -> Result<Document> {
    let milestone = state
        .application
        .milestones
        .get(slice)
        .ok_or_else(|| anyhow::anyhow!("there is no slice {slice}"))?;
    let config = task.config()?;
    let reports = last_reports(&task.log_lines()?);
    let merges: Vec<&crate::integration::MergeRecord> = state
        .merges
        .iter()
        .filter(|merge| milestone.required.contains(&merge.step))
        .collect();
    let worktree_of = |name: &str| {
        config
            .repos
            .iter()
            .find(|repo| repo.name == name)
            .map(|repo| {
                repo.worktree
                    .canonicalize()
                    .unwrap_or_else(|_| repo.worktree.clone())
            })
    };
    let card = crate::slices::cards(state)
        .into_iter()
        .find(|card| card.id == slice);

    let mut what = vec![Line::Text(milestone.title.clone())];
    if let Some(description) = &milestone.description {
        what.push(Line::Text(description.clone()));
    }

    let mut made = Vec::new();
    for step in &milestone.required {
        let title = state
            .steps
            .iter()
            .find(|found| &found.id == step)
            .map(|found| found.title.clone())
            .unwrap_or_default();
        made.push(Line::Item(format!("{step} · {title}")));
        if let Some(report) = reports.get(step) {
            made.push(Line::Text(format!("The builder: {report}")));
        }
        for merge in merges.iter().filter(|merge| &merge.step == step) {
            made.push(Line::Text(format!(
                "Merged as {} in {}:",
                short(&merge.commit),
                merge.repo
            )));
            if let Some(worktree) = worktree_of(&merge.repo) {
                for file in changed_files(&worktree, &merge.commit) {
                    made.push(Line::Code(file));
                }
            }
        }
    }

    let repo_names: Vec<String> = {
        let mut names: Vec<String> = merges.iter().map(|merge| merge.repo.clone()).collect();
        if names.is_empty() {
            names = config.repos.iter().map(|repo| repo.name.clone()).collect();
        }
        names.dedup();
        names
    };
    let mut place = Vec::new();
    let mut folders = Vec::new();
    for name in &repo_names {
        let Some(worktree) = worktree_of(name) else {
            continue;
        };
        let head = crate::checks::head(&worktree).unwrap_or_default();
        place.push(Line::Item(format!(
            "Repo {name}, branch {}, at commit {}",
            config.branch,
            short(&head)
        )));
        place.push(Line::Code(worktree.display().to_string()));
        folders.push(worktree);
    }

    let mut test = Vec::new();
    if let Some(folder) = folders.first() {
        test.push(Line::Text("Run every command from this folder:".into()));
        test.push(Line::Code(format!("cd {}", folder.display())));
    }
    let mut guides = 0;
    let mut cannot_run: Vec<String> = Vec::new();
    for step in &milestone.required {
        let guide = folders
            .iter()
            .find_map(|folder| read(folder, "HEAD", slice, step).ok().flatten());
        let Some(guide) = guide else { continue };
        guides += 1;
        test.push(Line::Text(format!("Step {step}: {}", guide.does)));
        test.push(Line::Text(format!("Before you start: {}", guide.before)));
        for (index, item) in guide.steps.iter().enumerate() {
            test.push(Line::Item(format!(
                "{}. {} → {}",
                index + 1,
                item.action,
                item.expect
            )));
        }
        test.push(Line::Text(format!("Limits: {}", guide.limits)));
        for review in reviews_of(state, step) {
            for result in &review.guide {
                if result.result == crate::reviews::GuideOutcome::CannotRun {
                    let action = guide
                        .steps
                        .get(result.step.saturating_sub(1))
                        .map(|item| item.action.as_str())
                        .unwrap_or_default();
                    cannot_run.push(format!(
                        "{step}, step {}: {action} (the reviewer could not run it: {})",
                        result.step, result.reason
                    ));
                }
            }
        }
    }
    if guides == 0 {
        test.push(Line::Text(
            "The builder wrote no test guide for this slice: only the plan's check below.".into(),
        ));
    }
    if let Some(check) = milestone.slice.as_ref().map(|slice| &slice.check) {
        let planned: Vec<Line> = check
            .open
            .iter()
            .map(|open| Line::Item(format!("Open: {open}")))
            .chain(
                check
                    .steps
                    .iter()
                    .map(|step| Line::Item(format!("Do: {step}"))),
            )
            .chain(
                check
                    .expect
                    .iter()
                    .map(|expect| Line::Item(format!("Expect: {expect}"))),
            )
            .collect();
        if !planned.is_empty() {
            test.push(Line::Text("The plan's check:".into()));
            test.extend(planned);
        }
    }

    let mut proven = Vec::new();
    if let Some(evidence) = state.milestone_evidence.get(slice) {
        for phase in &evidence.phases {
            proven.push(Line::Item(format!(
                "Check {}: {:?} in {} s",
                phase.profile, phase.outcome, phase.seconds
            )));
        }
    }
    for step in &milestone.required {
        for review in reviews_of(state, step) {
            let verdict = review
                .verdict
                .as_ref()
                .map(|verdict| format!("{verdict:?}"))
                .unwrap_or_else(|| "no verdict".into());
            proven.push(Line::Item(format!(
                "Review {} of {step} by {}: {verdict}",
                review.id, review.reviewer
            )));
            for finding in review.findings.iter().filter(|finding| finding.blocking) {
                proven.push(Line::Text(format!(
                    "Sent back: {} ({}:{}){}",
                    first_line(&finding.rationale),
                    finding.file,
                    finding.line,
                    finding
                        .resolution
                        .as_ref()
                        .map(|resolution| format!(", resolved: {}", first_line(resolution)))
                        .unwrap_or_default()
                )));
            }
        }
    }
    if proven.is_empty() {
        proven.push(Line::Text(
            "No check or review is recorded for this slice.".into(),
        ));
    }

    let mut unverified: Vec<Line> = state
        .milestone_unverified
        .get(slice)
        .into_iter()
        .flatten()
        .map(|line| Line::Item(line.clone()))
        .collect();
    unverified.extend(cannot_run.into_iter().map(Line::Item));
    if unverified.is_empty() {
        unverified.push(Line::Text(
            "Nothing is listed: the checks and reviews covered what the plan named.".into(),
        ));
    } else {
        unverified.insert(0, Line::Text("Your own check must cover these:".into()));
    }

    let assumed: Vec<Line> = card
        .map(|card| card.assumed.into_iter().map(Line::Item).collect())
        .filter(|lines: &Vec<Line>| !lines.is_empty())
        .unwrap_or_else(|| {
            vec![Line::Text(
                "Nothing: you started it yourself, or answered its questions.".into(),
            )]
        });

    let reverted: Vec<String> = merges.iter().map(|merge| short(&merge.commit)).collect();
    let answer = vec![
        Line::Item("Yes: it is right; the work that builds on it can start.".into()),
        Line::Item(
            "Change: it is close; your note says what to change, and the team plans a follow-up."
                .into(),
        ),
        Line::Item(if reverted.is_empty() {
            "No: it is wrong; the slice starts again from its questions.".into()
        } else {
            format!(
                "No: it is wrong; its merges ({}) are reverted and the slice starts again from its questions.",
                reverted.join(", ")
            )
        }),
    ];

    let sections = [what, made, place, test, proven, unverified, assumed, answer]
        .into_iter()
        .zip(SECTIONS)
        .map(|(lines, heading)| Section {
            heading: heading.to_string(),
            lines,
        })
        .collect();
    Ok(Document {
        slice: slice.to_string(),
        title: milestone.title.clone(),
        sections,
    })
}

/// The reviews of `step`'s orders, oldest first.
fn reviews_of<'s>(state: &'s crate::state::State, step: &str) -> Vec<&'s crate::reviews::Review> {
    state
        .reviews
        .iter()
        .filter(|review| {
            state
                .orders
                .iter()
                .any(|order| order.id == review.order && order.step == step)
        })
        .collect()
}

/// Each step's last done report, from the log.
fn last_reports(lines: &[String]) -> std::collections::BTreeMap<String, String> {
    let mut reports = std::collections::BTreeMap::new();
    for line in lines {
        let Ok(entry) = serde_json::from_str::<crate::log::Entry>(line) else {
            continue;
        };
        if entry.kind != crate::log::Kind::Report || entry.text.starts_with("blocked: ") {
            continue;
        }
        if let Some(step) = entry.step {
            reports.insert(step, entry.text);
        }
    }
    reports
}

/// The files merge `commit` changed against the branch it went into, with
/// their lines added and removed.
fn changed_files(worktree: &Path, commit: &str) -> Vec<String> {
    let range = format!("{commit}^1..{commit}");
    crate::checks::git(worktree, &["diff", "--numstat", &range])
        .unwrap_or_default()
        .lines()
        .filter_map(|line| {
            let mut fields = line.split('\t');
            let (added, removed, file) = (fields.next()?, fields.next()?, fields.next()?);
            Some(format!("{file} (+{added} −{removed})"))
        })
        .collect()
}

fn short(commit: &str) -> String {
    commit.chars().take(8).collect()
}

fn first_line(text: &str) -> &str {
    text.lines().next().unwrap_or_default()
}

/// The document as Markdown: the file kept for Telegram.
pub fn to_markdown(document: &Document) -> String {
    let mut out = format!("# Check slice {} · {}\n", document.slice, document.title);
    for section in &document.sections {
        out.push_str(&format!("\n## {}\n\n", section.heading));
        for line in &section.lines {
            match line {
                Line::Text(text) => out.push_str(&format!("{text}\n\n")),
                Line::Item(text) => out.push_str(&format!("- {text}\n")),
                Line::Code(text) => out.push_str(&format!("```\n{text}\n```\n")),
            }
        }
    }
    out
}

/// The document as HTML, escaped: the devws page's body.
pub fn to_html(document: &Document) -> String {
    let escape = crate::http::escape;
    let mut out = format!(
        "<h1>Check slice {} · {}</h1>",
        escape(&document.slice),
        escape(&document.title)
    );
    for section in &document.sections {
        out.push_str(&format!("<h2>{}</h2>", escape(&section.heading)));
        let mut in_list = false;
        for line in &section.lines {
            let item = matches!(line, Line::Item(_));
            if item && !in_list {
                out.push_str("<ul>");
            }
            if !item && in_list {
                out.push_str("</ul>");
            }
            in_list = item;
            match line {
                Line::Text(text) => out.push_str(&format!("<p>{}</p>", escape(text))),
                Line::Item(text) => out.push_str(&format!("<li>{}</li>", escape(text))),
                Line::Code(text) => {
                    out.push_str(&format!("<pre><code>{}</code></pre>", escape(text)))
                }
            }
        }
        if in_list {
            out.push_str("</ul>");
        }
    }
    out
}

/// Writes slice `slice`'s document where Telegram sends it from.
pub fn keep(
    task: &crate::task::Task,
    state: &crate::state::State,
    slice: &str,
) -> Result<std::path::PathBuf> {
    let document = assemble(task, state, slice)?;
    let path = kept_path(task, slice);
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    std::fs::write(&path, to_markdown(&document))?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    const GUIDE: &str = "# Check: app-look\n\n## What it does\nA clickable drawing of the app.\n\n\
        ## Before you start\nNothing.\n\n## Steps\n1. Open `desktop/mockup/index.html` in a browser\n   → An empty window asks for GPX files\n\
        2. Click Advanced → The hidden settings show\n\n## Limits\nThe 3D view is a stand-in.\n";

    #[test]
    fn a_full_guide_reads_into_its_parts() {
        let guide = parse(GUIDE).unwrap();
        assert_eq!(guide.does, "A clickable drawing of the app.");
        assert_eq!(guide.before, "Nothing.");
        assert_eq!(guide.limits, "The 3D view is a stand-in.");
        assert_eq!(
            guide.steps,
            vec![
                GuideStep {
                    action: "Open `desktop/mockup/index.html` in a browser".into(),
                    expect: "An empty window asks for GPX files".into(),
                },
                GuideStep {
                    action: "Click Advanced".into(),
                    expect: "The hidden settings show".into(),
                },
            ]
        );
    }

    #[test]
    fn a_guide_without_a_heading_names_what_is_missing() {
        let error = parse(&GUIDE.replace("## Limits\nThe 3D view is a stand-in.\n", ""))
            .unwrap_err()
            .to_string();
        assert!(error.contains("\"## Limits\""), "{error}");
        let error = parse("## What it does\nx\n").unwrap_err().to_string();
        for heading in ["Before you start", "Steps", "Limits"] {
            assert!(error.contains(heading), "{error}");
        }
    }

    #[test]
    fn a_step_must_say_what_the_user_sees() {
        let error = parse(&GUIDE.replace(
            "2. Click Advanced → The hidden settings show",
            "2. Click Advanced",
        ))
        .unwrap_err()
        .to_string();
        assert!(error.contains("step 2"), "{error}");
        let error = parse(
            &GUIDE
                .replace("1. Open", "Open")
                .replace("2. Click", "Click"),
        )
        .unwrap_err()
        .to_string();
        assert!(error.contains("no numbered step"), "{error}");
    }

    /// A task on a real repo whose slice M1 (step s1) is merged, checked
    /// and reviewed; `guide` commits the builder's test guide with it.
    fn checked_slice(guide: bool) -> (tempfile::TempDir, tempfile::TempDir, crate::task::Task) {
        use crate::checks::tests::{commit_file, repo};
        let home = tempfile::tempdir().unwrap();
        let repo = repo();
        if guide {
            commit_file(repo.path(), "docs/checks/M1/s1.md", GUIDE, "guide");
        }
        commit_file(repo.path(), "src/login.rs", "fn login() {}\n", "login");
        let merged = crate::checks::head(repo.path()).unwrap();
        let config = crate::task::TaskConfig {
            id: "t".into(),
            branch: "feat/x".into(),
            workspace: "dev-app".into(),
            max_agents: 3,
            max_attempts: 3,
            max_seats: crate::task::DEFAULT_MAX_SEATS,
            idle_close_minutes: crate::task::DEFAULT_IDLE_CLOSE_MINUTES,
            host: Default::default(),
            references_port: None,
            check_profiles: Default::default(),
            lanes: Vec::new(),
            routing: Default::default(),
            budget: Default::default(),
            router: Default::default(),
            reviews: Default::default(),
            reference_repos: Vec::new(),
            repos: vec![crate::task::Repo {
                name: "app".into(),
                worktree: repo.path().to_path_buf(),
                check: None,
            }],
        };
        let task =
            crate::task::Task::create(&crate::home::Home::at(home.path().to_path_buf()), &config)
                .unwrap();
        task.transaction(|tx| {
            tx.state.application.milestones.insert(
                "M1".into(),
                crate::execution::Milestone {
                    title: "Log in".into(),
                    description: Some("You can log in with your email.".into()),
                    required: vec!["s1".into()],
                    slice: Some(crate::execution::Slice {
                        check: crate::execution::CheckCard {
                            open: vec!["the login page".into()],
                            ..Default::default()
                        },
                        ..Default::default()
                    }),
                    ..Default::default()
                },
            );
            tx.state.steps.push(crate::state::Step {
                id: "s1".into(),
                title: "Add the login".into(),
                status: crate::state::StepStatus::Accepted,
                attempts: 1,
                spec: None,
                review_since: None,
            });
            tx.state.orders.push(
                serde_json::from_value(serde_json::json!({
                    "id": "o1", "step": "s1", "agent": "backend-1", "text": "x", "allowed": [],
                    "forbidden": [], "check": null, "base": "", "status": "closed"
                }))
                .unwrap(),
            );
            tx.state.reviews.push(crate::reviews::Review {
                id: "r1".into(),
                order: "o1".into(),
                reviewer: "code-reviewer-1".into(),
                verdict: Some(crate::reviews::Verdict::Approved),
                findings: vec![crate::reviews::Finding {
                    file: "src/login.rs".into(),
                    line: 1,
                    blocking: true,
                    rationale: "A wrong password logged you in".into(),
                    resolution: Some("fixed in the second round".into()),
                    ..Default::default()
                }],
                guide: vec![crate::reviews::GuideResult {
                    step: 1,
                    result: crate::reviews::GuideOutcome::CannotRun,
                    reason: "no browser in the runner".into(),
                }],
                ..Default::default()
            });
            tx.state.merges.push(crate::integration::MergeRecord {
                step: "s1".into(),
                repo: "app".into(),
                commit: merged.clone(),
                at: 1,
            });
            tx.state
                .milestone_unverified
                .insert("M1".into(), vec!["The page's look".into()]);
            tx.log(
                crate::log::Kind::Report,
                Some("backend-1"),
                Some("s1"),
                "added the login form",
            );
            Ok(())
        })
        .unwrap();
        (home, repo, task)
    }

    fn text(document: &Document, heading: &str) -> String {
        let section = document
            .sections
            .iter()
            .find(|section| section.heading == heading)
            .unwrap();
        format!("{:?}", section.lines)
    }

    #[test]
    fn the_document_tells_what_was_made_where_and_what_is_left_to_check() {
        let (_home, repo, task) = checked_slice(true);
        let document = assemble(&task, &task.state().unwrap(), "M1").unwrap();
        assert_eq!(
            document
                .sections
                .iter()
                .map(|section| section.heading.as_str())
                .collect::<Vec<_>>(),
            SECTIONS
        );
        assert!(text(&document, "What this slice is").contains("You can log in with your email."));
        let made = text(&document, "What the team made");
        assert!(
            made.contains("s1 · Add the login") && made.contains("added the login form"),
            "{made}"
        );
        assert!(made.contains("src/login.rs (+1 −0)"), "{made}");
        let folder = repo.path().canonicalize().unwrap().display().to_string();
        assert!(text(&document, "Where it is").contains(&folder));
        let test = text(&document, "How to test it");
        assert!(test.contains(&format!("cd {folder}")), "{test}");
        assert!(
            test.contains("Open `desktop/mockup/index.html` in a browser → An empty window"),
            "{test}"
        );
        assert!(
            test.contains("Open: the login page"),
            "the plan's check follows: {test}"
        );
        let proven = text(&document, "What was already proven");
        assert!(
            proven.contains("by code-reviewer-1: Approved")
                && proven.contains("fixed in the second round"),
            "{proven}"
        );
        let unverified = text(&document, "What nobody verified");
        assert!(
            unverified.contains("The page's look")
                && unverified.contains("no browser in the runner"),
            "{unverified}"
        );
        assert!(
            text(&document, "How to answer")
                .contains(&crate::checks::head(repo.path()).unwrap()[..8])
        );
    }

    #[test]
    fn a_slice_without_a_guide_says_so() {
        let (_home, _repo, task) = checked_slice(false);
        let document = assemble(&task, &task.state().unwrap(), "M1").unwrap();
        assert!(text(&document, "How to test it").contains("wrote no test guide"));
    }

    #[test]
    fn the_document_renders_as_markdown_and_escaped_html() {
        let (_home, _repo, task) = checked_slice(true);
        let mut document = assemble(&task, &task.state().unwrap(), "M1").unwrap();
        document.title = "Log <in>".into();
        let markdown = to_markdown(&document);
        for heading in SECTIONS {
            assert!(markdown.contains(&format!("## {heading}")), "{markdown}");
        }
        let html = to_html(&document);
        assert!(
            html.contains("Log &lt;in&gt;") && !html.contains("<in>"),
            "{html}"
        );
        assert_eq!(html.matches("<ul>").count(), html.matches("</ul>").count());
        let kept = keep(&task, &task.state().unwrap(), "M1").unwrap();
        assert!(
            std::fs::read_to_string(kept)
                .unwrap()
                .contains("## How to answer")
        );
    }

    #[test]
    fn the_template_is_a_guide_itself() {
        assert_eq!(parse(&template("S1", "a")).unwrap().steps.len(), 1);
    }

    #[test]
    fn a_guide_is_read_from_its_commit() {
        let repo = tempfile::tempdir().unwrap();
        let git = |arguments: &[&str]| crate::checks::git(repo.path(), arguments).unwrap();
        git(&["init", "-q"]);
        git(&[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "base",
        ]);
        let before = git(&["rev-parse", "HEAD"]).trim().to_string();
        std::fs::create_dir_all(repo.path().join("docs/checks/S1")).unwrap();
        std::fs::write(repo.path().join("docs/checks/S1/a.md"), GUIDE).unwrap();
        git(&["add", "."]);
        git(&[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-q",
            "-m",
            "guide",
        ]);
        assert_eq!(read(repo.path(), &before, "S1", "a").unwrap(), None);
        assert_eq!(
            read(repo.path(), "HEAD", "S1", "a")
                .unwrap()
                .unwrap()
                .steps
                .len(),
            2
        );
    }
}
