//! Runner images the team builds for itself: an infra agent writes the
//! Dockerfile, devAgentics builds it on the user's rootless daemon from the
//! project's own tracked files, and the leader puts the image ID in the
//! runner. A build has network (package downloads) and caps on memory, CPU
//! and time; no host folder is ever mounted into it.
use crate::runner::{self, ImageMount};
use crate::task::Task;
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

const BUILD_TIMEOUT: Duration = Duration::from_secs(30 * 60);
/// Two CPUs, as a quota of the default 100 ms period.
const BUILD_CPU_QUOTA: &str = "200000";
const LOG_TAIL: usize = 64 * 1024;

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BuildRequest {
    /// The image's name in its tag: `devws-runner/<repo>:<name>`.
    pub name: String,
    /// The repo whose files make the build context; the task's first by default.
    #[serde(default)]
    pub repo: Option<String>,
    pub dockerfile: String,
    /// Tracked files of the repo the Dockerfile copies (`backend/composer.lock`).
    #[serde(default)]
    pub context_files: Vec<String>,
    /// Another project's committed files, as `reference.tar` in the
    /// context: what an image takes from a project the team only reads.
    /// Building with them needs the user's yes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference_files: Option<ReferenceFiles>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReferenceFiles {
    /// A reference repo of the task, or `<team>/<repo>` of another team.
    pub repo: String,
    /// The commit to take them at; the repo's branch when left out.
    #[serde(default)]
    pub commit: Option<String>,
    /// Files or folders of that commit.
    pub paths: Vec<String>,
    /// The folder the archive puts them under.
    pub prefix: String,
}

/// The most files one image takes from another project.
const REFERENCE_FILES: usize = 20_000;

