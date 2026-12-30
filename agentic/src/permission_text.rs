//! What a leader's call that waits for the user means, in their words: what
//! it wants to do, what that does on this machine, and since when it waits.
//! The board, the devws page and Telegram all show this; the exact call
//! stays beside it, as the technical detail.

use serde_json::Value;

use crate::runner::Configuration;

/// Said wherever a permission is shown.
pub const ANSWERS: &str =
    "Allow: it runs once, exactly as asked. Deny: it does not run, and the leader is told.";

/// A call in plain words: what it wants, and what that means one line each.
#[derive(Clone, Debug, PartialEq)]
pub struct Explained {
    pub title: String,
    pub facts: Vec<String>,
}

/// `runner` is how the team's checks run now, to say what would change.
pub fn explain(tool: &str, arguments: &Value, runner: Option<&Configuration>) -> Explained {
    let input = &arguments["input"];
    let action = arguments["action"].as_str();
    match (tool, action) {
        ("application_workflow", Some("preview_start")) => preview(input),
        ("application_workflow", Some("runner_configure")) => {
            checks_change(&input["configuration"], runner)
        }
        ("application_workflow", Some("image_build")) => image(input),
        ("application_workflow", Some("provision_roles")) => explained(
            "Install the specialist agent roles",
            vec![
                "Writes role files in devAgentics' own folder, which every team here uses.".into(),
            ],
        ),
        ("open_prs", _) => explained(
            "Push the team's work and open its pull request",
            vec![
                "Sends the team's branch to GitHub, with what is accepted so far.".into(),
                "Opens the pull request, or updates it. Nothing is merged.".into(),
            ],
        ),
        ("add_repo", _) => explained(
            &format!("Add the project {} to this team", named(&arguments["repo"])),
            vec!["The team's agents can read it and change a copy on the team's branch.".into()],
        ),
        ("add_reference_repo", _) => explained(
            &format!(
                "Let the team read the project {}",
                named(&arguments["spec"])
            ),
            vec![format!(
                "Read only, at the branch {}: the team cannot change it.",
                named(&arguments["branch"])
            )],
        ),
        _ => explained(
            &format!("Run {}", action.unwrap_or(tool).replace('_', " ")),
            vec![],
        ),
    }
}

fn explained(title: &str, facts: Vec<String>) -> Explained {
    Explained {
        title: title.into(),
        facts,
    }
}

fn named(value: &Value) -> &str {
    value.as_str().unwrap_or("(not named)")
}

fn count(amount: u64, unit: &str) -> String {
    format!("{amount} {unit}{}", if amount == 1 { "" } else { "s" })
}

fn preview(input: &Value) -> Explained {
    let mut facts = Vec::new();
    match input["hours"].as_u64() {
        Some(hours) => facts.push(format!(
            "Runs the app on this machine for {}, then it stops by itself.",
            count(hours, "hour")
        )),
        None => facts.push("Runs the app on this machine for a few hours.".into()),
    }
    let addresses: Vec<String> = input["sockets"]
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(socket, port)| {
            let name = socket.trim_end_matches(".sock");
            Some(format!("http://127.0.0.1:{} ({name})", port.as_u64()?))
        })
        .collect();
    if !addresses.is_empty() {
        facts.push(format!(
            "Opens at {}, on this machine only.",
            addresses.join(" and ")
        ));
    }
    explained("Start a preview of the app, for you to open", facts)
}

/// Only what needs the user: more disk, more time, another Docker.
fn checks_change(requested: &Value, runner: Option<&Configuration>) -> Explained {
    let mut facts = Vec::new();
    let mut titles = Vec::new();
    let scratch = runner
        .and_then(|runner| runner.scratch_gb)
        .map_or(0, u64::from);
    if let Some(gigabytes) = requested["scratch_gb"].as_u64()
        && gigabytes > scratch
    {
        let now = if scratch == 0 {
            "none".to_string()
        } else {
            format!("{scratch} GB")
        };
        titles.push("Give the team's checks more disk space");
        facts.push(format!(
            "Each check may use up to {gigabytes} GB of this machine's disk while it runs (now {now})."
        ));
    }
    let longest = runner.map_or(0, |runner| runner.timeout_seconds);
    if let Some(seconds) = requested["timeout_seconds"].as_u64()
        && seconds > longest.max(crate::runner::TIMEOUT_WITHOUT_USER)
    {
        let now = if longest == 0 {
            String::new()
        } else {
            format!(" (now {})", count(longest / 60, "minute"))
        };
        titles.push("Let the team's checks run longer");
        facts.push(format!(
            "A check may run for up to {}{now}.",
            count(seconds / 60, "minute")
        ));
    }
    let docker = requested["docker_host"].as_str();
    if docker != runner.and_then(|runner| runner.docker_host.as_deref()) {
        titles.push("Run the team's checks on another Docker");
        facts.push(format!(
            "The checks run on another Docker: {}.",
            docker.unwrap_or("this machine's default one")
        ));
    }
    let title = match titles.as_slice() {
        [only] => only,
        _ => "Change how the team's checks run",
    };
    explained(title, facts)
}

