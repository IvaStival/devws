//! Project-local planning API shared by CLI and leader MCP tools.
use crate::{
    execution::{self, Workflow},
    performance, reviews,
    task::Task,
};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// Each baseline item: its stage, whether it is assigned, and whether it is
/// ready to start or what blocks it.
pub fn ready_work(task: &Task) -> Result<Vec<Value>> {
    let state = task.state()?;
    let config = task.config()?;
    let mut items = Vec::new();
    let home = crate::home::Home::at(
        task.dir()
            .parent()
            .and_then(std::path::Path::parent)
            .context("task home missing")?
            .to_path_buf(),
    );
    for (id, item) in &state.application.items {
        let stage = state
            .steps
            .iter()
            .find(|step| step.id == *id)
            .map(|step| step.status);
        let assigned = state
            .orders
            .iter()
            .any(|order| order.step == *id && order.status == crate::state::OrderStatus::Open);
        let reusable = state.agents.iter().any(|agent| {
            agent.live
                && !agent.lost
                && agent.role == item.role
                && agent.lane.as_deref() == Some(&item.lane)
                && state.open_order_of(&agent.id).is_none()
                && !state.worker_turns.contains_key(&agent.id)
        });
        let reason = (|| -> Result<()> {
            state.application.ready(id, &state)?;
            ensure!(!state.paused, "task paused");
            ensure!(state.runner.is_some(), "isolated runner not configured");
            ensure!(!assigned, "assignment already in progress");
            ensure!(
                !matches!(
                    stage,
                    Some(
                        crate::state::StepStatus::Accepted
                            | crate::state::StepStatus::Reported
                            | crate::state::StepStatus::Closed
                    )
                ),
                "completed, closed or awaiting independent review"
            );
            let repo = config
                .repos
                .iter()
                .find(|repo| repo.name == item.repo)
                .context("repository not configured")?;
            let roles = crate::roles::Roles::load(&home, Some(&repo.worktree))?;
            ensure!(
                roles.get(&item.role).is_some_and(|role| role.writes),
                "implementation specialist role missing or read-only"
            );
            ensure!(
                config
                    .lanes
                    .iter()
                    .any(|lane| lane.name == item.lane && lane.repo == item.repo),
                "implementation lane not configured"
            );
            let profiles = config
                .check_profiles
                .get(&item.repo)
                .context("named checks not configured")?;
            ensure!(
                item.profiles
                    .iter()
                    .all(|name| profiles.checks.contains_key(name)),
                "required named profile missing"
            );
            ensure!(
                reusable || state.live_agents(true) < config.max_agents,
                "writer capacity occupied; reuse an idle writer or stop one before adding a writer"
            );
            Ok(())
        })()
        .err()
        .map(|error| error.to_string());
        let routing = state
            .application
            .routing(id, crate::failures::work_failures(&state, id))?
            .under(config.routing);
        // Unmerged work in its lane it may not run next to (another seat).
        let overlaps: Vec<Value> = crate::orders::overlapping_orders(
            &state,
            &item.lane,
            id,
            &item.allowed,
        )
        .into_iter()
        .map(|(order, author)| json!({"order": order.id, "step": order.step, "agent": author.id}))
        .collect();
        items.push(json!({"id":id,"scope":item.scope,"role":item.role,"lane":item.lane,"allowed":item.allowed,"overlaps":overlaps,"kind":routing.kind,"rigor":routing.rigor,"required":routing.rigor.required(),"rigor_why":routing.why,"stage":stage,"assigned":assigned,"reusable_worker":reusable,"ready":reason.is_none(),"blocked":reason}));
    }
    Ok(items)
}

pub fn status(task: &Task) -> Result<Value> {
    let state = task.state()?;
    let config = task.config()?;
    let items = ready_work(task)?;
    // A repo without candidate profiles merges reviewed work untested in
    // combination until the milestone check: say so.
    let candidate_checks: serde_json::Map<String, Value> = config
        .repos
        .iter()
        .map(|repo| {
            let profiles = config
                .check_profiles
                .get(&repo.name)
                .map(|checks| checks.candidate.clone())
                .unwrap_or_default();
            let warning = profiles.is_empty().then(|| {
                "no candidate check: merges are first tested together at the milestone".to_string()
            });
            (
                repo.name.clone(),
                json!({"profiles":profiles,"warning":warning}),
            )
        })
        .collect();
    // Who approves the pending proposal: the user for a change to what the
    // work is for or what judges it, the leader for the rest.
    let proposal_approval = state.application_proposal.as_ref().map(|proposal| {
        let why = execution::user_approval_needed_in(&state, proposal);
        let changes = execution::changes(&state.application, proposal);
        match why {
            Some(why) => json!({"needs_user": true, "why": why, "changes": changes, "ask": "the board shows the user these changes under NEEDS YOU; ask in plain words: the problem with a concrete example, what each change does, what it must not touch, what yes and what no lead to, and your recommendation"}),
            None => json!({"needs_user": false, "why": "it changes only how steps are carried out, adds steps, adds work to a milestone, adds checks, or takes an accepted item that stays in the plan out of a milestone: confirm nothing, approve it yourself and tell the user in one line of your next summary what changed and why", "changes": changes}),
        }
    });
    Ok(
        json!({"workflow":state.workflow,"validated_slices":state.validated_slices,"publish":state.publish,"attention":attention(&state),"proposal_approval":proposal_approval,"candidate_checks":candidate_checks,"running_in_background":crate::background::running(&state),"application":state.application,"proposal":state.application_proposal,"interview_frontier":execution::question_frontier(state.application_proposal.as_ref().unwrap_or(&state.application)),"assumed_decisions":execution::assumed(state.application_proposal.as_ref().unwrap_or(&state.application)),"ready_work":items,"reviews":state.reviews,"performance":performance::update(task)?,"capacity":{"limit":config.max_agents,"host_busy":crate::host_load::busy_now(&config.host),"writers":state.live_agents(true),"read_only":state.live_agents(false)},"runner":{"configured":state.runner.is_some(),"available":state.runner.is_some(),"adapter":if state.codex_team {"claude_mcp_only or opencode_mcp_only or codex_sandbox: the user put the whole team on Codex (task codex-team); Codex workers write only their snapshot, without network"} else {"claude_mcp_only or opencode_mcp_only"},"worker_programs":if state.codex_team {vec!["claude","opencode","codex"]} else {vec!["claude","opencode"]},"reviewer_adapter":if state.codex_reviewers || state.codex_team {"codex_read_only_sandbox: cannot write; its shell can read host files"} else {"claude_mcp_only or opencode_mcp_only"},"network":"none","live_project_mounts":false,"configuration":state.runner}}),
    )
}
/// The status small enough to come back in one call: the baseline and the
/// proposal as outlines, and how to read the rest.
pub fn compact(task: &Task) -> Result<Value> {
    let mut status = status(task)?;
    let state = task.state()?;
    status["application"] = execution::outline(&state.application);
    if let Some(proposal) = &state.application_proposal {
        status["proposal"] = execution::outline(proposal);
    }
    slim_growing_parts(&mut status, &state);
    status["read_more"] = json!(format!(
        "status with section, one part in full: {}; section application or proposal with items [ids]: those items' full contracts; section reviews with items [review ids]: those reviews in full",
        SECTIONS.join(", ")
    ));
    Ok(status)
}

/// The parts of the status a section names.
const SECTIONS: [&str; 10] = [
    "application",
    "proposal",
    "reviews",
    "ready_work",
    "runner",
    "candidate_checks",
    "interview_frontier",
    "performance",
    "capacity",
    "attention",
];

/// The newest reviews and attention lines a status shows; the sections have
/// them all.
const RECENT_REVIEWS: usize = 20;
const RECENT_ATTENTION: usize = 15;

/// Reviews, warnings and accepted items only grow as the team works: keep
/// the newest reviews' outcomes, the newest warnings and the work still to
/// do, each item in one line; their sections have the rest.
fn slim_growing_parts(status: &mut Value, state: &crate::state::State) {
    let skipped = state.reviews.len().saturating_sub(RECENT_REVIEWS);
    status["reviews"] = json!(state.reviews[skipped..].iter().map(|review| json!({"id":review.id,"order":review.order,"author":review.author,"reviewer":review.reviewer,"verdict":review.verdict,"findings":review.findings.len(),"submitted_at":review.submitted_at,"carried_from":state.carried_reviews.get(&review.id),"abandoned":state.abandoned_reviews.get(&review.id).map(|abandoned| abandoned.reason.clone())})).collect::<Vec<_>>());
    status["reviews_total"] = json!(state.reviews.len());
    let attention = status["attention"].as_array().cloned().unwrap_or_default();
    status["attention_total"] = json!(attention.len());
    status["attention"] = json!(attention[attention.len().saturating_sub(RECENT_ATTENTION)..]);
    let ready_work = status["ready_work"].as_array().cloned().unwrap_or_default();
    let (accepted, open): (Vec<_>, Vec<_>) = ready_work
        .into_iter()
        .partition(|item| item["stage"] == "accepted");
    status["ready_work"] = json!(open.iter().map(|item| json!({"id":item["id"],"stage":item["stage"],"lane":item["lane"],"ready":item["ready"],"blocked":item["blocked"],"assigned":item["assigned"]})).collect::<Vec<_>>());
    status["accepted_items"] = json!(accepted.len());
}