#[derive(Debug, Serialize)]
pub struct Built {
    pub success: bool,
    /// The image ID to put in the runner, when it built.
    pub image: Option<String>,
    pub tag: String,
    pub timed_out: bool,
    pub log: PathBuf,
    /// The end of the build output.
    pub output: String,
    /// Files of `reference_files` the read rules kept out of the archive.
    pub left_out: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TryRequest {
    pub image: String,
    #[serde(default)]
    pub image_mounts: Vec<ImageMount>,
    pub command: String,
}

/// What refuses a build before it starts.
fn check_request(request: &BuildRequest) -> Result<()> {
    validate_name(&request.name)?;
    ensure!(
        !request.dockerfile.trim().is_empty() && request.dockerfile.len() <= 64 * 1024,
        "a Dockerfile of at most 64 KB is required"
    );
    Ok(())
}

/// The lines of a failed build's output the leader is told: its log keeps
/// the rest.
const FAILED_BUILD_LINES: usize = 20;

/// Starts the build of `request` in a process of its own (`command`): it
/// takes up to `BUILD_TIMEOUT`, and the leader's tools answer one call at a
/// time. Images with other names build at the same time.
pub fn build_in_background(
    task: &Task,
    request: &BuildRequest,
    command: &str,
) -> Result<serde_json::Value> {
    check_request(request)?;
    crate::background::start(
        task,
        &background_key(&request.name),
        &format!("the build of image {}", request.name),
        "image_build",
        serde_json::to_value(request)?,
        command,
        None,
    )?;
    Ok(serde_json::json!({
        "started": request.name,
        "next": "the image builds in the background: its ID, or why it did not build, comes to your inbox. Do not ask again; go on with other work.",
    }))
}

/// The end of a background build: the leader hears how it went.
pub fn finish_background(task: &Task, name: &str, outcome: &Result<Built>) -> Result<()> {
    let message = match outcome {
        Ok(built) if built.success => format!(
            "Image {name} built: {}. Put it in the runner with runner_configure; image_check runs its isolation preflight.{}",
            built.image.as_deref().unwrap_or("no image ID"),
            left_out(&built.left_out)
        ),
        Ok(built) => {
            let lines: Vec<&str> = built.output.lines().collect();
            format!(
                "Image {name} did not build{}. The end of its output:\n{}\nIts whole log: {}",
                if built.timed_out { " in its time" } else { "" },
                lines[lines.len().saturating_sub(FAILED_BUILD_LINES)..].join("\n"),
                built.log.display()
            )
        }
        Err(error) => format!("Image {name} could not be built: {error:#}"),
    };
    crate::background::finish(task, &background_key(name), message)
}

fn left_out(files: &[String]) -> String {
    if files.is_empty() {
        return String::new();
    }
    format!(
        " The read rules kept {} file(s) of reference_files out of reference.tar: {}.",
        files.len(),
        files
            .iter()
            .take(10)
            .cloned()
            .collect::<Vec<_>>()
            .join(", ")
    )
}

fn background_key(name: &str) -> String {
    format!("image {name}")
}

/// Builds `request` into a local image.
pub fn build(task: &Task, request: &BuildRequest) -> Result<Built> {
    check_request(request)?;
    let config = task.config()?;
    let repo = match &request.repo {
        Some(name) => config.repos.iter().find(|repo| repo.name == *name),
        None => config.repos.first(),
    }
    .context("unknown repo for the image build")?;
    let folder = task.dir().join("images").join(&request.name);
    let context = folder.join("context");
    if context.exists() {
        fs::remove_dir_all(&context)?;
    }
    fs::create_dir_all(&context)?;
    copy_context(&repo.worktree, &request.context_files, &context)?;
    let left_out = match &request.reference_files {
        Some(files) => archive_reference(task, files, &context.join("reference.tar"))?,
        None => Vec::new(),
    };
    fs::write(context.join("Dockerfile"), &request.dockerfile)?;

    let tag = format!("devws-runner/{}:{}", tag_part(&repo.name), request.name);
    let mut built = docker_build(&tag, &config.id, &context, &folder.join("build.log"))?;
    built.left_out = left_out;
    Ok(built)
}

/// Builds `context` into `tag` on the user's rootless Docker, with the
/// runner's caps and a time limit, its output in `log`.
fn docker_build(tag: &str, task_id: &str, context: &Path, log: &Path) -> Result<Built> {
    let endpoint = runner::user_docker_endpoint()?;
    let file = fs::File::create(log)?;
    let mut child = runner::docker(&endpoint)
        // The classic builder takes memory and CPU caps; BuildKit does not.
        .env("DOCKER_BUILDKIT", "0")
        .args(build_arguments(tag, task_id, context))
        .stdin(Stdio::null())
        .stdout(file.try_clone()?)
        .stderr(file)
        .spawn()
        .context("Docker must be installed and running")?;
    let started = Instant::now();
    let mut timed_out = false;
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if started.elapsed() > BUILD_TIMEOUT {
            timed_out = true;
            let _ = child.kill();
            break child.wait()?;
        }
        std::thread::sleep(Duration::from_millis(200));
    };
    let success = status.success() && !timed_out;
    let image = if success {
        Some(image_id(&endpoint, tag)?)
    } else {
        None
    };
    Ok(Built {
        success,
        image,
        tag: tag.to_string(),
        timed_out,
        output: tail(&fs::read(log)?),
        log: log.to_path_buf(),
        left_out: Vec::new(),
    })
}

/// The built-in designer's tools (roles/designer.md, `runner = "design"`).
pub const DESIGN_DOCKERFILE: &str = include_str!("../runner/design.Dockerfile");

/// The background run that builds the design image.
const DESIGN_BUILD: &str = "image design";

/// The design image's tag: its Dockerfile's hash, so a changed Dockerfile
/// is a new image and an old one is never used.
pub fn design_tag() -> String {
    use sha2::{Digest, Sha256};
    let hash = Sha256::digest(DESIGN_DOCKERFILE.as_bytes());
    let short: String = hash
        .iter()
        .take(6)
        .map(|byte| format!("{byte:02x}"))
        .collect();
    format!("devws-runner/design:{short}")
}

/// The design image's ID, when it is built on this machine.
pub fn design_image() -> Option<String> {
    let endpoint = runner::user_docker_endpoint().ok()?;
    image_id(&endpoint, &design_tag()).ok()
}

/// Starts building the design image in the background, unless it is built
/// or being built: once per machine, the first time a team needs a designer.
/// Answers whether it is ready now.
pub fn ensure_design_image(task: &Task, command: &str) -> Result<bool> {
    if design_image().is_some() {
        return Ok(true);
    }
    if task.state()?.background_runs.contains_key(DESIGN_BUILD) {
        return Ok(false);
    }
    crate::background::start(
        task,
        DESIGN_BUILD,
        "the build of the designer's image",
        "design_image_build",
        serde_json::json!({}),
        command,
        None,
    )?;
    Ok(false)
}

