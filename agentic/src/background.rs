//! Work of the leader's that takes minutes (a merge check before a review, an
//! order's checks): it runs in a process of its own, so the leader's tools —
//! one call at a time — keep answering, and the outcome comes to its inbox.

use crate::{log::Kind, task::Task};
use anyhow::Result;
use serde::{Deserialize, Serialize};

/// One run in the background, by its key (`review o12`, `check o12`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Run {
    /// What it is, for the leader: "merge check, then review by code-reviewer-3".
    pub what: String,
    pub started_at: u64,
    pub pid: u32,
    /// The agent whose work comes when it ends: the reviewer of a review
    /// whose merge check runs. It is not idle while it waits (idle.rs).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waits_for: Option<String>,
}

/// Starts `command workflow <task> <action>` with `input` and `background`
/// set: the action does its work, then calls `finish`. Refused while the
/// same key runs.
pub fn start(
    task: &Task,
    key: &str,
    what: &str,
    action: &str,
    input: serde_json::Value,
    command: &str,
    waits_for: Option<&str>,
) -> Result<()> {
    use std::os::unix::process::CommandExt;
    if let Some(run) = task.state()?.background_runs.get(key) {
        anyhow::bail!(
            "{key} is already running ({}, started {} s ago): its result comes to your inbox",
            run.what,
            crate::log::now().saturating_sub(run.started_at)
        );
    }
    let folder = task.dir().join("background");
    std::fs::create_dir_all(&folder)?;
    let log = std::fs::File::create(folder.join(format!("{}.log", key.replace(' ', "-"))))?;
    let mut input = input;
    input["background"] = serde_json::Value::Bool(true);
    let mut process = std::process::Command::new(command);
    process
        .args([
            "workflow",
            &task.config()?.id,
            action,
            "--input",
            &input.to_string(),
        ])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(log);
    // Its own session: it outlives the leader's turn, its pane and restarts.
    unsafe {
        process.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    let pid = process.spawn()?.id();
    task.transaction(|tx| {
        tx.state.background_runs.insert(
            key.to_string(),
            Run {
                what: what.to_string(),
                started_at: crate::log::now(),
                pid,
                waits_for: waits_for.map(str::to_string),
            },
        );
        tx.log(
            Kind::Check,
            None,
            None,
            &format!("{key} started in the background: {what}"),
        );
        Ok(())
    })
}

/// The end of a run: its record goes, and the leader hears `message`.
pub fn finish(task: &Task, key: &str, message: String) -> Result<()> {
    finish_routed(task, key, message, crate::state::Route::Act)
}

/// The end of a run whose message needs what `route` says (router.rs).
pub fn finish_routed(
    task: &Task,
    key: &str,
    message: String,
    route: crate::state::Route,
) -> Result<()> {
    task.transaction(|tx| {
        tx.state.background_runs.remove(key);
        tx.state.say_routed(message, route);
        Ok(())
    })
}

/// How long the last runs of timing `category` took, for the leader to plan
/// around.
pub fn expected(state: &crate::state::State, category: &str) -> String {
    let recent: Vec<u64> = state
        .timing
        .intervals
        .iter()
        .rev()
        .filter(|interval| interval.category == category)
        .take(5)
        .map(|interval| interval.end - interval.start)
        .collect();
    if recent.is_empty() {
        return "seconds when the same thing was already checked; a full suite's time otherwise"
            .into();
    }
    let average = recent.iter().sum::<u64>() / recent.len() as u64;
    format!(
        "about {} minutes (the last {} runs); seconds when the same thing was already checked",
        average.div_ceil(60).max(1),
        recent.len()
    )
}

/// What runs now, for `task_status`.
pub fn running(state: &crate::state::State) -> serde_json::Value {
    serde_json::json!(
        state
            .background_runs
            .iter()
            .map(|(key, run)| serde_json::json!({
                "key": key,
                "what": run.what,
                "seconds": crate::log::now().saturating_sub(run.started_at),
            }))
            .collect::<Vec<_>>()
    )
}

/// Runs whose process is gone without finishing (killed, the machine
/// restarted): their record goes, and the leader may ask again.
pub fn forget_lost(task: &Task, alive: impl Fn(u32) -> bool) -> Result<()> {
    let lost: Vec<String> = task
        .state()?
        .background_runs
        .iter()
        .filter(|(_, run)| !alive(run.pid))
        .map(|(key, _)| key.clone())
        .collect();
    if lost.is_empty() {
        return Ok(());
    }
    task.transaction(|tx| {
        for key in &lost {
            if let Some(run) = tx.state.background_runs.remove(key) {
                tx.state.say(
                    crate::state::LEADER,
                    format!(
                        "{key} ({}) stopped without a result: ask for it again.",
                        run.what
                    ),
                );
            }
        }
        Ok(())
    })
}

/// Whether process `pid` still runs (a zombie child counts as gone).
pub fn process_alive(pid: u32) -> bool {
    if cfg!(target_os = "linux") {
        let Ok(stat) = std::fs::read_to_string(format!("/proc/{pid}/stat")) else {
            return false;
        };
        // The state follows the command's closing parenthesis.
        return !stat
            .rsplit_once(')')
            .is_some_and(|(_, rest)| rest.trim_start().starts_with('Z'));
    }
    // macOS has no /proc: the kernel answers whether the process exists (a
    // process of another user answers EPERM), and ps whether it is a zombie.
    let Ok(pid_t) = libc::pid_t::try_from(pid) else {
        return false;
    };
    // SAFETY: signal 0 only checks that the process exists.
    let exists = unsafe { libc::kill(pid_t, 0) } == 0
        || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM);
    exists
        && std::process::Command::new("ps")
            .args(["-o", "stat=", "-p", &pid.to_string()])
            .output()
            .map_or(true, |output| {
                !String::from_utf8_lossy(&output.stdout)
                    .trim_start()
                    .starts_with('Z')
            })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn leader_messages(task: &Task) -> Vec<String> {
        task.state()
            .unwrap()
            .queue
            .iter()
            .filter(|message| message.to == crate::state::LEADER)
            .map(|message| message.text.clone())
            .collect()
    }

    #[test]
    fn a_run_is_recorded_once_and_its_end_or_loss_tells_the_leader() {
        let root = tempfile::TempDir::new().unwrap();
        let (_home, _devws, task, _repo) = crate::board::tests::started(&root);
        start(
            &task,
            "check o1",
            "the order's checks",
            "run_check",
            serde_json::json!({"order": "o1"}),
            "true",
            None,
        )
        .unwrap();
        assert!(
            task.state()
                .unwrap()
                .background_runs
                .contains_key("check o1")
        );
        assert_eq!(running(&task.state().unwrap())[0]["key"], "check o1");
        let again = start(
            &task,
            "check o1",
            "x",
            "run_check",
            serde_json::json!({}),
            "true",
            None,
        )
        .unwrap_err()
        .to_string();
        assert!(again.contains("already running"), "{again}");

        forget_lost(&task, |_| false).unwrap();
        assert!(task.state().unwrap().background_runs.is_empty());
        assert!(
            leader_messages(&task)
                .iter()
                .any(|text| text.contains("stopped without a result"))
        );

        start(
            &task,
            "check o1",
            "the order's checks",
            "run_check",
            serde_json::json!({}),
            "true",
            None,
        )
        .unwrap();
        finish(&task, "check o1", "Checks of o1 passed.".into()).unwrap();
        assert!(task.state().unwrap().background_runs.is_empty());
        assert!(
            leader_messages(&task)
                .iter()
                .any(|text| text == "Checks of o1 passed.")
        );
    }

    #[test]
    fn a_process_is_alive_until_it_ends() {
        assert!(process_alive(std::process::id()));
        let mut child = std::process::Command::new("true").spawn().unwrap();
        let pid = child.id();
        child.wait().unwrap();
        assert!(!process_alive(pid));
    }
}
