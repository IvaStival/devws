//! Other projects a task's team reads and never writes: reference repos
//! (a folder, `owner/repo` or a URL, at a branch) and the repos of linked
//! teams, whose leaders can also message each other. Only committed objects
//! are read, through git, so nothing here can change the other project.

use crate::log::Kind;
use crate::runner::safe_git_output;
use crate::state::Route;
use crate::task::Task;
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime};

/// A clone is fetched again when it is read and older than this: fresh
/// enough to follow the other team, without a fetch on every read.
const REFRESH: Duration = Duration::from_secs(5 * 60);
/// The longest message one leader sends another.
const MESSAGE_CHARACTERS: usize = 8000;

/// `reference_repos` in task.toml.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReferenceRepo {
    pub name: String,
    /// The git directory read: the folder's own, or a bare clone in the
    /// task's `reference-repos/`.
    pub source: PathBuf,
    pub branch: String,
    /// Where a clone comes from, to fetch it again; None for a folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

/// A reference resolved for reading: the git directory and the commit.
pub struct Reference {
    pub git_dir: PathBuf,
    pub commit: String,
    pub label: String,
}

fn git(dir: &Path, args: &[&str]) -> Result<Option<String>> {
    let output = safe_git_output(dir, args)?;
    Ok(output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().to_string()))
}

fn valid_name(name: &str) -> Result<()> {
    ensure!(
        !name.is_empty()
            && !name.starts_with(['.', '-'])
            && name
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || "._-".contains(character)),
        "a reference repo's name is letters, digits, '.', '_' and '-', not {name:?}"
    );
    Ok(())
}

fn valid_branch(branch: &str) -> Result<()> {
    let output = Command::new("git")
        .args(["check-ref-format", "--branch", branch])
        .output()
        .context("running git")?;
    ensure!(
        !branch.starts_with('-') && output.status.success(),
        "{branch:?} is not a branch name"
    );
    Ok(())
}

/// The commit `branch` names in `git_dir`: a local branch, or origin's.
fn branch_commit(git_dir: &Path, branch: &str) -> Result<String> {
    for name in [
        format!("refs/heads/{branch}"),
        format!("refs/remotes/origin/{branch}"),
    ] {
        if let Some(commit) = git(
            git_dir,
            &[
                "rev-parse",
                "--verify",
                "--quiet",
                &format!("{name}^{{commit}}"),
            ],
        )? {
            return Ok(commit);
        }
    }
    bail!("there is no branch {branch} in {}", git_dir.display())
}

/// The git directory of a folder: its repo's common one, or the `.bare`
/// devws keeps beside a project's worktrees.
fn folder_git_dir(folder: &Path) -> Result<PathBuf> {
    let bare = folder.join(".bare");
    let dir = if bare.is_dir() { &bare } else { folder };
    let common = git(
        dir,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
    )?
    .with_context(|| format!("{} is not a git repo", folder.display()))?;
    Ok(PathBuf::from(common))
}

/// What to clone for a spec that is not a folder: `owner/repo` on GitHub, or
/// a URL git fetches over a network or from a file. Nothing else, so no
/// spec reaches git as an option or a helper transport.
fn url_of(spec: &str) -> Result<String> {
    if ["https://", "http://", "ssh://", "git@", "file://"]
        .iter()
        .any(|scheme| spec.starts_with(scheme))
    {
        return Ok(spec.to_string());
    }
    let parts: Vec<&str> = spec.split('/').collect();
    if let [owner, repo] = parts.as_slice()
        && [owner, repo].iter().all(|part| valid_name(part).is_ok())
    {
        return Ok(format!("https://github.com/{owner}/{repo}.git"));
    }
    bail!("{spec} is not a folder with a git repo, owner/repo or a URL")
}

fn default_name(spec: &str) -> String {
    let last = spec
        .trim_end_matches('/')
        .rsplit(['/', ':'])
        .next()
        .unwrap_or(spec);
    last.trim_end_matches(".git").to_string()
}

fn clone_dir(task: &Task, name: &str) -> PathBuf {
    task.dir()
        .join("reference-repos")
        .join(format!("{name}.git"))
}

