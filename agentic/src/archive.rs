//! Putting a finished or abandoned task away: `devagentics task archive`.
//!
//! A task folder keeps its lanes' worktrees, its review checkouts and its
//! workers' snapshots after the work is done: several gigabytes, and a row in
//! every `task list`. Archiving frees what can be rebuilt, keeps what holds
//! work nobody merged, and moves the folder out of `tasks/`, so its id is
//! free for a new task, which takes the history back from the repo.

use crate::home::Home;
use crate::task::Task;
use anyhow::{Context, Result, bail};
use std::path::{Path, PathBuf};

/// How long archiving waits for the task's dispatcher to stop.
const STOP_WAIT: std::time::Duration = if cfg!(test) {
    std::time::Duration::from_millis(300)
} else {
    std::time::Duration::from_secs(10)
};

/// What archiving did.
#[derive(Debug, Default)]
pub struct Archived {
    pub moved_to: PathBuf,
    pub worktrees_removed: Vec<PathBuf>,
    /// Worktrees left in place, each with why.
    pub worktrees_kept: Vec<(PathBuf, String)>,
}

/// The git worktrees of `repo` that live inside the task's folder: its lanes
/// and seats, and checkouts older builds left behind.
fn worktrees_in(repo: &Path, folder: &Path) -> Result<Vec<PathBuf>> {
    let listing = crate::runner::safe_git(repo, &["worktree", "list", "--porcelain"])?;
    Ok(listing
        .lines()
        .filter_map(|line| line.strip_prefix("worktree "))
        .map(PathBuf::from)
        .filter(|path| {
            path.canonicalize()
                .is_ok_and(|real| real.starts_with(folder))
        })
        .collect())
}

/// Why a worktree may not be removed: uncommitted edits, or commits the
/// task branch does not hold. None when removing it loses nothing.
fn holds_unmerged_work(repo: &Path, worktree: &Path, branch: &str) -> Result<Option<String>> {
    let changes = crate::runner::safe_git(worktree, &["status", "--porcelain"])?;
    if !changes.is_empty() {
        return Ok(Some("it has uncommitted changes".into()));
    }
    let head = crate::runner::safe_git(worktree, &["rev-parse", "HEAD"])?;
    let merged =
        crate::runner::safe_git(repo, &["merge-base", "--is-ancestor", &head, branch]).is_ok();
    Ok((!merged).then(|| format!("its commits are not on {branch}")))
}

/// A free name under `<home>/archive/` for the task: its id, or `<id>-<n>`.
fn destination(home: &Home, id: &str) -> PathBuf {
    let archive = home.root().join("archive");
    let mut place = archive.join(id);
    let mut number = 2;
    while place.exists() {
        place = archive.join(format!("{id}-{number}"));
        number += 1;
    }
    place
}

