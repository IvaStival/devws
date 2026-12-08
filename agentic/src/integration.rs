//! Exact merge candidates and durable intent; approvals never follow moving refs.
use crate::{
    checks,
    execution::Workflow,
    reviews::{Review, Verdict},
    state::StepStatus,
    task::Task,
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Candidate {
    pub source: String,
    pub target: String,
    pub tree: String,
    pub commit: String,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Journal {
    pub step: String,
    pub review: String,
    pub repo: String,
    pub candidate: Candidate,
    pub merged: bool,
    pub accepted: bool,
}

/// One step merged into the task branch: the reviewed candidate commit,
/// whose first parent is the branch before it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MergeRecord {
    pub step: String,
    pub repo: String,
    pub commit: String,
    pub at: u64,
}

/// Reverts `commits` (newest first) in each repo's task worktree, all or
/// nothing: every repo is checked first (on `branch`, clean, each commit on
/// it), then each commit's own change is undone (`-m 1`: against the branch
/// it was merged into). A conflict with later work aborts every repo and
/// fails, so the user answers Change and the team fixes forward instead.
/// Returns the commits reverted.
pub fn revert_merges(
    repos: &[(std::path::PathBuf, Vec<String>)],
    branch: &str,
    message: &str,
) -> Result<Vec<String>> {
    use crate::runner::{safe_git, safe_git_output};
    for (worktree, commits) in repos {
        ensure!(
            safe_git(worktree, &["symbolic-ref", "--short", "HEAD"])? == branch,
            "{} is not on the task branch {branch}",
            worktree.display()
        );
        ensure!(
            checks::inspect(worktree, "HEAD", &[], &[])?
                .uncommitted
                .is_empty(),
            "{} has uncommitted edits: commit or drop them first",
            worktree.display()
        );
        for commit in commits {
            ensure!(
                safe_git(worktree, &["merge-base", "--is-ancestor", commit, "HEAD"]).is_ok(),
                "merge {commit} is not on {branch} in {}",
                worktree.display()
            );
        }
    }
    let undo = |worktree: &std::path::Path| {
        let _ = safe_git_output(worktree, &["revert", "--quit"]);
        let _ = safe_git_output(worktree, &["reset", "--hard", "HEAD"]);
    };
    let mut touched: Vec<&std::path::Path> = Vec::new();
    for (worktree, commits) in repos.iter().filter(|(_, commits)| !commits.is_empty()) {
        touched.push(worktree);
        let mut arguments = vec!["revert", "--no-commit", "-m", "1"];
        arguments.extend(commits.iter().map(String::as_str));
        let reverted = safe_git_output(worktree, &arguments)?;
        if !reverted.status.success() {
            let conflicts = safe_git(worktree, &["diff", "--name-only", "--diff-filter=U"])
                .unwrap_or_default()
                .lines()
                .map(str::to_string)
                .collect::<Vec<_>>();
            for worktree in &touched {
                undo(worktree);
            }
            anyhow::bail!(
                "the revert conflicts with later work in {} ({}): nothing was changed; answer Change with what is wrong, so the team fixes it forward",
                worktree.display(),
                if conflicts.is_empty() {
                    String::from_utf8_lossy(&reverted.stderr).trim().to_string()
                } else {
                    conflicts.join(", ")
                }
            );
        }
    }
    for worktree in &touched {
        safe_git(worktree, &["commit", "--allow-empty", "-m", message])?;
    }
    Ok(repos
        .iter()
        .flat_map(|(_, commits)| commits.iter().cloned())
        .collect())
}

pub fn candidate(task: &Task, lane: &crate::task::Lane) -> Result<Candidate> {
    let config = task.config()?;
    let repo = config
        .repos
        .iter()
        .find(|repo| repo.name == lane.repo)
        .context("unknown integration repo")?;
    ensure!(
        crate::runner::safe_git(&repo.worktree, &["symbolic-ref", "--short", "HEAD"])?
            == config.branch,
        "task integration worktree is on a different branch"
    );
    let source = checks::head(&lane.worktree)?;
    let target = checks::head(&repo.worktree)?;
    let tree = if source == target {
        crate::runner::safe_git(
            &repo.worktree,
            &["rev-parse", &format!("{source}^{{tree}}")],
        )?
    } else {
        let result = crate::runner::safe_git(
            &repo.worktree,
            &["merge-tree", "--write-tree", &target, &source],
        )?;
        result
            .lines()
            .next()
            .context("missing merge candidate tree")?
            .into()
    };
    ensure!(
        tree.chars().all(|character| character.is_ascii_hexdigit()),
        "invalid integration tree"
    );
    let commit = if source == target {
        target.clone()
    } else {
        crate::runner::safe_git(
            &repo.worktree,
            &[
                "commit-tree",
                &tree,
                "-p",
                &target,
                "-p",
                &source,
                "-m",
                "Merge independently reviewed implementation",
            ],
        )?
    };
    Ok(Candidate {
        source,
        target,
        tree,
        commit,
    })
}
/// A candidate with no work of its own (a re-check that changed nothing:
/// source, target and merge are one commit) that the task branch already
/// holds.
pub fn already_integrated(worktree: &std::path::Path, candidate: &Candidate) -> bool {
    !candidate.commit.is_empty()
        && candidate.source == candidate.target
        && candidate.commit == candidate.target
        && crate::runner::safe_git(
            worktree,
            &["merge-base", "--is-ancestor", &candidate.commit, "HEAD"],
        )
        .is_ok()
}

pub fn merge(task: &Task, lane: &crate::task::Lane, step: &str, review: &Review) -> Result<()> {
    let config = task.config()?;
    let repo = config
        .repos
        .iter()
        .find(|repo| repo.name == lane.repo)
        .context("unknown repo")?;
    let candidate = &review.candidate;
    ensure!(
        !candidate.commit.is_empty(),
        "review has no integration candidate"
    );
    ensure!(
        crate::runner::safe_git(&repo.worktree, &["symbolic-ref", "--short", "HEAD"])?
            == config.branch,
        "integration branch changed"
    );
    let nothing_to_merge = already_integrated(&repo.worktree, candidate);
    ensure!(
        nothing_to_merge
            || (crate::history::only_history_since(&repo.worktree, &candidate.target)?
                && checks::head(&lane.worktree)? == candidate.source),
        "review source or target is stale"
    );
    ensure!(
        checks::inspect(&repo.worktree, "HEAD", &[], &[])?
            .uncommitted
            .is_empty(),
        "integration worktree has uncommitted edits"
    );
    crate::reviews::validate(task, review)?;
    task.transaction(|tx| {
        tx.state.integrations.insert(
            step.into(),
            Journal {
                step: step.into(),
                review: review.id.clone(),
                repo: repo.name.clone(),
                candidate: candidate.clone(),
                merged: false,
                accepted: false,
            },
        );
        Ok(())
    })?;
    // History recorded since the review sits beside the reviewed code, so the
    // exact candidate is merged next to it rather than fast-forwarded.
    if nothing_to_merge {
        // The task branch already holds it: there is no merge to make.
    } else if checks::head(&repo.worktree)? == candidate.target {
        crate::runner::safe_git(
            &repo.worktree,
            &["merge", "--ff-only", "--no-edit", &candidate.commit],
        )?;
    } else {
        crate::runner::safe_git(
            &repo.worktree,
            &[
                "merge",
                "--no-ff",
                "-m",
                "Merge independently reviewed implementation beside the team's history",
                &candidate.commit,
            ],
        )?;
    }
    task.transaction(|tx| {
        tx.state
            .integrations
            .get_mut(step)
            .context("integration intent missing")?
            .merged = true;
        if !nothing_to_merge {
            tx.state.merges.push(MergeRecord {
                step: step.into(),
                repo: repo.name.clone(),
                commit: candidate.commit.clone(),
                at: crate::log::now(),
            });
        }
        Ok(())
    })
}
/// Reconcile only the exact approved candidate, optionally followed by metadata-only history.
pub fn recover(task: &Task, step: &str) -> Result<bool> {
    let state = task.state()?;
    if state.workflow == Workflow::Legacy {
        return Ok(false);
    }
    let Some(journal) = state.integrations.get(step) else {
        return Ok(false);
    };
    if journal.accepted {
        // The record of an integration already accepted. When the step was
        // reopened since (a re-check, a change), it is about that earlier
        // round: this acceptance goes the usual way, and its merge, if any,
        // writes a new record.
        let reopened = state
            .steps
            .iter()
            .any(|found| found.id == step && found.status != StepStatus::Accepted);
        return Ok(!reopened);
    }
    let review = state
        .reviews
        .iter()
        .find(|review| review.id == journal.review)
        .context("integration review missing")?;
    ensure!(
        review.verdict == Some(Verdict::Approved) && review.candidate == journal.candidate,
        "integration intent lacks an exact approved review"
    );
    require_candidate_evidence(task, &journal.repo, review)?;
    let config = task.config()?;
    let repo = config
        .repos
        .iter()
        .find(|repo| repo.name == journal.repo)
        .context("integration repo missing")?;
    let merged = crate::runner::safe_git(
        &repo.worktree,
        &[
            "merge-base",
            "--is-ancestor",
            &journal.candidate.commit,
            "HEAD",
        ],
    )
    .is_ok();
    if !merged && crate::history::only_history_since(&repo.worktree, &journal.candidate.target)? {
        return Ok(false);
    }
    ensure!(
        merged,
        "integration recovery found unrelated branch advancement; inspect before recovery"
    );
    let changed = crate::runner::safe_git(
        &repo.worktree,
        &[
            "diff",
            "--name-only",
            &format!("{}..HEAD", journal.candidate.commit),
        ],
    )?;
    ensure!(
        changed
            .lines()
            .all(|path| path.starts_with(".devagentics/history/")),
        "integration recovery found unreviewed code after candidate"
    );
    task.transaction(|tx| {
        let found = tx.state.step_mut(step).context("integrated step missing")?;
        found.set_status(StepStatus::Accepted, crate::log::now());
        let journal = tx
            .state
            .integrations
            .get_mut(step)
            .context("integration journal missing")?;
        journal.merged = true;
        journal.accepted = true;
        tx.log(
            crate::log::Kind::Review,
            None,
            Some(step),
            "recovered exact approved integration candidate",
        );
        Ok(())
    })?;
    Ok(true)
}

/// The candidate profiles' results on one merge candidate: the lane's work
/// merged with the task's branch, before anyone reviews it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CandidateEvidence {
    pub repo: String,
    pub source: String,
    pub target: String,
    pub tree: String,
    pub configuration: String,
    pub phases: Vec<crate::check_profiles::Phase>,
}