/// Builds the design image (the background run `ensure_design_image`
/// starts).
pub fn build_design(task: &Task) -> Result<Built> {
    let folder = task.dir().join("images").join("design");
    let context = folder.join("context");
    if context.exists() {
        fs::remove_dir_all(&context)?;
    }
    fs::create_dir_all(&context)?;
    fs::write(context.join("Dockerfile"), DESIGN_DOCKERFILE)?;
    docker_build(
        &design_tag(),
        &task.config()?.id,
        &context,
        &folder.join("build.log"),
    )
}

/// The end of the design image's build: the leader hears how it went, and
/// every designer that it may draw now.
pub fn finish_design(task: &Task, outcome: &Result<Built>) -> Result<()> {
    let message = match outcome {
        Ok(built) if built.success => {
            task.transaction(|tx| {
                let designers: Vec<String> = tx
                    .state
                    .agents
                    .iter()
                    .filter(|agent| agent.live && agent.role == crate::design::ROLE)
                    .map(|agent| agent.id.clone())
                    .collect();
                for designer in designers {
                    tx.state.say(
                        &designer,
                        "Your design image is ready: your commands (action=execute) run in it now. Draw your round.".to_string(),
                    );
                }
                Ok(())
            })?;
            format!("The designer's image built: {}.", built.tag)
        }
        Ok(built) => {
            let lines: Vec<&str> = built.output.lines().collect();
            format!(
                "The designer's image did not build{}. The end of its output:\n{}\nIts whole log: {}",
                if built.timed_out { " in its time" } else { "" },
                lines[lines.len().saturating_sub(FAILED_BUILD_LINES)..].join("\n"),
                built.log.display()
            )
        }
        Err(error) => format!("The designer's image could not be built: {error:#}"),
    };
    crate::background::finish(task, DESIGN_BUILD, message)
}

/// Writes `files`' committed files to `archive` (a tar, under its prefix)
/// and answers the ones left out: never what the leader may not read in
/// another project (secrets, data, dependency folders).
fn archive_reference(task: &Task, files: &ReferenceFiles, archive: &Path) -> Result<Vec<String>> {
    let reference = crate::reference_repos::resolve(task, &files.repo)?.with_context(|| {
        format!(
            "{} is neither a reference repo nor another team's repo",
            files.repo
        )
    })?;
    validate_prefix(&files.prefix)?;
    ensure!(
        (1..=64).contains(&files.paths.len()),
        "reference_files takes 1–64 paths"
    );
    let commit = match &files.commit {
        Some(commit) => {
            ensure!(
                (7..=40).contains(&commit.len())
                    && commit
                        .chars()
                        .all(|character| character.is_ascii_hexdigit()),
                "reference_files.commit must be a commit ID"
            );
            runner::safe_git(
                &reference.git_dir,
                &[
                    "rev-parse",
                    "--verify",
                    "--quiet",
                    &format!("{commit}^{{commit}}"),
                ],
            )
            .with_context(|| format!("{commit} is not a commit of {}", files.repo))?
        }
        None => reference.commit,
    };
    for path in &files.paths {
        runner::leader_unreadable(path, None)?;
    }
    let mut listing = vec!["ls-tree", "-r", "--name-only", commit.as_str(), "--"];
    listing.extend(files.paths.iter().map(String::as_str));
    let listed = runner::safe_git(&reference.git_dir, &listing)?;
    let mut taken = Vec::new();
    let mut left_out = Vec::new();
    for file in listed.lines().filter(|line| !line.is_empty()) {
        match runner::leader_unreadable(file, None) {
            Ok(None) => taken.push(file),
            _ => left_out.push(file.to_string()),
        }
    }
    ensure!(
        !taken.is_empty(),
        "reference_files names no readable committed file of {} at {commit}",
        files.repo
    );
    ensure!(
        taken.len() <= REFERENCE_FILES,
        "reference_files names {} files; at most {REFERENCE_FILES}",
        taken.len()
    );
    let output = archive.to_str().context("invalid archive path")?;
    let prefix = format!("--prefix={}/", files.prefix);
    let mut arguments = vec![
        "archive",
        "--format=tar",
        prefix.as_str(),
        "-o",
        output,
        commit.as_str(),
        "--",
    ];
    arguments.extend(taken);
    runner::safe_git(&reference.git_dir, &arguments)?;
    Ok(left_out)
}