fn clone(url: &str, branch: &str, into: &Path) -> Result<()> {
    std::fs::create_dir_all(into.parent().context("a clone's folder")?)?;
    let output = Command::new("git")
        .args([
            "-c",
            "core.hooksPath=/dev/null",
            "clone",
            "--bare",
            "--quiet",
        ])
        .args(["--single-branch", "--branch", branch, "--", url])
        .arg(into)
        .output()
        .context("running git")?;
    ensure!(
        output.status.success(),
        "cannot clone {url} at {branch}: {}",
        String::from_utf8_lossy(&output.stderr).trim()
    );
    Ok(())
}

/// Adds `spec` (a folder, `owner/repo` or a URL) at `branch` as a reference
/// repo, named `name` or after the spec.
pub fn add(task: &Task, spec: &str, branch: &str, name: Option<&str>) -> Result<ReferenceRepo> {
    let _control = task.control_lock()?;
    valid_branch(branch)?;
    let name = name.map_or_else(|| default_name(spec), str::to_string);
    let mut config = task.config()?;
    ensure!(
        !config.repos.iter().any(|repo| repo.name == name),
        "the task's own repo is named {name}: name the reference otherwise (--name)"
    );
    valid_name(&name)?;
    ensure!(
        !config
            .reference_repos
            .iter()
            .any(|found| found.name == name),
        "the task already has a reference repo named {name}"
    );
    let folder = match spec.strip_prefix("~/") {
        Some(rest) => PathBuf::from(std::env::var("HOME").context("HOME")?).join(rest),
        None => PathBuf::from(spec),
    };
    let reference = if folder.is_dir() {
        let source = folder_git_dir(&folder)?;
        branch_commit(&source, branch)?;
        ReferenceRepo {
            name: name.clone(),
            source,
            branch: branch.to_string(),
            url: None,
        }
    } else {
        let url = url_of(spec)?;
        let source = clone_dir(task, &name);
        ensure!(
            !source.exists(),
            "{} is in the way: remove it first",
            source.display()
        );
        clone(&url, branch, &source)?;
        ReferenceRepo {
            name: name.clone(),
            source,
            branch: branch.to_string(),
            url: Some(url),
        }
    };
    config.reference_repos.push(reference.clone());
    task.write_config(&config)?;
    task.transaction(|tx| {
        tx.log(
            Kind::Repo,
            None,
            None,
            &format!("added the reference repo {name} at {branch}: read-only"),
        );
        Ok(())
    })?;
    Ok(reference)
}

/// Removes a reference repo, and its clone when the task made one.
pub fn remove(task: &Task, name: &str) -> Result<()> {
    let _control = task.control_lock()?;
    let mut config = task.config()?;
    let index = config
        .reference_repos
        .iter()
        .position(|found| found.name == name)
        .with_context(|| format!("the task has no reference repo {name}"))?;
    let removed = config.reference_repos.remove(index);
    task.write_config(&config)?;
    if removed.url.is_some() && removed.source.starts_with(task.dir()) {
        std::fs::remove_dir_all(&removed.source)
            .with_context(|| format!("removing {}", removed.source.display()))?;
    }
    task.transaction(|tx| {
        tx.log(
            Kind::Repo,
            None,
            None,
            &format!("removed the reference repo {name}"),
        );
        Ok(())
    })
}

/// Fetches a clone's branch again when it was last fetched over
/// `REFRESH` ago. A failed fetch keeps what was fetched before: the
/// reference stays readable offline.
fn refresh(reference: &ReferenceRepo) -> Result<()> {
    let Some(url) = &reference.url else {
        return Ok(());
    };
    let stamp = reference.source.join("devagentics-fetched");
    let fresh = std::fs::metadata(&stamp)
        .and_then(|metadata| metadata.modified())
        .is_ok_and(|modified| {
            SystemTime::now()
                .duration_since(modified)
                .is_ok_and(|age| age < REFRESH)
        });
    if fresh {
        return Ok(());
    }
    let refspec = format!("+refs/heads/{0}:refs/heads/{0}", reference.branch);
    let fetched = safe_git_output(
        &reference.source,
        &["fetch", "--quiet", "--", url, &refspec],
    )?;
    if fetched.status.success() {
        std::fs::write(&stamp, b"")?;
    }
    Ok(())
}