impl CandidateEvidence {
    pub fn passed(&self) -> bool {
        !self.phases.is_empty()
            && self
                .phases
                .iter()
                .all(|phase| phase.outcome == crate::check_profiles::Outcome::Passed)
    }

    pub(crate) fn matches(&self, candidate: &Candidate) -> bool {
        self.source == candidate.source
            && self.target == candidate.target
            && self.tree == candidate.tree
    }

    pub fn hash(&self) -> Result<String> {
        crate::runner::content_hash(&serde_json::to_vec(self)?)
    }
}

/// The candidate profiles of `repo` and what their results depend on: the
/// profile definitions and the runner they ran in.
/// The profiles a candidate runs and their signature. `full`: the work's own
/// checks ran only on the order's targets, so the candidate runs every
/// selected profile everywhere, the candidate ones too: the full suite once,
/// before acceptance.
fn candidate_configuration(
    task: &Task,
    repo: &str,
    lane: Option<&str>,
    full: bool,
) -> Result<(Vec<String>, String)> {
    let checks = task
        .config()?
        .check_profiles
        .get(repo)
        .map(|checks| checks.for_lane(lane))
        .unwrap_or_default();
    let mut profiles = checks.candidate.clone();
    if full {
        profiles = checks.selected.clone();
        profiles.extend(
            checks
                .candidate
                .iter()
                .filter(|name| !checks.selected.contains(name))
                .cloned(),
        );
    }
    let runner = task.state()?.runner.map(|runner| runner.for_lane(lane));
    let signature = serde_json::to_string(&(&checks, runner, &profiles))?;
    Ok((profiles, signature))
}

