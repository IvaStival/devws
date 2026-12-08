//! The checkouts reviewers read, and the refs that keep their candidates.
//!
//! A merge candidate is a commit no branch holds (`git commit-tree`). It used
//! to stay alive only because each review kept a whole worktree of it under
//! `review-candidates/`, and those worktrees were never removed: one task
//! collected 69 of them, 6.9 GB. A reviewer reads a snapshot copied from the
//! checkout, so the checkout is needed only while that copy is made. The
//! candidate commit is kept by a ref instead, until its step is settled.

use crate::integration::Candidate;
use crate::state::{State, StepStatus};
use crate::task::Task;
use anyhow::{Context, Result};
use std::path::{Path, PathBuf};

const REF_ROOT: &str = "refs/devagentics/candidates";
const FOLDER: &str = "review-candidates";

/// What a sweep did, for the line it leaves in the log.
#[derive(Debug, Default, PartialEq)]
pub struct Sweep {
    pub checkouts_removed: usize,
    pub refs_removed: usize,
}

fn ref_prefix(task_id: &str) -> String {
    format!("{REF_ROOT}/{task_id}/")
}

/// Where review `r<n>`'s checkout goes while its snapshot is taken.
pub fn path(task: &Task, review_id: &str) -> PathBuf {
    task.dir()
        .join(FOLDER)
        .join(format!("review-{}", review_id.trim_start_matches('r')))
}

/// Keeps a candidate's merge commit from `git gc` until its step is settled.
/// A candidate whose commit is its target is already on the branch.
pub fn pin(repo: &Path, task_id: &str, candidate: &Candidate) -> Result<()> {
    if candidate.commit.is_empty() || candidate.commit == candidate.target {
        return Ok(());
    }
    let name = format!("{}{}", ref_prefix(task_id), candidate.tree);
    crate::runner::safe_git(repo, &["update-ref", &name, &candidate.commit])?;
    Ok(())
}

/// Checks `commit` out at `checkout`, runs `use_checkout` on it, then removes
/// the checkout whatever happened: the caller copies what it needs.
pub fn with_checkout<T>(
    repo: &Path,
    checkout: &Path,
    commit: &str,
    use_checkout: impl FnOnce(&Path) -> Result<T>,
) -> Result<T> {
    if let Some(parent) = checkout.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let location = checkout.to_str().context("invalid review checkout path")?;
    crate::runner::safe_git(repo, &["worktree", "add", "--detach", location, commit])?;
    let result = use_checkout(checkout);
    let removed = crate::runner::safe_git(repo, &["worktree", "remove", "--force", location]);
    let value = result?;
    removed.context("removing the review checkout")?;
    Ok(value)
}

fn step_of_review<'a>(state: &'a State, order_id: &str) -> Option<&'a str> {
    state
        .orders
        .iter()
        .find(|order| order.id == order_id)
        .map(|order| order.step.as_str())
}

fn step_is_open(state: &State, step_id: &str) -> bool {
    state
        .steps
        .iter()
        .find(|step| step.id == step_id)
        .is_some_and(|step| !matches!(step.status, StepStatus::Accepted | StepStatus::Closed))
}

/// The trees of candidates a step that is not settled may still merge.
fn open_trees(state: &State) -> std::collections::BTreeSet<&str> {
    state
        .reviews
        .iter()
        .filter(|review| !review.candidate.tree.is_empty())
        .filter(|review| {
            step_of_review(state, &review.order).is_some_and(|step| step_is_open(state, step))
        })
        .map(|review| review.candidate.tree.as_str())
        .collect()
}

fn holds_commit(repo: &Path, commit: &str) -> bool {
    crate::runner::safe_git(repo, &["cat-file", "-e", &format!("{commit}^{{commit}}")]).is_ok()
}