/// What a `repo` name reads when it is not one of the task's own: a
/// reference repo, or `<team>/<repo>` of a linked team at its task branch.
/// None when the name is neither.
pub fn resolve(task: &Task, name: &str) -> Result<Option<Reference>> {
    let config = task.config()?;
    if let Some(reference) = config
        .reference_repos
        .iter()
        .find(|found| found.name == name)
    {
        refresh(reference)?;
        return Ok(Some(Reference {
            git_dir: reference.source.clone(),
            commit: branch_commit(&reference.source, &reference.branch)?,
            label: format!("reference {name} at {}", reference.branch),
        }));
    }
    let Some((team, repo)) = name.split_once('/') else {
        return Ok(None);
    };
    if !config.linked_teams.iter().any(|linked| linked == team) {
        return Ok(None);
    }
    let other = task.sibling(team)?.config()?;
    let found = other
        .repos
        .iter()
        .find(|found| found.name == repo)
        .with_context(|| format!("team {team} has no repo {repo}"))?;
    let git_dir = folder_git_dir(&found.worktree)?;
    Ok(Some(Reference {
        commit: branch_commit(&git_dir, &other.branch)?,
        git_dir,
        label: format!("{repo} of team {team} at {}", other.branch),
    }))
}

/// Every name `resolve` reads, with its branch: references first, then the
/// linked teams' repos.
pub fn names(task: &Task) -> Result<Vec<(String, String)>> {
    let config = task.config()?;
    let mut names: Vec<(String, String)> = config
        .reference_repos
        .iter()
        .map(|reference| (reference.name.clone(), reference.branch.clone()))
        .collect();
    for team in &config.linked_teams {
        let Ok(other) = task.sibling(team).and_then(|other| other.config()) else {
            continue;
        };
        for repo in &other.repos {
            names.push((format!("{team}/{}", repo.name), other.branch.clone()));
        }
    }
    Ok(names)
}

fn set_link(task: &Task, team: &str, linked: bool) -> Result<()> {
    let _control = task.control_lock()?;
    let mut config = task.config()?;
    config.linked_teams.retain(|found| found != team);
    if linked {
        config.linked_teams.push(team.to_string());
    }
    task.write_config(&config)?;
    task.transaction(|tx| {
        let text = if linked {
            format!("linked with team {team}: its leader and this one can message each other, and read each other's repos")
        } else {
            format!("unlinked from team {team}")
        };
        tx.log(Kind::Team, None, None, &text);
        Ok(())
    })
}

/// Links two tasks, both ways: their leaders message each other
/// (`message`) and read each other's repos.
pub fn link(task: &Task, team: &str) -> Result<()> {
    let id = task.config()?.id;
    ensure!(team != id, "a task is not linked with itself");
    let other = task.sibling(team)?;
    set_link(task, team, true)?;
    set_link(&other, &id, true)
}

pub fn unlink(task: &Task, team: &str) -> Result<()> {
    let id = task.config()?.id;
    ensure!(
        task.config()?
            .linked_teams
            .iter()
            .any(|found| found == team),
        "{id} is not linked with {team}"
    );
    set_link(task, team, false)?;
    if let Ok(other) = task.sibling(team) {
        set_link(&other, &id, false)?;
    }
    Ok(())
}

fn excerpt(text: &str) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match line.char_indices().nth(120) {
        Some((end, _)) => format!("{}…", &line[..end]),
        None => line,
    }
}