fn image(input: &Value) -> Explained {
    let files = &input["reference_files"];
    let paths: Vec<&str> = files["paths"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    explained(
        "Build the team's test container with another project's files",
        vec![
            format!(
                "Copies {} from {} into it. That project is not changed.",
                if paths.is_empty() {
                    "files".to_string()
                } else {
                    paths.join(", ")
                },
                named(&files["repo"])
            ),
            "Built on this machine's Docker; nothing is published.".into(),
        ],
    )
}

/// "Asked 14 days ago"; None when it was just now or the time is unknown.
pub fn asked(at: Option<u64>, now: u64) -> Option<String> {
    let hours = now.saturating_sub(at?) / 3600;
    match hours {
        0 => None,
        1..=47 => Some(format!("Asked {} ago", count(hours, "hour"))),
        _ => Some(format!("Asked {} ago", count(hours / 24, "day"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn workflow(action: &str, input: Value) -> Explained {
        explain(
            "application_workflow",
            &json!({"action": action, "input": input}),
            None,
        )
    }

    #[test]
    fn a_preview_says_how_long_and_where_it_opens() {
        let preview = workflow(
            "preview_start",
            json!({"hours": 4, "sockets": {"api.sock": 18001, "web.sock": 13000}}),
        );
        assert_eq!(preview.title, "Start a preview of the app, for you to open");
        assert_eq!(
            preview.facts,
            [
                "Runs the app on this machine for 4 hours, then it stops by itself.",
                "Opens at http://127.0.0.1:18001 (api) and http://127.0.0.1:13000 (web), on this machine only.",
            ]
        );
    }

    #[test]
    fn a_change_to_the_checks_says_only_what_needs_the_user() {
        let asked = json!({"configuration": {"scratch_gb": 16, "timeout_seconds": 1800, "source_paths": ["src"]}});
        let change = workflow("runner_configure", asked.clone());
        assert_eq!(change.title, "Change how the team's checks run");
        assert_eq!(
            change.facts,
            [
                "Each check may use up to 16 GB of this machine's disk while it runs (now none).",
                "A check may run for up to 30 minutes.",
            ]
        );
        let now: Configuration = serde_json::from_value(json!({
            "image": "sha256:a", "source_paths": ["src"], "protected_paths": [],
            "timeout_seconds": 1800, "scratch_gb": 8,
        }))
        .unwrap();
        let change = explain(
            "application_workflow",
            &json!({"action": "runner_configure", "input": asked}),
            Some(&now),
        );
        assert_eq!(change.title, "Give the team's checks more disk space");
        assert_eq!(
            change.facts,
            ["Each check may use up to 16 GB of this machine's disk while it runs (now 8 GB)."]
        );
    }

    #[test]
    fn every_call_that_asks_is_said_without_its_internal_name() {
        let calls = [
            ("application_workflow", json!({"action": "preview_start"})),
            (
                "application_workflow",
                json!({"action": "runner_configure"}),
            ),
            (
                "application_workflow",
                json!({"action": "image_build", "input": {"reference_files": {"repo": "pp", "paths": ["web"]}}}),
            ),
            ("application_workflow", json!({"action": "provision_roles"})),
            ("open_prs", json!({})),
            ("add_repo", json!({"repo": "me/api"})),
            (
                "add_reference_repo",
                json!({"spec": "me/web", "branch": "main"}),
            ),
            ("some_new_tool", json!({})),
        ];
        for (tool, arguments) in calls {
            let said = explain(tool, &arguments, None);
            assert!(!said.title.contains('_'), "{}", said.title);
            assert!(
                !said.facts.iter().any(|fact| fact.contains("_")),
                "{said:?}"
            );
        }
        assert_eq!(
            explain("add_repo", &json!({"repo": "me/api"}), None).title,
            "Add the project me/api to this team"
        );
    }

    #[test]
    fn an_old_request_says_since_when_it_waits() {
        let day = 24 * 3600;
        assert_eq!(
            asked(Some(0), 14 * day).as_deref(),
            Some("Asked 14 days ago")
        );
        assert_eq!(asked(Some(0), 3600).as_deref(), Some("Asked 1 hour ago"));
        assert_eq!(asked(Some(100), 200), None);
        assert_eq!(asked(None, day), None);
    }
}