/// The status inside `task_status`, which carries much else: of the baseline
/// and the proposal only their revisions and size.
pub fn brief(task: &Task) -> Result<Value> {
    let mut status = status(task)?;
    let state = task.state()?;
    let size = |application: &execution::Application| json!({"revision":application.revision,"confirmed_revision":application.confirmed_revision,"approved_revision":application.approved_revision,"items":application.items.len()});
    status["application"] = size(&state.application);
    if let Some(proposal) = &state.application_proposal {
        status["proposal"] = size(proposal);
    }
    slim_growing_parts(&mut status, &state);
    status["read_more"] = json!(
        "application_workflow status: the baseline's outline; section (reviews, ready_work, runner, …) for the full part, and items for contracts or for reviews by ID"
    );
    Ok(status)
}

/// One part of the status. The baseline and the proposal are outlines, or
/// the full contracts of `items`.
fn section(task: &Task, section: &str, input: &Value) -> Result<Value> {
    let state = task.state()?;
    let application = match section {
        "application" => Some(&state.application),
        "proposal" => Some(
            state
                .application_proposal
                .as_ref()
                .context("no baseline proposal awaiting decision")?,
        ),
        _ => None,
    };
    if let Some(application) = application {
        return match input.get("items") {
            Some(ids) => execution::items(
                application,
                &serde_json::from_value::<Vec<String>>(ids.clone())?,
            ),
            None => Ok(execution::outline(application)),
        };
    }
    if section == "reviews"
        && let Some(ids) = input.get("items")
    {
        return reviews(&state, &serde_json::from_value::<Vec<String>>(ids.clone())?);
    }
    let status = status(task)?;
    let part = status.get(section).with_context(|| {
        format!(
            "status has no section {section}; its sections are {}",
            SECTIONS.join(", ")
        )
    })?;
    Ok(json!({ section: part }))
}