/// The leader's words to a linked team's leader: in that leader's inbox,
/// and in both logs. Words only: nothing in the other team is ordered,
/// stopped or approved by it.
pub fn message(task: &Task, team: &str, text: &str) -> Result<()> {
    let text = text.trim();
    ensure!(
        !text.is_empty() && text.chars().count() <= MESSAGE_CHARACTERS,
        "the message is 1 to {MESSAGE_CHARACTERS} characters"
    );
    let id = task.config()?.id;
    let linked = |config: &crate::task::TaskConfig, with: &str| {
        config.linked_teams.iter().any(|found| found == with)
    };
    ensure!(
        linked(&task.config()?, team),
        "team {team} is not linked with this one: the user links them (devagentics task link {id} {team}), or you ask with link_team"
    );
    let other = task.sibling(team)?;
    ensure!(
        linked(&other.config()?, &id),
        "team {team} no longer links with this one"
    );
    other.transaction(|tx| {
        tx.state.say_routed(
            format!(
                "From the leader of team {id} (a linked team; words only, you decide what your team does): {text}\nAnswer with message_team (team \"{id}\")."
            ),
            Route::Act,
        );
        tx.log(Kind::Team, None, None, &format!("from team {id}: {}", excerpt(text)));
        Ok(())
    })?;
    task.transaction(|tx| {
        tx.log(
            Kind::Team,
            None,
            None,
            &format!("to team {team}: {}", excerpt(text)),
        );
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::tests::{commit_file, run};
    use tempfile::TempDir;

    fn project(dir: &Path) -> PathBuf {
        let folder = dir.join("other");
        std::fs::create_dir_all(&folder).unwrap();
        run(&folder, &["init", "-q", "-b", "main"]);
        run(&folder, &["config", "user.email", "t@example.com"]);
        run(&folder, &["config", "user.name", "T"]);
        run(&folder, &["config", "core.excludesFile", "/dev/null"]);
        commit_file(
            &folder,
            "docs/contract.md",
            "# Contract\nPOST /events\n",
            "contract",
        );
        commit_file(&folder, ".env", "SECRET=1\n", "env");
        run(&folder, &["checkout", "-q", "-b", "feat/observer"]);
        commit_file(&folder, "src/consumer.rs", "fn consume() {}\n", "consumer");
        run(&folder, &["checkout", "-q", "main"]);
        folder
    }

    #[test]
    fn a_folder_reference_is_read_at_its_branch_and_never_a_secret() {
        let dir = TempDir::new().unwrap();
        let (_home, _devws, task, _repo) = crate::board::tests::started(&dir);
        let folder = project(dir.path());

        let added = add(&task, folder.to_str().unwrap(), "feat/observer", None).unwrap();
        assert_eq!(added.name, "other");
        assert_eq!(
            names(&task).unwrap(),
            vec![("other".into(), "feat/observer".into())]
        );

        let text = crate::code_access::read_file(
            &task,
            "src/consumer.rs",
            None,
            Some("other"),
            None,
            None,
        )
        .unwrap();
        assert!(
            text.starts_with("src/consumer.rs @ reference other at feat/observer"),
            "{text}"
        );
        assert!(text.contains("fn consume()"), "{text}");
        let refused = crate::code_access::read_file(&task, ".env", None, Some("other"), None, None)
            .unwrap_err();
        assert!(refused.to_string().contains("not readable"), "{refused}");
        let found =
            crate::code_access::search_code(&task, "POST", None, Some("other"), None, false)
                .unwrap();
        assert!(found.contains("docs/contract.md:2:POST /events"), "{found}");
        let at = crate::code_access::read_file(
            &task,
            "src/consumer.rs",
            Some("lane:back"),
            Some("other"),
            None,
            None,
        )
        .unwrap_err();
        assert!(at.to_string().contains("reads its branch"), "{at}");

        remove(&task, "other").unwrap();
        assert!(
            crate::code_access::read_file(
                &task,
                "docs/contract.md",
                None,
                Some("other"),
                None,
                None
            )
            .is_err()
        );
        assert!(
            folder.join("docs/contract.md").is_file(),
            "the folder itself is never touched"
        );
    }

    #[test]
    fn a_bad_reference_is_refused_with_the_reason() {
        let dir = TempDir::new().unwrap();
        let (_home, _devws, task, repo) = crate::board::tests::started(&dir);
        let folder = project(dir.path());
        let own = task.config().unwrap().repos[0].name.clone();
        let spec = folder.to_str().unwrap();

        let same = add(&task, spec, "main", Some(&own)).unwrap_err();
        assert!(same.to_string().contains("own repo is named"), "{same}");
        let missing = add(&task, spec, "nope", None).unwrap_err();
        assert!(missing.to_string().contains("no branch nope"), "{missing}");
        let plain = dir.path().join("plain");
        std::fs::create_dir_all(&plain).unwrap();
        let not_git = add(&task, plain.to_str().unwrap(), "main", None).unwrap_err();
        assert!(not_git.to_string().contains("not a git repo"), "{not_git}");
        let option = add(&task, spec, "--upload-pack=x", None).unwrap_err();
        assert!(option.to_string().contains("not a branch name"), "{option}");
        assert!(url_of("ext::sh -c x").is_err());
        assert!(task.config().unwrap().reference_repos.is_empty());
        drop(repo);
    }

    #[test]
    fn a_cloned_reference_sees_new_commits_after_a_refresh() {
        let dir = TempDir::new().unwrap();
        let (_home, _devws, task, _repo) = crate::board::tests::started(&dir);
        let folder = project(dir.path());
        let url = format!("file://{}", folder.display());

        let added = add(&task, &url, "main", Some("upstream")).unwrap();
        assert!(
            added.source.starts_with(task.dir()),
            "cloned into the task's folder"
        );
        let read = |path: &str| {
            crate::code_access::read_file(&task, path, None, Some("upstream"), None, None)
        };
        assert!(read("docs/contract.md").unwrap().contains("POST /events"));

        commit_file(&folder, "docs/new.md", "new\n", "new");
        assert!(
            read("docs/new.md").is_err(),
            "fetched at most every 5 minutes"
        );
        std::fs::remove_file(added.source.join("devagentics-fetched")).unwrap();
        assert!(read("docs/new.md").unwrap().contains("new"));

        remove(&task, "upstream").unwrap();
        assert!(!added.source.exists(), "the task's clone goes with it");
    }

    #[test]
    fn linked_leaders_message_each_other_and_read_each_others_repos() {
        let dir = TempDir::new().unwrap();
        let (home, devws, task, _repo) = crate::board::tests::started(&dir);
        let second = crate::checks::tests::repo();
        run(second.path(), &["checkout", "-q", "-b", "feat/desktop"]);
        commit_file(second.path(), "src/app.rs", "fn window() {}\n", "app");
        crate::start::start_task(&home, &devws, second.path(), "d", None).unwrap();
        let desktop = Task::open(&home, "feat-desktop").unwrap();
        let desktop_repo = desktop.config().unwrap().repos[0].name.clone();

        let unlinked = message(&task, "feat-desktop", "hello").unwrap_err();
        assert!(unlinked.to_string().contains("not linked"), "{unlinked}");

        link(&task, "feat-desktop").unwrap();
        assert_eq!(task.config().unwrap().linked_teams, vec!["feat-desktop"]);
        assert_eq!(desktop.config().unwrap().linked_teams, vec!["feat-x"]);

        message(&task, "feat-desktop", "Which sample covers a dead letter?").unwrap();
        let inbox = desktop.state().unwrap();
        let said = inbox
            .queue
            .iter()
            .find(|queued| queued.text.contains("dead letter"))
            .expect("in the other leader's inbox");
        assert_eq!(said.to, crate::state::LEADER);
        assert!(
            said.text.starts_with("From the leader of team feat-x"),
            "{}",
            said.text
        );
        let logged = |task: &Task, text: &str| {
            task.log_lines()
                .unwrap()
                .iter()
                .any(|line| line.contains("\"team\"") && line.contains(text))
        };
        assert!(logged(&task, "to team feat-desktop: Which sample"));
        assert!(logged(&desktop, "from team feat-x: Which sample"));

        let shared = format!("feat-desktop/{desktop_repo}");
        let text =
            crate::code_access::read_file(&task, "src/app.rs", None, Some(&shared), None, None)
                .unwrap();
        assert!(
            text.contains(&format!(
                "{desktop_repo} of team feat-desktop at feat/desktop"
            )),
            "{text}"
        );

        unlink(&desktop, "feat-x").unwrap();
        assert!(task.config().unwrap().linked_teams.is_empty());
        assert!(message(&task, "feat-desktop", "still there?").is_err());
        assert!(
            crate::code_access::read_file(&task, "src/app.rs", None, Some(&shared), None, None)
                .is_err()
        );
    }
}