/// Removes every review checkout and the refs of settled candidates, after
/// pinning the candidates open steps still need. Takes the control lock: a
/// review request makes and removes its checkout under it.
pub fn sweep(task: &Task) -> Result<Sweep> {
    let _control = task.control_lock()?;
    let state = task.state()?;
    let config = task.config()?;
    let open = open_trees(&state);
    for review in state
        .reviews
        .iter()
        .filter(|review| open.contains(review.candidate.tree.as_str()))
    {
        for repo in &config.repos {
            if holds_commit(&repo.worktree, &review.candidate.commit) {
                pin(&repo.worktree, &config.id, &review.candidate)?;
            }
        }
    }
    let mut sweep = Sweep::default();
    let folder = task.dir().join(FOLDER);
    if folder.is_dir() {
        for entry in std::fs::read_dir(&folder)? {
            let path = entry?.path();
            if path.is_dir() {
                std::fs::remove_dir_all(&path)
                    .with_context(|| format!("removing {}", path.display()))?;
                sweep.checkouts_removed += 1;
            }
        }
    }
    for repo in &config.repos {
        crate::runner::safe_git(&repo.worktree, &["worktree", "prune"])?;
        let names = crate::runner::safe_git(
            &repo.worktree,
            &[
                "for-each-ref",
                "--format=%(refname)",
                &ref_prefix(&config.id),
            ],
        )?;
        for name in names.lines().filter(|name| !name.is_empty()) {
            let tree = name.trim_start_matches(&ref_prefix(&config.id));
            if !open.contains(tree) {
                crate::runner::safe_git(&repo.worktree, &["update-ref", "-d", name])?;
                sweep.refs_removed += 1;
            }
        }
    }
    Ok(sweep)
}

/// Drops every candidate ref of a task that will not merge again (archived).
pub fn release_all(repo: &Path, task_id: &str) -> Result<usize> {
    let names = crate::runner::safe_git(
        repo,
        &["for-each-ref", "--format=%(refname)", &ref_prefix(task_id)],
    )?;
    let mut removed = 0;
    for name in names.lines().filter(|name| !name.is_empty()) {
        crate::runner::safe_git(repo, &["update-ref", "-d", name])?;
        removed += 1;
    }
    Ok(removed)
}