pub fn archive(home: &Home, task: &Task, delete_lanes: bool, force: bool) -> Result<Archived> {
    let config = task.config()?;
    let state = task.state()?;
    let live: Vec<&str> = state
        .agents
        .iter()
        .filter(|agent| agent.live)
        .map(|agent| agent.id.as_str())
        .collect();
    if !live.is_empty() {
        bail!(
            "task {} still has agents running ({}): run `devagentics task cancel {}` first",
            config.id,
            live.join(", "),
            config.id
        );
    }
    // The dispatcher runs on its own (a board keeps it going): it is asked to
    // stop between two passes, then its lock is taken so none starts again.
    crate::watch::stop(task, STOP_WAIT).with_context(|| {
        format!(
            "task {} has a dispatcher running that did not stop: close its board or `devagentics watch` first",
            config.id
        )
    })?;
    let _dispatcher = crate::watch::lock_within(task, STOP_WAIT).with_context(|| {
        format!(
            "task {} has a dispatcher running: close its board or `devagentics watch` first",
            config.id
        )
    })?;
    if state.approved {
        crate::history::save(task, None).context("saving the team's history to the repo")?;
    }
    crate::review_checkouts::sweep(task)?;
    for repo in &config.repos {
        crate::review_checkouts::release_all(&repo.worktree, &config.id)?;
    }
    let workers: std::collections::BTreeSet<String> = state
        .runner_workspaces
        .keys()
        .chain(state.runner_identities.keys())
        .cloned()
        .collect();
    drop(state);
    for worker in &workers {
        crate::runner::forget(task, worker)?;
    }

    // Git names worktrees by their real path (macOS `/var` is a link to
    // `/private/var`), so the folder is compared, and moved, in that form.
    let folder = task.dir().canonicalize()?;
    let mut archived = Archived::default();
    let mut kept_by_repo: Vec<(PathBuf, Vec<PathBuf>)> = Vec::new();
    for repo in &config.repos {
        let mut kept = Vec::new();
        for worktree in worktrees_in(&repo.worktree, &folder)? {
            let reason = if delete_lanes {
                holds_unmerged_work(&repo.worktree, &worktree, &config.branch)?
            } else {
                Some("lanes are kept without --delete-lanes".into())
            };
            match reason {
                Some(reason) if !(delete_lanes && force) => {
                    kept.push(worktree.clone());
                    archived.worktrees_kept.push((worktree, reason));
                }
                _ => {
                    let location = worktree.to_str().context("invalid worktree path")?;
                    crate::runner::safe_git(
                        &repo.worktree,
                        &["worktree", "remove", "--force", location],
                    )?;
                    archived.worktrees_removed.push(worktree);
                }
            }
        }
        kept_by_repo.push((repo.worktree.clone(), kept));
    }

    let place = destination(home, &config.id);
    std::fs::create_dir_all(place.parent().context("archive folder")?)?;
    std::fs::rename(&folder, &place)
        .with_context(|| format!("moving {} to {}", folder.display(), place.display()))?;
    let place = place.canonicalize()?;
    // A kept worktree moved with the folder: tell git where it is now, so it
    // still works and is not pruned as missing.
    for (repo, kept) in kept_by_repo {
        if kept.is_empty() {
            continue;
        }
        let moved: Vec<String> = kept
            .iter()
            .filter_map(|path| path.strip_prefix(&folder).ok())
            .map(|relative| place.join(relative).to_string_lossy().into_owned())
            .collect();
        let mut arguments = vec!["worktree", "repair"];
        arguments.extend(moved.iter().map(String::as_str));
        crate::runner::safe_git(&repo, &arguments)?;
    }
    archived.worktrees_kept = archived
        .worktrees_kept
        .into_iter()
        .map(|(path, reason)| {
            let moved = path
                .strip_prefix(&folder)
                .map(|relative| place.join(relative))
                .unwrap_or(path);
            (moved, reason)
        })
        .collect();
    archived.moved_to = place;
    Ok(archived)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::tests::commit_file;

    fn worktree_list(repo: &Path) -> String {
        crate::runner::safe_git(repo, &["worktree", "list"]).unwrap()
    }

    #[test]
    fn archiving_refuses_a_task_with_a_live_agent() {
        let directory = tempfile::TempDir::new().unwrap();
        let (home, _devws, task, _repo) = crate::board::tests::started(&directory);
        task.transaction(|tx| {
            tx.state.agents.push(
                serde_json::from_value(serde_json::json!({
                    "id": "executor-1", "role": "executor", "agent": "claude",
                    "repo": "x", "session": "", "pane": "%1", "writes": true,
                    "live": true, "unavailable": false, "ready": true, "lost": false
                }))
                .unwrap(),
            );
            Ok(())
        })
        .unwrap();

        let error = archive(&home, &task, false, false).unwrap_err().to_string();

        assert!(error.contains("task cancel feat-x"), "{error}");
        assert!(task.dir().is_dir(), "nothing moved");
    }

    #[test]
    fn archiving_refuses_while_a_dispatcher_runs() {
        let directory = tempfile::TempDir::new().unwrap();
        let (home, _devws, task, _repo) = crate::board::tests::started(&directory);
        let _running = crate::watch::lock(&task).unwrap();

        let error = format!("{:#}", archive(&home, &task, false, false).unwrap_err());

        assert!(error.contains("dispatcher running"), "{error}");
    }

    #[test]
    fn an_archived_task_leaves_the_list_and_frees_its_id() {
        let directory = tempfile::TempDir::new().unwrap();
        let (home, _devws, task, _repo) = crate::board::tests::started(&directory);

        let archived = archive(&home, &task, false, false).unwrap();

        assert!(home.task_ids().unwrap().is_empty());
        assert_eq!(
            archived.moved_to,
            home.root().join("archive/feat-x").canonicalize().unwrap()
        );
        assert!(archived.moved_to.join("task.toml").is_file());
    }

    #[test]
    fn a_lane_with_unmerged_work_is_kept_and_still_works_after_the_move() {
        let directory = tempfile::TempDir::new().unwrap();
        let (home, _devws, task, repo) = crate::board::tests::started(&directory);
        let lane = crate::lanes::add(&task, "back", &["back/**".into()], None).unwrap();
        commit_file(&lane.worktree, "back/a.rs", "work\n", "unmerged work");

        let archived = archive(&home, &task, true, false).unwrap();

        assert!(archived.worktrees_removed.is_empty());
        let (kept, reason) = &archived.worktrees_kept[0];
        assert!(reason.contains("not on feat/x"), "{reason}");
        assert!(kept.starts_with(&archived.moved_to));
        assert!(
            crate::runner::safe_git(kept, &["status", "--porcelain"]).is_ok(),
            "the moved lane is still a working checkout"
        );
        assert!(worktree_list(repo.path()).contains(&archived.moved_to.display().to_string()));
    }

    #[test]
    fn a_merged_clean_lane_is_removed_and_its_branch_kept() {
        let directory = tempfile::TempDir::new().unwrap();
        let (home, _devws, task, repo) = crate::board::tests::started(&directory);
        let lane = crate::lanes::add(&task, "back", &["back/**".into()], None).unwrap();
        let lane_path = lane.worktree.canonicalize().unwrap();

        let archived = archive(&home, &task, true, false).unwrap();

        assert_eq!(archived.worktrees_removed, vec![lane_path]);
        assert!(!worktree_list(repo.path()).contains("lanes/back"));
        let branches = crate::runner::safe_git(repo.path(), &["branch", "--list", &lane.branch]);
        assert!(!branches.unwrap().is_empty(), "branches are never deleted");
    }

    #[test]
    fn force_removes_an_unmerged_lane() {
        let directory = tempfile::TempDir::new().unwrap();
        let (home, _devws, task, _repo) = crate::board::tests::started(&directory);
        let lane = crate::lanes::add(&task, "back", &["back/**".into()], None).unwrap();
        commit_file(&lane.worktree, "back/a.rs", "work\n", "unmerged work");

        let archived = archive(&home, &task, true, true).unwrap();

        assert_eq!(archived.worktrees_removed.len(), 1);
        assert!(archived.worktrees_kept.is_empty());
    }
}
