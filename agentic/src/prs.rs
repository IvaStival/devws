//! Publishing a task: every repo's branch pushed and one draft pull request
//! for it against the default branch, each linking the others, updated as
//! work is accepted and marked ready at the end. The user reviews them.

use crate::checks;
use crate::log::Kind;
use crate::state::{LEADER, StepStatus};
use crate::task::Task;
use anyhow::{Context, Result, bail};
use std::path::Path;
use std::process::Command;

/// `gh`, or `DEVAGENTICS_GH`.
pub fn gh_command() -> String {
    std::env::var("DEVAGENTICS_GH").unwrap_or_else(|_| "gh".to_string())
}

fn run(program: &str, worktree: &Path, arguments: &[&str]) -> Result<std::process::Output> {
    Command::new(program)
        .args(arguments)
        .current_dir(worktree)
        .output()
        .with_context(|| format!("running {program}"))
}

fn succeed(program: &str, worktree: &Path, arguments: &[&str]) -> Result<String> {
    let output = run(program, worktree, arguments)?;
    if !output.status.success() {
        bail!(
            "{program} {} failed in {}: {}",
            arguments.join(" "),
            worktree.display(),
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

const NOT_VERIFIED: &str = "## Not verified";

/// What the task's milestones did not verify, as a pull request section;
/// None when they noted nothing (`milestones::set_unverified`).
fn not_verified_section(state: &crate::state::State) -> Option<String> {
    if state.milestone_unverified.is_empty() {
        return None;
    }
    let lines: Vec<String> = state
        .milestone_unverified
        .iter()
        .flat_map(|(milestone, notes)| {
            notes
                .iter()
                .map(move |note| format!("- {milestone}: {note}"))
        })
        .collect();
    Some(format!(
        "{NOT_VERIFIED}\n\nThe checks passed, but they did not cover:\n\n{}",
        lines.join("\n")
    ))
}

const CARRIED_OVER: &str = "## Approvals carried over";

/// The accepted steps whose approval carried over to a moved base without a
/// reviewer reading the new combination: the user sees each one.
fn carried_over_section(state: &crate::state::State) -> Option<String> {
    let lines: Vec<String> = state
        .carried_reviews
        .iter()
        .filter_map(|(carried, from)| {
            let review = state.reviews.iter().find(|review| &review.id == carried)?;
            let step = state
                .orders
                .iter()
                .find(|order| order.id == review.order)?
                .step
                .clone();
            let accepted = state
                .integrations
                .values()
                .any(|journal| journal.accepted && journal.review == *carried);
            accepted.then(|| format!("- {step}: review {carried}, carried over from {from}"))
        })
        .collect();
    (!lines.is_empty()).then(|| {
        format!(
            "{CARRIED_OVER}\n\nOnly the base of these steps moved after their approval: their change was the same and touched no file the branch changed, and the candidate checks passed on the new combination, but no reviewer read it again.\n\n{}",
            lines.join("\n")
        )
    })
}

/// One repo's pull request after a publish.
#[derive(Clone, Debug, PartialEq)]
pub struct Published {
    pub repo: String,
    pub url: String,
    /// Marked ready for review: everything is done.
    pub ready: bool,
}

/// Each pull request as `repo: url (draft|ready)`, one a line.
pub fn describe(published: &[Published]) -> String {
    published
        .iter()
        .map(|request| {
            format!(
                "{}: {} ({})",
                request.repo,
                request.url,
                if request.ready { "ready" } else { "draft" }
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The branch a pull request goes into: the remote's default branch, or
/// main when `gh` does not say.
fn base(gh: &str, worktree: &Path) -> String {
    succeed(
        gh,
        worktree,
        &[
            "repo",
            "view",
            "--json",
            "defaultBranchRef",
            "-q",
            ".defaultBranchRef.name",
        ],
    )
    .ok()
    .filter(|name| !name.is_empty())
    .unwrap_or_else(|| "main".to_string())
}

/// Pushes `branch`, never forcing: a remote that moved is the user's to
/// sort out.
fn push(worktree: &Path, repo: &str, branch: &str) -> Result<()> {
    let output = run("git", worktree, &["push", "-u", "origin", branch])?;
    if !output.status.success() {
        bail!(
            "{repo}: the push of {branch} was refused: {}. The remote moved: tell the user; never force-push.",
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(())
}

const STATUS_START: &str = "<!-- devagentics:status -->";
const STATUS_END: &str = "<!-- /devagentics:status -->";

/// Where the work stands, for the pull request: each slice and its status
/// in a sliced task, each step otherwise. Ids, titles and statuses only.
fn status_section(state: &crate::state::State) -> String {
    let lines: Vec<String> = if sliced(state) {
        state
            .application
            .milestones
            .iter()
            .filter_map(|(id, milestone)| {
                let status = crate::slices::status(state, id)?;
                Some(format!("- {id} {}: {}", milestone.title, status.label()))
            })
            .collect()
    } else {
        state
            .steps
            .iter()
            .map(|step| {
                let status = match step.status {
                    StepStatus::Accepted => "accepted",
                    StepStatus::Closed => "closed",
                    _ => "in progress",
                };
                format!("- {} {}: {status}", step.id, step.title)
            })
            .collect()
    };
    format!("## Progress\n\n{}", lines.join("\n"))
}

/// `body` with `section` between the status markers: replaced when they are
/// there, appended once otherwise. The rest of the body is kept.
fn with_status(body: &str, section: &str) -> String {
    let block = format!("{STATUS_START}\n{section}\n{STATUS_END}");
    if let Some(start) = body.find(STATUS_START)
        && let Some(end) = body[start..].find(STATUS_END)
    {
        let after = start + end + STATUS_END.len();
        return format!("{}{block}{}", &body[..start], &body[after..]);
    }
    if body.trim().is_empty() {
        block
    } else {
        format!("{body}\n\n{block}")
    }
}

/// The task is worked in slices the user validates.
fn sliced(state: &crate::state::State) -> bool {
    state.validated_slices
        && state
            .application
            .milestones
            .values()
            .any(|milestone| milestone.slice.is_some())
}

/// Everything is done: the pull requests are ready for review. In a sliced
/// task every slice is checked (a Change once its follow-up is planned);
/// otherwise every step is accepted and, reviewed, every milestone ready.
fn complete(task: &Task, state: &crate::state::State) -> Result<bool> {
    if sliced(state) {
        return Ok(state
            .application
            .milestones
            .keys()
            .filter_map(|id| crate::slices::status(state, id))
            .all(|status| {
                status.is_checked() && status != crate::slices::Status::Change { follow_up: None }
            }));
    }
    // A closed step (a plan or an investigation whose report was used)
    // waits for nothing.
    if state.steps.is_empty()
        || state
            .steps
            .iter()
            .any(|step| !matches!(step.status, StepStatus::Accepted | StepStatus::Closed))
    {
        return Ok(false);
    }
    if state.workflow == crate::execution::Workflow::Reviewed {
        if state.application.milestones.is_empty() {
            return Ok(false);
        }
        let ready = crate::milestones::ready_ones(task, state)?;
        return Ok(state
            .application
            .milestones
            .keys()
            .all(|id| ready.contains(id)));
    }
    Ok(true)
}

/// Pushes each repo's task branch and opens or updates one draft pull
/// request per repo against its default branch, with what is accepted so
/// far; marks them ready once everything is done. Every worktree must be
/// clean.
pub fn publish(task: &Task, gh: &str) -> Result<Vec<Published>> {
    crate::workflow::block_unverified_runner(task)?;
    let config = task.config()?;
    let state = task.state()?;
    anyhow::ensure!(
        state
            .steps
            .iter()
            .any(|step| step.status == StepStatus::Accepted),
        "nothing to publish yet: no step is accepted"
    );
    for repo in &config.repos {
        let work = checks::inspect(&repo.worktree, "HEAD", &[], &[])?;
        if !work.uncommitted.is_empty() {
            bail!(
                "{} has uncommitted changes: {}",
                repo.name,
                work.uncommitted.join(", ")
            );
        }
    }

    // A pull request needs a branch of its own: a task working on the
    // default branch itself would push its work straight into it.
    let mut bases = Vec::new();
    for repo in &config.repos {
        let base = base(gh, &repo.worktree);
        if base == config.branch {
            bail!(
                "{}: the task works on {base} itself, the branch its pull request would go into; nothing was pushed. Never push {base}: tell the user, who can put the work on a branch of its own (git push origin {base}:<new-branch>) and open the pull request from it",
                repo.name
            );
        }
        bases.push(base);
    }

    let mut requests = Vec::new();
    for (repo, base) in config.repos.iter().zip(&bases) {
        push(&repo.worktree, &repo.name, &config.branch)?;
        // One that exists already (an earlier publish) is kept.
        let url = match succeed(
            gh,
            &repo.worktree,
            &["pr", "view", "--json", "url", "-q", ".url"],
        ) {
            Ok(url) if !url.is_empty() => url,
            _ => succeed(
                gh,
                &repo.worktree,
                &[
                    "pr",
                    "create",
                    "--draft",
                    "--base",
                    base,
                    "--head",
                    &config.branch,
                    "--fill",
                ],
            )?
            .lines()
            .last()
            .unwrap_or_default()
            .to_string(),
        };
        requests.push((repo.clone(), url));
    }

    // One edit a pull request: the links to the others and the notes once,
    // the progress rewritten each time.
    let status = status_section(&state);
    for (repo, url) in &requests {
        let body = succeed(
            gh,
            &repo.worktree,
            &["pr", "view", url, "--json", "body", "-q", ".body"],
        )?;
        let mut edited = body.clone();
        if requests.len() > 1 && !edited.contains("Part of the task") {
            let links: Vec<_> = requests
                .iter()
                .filter(|(_, other)| other != url)
                .map(|(other, other_url)| format!("- {}: {other_url}", other.name))
                .collect();
            edited = format!(
                "{edited}\n\n---\nPart of the task {} with:\n{}",
                config.id,
                links.join("\n")
            );
        }
        // Passing checks are not read as more than they are: what the
        // milestones did not verify goes in each pull request, once.
        for (heading, section) in [
            (NOT_VERIFIED, not_verified_section(&state)),
            (CARRIED_OVER, carried_over_section(&state)),
        ] {
            if let Some(section) = section
                && !edited.contains(heading)
            {
                edited = format!("{edited}\n\n{section}");
            }
        }
        edited = with_status(&edited, &status);
        if edited != body {
            succeed(gh, &repo.worktree, &["pr", "edit", url, "--body", &edited])?;
        }
    }

    // A pull request goes ready once, and never back to draft.
    let ready = complete(task, &state)?;
    if ready {
        for (repo, url) in &requests {
            let draft = succeed(
                gh,
                &repo.worktree,
                &["pr", "view", url, "--json", "isDraft", "-q", ".isDraft"],
            )?;
            if draft == "true" {
                succeed(gh, &repo.worktree, &["pr", "ready", url])?;
            }
        }
    }

    let published: Vec<_> = requests
        .into_iter()
        .map(|(repo, url)| Published {
            repo: repo.name,
            url,
            ready,
        })
        .collect();
    task.transaction(|tx| {
        for request in &published {
            tx.log(
                Kind::Pr,
                None,
                None,
                &format!(
                    "{}: {} ({})",
                    request.repo,
                    request.url,
                    if ready { "ready" } else { "draft" }
                ),
            );
        }
        Ok(())
    })?;
    Ok(published)
}

/// The user turns publishing on or off for this task; the leader is told.
pub fn set_publish(task: &Task, on: bool) -> Result<()> {
    task.transaction(|tx| {
        tx.state.publish = on;
        tx.state.say(
            LEADER,
            if on {
                "Publishing is on: open_prs needs no approval, and a slice's Yes publishes by itself."
            } else {
                "Publishing is off: open_prs needs the user's approval each time, and a slice's Yes no longer publishes."
            }
            .to_string(),
        );
        tx.log(
            Kind::Plan,
            None,
            None,
            if on {
                "the user turned publishing on"
            } else {
                "the user turned publishing off"
            },
        );
        Ok(())
    })
}

const BACKGROUND: &str = "publish";

/// After a slice's Yes: publishes in a process of its own (`command`) when
/// the task publishes. One runs at a time: a Yes during a run publishes
/// again when it ends. Returns whether a publish started or was queued.
pub fn publish_in_background(task: &Task, command: &str) -> Result<bool> {
    if !task.state()?.publish {
        return Ok(false);
    }
    let queued = task.transaction(|tx| {
        let running = tx.state.background_runs.contains_key(BACKGROUND);
        if running {
            tx.state.publish_again = true;
        }
        Ok(running)
    })?;
    if !queued {
        crate::background::start(
            task,
            BACKGROUND,
            "pushing the branch and updating the pull request",
            "publish",
            serde_json::json!({}),
            command,
            None,
        )?;
    }
    Ok(true)
}

/// The end of a background publish: the leader hears the links or why it
/// failed, and a publish queued meanwhile starts.
pub fn finish_background(
    task: &Task,
    outcome: &Result<Vec<Published>>,
    command: &str,
) -> Result<()> {
    let message = match outcome {
        Ok(published) => format!(
            "Slice work is on the pull request:\n{}\nTell the user in one line.",
            describe(published)
        ),
        Err(error) => {
            format!("Publishing failed: {error:#}. Tell the user why; never force-push.")
        }
    };
    crate::background::finish(task, BACKGROUND, message)?;
    let again = task.transaction(|tx| Ok(std::mem::take(&mut tx.state.publish_again)))?;
    if again {
        publish_in_background(task, command)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::tests::{commit_file, repo, run as git, write_script};

    #[test]
    fn an_accepted_step_whose_approval_carried_over_is_named_in_the_pull_requests() {
        let mut state = crate::state::State::default();
        assert_eq!(carried_over_section(&state), None);
        state.orders.push(
            serde_json::from_value(serde_json::json!({
                "id": "o5", "step": "s1", "agent": "executor-1", "text": "",
                "allowed": [], "forbidden": [], "check": null, "base": "",
                "status": "closed", "delivered": true
            }))
            .unwrap(),
        );
        state.reviews.push(crate::reviews::Review {
            id: "r9".into(),
            order: "o5".into(),
            ..crate::reviews::Review::default()
        });
        state.carried_reviews.insert("r9".into(), "r4".into());
        assert_eq!(carried_over_section(&state), None, "not accepted yet");
        state.integrations.insert(
            "s1".into(),
            crate::integration::Journal {
                step: "s1".into(),
                review: "r9".into(),
                repo: "app".into(),
                candidate: Default::default(),
                merged: true,
                accepted: true,
            },
        );
        let section = carried_over_section(&state).unwrap();
        assert!(section.starts_with(CARRIED_OVER));
        assert!(
            section.ends_with("- s1: review r9, carried over from r4"),
            "{section}"
        );
    }
    use crate::home::Home;
    use crate::state::Step;
    use crate::task::{Repo, TaskConfig};
    use std::fs;
    use tempfile::TempDir;

    /// A repo on feat/x with its own bare "origin" and a commit to push.
    fn pushable_repo() -> (TempDir, TempDir) {
        let repo = repo();
        let origin = TempDir::new().unwrap();
        git(origin.path(), &["init", "-q", "--bare", "-b", "main"]);
        git(
            repo.path(),
            &[
                "remote",
                "add",
                "origin",
                &origin.path().display().to_string(),
            ],
        );
        git(repo.path(), &["checkout", "-q", "-b", "feat/x"]);
        commit_file(repo.path(), "src/a.rs", "x\n", "a");
        (repo, origin)
    }

    /// A gh that records its calls, has no pull request until it creates one,
    /// answers with a URL named after the folder it runs in, keeps the body
    /// it is given, and names the default branch in `default` (main without).
    fn stub_gh(dir: &Path) -> String {
        let path = dir.join("gh");
        write_script(
            &path,
            &format!(
                r#"#!/bin/sh
name=$(basename "$PWD")
echo "$name: $*" | tr '\n' ' ' >> "{log}"; echo >> "{log}"
case "$1 $2" in
  "repo view") if [ -f "{dir}/default" ]; then cat "{dir}/default"; else echo main; fi ;;
  "pr view")
    case "$*" in
      *"-q .url"*) [ -f "{dir}/$name.pr" ] && echo "https://github.com/acme/$name/pull/1" || exit 1 ;;
      *"-q .body"*) if [ -f "{dir}/$name.body" ]; then cat "{dir}/$name.body"; else echo "body of $name"; fi ;;
      *"-q .isDraft"*) if [ -f "{dir}/$name.ready" ]; then echo false; else echo true; fi ;;
    esac ;;
  "pr create") touch "{dir}/$name.pr"; echo "Creating draft"; echo "https://github.com/acme/$name/pull/1" ;;
  "pr edit") printf '%s' "$5" > "{dir}/$name.body" ;;
  "pr ready") touch "{dir}/$name.ready" ;;
esac
"#,
                log = dir.join("gh.log").display(),
                dir = dir.display()
            ),
        );
        path.display().to_string()
    }

    fn task_with(repos: &[(&str, &Path)], accepted: bool) -> (TempDir, Task) {
        let dir = TempDir::new().unwrap();
        let config = TaskConfig {
            id: "t".into(),
            branch: "feat/x".into(),
            workspace: "dev-a".into(),
            max_agents: 3,
            max_attempts: crate::task::DEFAULT_MAX_ATTEMPTS,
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
            repos: repos
                .iter()
                .map(|(name, path)| Repo {
                    name: name.to_string(),
                    worktree: path.to_path_buf(),
                    check: None,
                })
                .collect(),
        };
        let task = Task::create(&Home::at(dir.path().to_path_buf()), &config).unwrap();
        task.transaction(|tx| {
            tx.state.steps.push(Step {
                id: "s1".into(),
                title: "T".into(),
                status: if accepted {
                    StepStatus::Accepted
                } else {
                    StepStatus::Reported
                },
                attempts: 1,
                spec: None,
                review_since: None,
            });
            Ok(())
        })
        .unwrap();
        (dir, task)
    }

    fn gh_log(bin: &TempDir) -> String {
        fs::read_to_string(bin.path().join("gh.log")).unwrap_or_default()
    }

    fn folder_name(repo: &TempDir) -> String {
        repo.path()
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned()
    }

    fn revision(dir: &Path, name: &str) -> String {
        let output = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(["rev-parse", name])
            .output()
            .unwrap();
        String::from_utf8_lossy(&output.stdout).trim().to_string()
    }

    fn origin_branches(origin: &TempDir) -> String {
        let branches = Command::new("git")
            .arg("-C")
            .arg(origin.path())
            .args(["branch", "--list"])
            .output()
            .unwrap();
        String::from_utf8_lossy(&branches.stdout).into_owned()
    }

    #[test]
    fn each_repos_branch_is_pushed_and_gets_a_draft_pr_linking_the_others() {
        let (api, api_origin) = pushable_repo();
        let (web, web_origin) = pushable_repo();
        let bin = TempDir::new().unwrap();
        let gh = stub_gh(bin.path());
        let (_dir, task) = task_with(&[("api", api.path()), ("web", web.path())], true);

        let published = publish(&task, &gh).unwrap();
        assert_eq!(published.len(), 2);
        assert_eq!(published[0].repo, "api");
        for origin in [&api_origin, &web_origin] {
            assert!(
                origin_branches(origin).contains("feat/x"),
                "the branch was not pushed"
            );
        }

        let log = gh_log(&bin);
        assert_eq!(
            log.matches("pr create --draft --base main --head feat/x --fill")
                .count(),
            2,
            "{log}"
        );
        assert_eq!(log.matches("pr edit").count(), 2, "{log}");
        let edits: Vec<_> = log
            .lines()
            .filter(|line| line.contains("pr edit"))
            .collect();
        let (api_name, web_name) = (folder_name(&api), folder_name(&web));
        assert!(
            edits
                .iter()
                .any(|line| line.starts_with(&format!("{api_name}:"))
                    && line.contains("web: https://github.com/acme/")
                    && line.contains(&format!("body of {api_name}"))),
            "{edits:?}"
        );
        assert!(
            edits
                .iter()
                .any(|line| line.starts_with(&format!("{web_name}:"))
                    && line.contains("api: https://github.com/acme/")),
            "{edits:?}"
        );
        assert!(
            task.log_lines()
                .unwrap()
                .iter()
                .any(|line| line.contains("\"kind\":\"pr\""))
        );

        // Again: the pull requests that exist are kept, the links not added twice.
        publish(&task, &gh).unwrap();
        let again = gh_log(&bin);
        assert_eq!(again.matches("pr create").count(), 2, "{again}");
        let body = fs::read_to_string(bin.path().join(format!("{api_name}.body"))).unwrap();
        assert_eq!(body.matches("Part of the task").count(), 1, "{body}");
        assert_eq!(body.matches(STATUS_START).count(), 1, "{body}");
    }

    #[test]
    fn a_single_repo_gets_its_pr_and_no_links() {
        let (repo, _origin) = pushable_repo();
        let bin = TempDir::new().unwrap();
        let gh = stub_gh(bin.path());
        let (_dir, task) = task_with(&[("app", repo.path())], true);
        let published = publish(&task, &gh).unwrap();
        assert_eq!(published.len(), 1);
        assert!(
            published[0].url.starts_with("https://github.com/acme/"),
            "{}",
            published[0].url
        );
        assert!(!gh_log(&bin).contains("Part of the task"));
    }

    #[test]
    fn a_pr_goes_into_the_remotes_default_branch() {
        let (repo, _origin) = pushable_repo();
        let bin = TempDir::new().unwrap();
        let gh = stub_gh(bin.path());
        fs::write(bin.path().join("default"), "develop\n").unwrap();
        let (_dir, task) = task_with(&[("app", repo.path())], true);
        publish(&task, &gh).unwrap();
        let log = gh_log(&bin);
        assert!(log.contains("pr create --draft --base develop"), "{log}");
    }

    #[test]
    fn accepted_work_is_published_while_other_steps_are_open() {
        let (repo, origin) = pushable_repo();
        let bin = TempDir::new().unwrap();
        let gh = stub_gh(bin.path());
        let (_dir, task) = task_with(&[("app", repo.path())], true);
        task.transaction(|tx| {
            tx.state.steps.push(Step {
                id: "s2".into(),
                title: "Later".into(),
                status: StepStatus::Reported,
                attempts: 1,
                spec: None,
                review_since: None,
            });
            Ok(())
        })
        .unwrap();
        let published = publish(&task, &gh).unwrap();
        assert!(
            !published[0].ready,
            "a step is still open: it stays a draft"
        );
        assert!(origin_branches(&origin).contains("feat/x"));
        let log = gh_log(&bin);
        assert!(log.contains("pr create --draft --base main"), "{log}");
        assert!(!log.contains("pr ready"), "{log}");
        assert!(
            log.contains("- s1 T: accepted") && log.contains("- s2 Later: in progress"),
            "{log}"
        );
    }

    #[test]
    fn a_pr_is_marked_ready_once_everything_is_done_and_only_once() {
        let (repo, _origin) = pushable_repo();
        let bin = TempDir::new().unwrap();
        let gh = stub_gh(bin.path());
        let (_dir, task) = task_with(&[("app", repo.path())], true);
        let published = publish(&task, &gh).unwrap();
        assert!(published[0].ready);
        assert_eq!(gh_log(&bin).matches("pr ready").count(), 1);
        publish(&task, &gh).unwrap();
        assert_eq!(
            gh_log(&bin).matches("pr ready").count(),
            1,
            "already ready: not asked again"
        );
        assert!(
            task.log_lines()
                .unwrap()
                .iter()
                .any(|line| line.contains("pull/1 (ready)"))
        );
    }

    /// A task whose four slices are worked in validated slices, with s1
    /// accepted.
    fn sliced_task(repo: &Path, yes: &[&str]) -> (TempDir, Task) {
        let (dir, task) = task_with(&[("app", repo)], true);
        task.transaction(|tx| {
            let mut sliced = crate::slices::tests::state();
            for id in yes {
                sliced.slices.entry(id.to_string()).or_default().card_at = Some(1);
                crate::slices::tests::say(&mut sliced, id, crate::slices::Verdict::Yes);
            }
            tx.state.application = sliced.application;
            tx.state.slices = sliced.slices;
            tx.state.validated_slices = true;
            Ok(())
        })
        .unwrap();
        (dir, task)
    }

    #[test]
    fn a_sliced_task_lists_its_slices_and_is_ready_when_the_user_said_yes_to_each() {
        let (repo, _origin) = pushable_repo();
        let bin = TempDir::new().unwrap();
        let gh = stub_gh(bin.path());
        let (_dir, waiting) = sliced_task(repo.path(), &["M01", "M02", "M03"]);
        assert!(!publish(&waiting, &gh).unwrap()[0].ready);
        let log = gh_log(&bin);
        assert!(!log.contains("pr ready"), "{log}");
        assert!(
            log.contains("- M01 Slice 1: Yes: checked") && log.contains("- M04 Slice 4: "),
            "{log}"
        );

        let (_dir, done) = sliced_task(repo.path(), &["M01", "M02", "M03", "M04"]);
        assert!(publish(&done, &gh).unwrap()[0].ready);
        assert!(gh_log(&bin).contains("pr ready"));
    }

    #[test]
    fn the_progress_block_is_appended_once_then_replaced_and_the_rest_is_kept() {
        let first = with_status("Intro", "## Progress\n\n- s1 A: in progress");
        assert_eq!(
            first,
            format!("Intro\n\n{STATUS_START}\n## Progress\n\n- s1 A: in progress\n{STATUS_END}")
        );
        let later = with_status(
            &format!("{first}\n\nAfter"),
            "## Progress\n\n- s1 A: accepted",
        );
        assert_eq!(
            later,
            format!(
                "Intro\n\n{STATUS_START}\n## Progress\n\n- s1 A: accepted\n{STATUS_END}\n\nAfter"
            )
        );
        assert_eq!(later.matches(STATUS_START).count(), 1);
        assert!(with_status("", "x").starts_with(STATUS_START));
    }

    #[test]
    fn the_progress_block_holds_only_ids_titles_and_statuses() {
        let mut state = crate::slices::tests::state();
        state.slices.entry("M03".into()).or_default().card_at = Some(1);
        crate::slices::tests::say(&mut state, "M01", crate::slices::Verdict::Yes);
        let section = status_section(&state);
        let lines: Vec<_> = section.lines().skip(2).collect();
        assert_eq!(lines.len(), 4, "{section}");
        assert_eq!(lines[0], "- M01 Slice 1: Yes: checked");
        assert_eq!(lines[2], "- M03 Slice 3: waits for your check");
        for line in lines {
            let (name, status) = line.split_once(": ").unwrap();
            assert!(name.starts_with("- M0"), "{line}");
            assert!(!status.contains('/') || status.contains(" done"), "{line}");
        }
    }

    #[test]
    fn a_task_on_the_default_branch_itself_pushes_nothing() {
        let (repo, origin) = pushable_repo();
        let bin = TempDir::new().unwrap();
        let gh = stub_gh(bin.path());
        fs::write(bin.path().join("default"), "feat/x\n").unwrap();
        let (_dir, task) = task_with(&[("app", repo.path())], true);
        let error = publish(&task, &gh).unwrap_err().to_string();
        assert!(
            error.contains("works on feat/x itself") && error.contains("nothing was pushed"),
            "{error}"
        );
        assert!(
            origin_branches(&origin).trim().is_empty(),
            "something was pushed"
        );
        assert!(!gh_log(&bin).contains("pr create"));
    }

    #[test]
    fn closed_steps_do_not_keep_the_pull_request_a_draft() {
        let (repo, _origin) = pushable_repo();
        let bin = TempDir::new().unwrap();
        let gh = stub_gh(bin.path());
        let (_dir, task) = task_with(&[("app", repo.path())], true);
        task.transaction(|tx| {
            tx.state.steps.push(Step {
                id: "plan-1".into(),
                title: "Plan".into(),
                status: StepStatus::Closed,
                attempts: 1,
                spec: None,
                review_since: None,
            });
            Ok(())
        })
        .unwrap();
        assert!(publish(&task, &gh).unwrap()[0].ready);
    }

    #[test]
    fn a_push_the_remote_refuses_is_never_forced() {
        let (repo, origin) = pushable_repo();
        // Someone else pushed feat/x first: the branches diverged.
        let other = crate::checks::tests::repo();
        git(
            other.path(),
            &[
                "remote",
                "add",
                "origin",
                &origin.path().display().to_string(),
            ],
        );
        git(other.path(), &["checkout", "-q", "-b", "feat/x"]);
        commit_file(other.path(), "src/b.rs", "y\n", "b");
        git(other.path(), &["push", "-q", "origin", "feat/x"]);
        let theirs = revision(other.path(), "HEAD");

        let bin = TempDir::new().unwrap();
        let gh = stub_gh(bin.path());
        let (_dir, task) = task_with(&[("app", repo.path())], true);
        let error = publish(&task, &gh).unwrap_err().to_string();
        assert!(
            error.contains("was refused") && error.contains("never force-push"),
            "{error}"
        );
        assert_eq!(
            revision(origin.path(), "feat/x"),
            theirs,
            "their branch is untouched"
        );
        assert!(!gh_log(&bin).contains("pr create"));
    }

    #[test]
    fn nothing_is_pushed_until_a_step_is_accepted_and_every_tree_is_clean() {
        let (repo, origin) = pushable_repo();
        let bin = TempDir::new().unwrap();
        let gh = stub_gh(bin.path());

        let (_dir, unfinished) = task_with(&[("app", repo.path())], false);
        let error = publish(&unfinished, &gh).unwrap_err().to_string();
        assert!(error.contains("nothing to publish yet"), "{error}");

        let (_dir, empty) = task_with(&[("app", repo.path())], true);
        empty
            .transaction(|tx| {
                tx.state.steps.clear();
                Ok(())
            })
            .unwrap();
        assert!(
            publish(&empty, &gh)
                .unwrap_err()
                .to_string()
                .contains("nothing to publish yet")
        );

        let (_dir, task) = task_with(&[("app", repo.path())], true);
        fs::write(repo.path().join("loose.txt"), "x").unwrap();
        assert!(
            publish(&task, &gh)
                .unwrap_err()
                .to_string()
                .contains("uncommitted changes: loose.txt")
        );

        assert!(
            origin_branches(&origin).trim().is_empty(),
            "something was pushed"
        );
        assert!(!bin.path().join("gh.log").exists(), "gh was called");
    }

    #[test]
    fn the_user_turns_publishing_off_and_on_and_the_leader_hears_it() {
        let (repo, _origin) = pushable_repo();
        let (_dir, task) = task_with(&[("app", repo.path())], true);
        set_publish(&task, true).unwrap();
        assert!(task.state().unwrap().publish);
        set_publish(&task, false).unwrap();
        let state = task.state().unwrap();
        assert!(!state.publish);
        let said: Vec<_> = state
            .queue
            .iter()
            .filter(|message| message.to == LEADER)
            .map(|message| message.text.as_str())
            .collect();
        assert!(said[0].starts_with("Publishing is on"), "{said:?}");
        assert!(said[1].starts_with("Publishing is off"), "{said:?}");
    }

    #[test]
    fn a_background_publish_runs_once_and_a_yes_meanwhile_publishes_again() {
        let (repo, _origin) = pushable_repo();
        let (_dir, task) = task_with(&[("app", repo.path())], true);
        assert!(
            !publish_in_background(&task, "true").unwrap(),
            "publishing is off: nothing starts"
        );
        assert!(task.state().unwrap().background_runs.is_empty());

        set_publish(&task, true).unwrap();
        assert!(publish_in_background(&task, "true").unwrap());
        assert!(
            task.state()
                .unwrap()
                .background_runs
                .contains_key(BACKGROUND)
        );
        assert!(publish_in_background(&task, "true").unwrap());
        assert!(
            task.state().unwrap().publish_again,
            "queued, not a second run"
        );

        let published = vec![Published {
            repo: "app".into(),
            url: "https://github.com/acme/app/pull/1".into(),
            ready: false,
        }];
        finish_background(&task, &Ok(published), "true").unwrap();
        let state = task.state().unwrap();
        assert!(!state.publish_again);
        assert!(
            state.background_runs.contains_key(BACKGROUND),
            "the queued publish started"
        );
        assert!(state.queue.iter().any(|message| {
            message.to == LEADER
                && message
                    .text
                    .contains("app: https://github.com/acme/app/pull/1 (draft)")
        }));

        finish_background(&task, &Err(anyhow::anyhow!("the remote moved")), "true").unwrap();
        let state = task.state().unwrap();
        assert!(state.background_runs.is_empty());
        assert!(state.queue.iter().any(|message| message.to == LEADER
            && message.text.contains("Publishing failed: the remote moved")
            && message.text.contains("never force-push")));
    }
}