/// Sweeps and says so in the log, for `task prune` and a dispatcher's start.
pub fn sweep_and_log(task: &Task) -> Result<Sweep> {
    let text = match sweep(task) {
        Ok(sweep) if sweep == Sweep::default() => return Ok(sweep),
        Ok(sweep) => {
            let text = format!(
                "removed {} review checkouts and {} settled candidate refs",
                sweep.checkouts_removed, sweep.refs_removed
            );
            task.transaction(|tx| {
                tx.log(crate::log::Kind::Stop, None, None, &text);
                Ok(())
            })?;
            return Ok(sweep);
        }
        Err(error) => format!("removing review checkouts failed: {error:#}"),
    };
    task.transaction(|tx| {
        tx.log(crate::log::Kind::Stop, None, None, &text);
        Ok(())
    })?;
    Ok(Sweep::default())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::tests::{commit_file, run};
    use crate::reviews::Review;
    use crate::state::{Order, Step};

    fn git(repo: &Path, arguments: &[&str]) -> String {
        crate::runner::safe_git(repo, arguments).unwrap()
    }

    /// A merge commit no branch holds, as a merge candidate is.
    fn dangling_candidate(repo: &Path, name: &str) -> Candidate {
        let target = git(repo, &["rev-parse", "HEAD"]);
        run(repo, &["checkout", "-q", "-b", name]);
        commit_file(repo, &format!("{name}.txt"), "work\n", name);
        let source = git(repo, &["rev-parse", "HEAD"]);
        run(repo, &["checkout", "-q", "-"]);
        run(repo, &["branch", "-q", "-D", name]);
        let tree = git(repo, &["merge-tree", "--write-tree", &target, &source]);
        let tree = tree.lines().next().unwrap().to_string();
        let commit = git(
            repo,
            &[
                "commit-tree",
                &tree,
                "-p",
                &target,
                "-p",
                &source,
                "-m",
                "candidate",
            ],
        );
        Candidate {
            source,
            target,
            tree,
            commit,
        }
    }

    fn collect_garbage(repo: &Path) {
        run(repo, &["reflog", "expire", "--expire=now", "--all"]);
        run(repo, &["gc", "-q", "--prune=now"]);
    }

    fn worktrees(repo: &Path) -> String {
        git(repo, &["worktree", "list"])
    }

    fn step(id: &str, status: StepStatus) -> Step {
        Step {
            id: id.into(),
            title: id.into(),
            status,
            attempts: 1,
            spec: None,
            review_since: None,
        }
    }

    fn order(id: &str, step: &str) -> Order {
        serde_json::from_value(serde_json::json!({
            "id": id, "step": step, "agent": "executor-1", "text": "",
            "allowed": [], "forbidden": [], "check": null, "base": "",
            "status": "closed", "delivered": true
        }))
        .unwrap()
    }

    fn review(id: &str, order: &str, candidate: &Candidate) -> Review {
        Review {
            id: id.into(),
            order: order.into(),
            reviewer: "code-reviewer-1".into(),
            candidate: candidate.clone(),
            ..Review::default()
        }
    }

    /// The way builds before this change left a review's checkout behind.
    fn left_behind_checkout(task: &Task, repo: &Path, review_id: &str, commit: &str) -> PathBuf {
        let checkout = path(task, review_id);
        std::fs::create_dir_all(checkout.parent().unwrap()).unwrap();
        run(
            repo,
            &[
                "worktree",
                "add",
                "--detach",
                checkout.to_str().unwrap(),
                commit,
            ],
        );
        checkout
    }

    #[test]
    fn a_pinned_candidate_survives_garbage_collection() {
        let repo = crate::checks::tests::repo();
        let candidate = dangling_candidate(repo.path(), "work");

        pin(repo.path(), "feat-x", &candidate).unwrap();
        collect_garbage(repo.path());

        assert!(holds_commit(repo.path(), &candidate.commit));
    }

    #[test]
    fn a_review_checkout_is_gone_once_its_copy_is_made() {
        let repo = crate::checks::tests::repo();
        let candidate = dangling_candidate(repo.path(), "work");
        let place = tempfile::TempDir::new().unwrap();
        let checkout = place.path().join("review-candidates/review-7");

        let seen = with_checkout(repo.path(), &checkout, &candidate.commit, |source| {
            Ok(source.join("work.txt").is_file())
        })
        .unwrap();

        assert!(seen, "the caller reads the candidate's files");
        assert!(!checkout.exists());
        assert!(!worktrees(repo.path()).contains("review-7"));
    }

    #[test]
    fn a_failed_copy_still_removes_the_checkout() {
        let repo = crate::checks::tests::repo();
        let candidate = dangling_candidate(repo.path(), "work");
        let place = tempfile::TempDir::new().unwrap();
        let checkout = place.path().join("review-candidates/review-8");

        let result: Result<()> = with_checkout(repo.path(), &checkout, &candidate.commit, |_| {
            anyhow::bail!("snapshot failed")
        });

        assert!(result.is_err());
        assert!(!checkout.exists());
    }

    #[test]
    fn a_sweep_removes_checkouts_left_by_older_builds_and_keeps_open_candidates() {
        let directory = tempfile::TempDir::new().unwrap();
        let (_home, _devws, task, repo) = crate::board::tests::started(&directory);
        let open = dangling_candidate(repo.path(), "open");
        let settled = dangling_candidate(repo.path(), "settled");
        task.transaction(|tx| {
            tx.state.steps = vec![
                step("open-step", StepStatus::Reported),
                step("settled-step", StepStatus::Accepted),
            ];
            tx.state.orders = vec![order("o1", "open-step"), order("o2", "settled-step")];
            tx.state.reviews = vec![review("r3", "o1", &open), review("r4", "o2", &settled)];
            Ok(())
        })
        .unwrap();
        let first = left_behind_checkout(&task, repo.path(), "r3", &open.commit);
        let second = left_behind_checkout(&task, repo.path(), "r4", &settled.commit);
        pin(repo.path(), "feat-x", &settled).unwrap();

        let sweep = sweep(&task).unwrap();
        collect_garbage(repo.path());

        assert_eq!(
            sweep,
            Sweep {
                checkouts_removed: 2,
                refs_removed: 1
            }
        );
        assert!(!first.exists() && !second.exists());
        assert!(!worktrees(repo.path()).contains("review-"));
        assert!(
            holds_commit(repo.path(), &open.commit),
            "a step still waiting to merge keeps its candidate"
        );
        assert!(
            !holds_commit(repo.path(), &settled.commit),
            "an accepted step's candidate is let go"
        );
    }

    #[test]
    fn a_sweep_with_nothing_to_do_changes_nothing() {
        let directory = tempfile::TempDir::new().unwrap();
        let (_home, _devws, task, _repo) = crate::board::tests::started(&directory);

        assert_eq!(sweep(&task).unwrap(), Sweep::default());
        let before = std::fs::read(task.dir().join("log.jsonl")).unwrap().len();
        sweep_and_log(&task).unwrap();
        assert_eq!(
            std::fs::read(task.dir().join("log.jsonl")).unwrap().len(),
            before,
            "an empty sweep logs nothing"
        );
    }
}