fn validate_prefix(prefix: &str) -> Result<()> {
    ensure!(
        !prefix.is_empty()
            && prefix.len() <= 64
            && !prefix.starts_with('.')
            && prefix
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || "-_.".contains(character)),
        "reference_files.prefix must be one folder name (letters, digits, - _ .)"
    );
    Ok(())
}

/// Runs `request.command` in `request.image` on `agent`'s read-only snapshot,
/// under the task's runner policy (no network, its memory, CPUs and timeout):
/// how an infra agent checks an image before the runner uses it.
pub fn try_image(task: &Task, agent: &str, request: &TryRequest) -> Result<runner::Output> {
    runner::validate_image(&request.image)?;
    runner::validate_mounts(&request.image_mounts)?;
    let state = task.state()?;
    let workspace = state
        .runner_workspaces
        .get(agent)
        .context("worker source missing")?;
    let mut config = state
        .runner
        .as_ref()
        .context("runner missing")?
        .for_lane(None);
    config.image = request.image.clone();
    config.image_mounts = request.image_mounts.clone();
    runner::run_container(&config, &workspace.snapshot, true, &request.command)
}

/// The runner's isolation preflight on `input.image` (and its
/// `input.image_mounts`), changing nothing: each rule, passed or why not.
pub fn check(task: &Task, input: &serde_json::Value) -> Result<serde_json::Value> {
    let image = input["image"]
        .as_str()
        .context("image required: a local sha256 image ID")?;
    let image_mounts = match input.get("image_mounts") {
        Some(mounts) => serde_json::from_value(mounts.clone())?,
        None => Vec::new(),
    };
    runner::image_check(task, image, &image_mounts)
}

/// A repo name as a Docker repository path part: lowercase letters, digits
/// and single dashes, starting and ending with a letter or digit.
fn tag_part(name: &str) -> String {
    let mapped: String = name
        .to_ascii_lowercase()
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() {
                character
            } else {
                '-'
            }
        })
        .collect();
    let part = mapped
        .split('-')
        .filter(|piece| !piece.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    if part.is_empty() { "repo".into() } else { part }
}

fn validate_name(name: &str) -> Result<()> {
    ensure!(
        !name.is_empty()
            && name.len() <= 40
            && name.chars().all(|character| character.is_ascii_lowercase()
                || character.is_ascii_digit()
                || character == '-'),
        "an image name is 1-40 lowercase letters, digits or -"
    );
    Ok(())
}

/// Copies each tracked `file` of `worktree` into `context` at the same path:
/// never a symlink, a path out of the repo, or a file git does not track.
fn copy_context(worktree: &Path, files: &[String], context: &Path) -> Result<()> {
    ensure!(files.len() <= 256, "at most 256 context files");
    for file in files {
        let source = runner::regular(worktree, file)?;
        crate::checks::git(worktree, &["ls-files", "--error-unmatch", "--", file])
            .with_context(|| format!("{file} is not a tracked file of the repo"))?;
        let target = context.join(file);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&target, runner::bytes(&source)?)?;
    }
    Ok(())
}

/// The `docker build` arguments: the caps, the tag and the task's label.
fn build_arguments(tag: &str, task_id: &str, context: &Path) -> Vec<String> {
    // The same cap as every container the runner starts.
    let memory = format!("{}m", runner::MEMORY_LIMIT_MB);
    vec![
        "build".into(),
        "--memory".into(),
        memory.clone(),
        "--memory-swap".into(),
        memory,
        "--cpu-quota".into(),
        BUILD_CPU_QUOTA.into(),
        "--label".into(),
        format!("devagentics.task={task_id}"),
        "--tag".into(),
        tag.into(),
        context.to_string_lossy().into_owned(),
    ]
}