/// The repo has candidate checks for this lane: what re-tests a combination
/// nobody re-read before an approval may carry over to it.
pub fn has_candidate_checks(task: &Task, repo: &str, lane: Option<&str>) -> Result<bool> {
    Ok(!candidate_configuration(task, repo, lane, false)?
        .0
        .is_empty())
}

/// Two ends of a step's change: the task branch it merges into, and the
/// lane head it merges.
#[derive(Clone, Copy, Debug)]
pub struct Ends<'a> {
    pub target: &'a str,
    pub source: &'a str,
}

/// Whether the step's change between `reviewed` and `now` is the same one,
/// with only its base moved: the lane took no commit of its own (only
/// catch-up merges of the task branch), its change has the same patch, and
/// nothing the task branch changed since touches a file of the change. The
/// refusal says why, for the log.
pub fn same_change_on_a_moved_base(
    repo: &std::path::Path,
    reviewed: Ends,
    now: Ends,
) -> Result<std::result::Result<(), String>> {
    let ancestor = |older: &str, newer: &str| {
        crate::runner::safe_git(repo, &["merge-base", "--is-ancestor", older, newer]).is_ok()
    };
    if !ancestor(reviewed.source, now.source) || !ancestor(reviewed.target, now.target) {
        return Ok(Err("the lane or the task branch was rewritten".into()));
    }
    let own = crate::runner::safe_git(
        repo,
        &[
            "rev-list",
            "--no-merges",
            &format!("{}..{}", reviewed.source, now.source),
            &format!("^{}", now.target),
        ],
    )?;
    if !own.trim().is_empty() {
        return Ok(Err("the lane has new commits of its own".into()));
    }
    if patch_id(repo, reviewed)? != patch_id(repo, now)? {
        return Ok(Err("the step's change is not the same any more".into()));
    }
    let names = |range: String| -> Result<std::collections::BTreeSet<String>> {
        Ok(
            crate::runner::safe_git(repo, &["diff", "--name-only", "--no-renames", &range])?
                .lines()
                .filter(|line| !line.is_empty())
                .map(str::to_string)
                .collect(),
        )
    };
    let moved = names(format!("{}..{}", reviewed.target, now.target))?;
    let change = names(format!("{}...{}", now.target, now.source))?;
    let shared: Vec<&String> = moved.intersection(&change).collect();
    if !shared.is_empty() {
        return Ok(Err(format!(
            "the task branch changed files the step changes: {}",
            shared
                .iter()
                .map(|name| name.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        )));
    }
    Ok(Ok(()))
}

/// `git patch-id --stable` of the step's change: the same for the same
/// change, whatever its base.
fn patch_id(repo: &std::path::Path, ends: Ends) -> Result<String> {
    use std::io::Write;
    let diff = crate::runner::safe_git(
        repo,
        &[
            "diff",
            "--no-ext-diff",
            "--no-textconv",
            "--no-color",
            &format!("{}...{}", ends.target, ends.source),
        ],
    )?;
    let mut process = std::process::Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(["patch-id", "--stable"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .context("running git patch-id")?;
    process
        .stdin
        .take()
        .context("git patch-id's input")?
        .write_all(format!("{diff}\n").as_bytes())?;
    let output = process.wait_with_output()?;
    ensure!(output.status.success(), "git patch-id failed");
    Ok(String::from_utf8_lossy(&output.stdout)
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .to_string())
}

/// Runs the repo's candidate profiles on `candidate` in a disposable runner
/// workspace of its own (never an agent's identity), without holding the
/// control lock. None when the repo configures no candidate check. Passing
/// evidence for the same candidate and configuration is reused.
pub fn check_candidate(
    task: &Task,
    repo: &str,
    lane: Option<&str>,
    candidate: &Candidate,
    full: bool,
) -> Result<Option<CandidateEvidence>> {
    let (profiles, configuration) = candidate_configuration(task, repo, lane, full)?;
    if profiles.is_empty() || task.state()?.workflow == Workflow::Legacy {
        return Ok(None);
    }
    if let Some(found) = task.state()?.candidate_evidence.get(&candidate.tree)
        && found.matches(candidate)
        && found.configuration == configuration
        && found.passed()
    {
        return Ok(Some(found.clone()));
    }
    let config = task.config()?;
    let worktree = &config
        .repos
        .iter()
        .find(|found| found.name == repo)
        .context("unknown candidate repo")?
        .worktree;
    let definitions =
        crate::check_profiles::named(&config.check_profiles[repo].for_lane(lane), profiles)?;
    let short = &candidate.tree[..candidate.tree.len().min(12)];
    let directory = task.dir().join("candidate-checks").join(format!(
        "{short}-{}",
        chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
    ));
    std::fs::create_dir_all(&directory)?;
    let checkout = directory.join("source");
    crate::runner::safe_git(
        worktree,
        &[
            "worktree",
            "add",
            "--detach",
            checkout
                .to_str()
                .context("invalid candidate checkout path")?,
            &candidate.commit,
        ],
    )?;
    let worker = format!("candidate-{short}");
    let started = crate::log::now();
    let phases = run_candidate_phases(task, &worker, lane, &checkout, &directory, definitions);
    // Its evidence and logs are in `directory`; its source is never used again.
    crate::runner::forget(task, &worker)?;
    // The snapshot holds its own copy; the checkout only had to outlive the runs.
    crate::runner::safe_git(
        worktree,
        &[
            "worktree",
            "remove",
            "--force",
            checkout
                .to_str()
                .context("invalid candidate checkout path")?,
        ],
    )?;
    let evidence = CandidateEvidence {
        repo: repo.into(),
        source: candidate.source.clone(),
        target: candidate.target.clone(),
        tree: candidate.tree.clone(),
        configuration,
        phases: phases?,
    };
    std::fs::write(
        directory.join("evidence.json"),
        serde_json::to_vec_pretty(&evidence)?,
    )?;
    task.transaction(|tx| {
        tx.state
            .timing
            .record("candidate_checks", started, crate::log::now().max(started))?;
        tx.state
            .candidate_evidence
            .insert(evidence.tree.clone(), evidence.clone());
        Ok(())
    })?;
    Ok(Some(evidence))
}

fn run_candidate_phases(
    task: &Task,
    worker: &str,
    lane: Option<&str>,
    checkout: &std::path::Path,
    directory: &std::path::Path,
    definitions: Vec<(
        String,
        crate::check_profiles::Profile,
        crate::check_profiles::Environment,
    )>,
) -> Result<Vec<crate::check_profiles::Phase>> {
    crate::runner::prepare(task, worker, checkout, false)?;
    definitions
        .into_iter()
        .enumerate()
        .map(|(index, (name, profile, environment))| {
            crate::check_profiles::run_container_profile(
                task,
                crate::check_profiles::Container {
                    agent: worker,
                    lane,
                    targets: &[],
                },
                &name,
                &profile,
                &environment,
                directory,
                index,
            )
        })
        .collect()
}

/// A review may lead to a merge only with passing, current candidate
/// evidence for its exact candidate, when the repo configures candidate
/// profiles: the same rule for the merge, the acceptance and recovery.
pub fn require_candidate_evidence(task: &Task, repo: &str, review: &Review) -> Result<()> {
    let lane = crate::runner::lane_of_order(&task.state()?, &review.order);
    // Work checked on its targets needs the full run before it merges.
    let full = task
        .state()?
        .orders
        .iter()
        .any(|order| order.id == review.order && !order.targets.is_empty());
    let (profiles, configuration) = candidate_configuration(task, repo, lane.as_deref(), full)?;
    // Candidate checks run in the reviewed runner; a legacy task has none.
    if profiles.is_empty() || task.state()?.workflow == Workflow::Legacy {
        return Ok(());
    }
    ensure!(
        !review.candidate_evidence.is_empty(),
        "review {} has no candidate check evidence: request a fresh review",
        review.id
    );
    let state = task.state()?;
    let evidence = state
        .candidate_evidence
        .get(&review.candidate.tree)
        .context("candidate check evidence is missing")?;
    ensure!(
        evidence.matches(&review.candidate),
        "candidate check evidence is for another candidate"
    );
    ensure!(evidence.passed(), "the candidate check did not pass");
    ensure!(
        evidence.configuration == configuration,
        "candidate check configuration changed: request a fresh review"
    );
    ensure!(
        evidence.hash()? == review.candidate_evidence,
        "candidate check evidence changed"
    );
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::check_profiles::{Outcome, Phase, RepositoryChecks};
    use crate::checks::tests::{commit_file, repo, run as git};

    fn rev(dir: &std::path::Path, what: &str) -> String {
        crate::runner::safe_git(dir, &["rev-parse", what]).unwrap()
    }

    #[test]
    fn a_change_whose_base_moved_beside_it_is_the_same_change() {
        let repo = repo();
        let dir = repo.path();
        commit_file(dir, "README.md", "start\n", "start");
        git(dir, &["checkout", "-q", "-b", "lane"]);
        commit_file(dir, "back/a.rs", "fn a() {}\n", "the step");
        git(dir, &["checkout", "-q", "main"]);
        let reviewed_target = rev(dir, "main");
        let reviewed_source = rev(dir, "lane");
        let reviewed = Ends {
            target: &reviewed_target,
            source: &reviewed_source,
        };
        commit_file(dir, "front/b.ts", "b\n", "another step merged");
        let target = rev(dir, "main");
        assert_eq!(
            same_change_on_a_moved_base(
                dir,
                reviewed,
                Ends {
                    target: &target,
                    source: &reviewed_source
                }
            )
            .unwrap(),
            Ok(())
        );

        // The lane caught up with the branch: still the same change.
        git(dir, &["checkout", "-q", "lane"]);
        git(dir, &["merge", "-q", "--no-edit", "main"]);
        let caught_up = rev(dir, "lane");
        assert_eq!(
            same_change_on_a_moved_base(
                dir,
                reviewed,
                Ends {
                    target: &target,
                    source: &caught_up
                }
            )
            .unwrap(),
            Ok(())
        );

        // A commit of its own is new work nobody read.
        commit_file(dir, "back/c.rs", "fn c() {}\n", "more work");
        let more = rev(dir, "lane");
        assert_eq!(
            same_change_on_a_moved_base(
                dir,
                reviewed,
                Ends {
                    target: &target,
                    source: &more
                }
            )
            .unwrap(),
            Err("the lane has new commits of its own".into())
        );
    }

    #[test]
    fn a_base_that_moved_on_the_steps_own_files_needs_a_review() {
        let repo = repo();
        let dir = repo.path();
        commit_file(dir, "back/a.rs", "fn a() {}\n", "start");
        git(dir, &["checkout", "-q", "-b", "lane"]);
        commit_file(dir, "back/a.rs", "fn a() { 1 }\n", "the step");
        git(dir, &["checkout", "-q", "main"]);
        let reviewed_target = rev(dir, "main");
        let source = rev(dir, "lane");
        commit_file(dir, "back/b.rs", "fn b() {}\n", "unrelated");
        commit_file(
            dir,
            "back/a.rs",
            "fn a() {}\n// note\n",
            "another step on a.rs",
        );
        let target = rev(dir, "main");
        assert_eq!(
            same_change_on_a_moved_base(
                dir,
                Ends {
                    target: &reviewed_target,
                    source: &source
                },
                Ends {
                    target: &target,
                    source: &source
                }
            )
            .unwrap(),
            Err("the task branch changed files the step changes: back/a.rs".into())
        );
    }

    /// Merges a lane commit adding `file` into `main` the way devAgentics
    /// does: a two-parent candidate whose first parent is main, fast-forward
    /// when main did not move, else merged beside main's history.
    fn merge_step(dir: &std::path::Path, file: &str, history: Option<&str>) -> String {
        let target = rev(dir, "main");
        git(
            dir,
            &["checkout", "-q", "-b", &format!("lane-{file}"), &target],
        );
        commit_file(dir, file, "step\n", file);
        let source = rev(dir, "HEAD");
        git(dir, &["checkout", "-q", "main"]);
        if let Some(history) = history {
            commit_file(dir, history, "history\n", history);
        }
        let tree = crate::runner::safe_git(dir, &["merge-tree", "--write-tree", &target, &source])
            .unwrap()
            .lines()
            .next()
            .unwrap()
            .to_string();
        let candidate = crate::runner::safe_git(
            dir,
            &[
                "commit-tree",
                &tree,
                "-p",
                &target,
                "-p",
                &source,
                "-m",
                "Merge independently reviewed implementation",
            ],
        )
        .unwrap();
        if history.is_some() {
            git(
                dir,
                &["merge", "--no-ff", "-q", "-m", "beside history", &candidate],
            );
        } else {
            git(dir, &["merge", "--ff-only", "-q", &candidate]);
        }
        candidate
    }

    #[test]
    fn a_slices_merges_are_reverted_newest_first_and_history_stays() {
        let dir = repo();
        let first = merge_step(dir.path(), "a.txt", None);
        let second = merge_step(dir.path(), "b.txt", Some("notes.md"));
        let reverted = revert_merges(
            &[(
                dir.path().to_path_buf(),
                vec![second.clone(), first.clone()],
            )],
            "main",
            "Revert slice M01: the user said No",
        )
        .unwrap();
        assert_eq!(reverted, [second, first]);
        assert!(!dir.path().join("a.txt").exists());
        assert!(!dir.path().join("b.txt").exists());
        assert!(dir.path().join("notes.md").exists(), "history stays");
        assert!(dir.path().join("README.md").exists());
        let subject = crate::runner::safe_git(dir.path(), &["log", "-1", "--format=%s"]).unwrap();
        assert_eq!(subject, "Revert slice M01: the user said No");
    }

    #[test]
    fn a_revert_that_conflicts_changes_nothing() {
        let dir = repo();
        let first = merge_step(dir.path(), "a.txt", None);
        commit_file(
            dir.path(),
            "a.txt",
            "later work on the same line\n",
            "later",
        );
        let head = rev(dir.path(), "HEAD");
        let error = revert_merges(
            &[(dir.path().to_path_buf(), vec![first])],
            "main",
            "Revert slice M01: the user said No",
        )
        .unwrap_err()
        .to_string();
        assert!(error.contains("conflicts with later work"), "{error}");
        assert!(error.contains("a.txt"), "{error}");
        assert_eq!(rev(dir.path(), "HEAD"), head, "no commit");
        assert!(
            crate::checks::inspect(dir.path(), "HEAD", &[], &[])
                .unwrap()
                .uncommitted
                .is_empty(),
            "the worktree is as it was"
        );
    }

    #[test]
    fn a_revert_checks_every_repo_before_touching_any() {
        let ready = repo();
        let first = merge_step(ready.path(), "a.txt", None);
        let dirty = repo();
        std::fs::write(dirty.path().join("README.md"), "edited\n").unwrap();
        let head = rev(ready.path(), "HEAD");
        let error = revert_merges(
            &[
                (ready.path().to_path_buf(), vec![first]),
                (dirty.path().to_path_buf(), vec![]),
            ],
            "main",
            "x",
        )
        .unwrap_err()
        .to_string();
        assert!(error.contains("uncommitted edits"), "{error}");
        assert_eq!(
            rev(ready.path(), "HEAD"),
            head,
            "the first repo is untouched"
        );
    }

    fn phase(outcome: Outcome) -> Phase {
        Phase {
            profile: "smoke".into(),
            outcome,
            exit_code: Some(0),
            seconds: 1,
            diagnostic: String::new(),
            log: std::path::PathBuf::new(),
        }
    }

    /// A reviewed task's repo with one candidate profile.
    pub(crate) fn with_candidate_profile(task: &Task, repo: &str) {
        task.transaction(|tx| {
            tx.state.workflow = Workflow::Reviewed;
            Ok(())
        })
        .unwrap();
        let checks: RepositoryChecks = serde_json::from_value(serde_json::json!({
            "environments": {"testing": {}},
            "checks": {"smoke": {"command": "true", "environment": "testing"}},
            "candidate": ["smoke"]
        }))
        .unwrap();
        crate::check_profiles::configure(task, repo, checks).unwrap();
    }

    fn candidate() -> Candidate {
        Candidate {
            source: "s".into(),
            target: "t".into(),
            tree: "abc".into(),
            commit: "c".into(),
        }
    }

    /// Records candidate evidence for `candidate()` with `outcome`, and a
    /// review bound to it.
    fn checked(task: &Task, repo: &str, outcome: Outcome) -> Review {
        let (_, configuration) = candidate_configuration(task, repo, None, false).unwrap();
        let evidence = CandidateEvidence {
            repo: repo.into(),
            source: "s".into(),
            target: "t".into(),
            tree: "abc".into(),
            configuration,
            phases: vec![phase(outcome)],
        };
        let hash = evidence.hash().unwrap();
        task.transaction(|tx| {
            tx.state.candidate_evidence.insert("abc".into(), evidence);
            Ok(())
        })
        .unwrap();
        Review {
            id: "r1".into(),
            candidate: candidate(),
            candidate_evidence: hash,
            ..Review::default()
        }
    }

    #[test]
    fn an_earlier_accepted_integration_does_not_swallow_a_reopened_steps_acceptance() {
        let root = tempfile::TempDir::new().unwrap();
        let (_home, _devws, task, _repo) = crate::board::tests::started(&root);
        let repo = task.config().unwrap().repos[0].name.clone();
        let set_status = |status| {
            task.transaction(|tx| {
                tx.state.workflow = Workflow::Reviewed;
                tx.state.steps.retain(|found| found.id != "S1");
                tx.state.steps.push(crate::state::Step {
                    id: "S1".into(),
                    title: "S1".into(),
                    status,
                    attempts: 1,
                    spec: None,
                    review_since: None,
                });
                tx.state.integrations.insert(
                    "S1".into(),
                    Journal {
                        step: "S1".into(),
                        review: "r1".into(),
                        repo: repo.clone(),
                        candidate: candidate(),
                        merged: true,
                        accepted: true,
                    },
                );
                Ok(())
            })
            .unwrap();
        };
        set_status(StepStatus::Accepted);
        assert!(
            recover(&task, "S1").unwrap(),
            "an accepted step stays accepted"
        );
        // Reopened for a re-check that changed nothing, then approved again.
        set_status(StepStatus::Reported);
        assert!(
            !recover(&task, "S1").unwrap(),
            "the new acceptance goes the usual way"
        );
    }

    #[test]
    fn only_an_empty_candidate_the_branch_holds_is_already_integrated() {
        let root = tempfile::TempDir::new().unwrap();
        let (_home, _devws, task, _repo) = crate::board::tests::started(&root);
        let worktree = task.config().unwrap().repos[0].worktree.clone();
        let head = checks::head(&worktree).unwrap();
        let empty = |commit: &str| Candidate {
            source: commit.into(),
            target: commit.into(),
            tree: String::new(),
            commit: commit.into(),
        };
        assert!(already_integrated(&worktree, &empty(&head)));
        let with_work = Candidate {
            source: "other".into(),
            ..empty(&head)
        };
        assert!(!already_integrated(&worktree, &with_work));
        assert!(!already_integrated(
            &worktree,
            &empty("0123456789abcdef0123456789abcdef01234567")
        ));
        assert!(!already_integrated(&worktree, &empty("")));
    }

    #[test]
    fn work_checked_on_its_targets_gets_the_full_suite_at_review() {
        let root = tempfile::TempDir::new().unwrap();
        let (_home, _devws, task, _repo) = crate::board::tests::started(&root);
        let repo = task.config().unwrap().repos[0].name.clone();
        task.transaction(|tx| {
            tx.state.workflow = Workflow::Reviewed;
            Ok(())
        })
        .unwrap();
        let checks: RepositoryChecks = serde_json::from_value(serde_json::json!({
            "environments": {"testing": {}},
            "checks": {
                "lint": {"command": "true", "environment": "testing"},
                "typecheck": {"command": "true", "environment": "testing"},
                "test": {"command": "true", "environment": "testing"}
            },
            "selected": ["lint", "typecheck", "test"],
            "candidate": ["lint", "typecheck"]
        }))
        .unwrap();
        crate::check_profiles::configure(&task, &repo, checks).unwrap();
        let (usual, usual_signature) = candidate_configuration(&task, &repo, None, false).unwrap();
        assert_eq!(usual, ["lint", "typecheck"]);
        let (full, full_signature) = candidate_configuration(&task, &repo, None, true).unwrap();
        assert_eq!(full, ["lint", "typecheck", "test"], "the whole suite, once");
        assert_ne!(
            usual_signature, full_signature,
            "a short run never counts as the full one"
        );
    }

    #[test]
    fn without_candidate_profiles_no_candidate_evidence_is_needed() {
        let root = tempfile::TempDir::new().unwrap();
        let (_home, _devws, task, _repo) = crate::board::tests::started(&root);
        let repo = task.config().unwrap().repos[0].name.clone();
        require_candidate_evidence(&task, &repo, &Review::default()).unwrap();
        assert_eq!(
            check_candidate(&task, &repo, None, &candidate(), false).unwrap(),
            None
        );

        with_candidate_profile(&task, &repo);
        task.transaction(|tx| {
            tx.state.workflow = Workflow::Legacy;
            Ok(())
        })
        .unwrap();
        require_candidate_evidence(&task, &repo, &Review::default()).unwrap();
        assert_eq!(
            check_candidate(&task, &repo, None, &candidate(), false).unwrap(),
            None,
            "a legacy task has no runner to check candidates in"
        );
    }

    #[test]
    fn a_merge_needs_passing_current_evidence_for_its_exact_candidate() {
        let root = tempfile::TempDir::new().unwrap();
        let (_home, _devws, task, _repo) = crate::board::tests::started(&root);
        let repo = task.config().unwrap().repos[0].name.clone();
        with_candidate_profile(&task, &repo);

        let error = require_candidate_evidence(&task, &repo, &Review::default())
            .unwrap_err()
            .to_string();
        assert!(error.contains("no candidate check evidence"), "{error}");

        let review = checked(&task, &repo, Outcome::Passed);
        require_candidate_evidence(&task, &repo, &review).unwrap();
        assert_eq!(
            check_candidate(&task, &repo, None, &candidate(), false).unwrap(),
            Some(task.state().unwrap().candidate_evidence["abc"].clone()),
            "passing evidence for the same candidate is reused, not rerun"
        );

        let other = Review {
            candidate: Candidate {
                target: "moved".into(),
                ..candidate()
            },
            ..review.clone()
        };
        let error = require_candidate_evidence(&task, &repo, &other)
            .unwrap_err()
            .to_string();
        assert!(error.contains("another candidate"), "{error}");

        let forged = Review {
            candidate_evidence: "0".repeat(64),
            ..review.clone()
        };
        assert!(require_candidate_evidence(&task, &repo, &forged).is_err());

        let failed = checked(&task, &repo, Outcome::TestFailure);
        let error = require_candidate_evidence(&task, &repo, &failed)
            .unwrap_err()
            .to_string();
        assert!(error.contains("did not pass"), "{error}");

        let review = checked(&task, &repo, Outcome::Passed);
        let mut config = task.config().unwrap();
        config
            .check_profiles
            .get_mut(&repo)
            .unwrap()
            .checks
            .get_mut("smoke")
            .unwrap()
            .command = "false".into();
        task.write_config(&config).unwrap();
        let error = require_candidate_evidence(&task, &repo, &review)
            .unwrap_err()
            .to_string();
        assert!(error.contains("configuration changed"), "{error}");
    }
}
