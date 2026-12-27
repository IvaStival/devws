//! The devws page's "Approved by the leader": the "leader approves" switch
//! and what the leader decided in the user's place (`approvals.rs`), each
//! with OK and Undo.

use crate::approvals::Approval;
use crate::http::{Request, Response, escape, form_fields};
use crate::task::Task;

/// The section: the switch, then each decision still to check.
pub fn section(base: &str, on: bool, approvals: &[&Approval]) -> String {
    let (state, flip, value) = if on {
        (
            "on: the leader settles what would wait for you, and lists it here",
            "Turn off",
            "off",
        )
    } else {
        ("off: the leader asks you", "Turn on", "on")
    };
    let switch = format!(
        "<form class=\"card\" method=\"post\" action=\"{base}leader-approves\"><p><b>Leader approves</b> is {state}. It still asks you for pushes, another Docker daemon and anything hard to undo.</p><input type=\"hidden\" name=\"switch\" value=\"{value}\"><div class=\"actions\"><button class=\"button\">{flip}</button></div></form>"
    );
    let rows: String = approvals
        .iter()
        .map(|approval| row(base, approval))
        .collect();
    crate::web_team::section(
        "Approved by the leader",
        (!approvals.is_empty()).then_some(approvals.len()),
        "What the leader decided in your place. OK takes it off the list; Undo reverses it.",
        &format!("{switch}<ul class=\"needs\">{rows}</ul>"),
    )
}

fn row(base: &str, approval: &Approval) -> String {
    let id = escape(&approval.id);
    let reason = if approval.reason.is_empty() {
        String::new()
    } else {
        format!("<p><b>Why:</b> {}</p>", escape(&approval.reason))
    };
    let evidence = if approval.evidence.is_empty() {
        String::new()
    } else {
        format!(
            "<p><b>What it looked at:</b> {}</p>",
            escape(&approval.evidence.join(", "))
        )
    };
    format!(
        "<li><details class=\"card\"><summary><span class=\"need-flag\">{kind}</span> <span class=\"need-title\">{title}</span> <span class=\"meta\">{id} · {decision}</span></summary><p><b>The leader decided:</b> {decision}</p>{reason}{evidence}<form method=\"post\" action=\"{base}approvals/{id}/ok\"><button class=\"button\">OK</button></form><form method=\"post\" action=\"{base}approvals/{id}/undo\"><label for=\"undo-{id}\">Your words for the leader (optional)</label><textarea id=\"undo-{id}\" name=\"note\"></textarea><button class=\"button danger\">Undo</button></form></details></li>",
        kind = approval.kind.label(),
        title = escape(&approval.title),
        decision = escape(&approval.decision),
    )
}

/// `POST leader-approves` and `POST approvals/<id>/ok|undo`.
pub fn respond(task: &Task, base: &str, rest: &[&str], request: &Request) -> Option<Response> {
    if request.method != "POST" {
        return None;
    }
    let form = form_fields(&request.body);
    let done = match rest {
        ["leader-approves"] => {
            let on = form.get("switch").map(String::as_str) == Some("on");
            crate::approvals::set_enabled(task, on)
        }
        ["approvals", id, "ok"] => crate::approvals::ok(task, id),
        ["approvals", id, "undo"] => {
            crate::approvals::undo(task, id, form.get("note").cloned()).map(|_| ())
        }
        _ => return None,
    };
    Some(match done {
        Ok(()) => Response::back_to(base.to_string()),
        Err(error) => Response::page(400, escape(&format!("{error:#}"))),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_switches_the_mode_and_checks_each_decision() {
        let dir = tempfile::TempDir::new().unwrap();
        let (_home, _devws, task, _repo) = crate::board::tests::started(&dir);
        let post = |path: &[&str], body: &str| {
            let request = Request {
                method: "POST".into(),
                path: String::new(),
                content_type: "application/x-www-form-urlencoded".into(),
                body: body.as_bytes().to_vec(),
            };
            respond(&task, "/team/t/", path, &request).unwrap()
        };
        assert_eq!(post(&["leader-approves"], "switch=on").status, 303);
        assert!(task.state().unwrap().leader_approves);
        let id = task
            .transaction(|tx| {
                Ok(crate::approvals::record(
                    &mut tx.state,
                    crate::approvals::Kind::Question,
                    crate::approvals::Decision {
                        subject: "question".into(),
                        title: "Keep <history>?".into(),
                        decision: "24 h".into(),
                        reason: String::new(),
                        evidence: vec![],
                        before: None,
                    },
                    1,
                ))
            })
            .unwrap();
        let state = task.state().unwrap();
        let html = section("/team/t/", true, &crate::approvals::to_check(&state));
        assert!(html.contains("Keep &lt;history&gt;?"), "escaped: {html}");
        assert!(html.contains(&format!("approvals/{id}/undo")));
        assert!(html.contains("Turn off"));

        assert_eq!(post(&["approvals", &id, "undo"], "note=7+days").status, 303);
        assert!(crate::approvals::to_check(&task.state().unwrap()).is_empty());
        assert_eq!(
            post(&["approvals", &id, "ok"], "").status,
            400,
            "checked already"
        );
        assert_eq!(post(&["leader-approves"], "switch=off").status, 303);
        assert!(!task.state().unwrap().leader_approves);
    }
}