/// Only the reviews `ids` names, in full: the whole history outgrows what
/// the leader's tools take in long before a task ends.
fn reviews(state: &crate::state::State, ids: &[String]) -> Result<Value> {
    let missing: Vec<&str> = ids
        .iter()
        .filter(|id| !state.reviews.iter().any(|review| &review.id == *id))
        .map(String::as_str)
        .collect();
    anyhow::ensure!(
        missing.is_empty(),
        "no review {}; the latest are {}",
        missing.join(", "),
        state
            .reviews
            .iter()
            .rev()
            .take(5)
            .map(|review| review.id.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    );
    let chosen: Vec<_> = state
        .reviews
        .iter()
        .filter(|review| ids.contains(&review.id))
        .collect();
    Ok(json!({ "reviews": chosen }))
}

pub fn adoption(task: &Task) -> Result<Value> {
    let state = task.state()?;
    let config = task.config()?;
    let direct = state
        .agents
        .iter()
        .filter(|agent| agent.writes && agent.live && agent.lane.is_none())
        .map(|agent| agent.id.clone())
        .collect::<Vec<_>>();
    Ok(
        json!({"current":state.workflow,"paused":state.paused,"direct_branch_writers":direct,"open_orders":state.orders.iter().filter(|order|order.status==crate::state::OrderStatus::Open).map(|order|&order.id).collect::<Vec<_>>(),"managed_storage":task.dir(),"repositories":config.repos.iter().map(|repo|&repo.worktree).collect::<Vec<_>>(),"blockers": if state.runner.is_none(){vec!["Configure and verify an isolated local image first"]}else if !state.paused{vec!["Pause task before adoption"]}else if state.agents.iter().any(|worker|worker.live){vec!["Stop unscoped legacy agents before adoption"]}else if state.orders.iter().any(|order|order.status==crate::state::OrderStatus::Open){vec!["Resolve open legacy orders before adoption"]}else{vec![]},"can_apply":state.runner.is_some() && state.paused && !state.agents.iter().any(|worker|worker.live) && !state.orders.iter().any(|order|order.status==crate::state::OrderStatus::Open)}),
    )
}
/// A part of the leader's role that its prompt leaves out. A user's own
/// leader role without that part falls back to the built-in one.
fn guide(task: &Task, topic: &str) -> Result<Value> {
    let instructions = crate::leader::instructions(task)?;
    let text = crate::roles::part(&instructions, topic)
        .or_else(|| crate::roles::part(crate::roles::LEADER, topic));
    if let Some(text) = text {
        return Ok(json!({"topic": topic, "text": text}));
    }
    // The leader's own skills, next to the built-in parts.
    let skills = crate::skills::for_task(task)?;
    let leader_skills: Vec<&crate::skills::Skill> = skills
        .all()
        .filter(|skill| skill.roles.iter().any(|role| role == crate::state::LEADER))
        .collect();
    if let Some(skill) = leader_skills.iter().find(|skill| skill.name == topic) {
        return Ok(json!({"topic": topic, "skill": true, "text": skill.body}));
    }
    if topic == "skills" {
        let listed: Vec<Value> = leader_skills
            .iter()
            .map(|skill| json!({"name": skill.name, "description": skill.description}))
            .collect();
        return Ok(json!({"topic": topic, "skills": listed}));
    }
    let mut topics: Vec<String> = crate::roles::parts(crate::roles::LEADER)
        .into_iter()
        .map(String::from)
        .collect();
    topics.push("skills (yours, listed)".into());
    topics.extend(
        leader_skills
            .iter()
            .map(|skill| format!("{} (your skill: {})", skill.name, skill.description)),
    );
    anyhow::bail!("unknown guide topic {topic}; topics: {}", topics.join(", "))
}

/// Caller must be the leader/user. Worker tools never expose this catalog.
pub fn call(task: &Task, action: &str, input: &Value) -> Result<Value> {
    match action {
        "status" => match input["section"].as_str() {
            Some(name) => section(task, name, input),
            None => compact(task),
        },
        "guide" => guide(task, input["topic"].as_str().context("topic required")?),
        "proposal_example" if input["variant"] == "light" => execution::light_proposal_example(),
        "proposal_example" => execution::proposal_example(),
        "preview_start" => {
            let request: crate::preview::Request = serde_json::from_value(input.clone())
                .context("preview_start input: image, command, sockets, hours (env, workdir)")?;
            let command = crate::executable::own()?.display().to_string();
            let preview = crate::preview::start(task, &request, &command)?;
            Ok(json!({"started": true, "urls": preview.urls(), "until": preview.until}))
        }
        "preview_stop" => Ok(json!({
            "stopped": crate::preview::stop(task, "the leader stopped it")?
        })),
        "preview_status" => crate::preview::status(task),
        "runner_images" => crate::runner::images(),
        "project_overview" => crate::runner::overview(task),
        "preflight_retry" => {
            let item = input["item"].as_str().context("item required")?;
            task.transaction(|tx| {
                tx.state.environment_preflight.remove(item);
                Ok(())
            })?;
            Ok(json!({"retry_enabled":item}))
        }
        "leader_inbox" => {
            // The messages handled last time go with the next read: one call.
            let acknowledged = match input.get("ack") {
                Some(ids) => acknowledge(task, serde_json::from_value(ids.clone())?)?,
                None => Vec::new(),
            };
            let mut inbox = leader_inbox(task)?;
            if !acknowledged.is_empty() {
                inbox["acknowledged"] = json!(acknowledged);
            }
            Ok(inbox)
        }
        "inbox_ack" => {
            let ids = acknowledge(task, serde_json::from_value(input["ids"].clone())?)?;
            Ok(json!({"acknowledged":ids}))
        }
        "preview_adoption" => adoption(task),
        "provision_roles" => {
            ensure!(
                input["approved_storage"].as_bool() == Some(true),
                "explicit approval for the task home role-storage target is required"
            );
            let home = crate::home::Home::at(
                task.dir()
                    .parent()
                    .and_then(std::path::Path::parent)
                    .context("task home missing")?
                    .to_path_buf(),
            );
            crate::roles::provision_specialists(&home)?;
            Ok(json!({"installed":true,"target":home.roles_dir()}))
        }
        "runner_configure" => {
            crate::runner::configure(
                task,
                serde_json::from_value(input["configuration"].clone())?,
            )?;
            Ok(
                json!({"configured":true,"adapter":if task.state()?.codex_team {"claude_mcp_only or opencode_mcp_only or codex_sandbox"} else {"claude_mcp_only or opencode_mcp_only"},"network":"none","live_project_mounts":false}),
            )
        }
        "image_build" => {
            let mut fields = input.clone();
            let in_background = fields
                .as_object_mut()
                .and_then(|fields| fields.remove("background"))
                == Some(json!(true));
            let request: crate::images::BuildRequest = serde_json::from_value(fields)?;
            if !in_background {
                return crate::images::build_in_background(
                    task,
                    &request,
                    &crate::executable::own()?.display().to_string(),
                );
            }
            let outcome = crate::images::build(task, &request);
            crate::images::finish_background(task, &request.name, &outcome)?;
            Ok(serde_json::to_value(outcome?)?)
        }
        // Started by images::ensure_design_image, never by the leader.
        "design_image_build" => {
            ensure!(
                input["background"] == json!(true),
                "the designer's image builds on its own when a designer needs it"
            );
            let outcome = crate::images::build_design(task);
            crate::images::finish_design(task, &outcome)?;
            Ok(serde_json::to_value(outcome?)?)
        }
        "image_check" => crate::images::check(task, input),
        "recover_turn" => {
            let agent = input["agent"].as_str().context("agent required")?;
            ensure!(
                input["resend_confirmed"].as_bool() == Some(true),
                "inspect the uncertain turn and explicitly confirm resend first"
            );
            let _control = task.control_lock()?;
            task.transaction(|tx| {
                ensure!(
                    !tx.state
                        .agents
                        .iter()
                        .any(|worker| worker.id == agent && worker.live && !worker.lost),
                    "stop the failed worker before recovery"
                );
                let message = tx
                    .state
                    .worker_turns
                    .remove(agent)
                    .context("no uncertain turn")?;
                tx.state.queue.push(message);
                Ok(())
            })?;
            Ok(json!({"queued":true}))
        }
        "adopt" => {
            let configured = task
                .state()?
                .runner
                .context("configure the isolated runner before adoption")?;
            crate::runner::probe(&configured)?;
            let _control = task.control_lock()?;
            task.transaction(|tx|{ensure!(tx.state.paused,"pause task before explicit adoption");ensure!(!tx.state.agents.iter().any(|worker|worker.live),"stop legacy agents before adopting scoped workers");ensure!(!tx.state.orders.iter().any(|order|order.status==crate::state::OrderStatus::Open),"resolve active legacy orders before adoption");tx.state.workflow=Workflow::Reviewed;tx.state.approved=tx.state.application.approved();tx.log(crate::log::Kind::Review,None,None,"user adopted reviewed execution for future work; historical steps retain legacy provenance");Ok(())})?;
            Ok(
                json!({"adopted":true,"next":"Read application_workflow action=guide topic=reviewed: the reviewed workflow your instructions did not carry."}),
            )
        }
        "answer" => {
            let id = input["question"].as_str().context("question required")?;
            let answer = input["answer"]
                .as_str()
                .filter(|answer| !answer.trim().is_empty())
                .context("nonempty answer required")?;
            let _control = task.control_lock()?;
            task.transaction(|tx| {
                let application = tx
                    .state
                    .application_proposal
                    .as_mut()
                    .context("no planning proposal")?;
                ensure!(
                    execution::answerable(application)
                        .iter()
                        .any(|decision| decision.id == id),
                    "question is already answered or prerequisites are unresolved"
                );
                let decision = application
                    .decisions
                    .iter_mut()
                    .find(|decision| decision.id == id)
                    .context("unknown question")?;
                decision.answer = Some(answer.into());
                application.confirmed_revision = None;
                application.approved_revision = None;
                tx.log(
                    crate::log::Kind::Answer,
                    None,
                    None,
                    &format!("user answered planning question {id}"),
                );
                Ok(())
            })?;
            Ok(json!({"recorded":id}))
        }
        "propose" => {
            let affected = execution::store_input(task, input)?;
            Ok(
                json!({"affected":affected,"next":"Planner interview/confirmation, then explicit baseline approval"}),
            )
        }
        "amend" => {
            let changes =
                serde_json::from_value(input.get("changes").context("changes required")?.clone())?;
            let affected = execution::amend(
                task,
                changes,
                input["reason"].as_str().context("reason required")?,
            )?;
            Ok(
                json!({"affected":affected,"next":"Planner interview/confirmation, then explicit baseline approval"}),
            )
        }
        "confirm" | "approve" => {
            execution::confirm(
                task,
                input["revision"]
                    .as_u64()
                    .context("revision must be an integer")?,
                action == "approve",
            )?;
            Ok(json!({"recorded":action}))
        }
        "review_carry_over" => {
            // Only start_or_carry starts it, in the background.
            ensure!(
                input["background"] == true,
                "review_carry_over runs in the background: use review_request"
            );
            let order = input["order"].as_str().context("order required")?;
            let outcome = reviews::carry(task, order);
            reviews::finish_carry(task, order, &outcome)?;
            Ok(serde_json::to_value(outcome?)?)
        }
        "review_request" => {
            let order = input["order"].as_str().context("order required")?;
            if input["wait"] != true && input["background"] != true {
                let command = crate::executable::own()?.display().to_string();
                return reviews::start_or_carry(task, order, input["reviewer"].as_str(), &command);
            }
            // Without a reviewer named, an idle one takes it: a new reviewer
            // reads the whole project again before it can start.
            let chosen = match input["reviewer"].as_str() {
                Some(reviewer) => reviewer.to_string(),
                None => reviews::idle_reviewer(&task.state()?, order)
                    .context("no code-reviewer is free for this review: spawn_agent a code-reviewer, then review_request again (without a reviewer, an idle one is reused)")?
                    .to_string(),
            };
            let reviewer = chosen.as_str();
            let outcome = reviews::request(task, order, reviewer)
                .map_err(|error| crate::failures::note_stale(task, None, Some(order), error));
            if input["background"] == true {
                reviews::finish_background(task, order, &outcome)?;
            }
            Ok(serde_json::to_value(outcome?)?)
        }
        "route_accept" => {
            // Only the router starts it (router.rs); the leader has accept_step.
            ensure!(
                input["background"] == true,
                "route_accept is the router's: use accept_step"
            );
            let step = input["step"].as_str().context("step required")?;
            let answer = crate::router::accept_in_background(task, step)?;
            Ok(json!({ "accepted": step, "answer": answer }))
        }
        "run_check" => {
            let order = input["order"].as_str().context("order required")?;
            let key = format!("check {order}");
            if input["background"] != true {
                crate::check_profiles::precheck(task, order)?;
                crate::background::start(
                    task,
                    &key,
                    &format!("the checks of {order}"),
                    "run_check",
                    json!({"order": order}),
                    &crate::executable::own()?.display().to_string(),
                    None,
                )?;
                return Ok(json!({
                    "started": order,
                    "expected": crate::background::expected(&task.state()?, "checks"),
                    "next": "the checks run in the background: their result comes to your inbox. Do not ask again; go on with other work."
                }));
            }
            let outcome = crate::check_profiles::run(task, order, None);
            let message = match &outcome {
                Ok(evidence) => format!(
                    "The checks of {order} {}: {}. task_status view=order and read_check_log have the details.",
                    if evidence.passed() {
                        "passed"
                    } else {
                        "failed"
                    },
                    crate::check_profiles::summary(&evidence.phases)
                ),
                Err(error) => format!("The checks of {order} could not run: {error:#}"),
            };
            crate::background::finish(task, &key, message)?;
            Ok(outcome?.response())
        }
        "validate_milestone" => {
            let milestone = input["milestone"].as_str().context("milestone required")?;
            if input["background"] != true {
                return crate::milestones::validate_in_background(
                    task,
                    milestone,
                    &crate::executable::own()?.display().to_string(),
                );
            }
            let outcome = crate::milestones::validate(task, milestone);
            crate::milestones::finish_background(task, milestone, &outcome)?;
            Ok(serde_json::to_value(outcome?)?)
        }
        "publish" => {
            // Only a slice's Yes starts it (prs::publish_in_background); the
            // leader has open_prs.
            ensure!(
                input["background"] == true,
                "publish runs after a slice's Yes: use open_prs"
            );
            let outcome = crate::prs::publish(task, &crate::prs::gh_command());
            crate::prs::finish_background(
                task,
                &outcome,
                &crate::executable::own()?.display().to_string(),
            )?;
            Ok(json!({ "published": crate::prs::describe(&outcome?) }))
        }
        "milestones" => milestones(task),
        "slices" => Ok(crate::slices::overview(&task.state()?)),
        "slice_grill" => {
            let questions: Vec<crate::slices::Question> =
                serde_json::from_value(input["questions"].clone())
                    .context("questions required: [{id, question, recommendation}], at most 7")?;
            crate::slices::grill(
                task,
                input["milestone"].as_str().context("milestone required")?,
                questions,
            )?;
            Ok(crate::slices::overview(&task.state()?))
        }
        "slice_answer" => {
            crate::slices::answer(
                task,
                input["milestone"].as_str().context("milestone required")?,
                input["question"].as_str().context("question required")?,
                input["answer"]
                    .as_str()
                    .context("answer required: the user's words")?,
            )?;
            Ok(crate::slices::overview(&task.state()?))
        }
        "slice_verdict" => {
            let verdict = match input["verdict"].as_str() {
                Some("yes") => crate::slices::Verdict::Yes,
                Some("change") => crate::slices::Verdict::Change,
                _ => anyhow::bail!("verdict must be yes or change: No is the user's"),
            };
            let evidence = input["evidence"]
                .as_array()
                .map(|items| {
                    items
                        .iter()
                        .filter_map(|item| item.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default();
            let told = crate::slices::leader_verdict(
                task,
                input["milestone"].as_str().context("milestone required")?,
                verdict,
                input["note"].as_str().map(str::to_string),
                evidence,
            )?;
            Ok(json!({"recorded": true, "next": told}))
        }
        "slice_start" => {
            let told = crate::slices::leader_start(
                task,
                input["milestone"].as_str().context("milestone required")?,
            )?;
            Ok(json!({"started": true, "next": told}))
        }
        "delegation_report" => Ok(serde_json::to_value(crate::delegation::report_for(task)?)?),
        "milestone_unverified" => {
            let notes: Vec<String> = input["notes"]
                .as_array()
                .context(
                    "notes required: a list of what the milestone did not verify, [] clears it",
                )?
                .iter()
                .map(|note| {
                    note.as_str()
                        .map(str::to_string)
                        .context("each note is a string")
                })
                .collect::<Result<_>>()?;
            crate::milestones::set_unverified(
                task,
                input["milestone"].as_str().context("milestone required")?,
                &notes,
            )?;
            milestones(task)
        }
        "diagnose" => {
            crate::milestones::diagnose(task, input["item"].as_str().context("item required")?)
        }
        _ => bail!("unknown workflow action: {action}"),
    }
}
pub fn milestones(task: &Task) -> Result<Value> {
    let state = task.state()?;
    let ready = crate::milestones::ready_ones(task, &state)?;
    let mut result = Vec::new();
    for (id, milestone) in &state.application.milestones {
        let accepted = milestone.required.iter().all(|item| {
            state
                .steps
                .iter()
                .any(|step| step.id == *item && step.status == crate::state::StepStatus::Accepted)
        });
        let status = if milestone.release_record.is_some() {
            "released"
        } else if accepted && ready.contains(id) {
            "ready"
        } else if accepted {
            "integration_validation_required"
        } else if milestone
            .required
            .iter()
            .any(|item| state.steps.iter().any(|step| step.id == *item))
        {
            "in_progress"
        } else {
            "planned"
        };
        result.push(json!({"id":id,"version":milestone.version,"title":milestone.title,"status":status,"required":milestone.required,"dependencies":milestone.dependencies,"unverified":state.milestone_unverified.get(id).cloned().unwrap_or_default()}));
    }
    Ok(json!(result))
}
/// The leader's messages, and the ready items nobody has started. Only
/// agents send messages; ready work is shown here, read when the leader reads
/// its inbox, and never wakes it on its own.
/// Takes the leader's handled messages out of its inbox.
fn acknowledge(task: &Task, ids: Vec<u64>) -> Result<Vec<u64>> {
    task.transaction(|tx| {
        ensure!(
            ids.iter().all(|id| tx
                .state
                .queue
                .iter()
                .any(|message| message.id == *id && message.to == crate::state::LEADER)),
            "cannot acknowledge foreign or already consumed notifications"
        );
        tx.state.queue.retain(|message| !ids.contains(&message.id));
        Ok(())
    })?;
    Ok(ids)
}

/// One line per live agent: what the leader needs between turns without a
/// status call. "hammer-17 hammer · lane front · claude · B3 · working".
fn roster(state: &crate::state::State) -> Vec<String> {
    state
        .agents
        .iter()
        .filter(|agent| agent.live)
        .map(|agent| {
            let order = state
                .open_order_of(&agent.id)
                .map(|order| order.step.as_str());
            let doing = if agent.lost {
                "lost"
            } else if state.worker_turns.contains_key(&agent.id) {
                "working"
            } else if !agent.ready {
                "starting"
            } else if order.is_some() {
                "has its order"
            } else {
                "idle"
            };
            let lane = agent
                .place()
                .map(|lane| format!(" · lane {lane}"))
                .unwrap_or_default();
            let step = order.map(|step| format!(" · {step}")).unwrap_or_default();
            format!(
                "{} {}{lane} · {}{step} · {doing}",
                agent.id, agent.role, agent.agent
            )
        })
        .collect()
}

pub(crate) fn leader_inbox(task: &Task) -> Result<Value> {
    let state = task.state()?;
    let team = roster(&state);
    // The router settles a routed message within a second (router.rs): the
    // leader would otherwise act on what code is already doing.
    let messages: Vec<_> = state
        .queue
        .into_iter()
        .filter(|message| message.to == crate::state::LEADER && !message.route.is_routed())
        .collect();
    let ready_not_started: Vec<Value> = ready_work(task)?
        .into_iter()
        .filter(|item| item["ready"] == true && item["assigned"] == false)
        .map(|item| json!({"id": item["id"], "lane": item["lane"], "rigor": item["rigor"], "allowed": item["allowed"], "overlaps": item["overlaps"]}))
        .collect();
    let config = task.config()?;
    let staffing = staffing(
        &ready_not_started,
        config.max_agents,
        config.max_seats,
        state.runner.as_ref().map(crate::runner::host_slots),
    );
    // Every report, review and question reaches the leader as a message, and
    // the dispatcher wakes an idle leader when one arrives (watch.rs): an
    // empty inbox is the end of the turn, not a reason to read it again.
    // Each read rereads the leader's whole context.
    let next = if !messages.is_empty() {
        "handle the messages, then read again with ack [their ids]"
    } else if !ready_not_started.is_empty() {
        "no messages: start the ready work below, or end your turn"
    } else {
        "nothing for you now: end your turn. devAgentics wakes you when a message arrives; do not read the inbox again or wait in a loop"
    };
    Ok(
        json!({"messages": messages, "team": team, "ready_not_started": ready_not_started, "staffing": staffing, "next": next}),
    )
}

/// What a person should look at first when they come back to the task:
/// the places where devAgentics or the leader took a shortcut or let
/// something through. Computed from the state, no agent writes it.
pub fn attention(state: &crate::state::State) -> Vec<String> {
    let mut lines = Vec::new();
    let step_of = |order: &str| {
        state
            .orders
            .iter()
            .find(|found| found.id == order)
            .map_or(String::new(), |found| found.step.clone())
    };
    for review in &state.reviews {
        let step = step_of(&review.order);
        if review.reviewer == crate::state::LEADER {
            lines.push(format!(
                "{step} was accepted light, without a reviewer: {}",
                review.summary.as_deref().unwrap_or("no reason")
            ));
        }
        if review.verdict == Some(crate::reviews::Verdict::Approved) {
            for automatic in &review.automatic {
                let resolution = review
                    .findings
                    .iter()
                    .find(|finding| finding.file == automatic.file)
                    .and_then(|finding| finding.resolution.as_deref())
                    .unwrap_or("unresolved");
                lines.push(format!(
                    "{step} was approved although devAgentics found weakened tests in {}: {resolution}",
                    automatic.file
                ));
            }
        }
        let old: Vec<String> = review
            .findings
            .iter()
            .filter(|finding| finding.pre_existing)
            .map(|finding| format!("{}:{}", finding.file, finding.line))
            .collect();
        if !old.is_empty() {
            lines.push(format!(
                "review {} found problems the base already had: {}",
                review.id,
                old.join(", ")
            ));
        }
    }
    for (step, failures) in &state.step_failures {
        let open_environment = failures.iter().any(|failure| {
            failure.kind == crate::failures::FailureKind::CheckEnvironment
                && failure.resolved_by.is_none()
        });
        if open_environment {
            lines.push(format!(
                "{step}'s check could not run (environment): inconclusive, not a pass"
            ));
        }
        if state.application.items.contains_key(step)
            && let Ok(routing) = state
                .application
                .routing(step, crate::failures::work_failures(state, step))
            && routing.why.iter().any(|why| why.ends_with("work failures"))
        {
            lines.push(format!(
                "{step} became {} after its work failed repeatedly",
                format!("{:?}", routing.rigor).to_lowercase()
            ));
        }
    }
    lines
}

/// How many writers the ready work can use: in each lane, as many as it has
/// ready items whose files are apart (a seat each, up to `max_seats`; an item
/// waiting on another's interface is not ready), no more than the task allows
/// or the host's container slots hold. A suggestion: the leader decides.
fn staffing(
    ready: &[Value],
    max_agents: usize,
    max_seats: usize,
    host_slots: Option<usize>,
) -> Value {
    let globs = |item: &Value| -> Vec<String> {
        item["allowed"]
            .as_array()
            .map(|globs| {
                globs
                    .iter()
                    .filter_map(|glob| glob.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default()
    };
    let mut apart: BTreeMap<&str, Vec<Vec<String>>> = BTreeMap::new();
    for item in ready {
        let Some(lane) = item["lane"].as_str() else {
            continue;
        };
        let chosen = apart.entry(lane).or_default();
        let files = globs(item);
        // Greedy: good enough for a hint, and the order is the plan's.
        if chosen.is_empty()
            || chosen
                .iter()
                .all(|other| crate::checks::disjoint(&files, other))
        {
            chosen.push(files);
        }
    }
    let writers: usize = apart
        .values()
        .map(|chosen| chosen.len().min(max_seats))
        .sum();
    let slots = host_slots.unwrap_or(1);
    json!({
        "independent_lanes_ready": apart.len(),
        "parallel_ready": writers,
        "host_slots": slots,
        "suggested_writers": writers.min(max_agents).min(slots),
    })
}

pub fn block_unverified_runner(task: &Task) -> Result<()> {
    crate::runner::available(task)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::execution::tests::baseline;
    #[test]
    fn status_comes_in_outlines_and_sections_small_enough_to_read() {
        let directory = tempfile::TempDir::new().unwrap();
        let (_home, _devws, task, _repo) = crate::board::tests::started(&directory);
        crate::execution::store(&task, baseline(), "first").unwrap();
        let read = |input: Value| call(&task, "status", &input).unwrap();

        let whole = read(json!({}));
        assert_eq!(
            whole["proposal"]["items"]["S01-B01"]["title"],
            "Token service"
        );
        assert!(
            whole["proposal"]["items"]["S01-B01"]
                .get("acceptance")
                .is_none()
        );
        assert!(whole["read_more"].as_str().unwrap().contains("items"));
        let brief = brief(&task).unwrap();
        assert_eq!(
            brief["proposal"]["items"], 1,
            "only its size inside task_status"
        );
        assert_eq!(brief["proposal"]["revision"], 1);

        let runner = read(json!({"section":"runner"}));
        assert_eq!(
            runner.as_object().unwrap().keys().collect::<Vec<_>>(),
            ["runner"]
        );
        let contracts = read(json!({"section":"proposal","items":["S01-B01"]}));
        assert_eq!(
            contracts["items"]["S01-B01"]["acceptance"][0],
            "Service contract passes"
        );
        let error = call(&task, "status", &json!({"section":"nothing"}))
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("its sections are application, proposal, reviews, ready_work, runner"),
            "a wrong section names the right ones: {error}"
        );
        let whole = call(&task, "status", &json!({})).unwrap();
        for section in SECTIONS
            .into_iter()
            .filter(|section| *section != "proposal")
        {
            assert!(whole.get(section).is_some(), "the status has {section}");
        }
        assert!(
            call(
                &task,
                "status",
                &json!({"section":"proposal","items":["S9"]})
            )
            .is_err()
        );
    }

    #[test]
    fn attention_lists_every_shortcut_and_inconclusive_check() {
        use crate::failures::FailureKind;
        use crate::reviews::{Finding, Review, Verdict};
        let mut state = crate::state::State {
            application: baseline(),
            ..Default::default()
        };
        for (id, step) in [("o1", "DOC-1"), ("o2", "S01-B01")] {
            state.orders.push(
                serde_json::from_value(json!({"id":id,"step":step,"agent":"a","text":"t","allowed":[],"forbidden":[],"base":"b","status":"closed","delivered":true}))
                    .unwrap(),
            );
        }
        let weakened = Finding {
            file: "tests/test_api.py".into(),
            line: 30,
            ..Finding::default()
        };
        state.reviews = vec![
            Review {
                id: "r1".into(),
                order: "o1".into(),
                reviewer: crate::state::LEADER.into(),
                verdict: Some(Verdict::Approved),
                summary: Some("one-line port fix".into()),
                ..Review::default()
            },
            Review {
                id: "r2".into(),
                order: "o2".into(),
                reviewer: "reviewer-1".into(),
                verdict: Some(Verdict::Approved),
                automatic: vec![weakened.clone()],
                findings: vec![
                    Finding {
                        resolution: Some("the removed asserts tested a deleted endpoint".into()),
                        ..weakened
                    },
                    Finding {
                        file: "src/old.rs".into(),
                        line: 7,
                        pre_existing: true,
                        ..Finding::default()
                    },
                ],
                ..Review::default()
            },
        ];
        for (order, kind) in [
            ("o-a", FailureKind::CheckFailed),
            ("o-b", FailureKind::CheckFailed),
            ("o-c", FailureKind::CheckEnvironment),
        ] {
            crate::failures::record(&mut state, "S01-B01", Some(order), kind, "x", 1);
        }
        let lines = attention(&state);
        for wanted in [
            "DOC-1 was accepted light, without a reviewer: one-line port fix",
            "S01-B01 was approved although devAgentics found weakened tests in tests/test_api.py: the removed asserts tested a deleted endpoint",
            "review r2 found problems the base already had: src/old.rs:7",
            "S01-B01's check could not run (environment): inconclusive, not a pass",
            "S01-B01 became strict after its work failed repeatedly",
        ] {
            assert!(
                lines.iter().any(|line| line == wanted),
                "{wanted}\n{lines:#?}"
            );
        }
        assert!(attention(&crate::state::State::default()).is_empty());
    }

    #[test]
    fn staffing_suggests_one_writer_per_ready_lane_within_the_limits() {
        let ready = [
            json!({"id": "B1", "lane": "back"}),
            json!({"id": "B2", "lane": "back"}),
            json!({"id": "F1", "lane": "front"}),
            json!({"id": "D1", "lane": "docs"}),
        ];
        let suggested =
            |max_agents, slots| staffing(&ready, max_agents, 2, slots)["suggested_writers"].clone();
        assert_eq!(
            staffing(&ready, 3, 2, Some(8))["independent_lanes_ready"],
            3
        );
        assert_eq!(suggested(3, Some(8)), 3);
        assert_eq!(suggested(2, Some(8)), 2, "the task's limit");
        assert_eq!(suggested(3, Some(1)), 1, "the host's container slots");
        assert_eq!(suggested(3, None), 1, "no runner: one at a time");
        assert_eq!(staffing(&[], 3, 2, Some(8))["suggested_writers"], 0);
    }

    #[test]
    fn staffing_counts_a_seat_for_each_ready_item_apart_in_a_lane() {
        let item =
            |id: &str, allowed: &[&str]| json!({"id": id, "lane": "front", "allowed": allowed});
        let ready = [
            item("G4", &["web/Team/Rail/**"]),
            item("R2", &["web/Observe/History/**"]),
            item("G5", &["web/Team/Records/**"]),
            item("G7", &["web/app/**", "web/Observe/**"]),
        ];
        let suggested =
            |max_seats| staffing(&ready, 6, max_seats, Some(8))["suggested_writers"].clone();
        assert_eq!(suggested(2), 2, "two seats");
        assert_eq!(suggested(3), 3, "G4, R2 and G5 are apart; G7 overlaps R2");
        let overlapping = [item("A", &["web/**"]), item("B", &["web/x/**"])];
        assert_eq!(
            staffing(&overlapping, 6, 3, Some(8))["suggested_writers"],
            1
        );
    }

    #[test]
    fn the_leader_checks_an_image_against_the_isolation_rules() {
        let directory = tempfile::TempDir::new().unwrap();
        let (_home, _devws, task, _repo) = crate::board::tests::started(&directory);
        let missing = call(&task, "image_check", &json!({})).unwrap_err();
        assert!(missing.to_string().contains("image required"), "{missing}");
        let tag = call(&task, "image_check", &json!({"image": "php:8.3"})).unwrap_err();
        assert!(tag.to_string().contains("sha256"), "{tag}");
    }

    #[test]
    fn the_leader_reads_what_delegating_each_step_cost() {
        let directory = tempfile::TempDir::new().unwrap();
        let (_home, _devws, task, _repo) = crate::board::tests::started(&directory);
        let report = call(&task, "delegation_report", &json!({})).unwrap();
        assert!(report["steps"].is_array(), "{report}");
        assert!(
            report["note"].as_str().unwrap().contains("not recorded"),
            "{report}"
        );
    }

    #[test]
    fn the_leader_records_what_a_milestone_did_not_verify() {
        let directory = tempfile::TempDir::new().unwrap();
        let (_home, _devws, task, _repo) = crate::board::tests::started(&directory);
        let missing = call(&task, "milestone_unverified", &json!({"milestone": "m1"})).unwrap_err();
        assert!(missing.to_string().contains("notes required"), "{missing}");
        let unknown = call(
            &task,
            "milestone_unverified",
            &json!({"milestone": "m9", "notes": ["x"]}),
        )
        .unwrap_err();
        assert!(
            unknown.to_string().contains("unknown milestone m9"),
            "{unknown}"
        );
    }

    #[test]
    fn the_leader_diagnoses_an_item_itself() {
        let directory = tempfile::TempDir::new().unwrap();
        let (_home, _devws, task, _repo) = crate::board::tests::started(&directory);
        let missing = call(&task, "diagnose", &json!({})).unwrap_err();
        assert!(missing.to_string().contains("item required"), "{missing}");
        let unknown = call(&task, "diagnose", &json!({"item": "nothing"})).unwrap_err();
        assert!(
            unknown.to_string().contains("no plan item or step nothing"),
            "{unknown}"
        );
    }

    #[test]
    fn the_leader_reads_a_left_out_part_of_its_role_with_guide() {
        let directory = tempfile::TempDir::new().unwrap();
        let (_home, _devws, task, _repo) = crate::board::tests::started(&directory);
        let accounts = call(&task, "guide", &json!({"topic": "accounts"})).unwrap();
        assert!(
            accounts["text"]
                .as_str()
                .unwrap()
                .contains("set_usage_limit_approval")
        );
        let reviewed = call(&task, "guide", &json!({"topic": "reviewed"})).unwrap();
        assert!(
            reviewed["text"]
                .as_str()
                .unwrap()
                .contains("For reviewed tasks")
        );
        let previews = call(&task, "guide", &json!({"topic": "previews"})).unwrap();
        assert!(
            previews["text"]
                .as_str()
                .unwrap()
                .contains("previews_publish")
        );
        let unknown = call(&task, "guide", &json!({"topic": "spikes"})).unwrap_err();
        assert!(unknown.to_string().contains("accounts"), "{unknown}");
    }

    #[test]
    fn the_leader_asks_for_the_light_example_by_variant() {
        let directory = tempfile::TempDir::new().unwrap();
        let (_home, _devws, task, _repo) = crate::board::tests::started(&directory);
        let light = call(&task, "proposal_example", &json!({"variant": "light"})).unwrap();
        assert_eq!(
            light["application"]["items"]["readme-port"]["kind"],
            "change"
        );
        let full = call(&task, "proposal_example", &json!({})).unwrap();
        assert!(full["application"]["items"].get("status-command").is_some());
    }

    #[test]
    fn ready_work_shows_each_items_rigor_and_what_it_needs() {
        let directory = tempfile::TempDir::new().unwrap();
        let (_home, _devws, task, _repo) = crate::board::tests::started(&directory);
        task.transaction(|tx| {
            let mut application = baseline();
            let item = application.items.get_mut("S01-B01").unwrap();
            item.kind = crate::execution::WorkKind::Change;
            item.allowed = vec!["README.md".into()];
            tx.state.application = application;
            Ok(())
        })
        .unwrap();
        let item = ready_work(&task).unwrap().remove(0);
        assert_eq!(item["kind"], "change");
        assert_eq!(item["rigor"], "light");
        assert_eq!(
            item["required"],
            json!(["candidate_check", "accept_reason"])
        );

        task.transaction(|tx| {
            tx.state
                .application
                .items
                .get_mut("S01-B01")
                .unwrap()
                .allowed = vec!["api/auth/**".into()];
            Ok(())
        })
        .unwrap();
        let item = ready_work(&task).unwrap().remove(0);
        assert_eq!(item["rigor"], "strict");
        assert_eq!(item["rigor_why"], json!(["sensitive path api/auth/**"]));
    }

    #[test]
    fn the_inbox_shows_ready_work_beside_the_messages() {
        let directory = tempfile::TempDir::new().unwrap();
        let (_home, _devws, task, _repo) = crate::board::tests::started(&directory);
        task.transaction(|tx| {
            tx.state
                .say(crate::state::LEADER, "hammer-1 reports".into());
            Ok(())
        })
        .unwrap();
        let inbox = call(&task, "leader_inbox", &json!({})).unwrap();
        assert_eq!(inbox["messages"][0]["text"], "hammer-1 reports");
        assert!(inbox["ready_not_started"].is_array());
    }

    #[test]
    fn an_empty_inbox_ends_the_leaders_turn_instead_of_another_read() {
        let directory = tempfile::TempDir::new().unwrap();
        let (_home, _devws, task, _repo) = crate::board::tests::started(&directory);
        let inbox = call(&task, "leader_inbox", &json!({})).unwrap();
        assert_eq!(inbox["messages"], json!([]));
        assert_eq!(inbox["ready_not_started"], json!([]));
        assert!(
            inbox["next"]
                .as_str()
                .unwrap()
                .starts_with("nothing for you now: end your turn"),
            "{inbox}"
        );
        task.transaction(|tx| {
            tx.state
                .say(crate::state::LEADER, "hammer-1 reports".into());
            Ok(())
        })
        .unwrap();
        let inbox = call(&task, "leader_inbox", &json!({})).unwrap();
        assert_eq!(
            inbox["next"],
            "handle the messages, then read again with ack [their ids]"
        );
    }

    #[test]
    fn one_inbox_read_acknowledges_the_last_and_shows_the_team() {
        let directory = tempfile::TempDir::new().unwrap();
        let (_home, _devws, task, _repo) = crate::board::tests::started(&directory);
        task.transaction(|tx| {
            tx.state.say(crate::state::LEADER, "first".into());
            tx.state.agents.push(crate::state::Agent {
                id: "hammer-17".into(),
                role: "hammer".into(),
                agent: "claude".into(),
                repo: "app".into(),
                session: String::new(),
                pane: "%9".into(),
                writes: true,
                group: None,
                lane: Some("front".into()),
                seat: 0,
                live: true,
                unavailable: false,
                ready: true,
                lost: false,
                usage: None,
                shows_references: false,
                direct_rounds: false,
                paired: false,
            });
            Ok(())
        })
        .unwrap();
        let inbox = call(&task, "leader_inbox", &json!({})).unwrap();
        assert_eq!(
            inbox["team"],
            json!(["hammer-17 hammer · lane front · claude · idle"])
        );
        let first = inbox["messages"][0]["id"].clone();
        task.transaction(|tx| {
            tx.state.say(crate::state::LEADER, "second".into());
            Ok(())
        })
        .unwrap();
        let next = call(&task, "leader_inbox", &json!({"ack": [first]})).unwrap();
        assert_eq!(next["acknowledged"], json!([first]));
        let texts: Vec<_> = next["messages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|message| message["text"].clone())
            .collect();
        assert_eq!(
            texts,
            [json!("second")],
            "the handled one is gone in the same call"
        );
        assert!(
            call(&task, "leader_inbox", &json!({"ack": [first]})).is_err(),
            "not twice"
        );
    }

    #[test]
    fn the_brief_keeps_review_outcomes_and_leaves_their_text_to_the_section() {
        let directory = tempfile::TempDir::new().unwrap();
        let (_home, _devws, task, _repo) = crate::board::tests::started(&directory);
        crate::execution::store(&task, baseline(), "first").unwrap();
        task.transaction(|tx| {
            tx.state.reviews.push(crate::reviews::Review {
                id: "r1".into(),
                order: "o1".into(),
                summary: Some("a long reviewed account ".repeat(100)),
                ..Default::default()
            });
            Ok(())
        })
        .unwrap();
        let brief = brief(&task).unwrap();
        assert_eq!(brief["reviews"][0]["id"], "r1");
        assert!(brief["reviews"][0].get("summary").is_none());
        assert_eq!(brief["reviews_total"], 1);
        assert_eq!(brief["accepted_items"], 0);
        let reviews = call(&task, "status", &json!({"section":"reviews"})).unwrap();
        assert!(
            reviews["reviews"][0]["summary"]
                .as_str()
                .unwrap()
                .starts_with("a long")
        );
        let one = call(
            &task,
            "status",
            &json!({"section":"reviews","items":["r1"]}),
        )
        .unwrap();
        assert_eq!(one["reviews"].as_array().unwrap().len(), 1);
        assert!(
            one["reviews"][0]["summary"]
                .as_str()
                .unwrap()
                .starts_with("a long")
        );
        let error = call(
            &task,
            "status",
            &json!({"section":"reviews","items":["r9"]}),
        )
        .unwrap_err()
        .to_string();
        assert!(error.contains("no review r9; the latest are r1"), "{error}");
    }

    #[test]
    fn the_brief_shows_only_the_newest_reviews_and_warnings() {
        let directory = tempfile::TempDir::new().unwrap();
        let (_home, _devws, task, _repo) = crate::board::tests::started(&directory);
        crate::execution::store(&task, baseline(), "first").unwrap();
        task.transaction(|tx| {
            for number in 0..RECENT_REVIEWS + 5 {
                tx.state.reviews.push(crate::reviews::Review {
                    id: format!("r{number}"),
                    order: "o1".into(),
                    ..Default::default()
                });
            }
            Ok(())
        })
        .unwrap();
        let brief = brief(&task).unwrap();
        let reviews = brief["reviews"].as_array().unwrap();
        assert_eq!(reviews.len(), RECENT_REVIEWS);
        assert_eq!(reviews[0]["id"], "r5", "the newest ones");
        assert_eq!(brief["reviews_total"], RECENT_REVIEWS + 5);
        assert!(brief["attention"].as_array().unwrap().len() <= RECENT_ATTENTION);
        let all = call(&task, "status", &json!({"section":"reviews"})).unwrap();
        assert_eq!(all["reviews"].as_array().unwrap().len(), RECENT_REVIEWS + 5);
    }

    #[test]
    fn the_leader_amends_the_baseline_with_only_the_changes() {
        let directory = tempfile::TempDir::new().unwrap();
        let (_home, _devws, task, _repo) = crate::board::tests::started(&directory);
        crate::execution::store(&task, baseline(), "first").unwrap();
        crate::execution::confirm(&task, 1, false).unwrap();
        crate::execution::confirm(&task, 1, true).unwrap();
        let mut item = baseline().items["S01-B01"].clone();
        item.title = "Token refresh".into();
        let result = call(
            &task,
            "amend",
            &json!({"reason":"refresh tokens","changes":{
                "items":{"S01-B02":item},
                "milestones":{"M01":{"version":"1.1.0","title":"Accounts ready","required":["S01-B01","S01-B02"]}}
            }}),
        )
        .unwrap();
        assert_eq!(result["affected"], json!(["S01-B02"]));
        let proposal = task.state().unwrap().application_proposal.unwrap();
        assert_eq!(proposal.revision, 2);
        assert_eq!(proposal.items.len(), 2);
        assert!(
            call(&task, "amend", &json!({"changes":{}})).is_err(),
            "a reason is required"
        );
    }

    #[test]
    fn status_says_codex_may_plan_and_write_when_the_team_is_on_codex() {
        let directory = tempfile::TempDir::new().unwrap();
        let (_home, _devws, task, _repo) = crate::board::tests::started(&directory);
        let runner = |task: &Task| status(task).unwrap()["runner"].clone();
        assert_eq!(
            runner(&task)["adapter"],
            "claude_mcp_only or opencode_mcp_only"
        );
        assert_eq!(
            runner(&task)["worker_programs"],
            serde_json::json!(["claude", "opencode"])
        );
        task.transaction(|tx| {
            tx.state.codex_team = true;
            Ok(())
        })
        .unwrap();
        assert_eq!(
            runner(&task)["worker_programs"],
            serde_json::json!(["claude", "opencode", "codex"]),
            "the user put the whole team on Codex: planners, writers and reviewers"
        );
        assert!(
            runner(&task)["adapter"].as_str().unwrap().contains("codex"),
            "{}",
            runner(&task)
        );
    }

    #[test]
    fn status_warns_about_a_repo_without_a_candidate_check() {
        let directory = tempfile::TempDir::new().unwrap();
        let (_home, _devws, task, _repo) = crate::board::tests::started(&directory);
        let repo = task.config().unwrap().repos[0].name.clone();
        let warning =
            |task: &Task| status(task).unwrap()["candidate_checks"][&repo]["warning"].clone();
        assert!(
            warning(&task)
                .as_str()
                .unwrap()
                .contains("no candidate check")
        );

        let checks = serde_json::from_value(serde_json::json!({
            "environments": {"testing": {}},
            "checks": {"smoke": {"command": "true", "environment": "testing"}},
            "candidate": ["smoke"]
        }))
        .unwrap();
        crate::check_profiles::configure(&task, &repo, checks).unwrap();
        assert!(warning(&task).is_null());
        assert_eq!(
            status(&task).unwrap()["candidate_checks"][&repo]["profiles"][0],
            "smoke"
        );
    }
    #[test]
    fn the_leader_approves_a_check_only_revision_but_not_a_plan_change() {
        let directory = tempfile::TempDir::new().unwrap();
        let (_home, _devws, task, _repo) = crate::board::tests::started(&directory);
        crate::execution::store(&task, baseline(), "first").unwrap();
        crate::execution::confirm(&task, 1, false).unwrap();
        crate::execution::confirm(&task, 1, true).unwrap();

        let mut checks_only = task.state().unwrap().application;
        checks_only.revision = 2;
        let app = checks_only.check_configuration.get_mut("app").unwrap();
        let lint = app.checks["backend"].clone();
        app.checks.insert("pint".into(), lint);
        crate::execution::store(&task, checks_only, "back lane checks").unwrap();
        let status = call(&task, "status", &json!({})).unwrap();
        assert_eq!(
            status["proposal_approval"]["needs_user"], false,
            "{}",
            status["proposal_approval"]
        );
        crate::execution::confirm(&task, 2, true).expect("no confirmation round for checks");
        assert!(
            task.state().unwrap().application.approved(),
            "a revision the leader approved lets orders go out"
        );
        assert!(
            task.log_lines()
                .unwrap()
                .iter()
                .any(|line| line.contains("the leader approved revision 2"))
        );

        let mut plan_change = task.state().unwrap().application;
        plan_change.revision = 3;
        plan_change.goal = "Something else".into();
        crate::execution::store(&task, plan_change, "new goal").unwrap();
        let status = call(&task, "status", &json!({})).unwrap();
        assert_eq!(status["proposal_approval"]["needs_user"], true);
        assert!(
            status["proposal_approval"]["why"]
                .as_str()
                .unwrap()
                .contains("changes the plan")
        );
        assert_eq!(
            status["proposal_approval"]["changes"],
            json!(["Changes the goal to: Something else"]),
            "the facts the user is asked about"
        );
        assert!(
            status["proposal_approval"]["ask"]
                .as_str()
                .unwrap()
                .contains("what yes and what no lead to")
        );
        assert!(
            crate::execution::confirm(&task, 3, true).is_err(),
            "the user confirms and approves a plan change"
        );

        crate::approvals::set_enabled(&task, true).unwrap();
        crate::execution::confirm(&task, 3, false).unwrap();
        crate::execution::confirm(&task, 3, true).unwrap();
        let state = task.state().unwrap();
        assert!(state.application.approved(), "the leader approved it");
        let listed = crate::approvals::to_check(&state);
        assert_eq!(listed[0].kind, crate::approvals::Kind::Revision);
        assert_eq!(listed[0].subject, "3");
        assert!(
            task.log_lines()
                .unwrap()
                .iter()
                .any(|line| line.contains("in the user's place"))
        );
    }

    #[test]
    fn approved_baseline_prevents_silent_check_weakening() {
        let directory = tempfile::TempDir::new().unwrap();
        let (_home, _devws, task, _repo) = crate::board::tests::started(&directory);
        let repo = task.config().unwrap().repos[0].name.clone();
        let mut proposal = baseline();
        let definitions = proposal.check_configuration.remove("app").unwrap();
        proposal.items.get_mut("S01-B01").unwrap().repo = repo.clone();
        proposal
            .check_configuration
            .insert(repo.clone(), definitions.clone());
        crate::check_profiles::configure(&task, &repo, definitions.clone()).unwrap();
        crate::execution::store(&task, proposal, "complete checks").unwrap();
        crate::execution::confirm(&task, 1, false).unwrap();
        crate::execution::confirm(&task, 1, true).unwrap();
        task.transaction(|tx| {
            tx.state.workflow = Workflow::Reviewed;
            Ok(())
        })
        .unwrap();
        let mut changed = definitions;
        changed.checks.get_mut("backend").unwrap().command = "false".into();
        assert!(crate::check_profiles::configure(&task, &repo, changed).is_err());
        assert_eq!(
            task.config().unwrap().check_profiles[&repo].checks["backend"].command,
            "true"
        );
    }
    #[test]
    fn material_amendments_preserve_unrelated_accepted_work_and_stable_ids() {
        let directory = tempfile::TempDir::new().unwrap();
        let (_home, _devws, task, _repo) = crate::board::tests::started(&directory);
        let mut proposal = baseline();
        proposal
            .scopes
            .insert("S02".into(), "Independent scope".into());
        let mut item = proposal.items["S01-B01"].clone();
        item.scope = "S02".into();
        proposal.items.insert("S02-B01".into(), item);
        proposal.milestones.insert(
            "M02".into(),
            crate::execution::Milestone {
                version: "1.2.0".into(),
                title: "Second milestone".into(),
                required: vec!["S02-B01".into()],
                ..Default::default()
            },
        );
        crate::execution::store(&task, proposal, "whole app").unwrap();
        crate::execution::confirm(&task, 1, false).unwrap();
        crate::execution::confirm(&task, 1, true).unwrap();
        task.transaction(|tx| {
            for id in ["S01-B01", "S02-B01"] {
                tx.state.steps.push(crate::state::Step {
                    id: id.into(),
                    title: id.into(),
                    status: crate::state::StepStatus::Accepted,
                    attempts: 1,
                    spec: None,
                    review_since: None,
                });
            }
            Ok(())
        })
        .unwrap();
        let mut changed = task.state().unwrap().application;
        changed.revision = 2;
        changed
            .items
            .get_mut("S01-B01")
            .unwrap()
            .behavior
            .push("New requirement".into());
        crate::execution::store(&task, changed, "material scope change").unwrap();
        crate::execution::confirm(&task, 2, false).unwrap();
        crate::execution::confirm(&task, 2, true).unwrap();
        let state = task.state().unwrap();
        assert_eq!(state.steps[0].status, crate::state::StepStatus::Rejected);
        assert_eq!(state.steps[1].status, crate::state::StepStatus::Accepted);
        assert_eq!(state.application.milestones["M02"].version, "1.2.0");
    }
    // A revision resets only what it changed: the work that depends on it
    // keeps its status and the leader is asked to check it; a removed item
    // closes.
    #[test]
    fn a_revision_resets_only_the_items_it_changed() {
        use crate::state::StepStatus;
        let directory = tempfile::TempDir::new().unwrap();
        let (_home, _devws, task, _repo) = crate::board::tests::started(&directory);
        let mut proposal = baseline();
        for (id, dependencies) in [("S01-B02", vec!["S01-B01"]), ("S01-B03", vec![])] {
            let mut item = proposal.items["S01-B01"].clone();
            item.dependencies = dependencies.into_iter().map(str::to_string).collect();
            proposal.items.insert(id.into(), item);
            for milestone in proposal.milestones.values_mut() {
                milestone.required.push(id.into());
            }
        }
        crate::execution::store(&task, proposal, "three items").unwrap();
        crate::execution::confirm(&task, 1, false).unwrap();
        crate::execution::confirm(&task, 1, true).unwrap();
        task.transaction(|tx| {
            for (id, status) in [
                ("S01-B01", StepStatus::Reported),
                ("S01-B02", StepStatus::Accepted),
                ("S01-B03", StepStatus::Failed),
            ] {
                tx.state.steps.push(crate::state::Step {
                    id: id.into(),
                    title: id.into(),
                    status,
                    attempts: 1,
                    spec: None,
                    review_since: None,
                });
                tx.state.integrations.insert(
                    id.into(),
                    crate::integration::Journal {
                        step: id.into(),
                        review: "r1".into(),
                        repo: "app".into(),
                        candidate: crate::integration::Candidate {
                            source: "s".into(),
                            target: "t".into(),
                            tree: "abc".into(),
                            commit: "c".into(),
                        },
                        merged: true,
                        accepted: id != "S01-B03",
                    },
                );
            }
            Ok(())
        })
        .unwrap();
        let mut changed = task.state().unwrap().application;
        changed.revision = 2;
        changed
            .items
            .get_mut("S01-B01")
            .unwrap()
            .behavior
            .push("New requirement".into());
        changed.items.remove("S01-B03");
        for milestone in changed.milestones.values_mut() {
            milestone.required.retain(|item| item != "S01-B03");
        }
        crate::execution::store(&task, changed, "one change, one removal").unwrap();
        crate::execution::confirm(&task, 2, false).unwrap();
        crate::execution::confirm(&task, 2, true).unwrap();

        let state = task.state().unwrap();
        let status = |id: &str| {
            state
                .steps
                .iter()
                .find(|step| step.id == id)
                .unwrap()
                .status
        };
        assert_eq!(status("S01-B01"), StepStatus::Rejected);
        assert_eq!(
            status("S01-B02"),
            StepStatus::Accepted,
            "its dependent keeps its status"
        );
        assert_eq!(
            status("S01-B03"),
            StepStatus::Closed,
            "a removed item closes"
        );
        assert_eq!(
            state.step_failures["S01-B01"][0].kind,
            crate::failures::FailureKind::RevisionReset
        );
        assert_eq!(crate::failures::work_failures(&state, "S01-B01"), 0);
        assert!(
            !state.integrations.contains_key("S01-B01"),
            "a reset step forgets its last accepted merge"
        );
        assert!(
            state.integrations.contains_key("S01-B02"),
            "a step the revision left alone keeps its record"
        );
        let told = state
            .queue
            .iter()
            .find(|message| {
                message.to == crate::state::LEADER && message.text.contains("Revision 2")
            })
            .expect("the leader hears what the revision reset");
        assert!(
            told.text.contains("S01-B01") && told.text.contains("S01-B02"),
            "{}",
            told.text
        );
    }

    #[test]
    fn coordinator_inbox_acknowledgement_cannot_consume_worker_messages() {
        let directory = tempfile::TempDir::new().unwrap();
        let (_home, _devws, task, _repo) = crate::board::tests::started(&directory);
        task.transaction(|tx| {
            tx.state.say(crate::state::LEADER, "report".into());
            tx.state.say("worker-1", "private assignment".into());
            Ok(())
        })
        .unwrap();
        let state = task.state().unwrap();
        let leader = state.queue[0].id;
        let worker = state.queue[1].id;
        assert!(call(&task, "inbox_ack", &json!({"ids":[worker]})).is_err());
        call(&task, "inbox_ack", &json!({"ids":[leader]})).unwrap();
        assert_eq!(task.state().unwrap().queue[0].to, "worker-1");
    }

    #[test]
    fn proposal_requires_exact_confirmation_then_approval_and_keeps_old_baseline() {
        let dir = tempfile::TempDir::new().unwrap();
        let (_home, _devws, task, _repo) = crate::board::tests::started(&dir);
        let proposal = baseline();
        execution::store(&task, proposal, "initial app").unwrap();
        assert_eq!(task.state().unwrap().application.revision, 0);
        assert!(execution::confirm(&task, 1, true).is_err());
        assert!(execution::confirm(&task, 2, false).is_err());
        execution::confirm(&task, 1, false).unwrap();
        execution::confirm(&task, 1, true).unwrap();
        assert!(task.state().unwrap().application.approved());
        let mut changed = task.state().unwrap().application;
        changed.revision = 2;
        changed.goal = "Additional requirements".into();
        execution::store(&task, changed, "material product change").unwrap();
        assert!(task.state().unwrap().application.approved());
        assert_eq!(task.state().unwrap().application.revision, 1);
        assert!(
            task.state()
                .unwrap()
                .application_proposal
                .unwrap()
                .approved_revision
                .is_none()
        );
        assert!(execution::confirm(&task, 1, true).is_err());
    }
    #[test]
    fn unverified_adoption_and_launch_make_no_configuration_or_branch_changes() {
        let dir = tempfile::TempDir::new().unwrap();
        let (_home, _devws, task, repo) = crate::board::tests::started(&dir);
        let head = crate::checks::head(repo.path()).unwrap();
        let before = task.state().unwrap();
        let config = task.config().unwrap();
        assert_eq!(adoption(&task).unwrap()["can_apply"], false);
        assert!(call(&task, "adopt", &json!({})).is_err());
        assert_eq!(task.state().unwrap(), before);
        assert_eq!(task.config().unwrap(), config);
        task.transaction(|tx| {
            tx.state.workflow = Workflow::Reviewed;
            Ok(())
        })
        .unwrap();
        assert!(block_unverified_runner(&task).is_err());
        assert_eq!(crate::checks::head(repo.path()).unwrap(), head);
    }
    #[test]
    fn released_status_cannot_be_forged_in_a_plan_submission() {
        let dir = tempfile::TempDir::new().unwrap();
        let (_home, _devws, task, _repo) = crate::board::tests::started(&dir);
        let mut proposal = baseline();
        proposal.milestones.get_mut("M01").unwrap().release_record = Some("trust me".into());
        assert!(execution::store(&task, proposal, "release claim").is_err());
    }
    #[test]
    fn the_leaders_guide_serves_its_skills() {
        use crate::skills::tests::skill_text;
        let dir = tempfile::TempDir::new().unwrap();
        let (home, _devws, task, _repo) = crate::board::tests::started(&dir);
        std::fs::create_dir_all(home.skills_dir()).unwrap();
        std::fs::write(
            home.skills_dir().join("my-slicing.md"),
            skill_text(
                "How I like slices cut",
                "roles = [\"leader\"]\n",
                "One screen per slice.",
            ),
        )
        .unwrap();
        std::fs::write(
            home.skills_dir().join("firmware.md"),
            skill_text("Firmware", "roles = [\"executor\"]\n", "idf.py"),
        )
        .unwrap();
        let read = guide(&task, "my-slicing").unwrap();
        assert_eq!(read["text"], "One screen per slice.");
        let listed = guide(&task, "skills").unwrap();
        assert_eq!(listed["skills"][0]["name"], "my-slicing");
        assert_eq!(listed["skills"].as_array().unwrap().len(), 1);
        let error = guide(&task, "firmware").unwrap_err().to_string();
        assert!(
            error.contains("my-slicing (your skill: How I like slices cut)")
                && error.contains("slices"),
            "a skill for other roles is not the leader's: {error}"
        );
    }
    #[test]
    fn portable_specialist_roles_never_overwrite_existing_customizations() {
        let root = tempfile::TempDir::new().unwrap();
        let home = crate::home::Home::at(root.path().into());
        crate::roles::provision_specialists(&home).unwrap();
        let path = home.roles_dir().join("backend-data.md");
        let original = std::fs::read_to_string(&path).unwrap();
        // It names its skills instead of holding their text.
        assert!(
            original.contains("skills = [\"backend-standards\", \"acceptance-tests\"]")
                && !original.contains("SOLID"),
            "{original}"
        );
        let roles = crate::roles::Roles::load(&home, None).unwrap();
        let infra = roles.get("infra").expect("an infra senior is provisioned");
        assert!(!infra.writes, "infra changes no repo file");
        assert!(infra.instructions.contains("image_build"));
        let expert = roles
            .get("expert")
            .expect("an expert senior is provisioned");
        assert!(
            expert.writes && expert.group == crate::roles::Group::Senior,
            "the expert is the senior that changes code"
        );
        assert!(
            expert.model.is_none(),
            "the seniors' model on the board applies"
        );
        assert!(
            expert.instructions.contains("What was tried")
                || expert.instructions.contains("what was tried")
        );
        std::fs::write(&path, "customized").unwrap();
        crate::roles::provision_specialists(&home).unwrap();
        assert_eq!(std::fs::read_to_string(path).unwrap(), "customized");
    }
}