fn image_id(endpoint: &str, tag: &str) -> Result<String> {
    let output = runner::docker(endpoint)
        .args(["image", "inspect", "--format", "{{.Id}}", tag])
        .output()?;
    ensure!(output.status.success(), "the built image {tag} is missing");
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

fn tail(bytes: &[u8]) -> String {
    let start = bytes.len().saturating_sub(LOG_TAIL);
    String::from_utf8_lossy(&bytes[start..]).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::tests::{commit_file, repo};

    #[test]
    fn a_build_is_capped_tagged_and_labelled() {
        let arguments =
            build_arguments("devws-runner/app:back", "feat-x", Path::new("/tmp/context"));
        let joined = arguments.join(" ");
        assert!(
            joined.starts_with("build --memory 4096m --memory-swap 4096m --cpu-quota 200000"),
            "{joined}"
        );
        assert!(
            joined.contains("--label devagentics.task=feat-x"),
            "{joined}"
        );
        assert!(joined.contains("--tag devws-runner/app:back"), "{joined}");
        assert!(joined.ends_with("/tmp/context"), "{joined}");
        assert!(
            !joined.contains("--mount") && !joined.contains("-v "),
            "no host folder"
        );
    }

    #[test]
    fn the_context_holds_only_tracked_files_of_the_repo() {
        let repo = repo();
        commit_file(repo.path(), "backend/composer.lock", "{}\n", "lock");
        std::fs::write(repo.path().join("secret.env"), "TOKEN=x\n").unwrap();
        let context = tempfile::TempDir::new().unwrap();
        copy_context(
            repo.path(),
            &["backend/composer.lock".into()],
            context.path(),
        )
        .unwrap();
        assert!(context.path().join("backend/composer.lock").is_file());
        for refused in ["secret.env", "../outside", "/etc/passwd"] {
            assert!(
                copy_context(repo.path(), &[refused.into()], context.path()).is_err(),
                "{refused}"
            );
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("/etc/passwd", repo.path().join("link")).unwrap();
            assert!(copy_context(repo.path(), &["link".into()], context.path()).is_err());
        }
    }

    #[test]
    #[ignore = "requires the local rootless Docker daemon and alpine:3.20"]
    fn the_team_builds_an_image_from_its_repo() {
        let dir = tempfile::TempDir::new().unwrap();
        let (_home, _devws, task, repo) = crate::board::tests::started(&dir);
        commit_file(repo.path(), "tool/version.txt", "1\n", "version");
        let built = build(
            &task,
            &BuildRequest {
                name: "probe".into(),
                repo: None,
                dockerfile: "FROM alpine:3.20\nCOPY tool/version.txt /version.txt\n".into(),
                context_files: vec!["tool/version.txt".into()],
                reference_files: None,
            },
        )
        .unwrap();
        assert!(built.success, "{}", built.output);
        let image = built.image.unwrap();
        runner::validate_image(&image).unwrap();
        let endpoint = runner::user_docker_endpoint().unwrap();
        let _ = runner::docker(&endpoint)
            .args(["image", "rm", &built.tag])
            .output();
    }

    #[test]
    fn an_image_takes_another_projects_committed_files_but_never_its_secrets() {
        let dir = tempfile::TempDir::new().unwrap();
        let (_home, _devws, task, _repo) = crate::board::tests::started(&dir);
        let other = repo();
        commit_file(other.path(), "web/app.ts", "export {}\n", "app");
        commit_file(other.path(), "web/.env", "KEY=secret\n", "env");
        commit_file(other.path(), "docs/guide.md", "# guide\n", "docs");
        let first = crate::checks::git(other.path(), &["rev-parse", "HEAD~2"])
            .unwrap()
            .trim()
            .to_string();
        crate::reference_repos::add(&task, other.path().to_str().unwrap(), "main", Some("pp"))
            .unwrap();
        let files = |paths: &[&str], commit: Option<&str>, prefix: &str| ReferenceFiles {
            repo: "pp".into(),
            commit: commit.map(str::to_string),
            paths: paths.iter().map(|path| path.to_string()).collect(),
            prefix: prefix.into(),
        };
        let archive = dir.path().join("reference.tar");
        let listing = || {
            let output = std::process::Command::new("tar")
                .arg("-tf")
                .arg(&archive)
                .output()
                .unwrap();
            String::from_utf8(output.stdout).unwrap()
        };

        let left_out = archive_reference(
            &task,
            &files(&["web", "docs"], None, "owl-reference"),
            &archive,
        )
        .unwrap();
        assert_eq!(left_out, ["web/.env"]);
        let names = listing();
        assert!(names.contains("owl-reference/web/app.ts"), "{names}");
        assert!(names.contains("owl-reference/docs/guide.md"), "{names}");
        assert!(!names.contains(".env"), "{names}");

        // At an older commit, only what it had.
        archive_reference(&task, &files(&["web"], Some(&first), "old"), &archive).unwrap();
        assert!(listing().contains("old/web/app.ts"));
        assert!(!listing().contains("docs"));

        for (bad, why) in [
            (files(&["web"], None, "../up"), "prefix"),
            (files(&["web"], Some("not-a-commit"), "x"), "commit ID"),
            (files(&["web"], Some("abcdef1234"), "x"), "is not a commit"),
            (
                files(&["web/.env"], None, "x"),
                "no readable committed file",
            ),
            (files(&[], None, "x"), "1–64 paths"),
        ] {
            let error = archive_reference(&task, &bad, &archive).unwrap_err();
            assert!(format!("{error:#}").contains(why), "{why}: {error:#}");
        }
        let mut unknown = files(&["web"], None, "x");
        unknown.repo = "nowhere".into();
        let error = archive_reference(&task, &unknown, &archive).unwrap_err();
        assert!(error.to_string().contains("neither a reference repo"));
    }

    // A build takes up to 30 minutes; run inside the leader's call it held
    // the leader's tools, which answer one call at a time.
    #[test]
    fn an_image_builds_in_the_background_and_its_outcome_comes_to_the_leader() {
        let dir = tempfile::TempDir::new().unwrap();
        let (_home, _devws, task, _repo) = crate::board::tests::started(&dir);
        let request = |name: &str| BuildRequest {
            name: name.into(),
            repo: None,
            dockerfile: "FROM alpine:3.20\n".into(),
            context_files: vec![],
            reference_files: None,
        };
        let leader_messages = || -> String {
            task.state()
                .unwrap()
                .queue
                .iter()
                .filter(|message| message.to == crate::state::LEADER)
                .map(|message| message.text.clone())
                .collect::<Vec<_>>()
                .join("\n")
        };

        assert!(
            build_in_background(&task, &request("Bad Name"), "true").is_err(),
            "a bad request is refused at once"
        );
        let started = build_in_background(&task, &request("back"), "true").unwrap();
        assert_eq!(started["started"], "back");
        assert!(started["next"].as_str().unwrap().contains("inbox"));
        assert!(
            task.state()
                .unwrap()
                .background_runs
                .contains_key("image back")
        );
        let again = build_in_background(&task, &request("back"), "true")
            .unwrap_err()
            .to_string();
        assert!(again.contains("already running"), "{again}");
        build_in_background(&task, &request("front"), "true")
            .expect("another image builds at the same time");

        let built = |success: bool| Built {
            success,
            image: success.then(|| "sha256:abc".to_string()),
            tag: "devws-runner/app:back".into(),
            timed_out: false,
            log: "build.log".into(),
            output: "step 3: npm ci failed".into(),
            left_out: vec![],
        };
        finish_background(&task, "back", &Ok(built(true))).unwrap();
        assert!(
            !task
                .state()
                .unwrap()
                .background_runs
                .contains_key("image back")
        );
        assert!(
            leader_messages().contains("Image back built: sha256:abc"),
            "{}",
            leader_messages()
        );
        build_in_background(&task, &request("back"), "true").unwrap();
        finish_background(&task, "back", &Ok(built(false))).unwrap();
        assert!(
            leader_messages().contains("Image back did not build")
                && leader_messages().contains("npm ci failed"),
            "{}",
            leader_messages()
        );
        build_in_background(&task, &request("back"), "true").unwrap();
        finish_background(&task, "back", &Err(anyhow::anyhow!("no Docker"))).unwrap();
        assert!(leader_messages().contains("Image back could not be built: no Docker"));
    }

    #[test]
    fn a_repo_name_becomes_a_valid_tag_part() {
        assert_eq!(tag_part("publisherProvider"), "publisherprovider");
        assert_eq!(tag_part(".tmpAB_c"), "tmpab-c");
        assert_eq!(tag_part("..."), "repo");
    }

    #[test]
    fn an_image_name_is_short_and_plain() {
        validate_name("back").unwrap();
        validate_name("php-8-4").unwrap();
        for bad in ["", "Back", "back end", "../x", &"a".repeat(41)] {
            assert!(validate_name(bad).is_err(), "{bad}");
        }
    }
}
