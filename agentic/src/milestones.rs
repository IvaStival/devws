//! Final integration evidence is bound to code trees, not step numbering.
use crate::state::{OrderStatus, State, StepStatus};
use crate::{checks, task::Task};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Evidence {
    pub baseline: u64,
    pub version: String,
    pub milestone: crate::execution::Milestone,
    pub contracts: BTreeMap<String, crate::execution::Contract>,
    pub code: BTreeMap<String, String>,
    pub configuration: String,
    pub phases: Vec<crate::check_profiles::Phase>,
}
impl Evidence {
    pub fn passed(&self) -> bool {
        self.phases
            .iter()
            .all(|phase| phase.outcome == crate::check_profiles::Outcome::Passed)
    }
}

pub fn code(task: &Task) -> Result<BTreeMap<String, String>> {
    let mut result = BTreeMap::new();
    for repo in task.config()?.repos {
        let entries = checks::git(&repo.worktree, &["ls-tree", "-r", "HEAD"])?;
        let entries = entries
            .lines()
            .filter(|line| {
                !line
                    .split_once('\t')
                    .is_some_and(|(_, path)| path.starts_with(".devagentics/history/"))
            })
            .collect::<Vec<_>>()
            .join("\n");
        result.insert(repo.name, crate::runner::content_hash(entries.as_bytes())?);
    }
    Ok(result)
}
fn configuration(task: &Task) -> Result<String> {
    configuration_of(task, &task.state()?)
}

fn configuration_of(task: &Task, state: &State) -> Result<String> {
    Ok(serde_json::to_string(&(
        task.config()?.check_profiles,
        &state.runner,
    ))?)
}

fn validate_item(state: &State, item: &str) -> Result<()> {
    ensure!(
        state
            .steps
            .iter()
            .any(|step| step.id == item && step.status == StepStatus::Accepted),
        "milestone item {item} is not accepted"
    );
    if let Some(journal) = state.integrations.get(item) {
        ensure!(
            journal.accepted
                && state.reviews.iter().any(|review| {
                    review.id == journal.review
                        && review.verdict == Some(crate::reviews::Verdict::Approved)
                        && review.candidate == journal.candidate
                }),
            "milestone item {item} has a merge record without its approved review: review {} must be approved on the candidate it merged; diagnose {item} shows both",
            journal.review
        );
        return Ok(());
    }

    // An accepted findings-only order never produces a merge journal. Prior
    // writing orders still require integration evidence, even after reassignment.
    let contract = state
        .application
        .items
        .get(item)
        .with_context(|| format!("milestone item {item} has no contract in the plan: drop it from the milestone or add it back"))?;
    let orders: Vec<_> = state
        .orders
        .iter()
        .filter(|order| order.step == item)
        .collect();
    let latest = orders.last().with_context(|| {
        format!("milestone implementation lacks reviewed integration: {item} has neither a merge nor an order")
    })?;
    // Every reason, so the leader can tell which step to fix and how.
    let mut reasons = Vec::new();
    if !latest.delivered || latest.status != OrderStatus::Closed {
        reasons.push(format!(
            "its last order {} is not delivered and closed",
            latest.id
        ));
    }
    if let Some(agent) = state
        .agent(&latest.agent)
        .filter(|agent| agent.role != contract.role)
    {
        reasons.push(format!(
            "the plan gives it to {}, but its last order {} was {}'s ({})",
            contract.role, latest.id, latest.agent, agent.role
        ));
    }
    for order in &orders {
        match state.agent(&order.agent) {
            Some(agent) if !agent.writes => {}
            Some(_) => reasons.push(format!(
                "writer order {} by {} was never integrated",
                order.id, order.agent
            )),
            None => reasons.push(format!(
                "order {} was {}'s, an agent the task no longer knows",
                order.id, order.agent
            )),
        }
    }
    ensure!(
        reasons.is_empty(),
        "milestone implementation lacks reviewed integration: {item}: {}",
        reasons.join("; ")
    );
    Ok(())
}

/// The leader's `milestone_unverified`: what a milestone's checks did not
/// verify (not run on the target platform, a mock's limits), shown with it
/// on the board and in its pull request, so passing checks are not read as
/// more than they are. An empty list clears it.
pub fn set_unverified(task: &Task, milestone: &str, notes: &[String]) -> Result<()> {
    task.transaction(|tx| {
        record_unverified(&mut tx.state, milestone, notes)?;
        let what = match tx.state.milestone_unverified.get(milestone) {
            Some(notes) => format!("milestone {milestone} did not verify: {}", notes.join("; ")),
            None => format!("milestone {milestone} has no unverified notes"),
        };
        tx.log(crate::log::Kind::Leader, None, None, &what);
        Ok(())
    })
}

fn record_unverified(state: &mut State, milestone: &str, notes: &[String]) -> Result<()> {
    ensure!(
        state.application.milestones.contains_key(milestone),
        "unknown milestone {milestone}: application_workflow milestones lists them"
    );
    let notes: Vec<String> = notes
        .iter()
        .map(|note| note.trim().to_string())
        .filter(|note| !note.is_empty())
        .collect();
    if notes.is_empty() {
        state.milestone_unverified.remove(milestone);
    } else {
        state
            .milestone_unverified
            .insert(milestone.to_string(), notes);
    }
    Ok(())
}

/// The leader's `diagnose`: the records behind one plan item's milestone
/// verdict, read-only, so a refusal is understood without the user relaying
/// it to whoever maintains devAgentics.
pub fn diagnose(task: &Task, item: &str) -> Result<serde_json::Value> {
    diagnosis(&task.state()?, item)
}

fn diagnosis(state: &State, item: &str) -> Result<serde_json::Value> {
    let step = state.steps.iter().find(|step| step.id == item);
    let contract = state.application.items.get(item);
    ensure!(
        step.is_some() || contract.is_some(),
        "no plan item or step {item}: application_workflow status lists the items"
    );
    let orders: Vec<_> = state
        .orders
        .iter()
        .filter(|order| order.step == item)
        .map(|order| {
            let agent = state.agent(&order.agent);
            serde_json::json!({
                "id": order.id,
                "agent": order.agent,
                "role": agent.map(|agent| agent.role.clone()),
                "writes": agent.map(|agent| agent.writes),
                "delivered": order.delivered,
                "status": order.status,
            })
        })
        .collect();
    let order_ids: BTreeSet<&str> = state
        .orders
        .iter()
        .filter(|order| order.step == item)
        .map(|order| order.id.as_str())
        .collect();
    let reviews: Vec<_> = state
        .reviews
        .iter()
        .filter(|review| order_ids.contains(review.order.as_str()))
        .map(|review| {
            serde_json::json!({
                "id": review.id, "order": review.order,
                "reviewer": review.reviewer, "verdict": review.verdict,
            })
        })
        .collect();
    let milestones: Vec<_> = state
        .application
        .milestones
        .iter()
        .filter(|(_, milestone)| milestone.required.iter().any(|required| required == item))
        .map(|(id, _)| id.clone())
        .collect();
    Ok(serde_json::json!({
        "item": item,
        "step": step.map(|step| serde_json::json!({"status": step.status, "attempts": step.attempts})),
        "plan_role": contract.map(|contract| contract.role.clone()),
        "integration": state.integrations.get(item).map(|journal| serde_json::json!({
            "review": journal.review, "merged": journal.merged, "accepted": journal.accepted,
        })),
        "orders": orders,
        "reviews": reviews,
        "required_by_milestones": milestones,
        "verdict": match validate_item(state, item) {
            Ok(()) => "ok".to_string(),
            Err(error) => format!("{error:#}"),
        },
    }))
}

/// The milestones whose integrated validation still holds for the code and
/// configuration now. One pass for them all: the tree listing and the
/// configuration are read once, and only when some evidence could hold,
/// since a team has dozens of milestones and the board asks every reading.
pub fn ready_ones(task: &Task, state: &State) -> Result<BTreeSet<String>> {
    let mut now: Option<(BTreeMap<String, String>, String)> = None;
    let mut ready = BTreeSet::new();
    for (id, evidence) in &state.milestone_evidence {
        let holds = state.application.milestones.get(id) == Some(&evidence.milestone)
            && evidence
                .milestone
                .required
                .iter()
                .all(|item| validate_item(state, item).is_ok())
            && evidence
                .contracts
                .iter()
                .all(|(id, contract)| state.application.items.get(id) == Some(contract))
            && !evidence.phases.is_empty()
            && evidence
                .phases
                .iter()
                .all(|phase| phase.outcome == crate::check_profiles::Outcome::Passed);
        if !holds {
            continue;
        }
        if now.is_none() {
            now = Some((code(task)?, configuration_of(task, state)?));
        }
        let (code, configuration) = now.as_ref().expect("read just above");
        if evidence.code == *code && evidence.configuration == *configuration {
            ready.insert(id.clone());
        }
    }
    Ok(ready)
}
/// The profiles a milestone runs, by repo: its items' own, and the check of
/// every interface they provide, so the lanes are tested against what they
/// agreed on once their work is together.
/// The profiles a milestone runs, by repo: its items' own, the checks of the
/// interfaces they provide, and each repo's system checks (the application
/// starts and its flows work).
fn profiles(
    application: &crate::execution::Application,
    milestone: &crate::execution::Milestone,
    checks: &BTreeMap<String, crate::check_profiles::RepositoryChecks>,
) -> Result<BTreeMap<String, BTreeSet<String>>> {
    let mut selected: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for item in &milestone.required {
        let contract = application
            .items
            .get(item)
            .with_context(|| format!("milestone item {item} has no contract in the plan: drop it from the milestone or add it back"))?;
        let repo = selected.entry(contract.repo.clone()).or_default();
        repo.extend(contract.profiles.iter().cloned());
        repo.extend(
            contract
                .provides
                .iter()
                .filter_map(|interface| application.interfaces.get(interface))
                .filter_map(|interface| interface.check.clone()),
        );
    }
    for (repo, names) in selected.iter_mut() {
        if let Some(checks) = checks.get(repo) {
            names.extend(checks.system.iter().cloned());
        }
    }
    Ok(selected)
}

/// Where each check runs: in the image of every lane that defines it, so the
/// milestone covers the backend as well as the frontend; a check no lane
/// defines runs in the repo's own image. A lane's tools exist only in its
/// image (`with-google-fonts` in the frontend's), so a check never runs in
/// a lane that does not define it, nor again in the repo's image.
fn placements(
    definitions: &crate::check_profiles::RepositoryChecks,
    profiles: &BTreeSet<String>,
) -> BTreeMap<Option<String>, Vec<String>> {
    let mut placed: BTreeMap<Option<String>, Vec<String>> = BTreeMap::new();
    for name in profiles {
        let lanes: Vec<_> = definitions
            .lanes
            .iter()
            .filter(|(_, own)| own.contains_key(name))
            .map(|(lane, _)| Some(lane.clone()))
            .collect();
        if lanes.is_empty() {
            placed.entry(None).or_default().push(name.clone());
        }
        for lane in lanes {
            placed.entry(lane).or_default().push(name.clone());
        }
    }
    placed
}

/// Milestone `id`, when it can be validated now: what refuses it does so
/// before any check starts.
fn ready_to_validate<'a>(state: &'a State, id: &str) -> Result<&'a crate::execution::Milestone> {
    ensure!(
        state.application.approved(),
        "the plan is not approved at its current revision: approve it before validating a milestone"
    );
    let milestone = state.application.milestones.get(id).with_context(|| {
        format!("unknown milestone {id}: application_workflow milestones lists them")
    })?;
    for item in &milestone.required {
        validate_item(state, item)?;
    }
    for dependency in &milestone.dependencies {
        ensure!(
            state
                .milestone_evidence
                .get(dependency)
                .is_some_and(Evidence::passed),
            "milestone {id} depends on {dependency}, which has not passed validation: validate {dependency} first"
        );
    }
    Ok(milestone)
}

/// Starts milestone `id`'s validation in a process of its own (`command`):
/// its checks take minutes, and the leader's tools answer one call at a time.
pub fn validate_in_background(task: &Task, id: &str, command: &str) -> Result<serde_json::Value> {
    ready_to_validate(&task.state()?, id)?;
    crate::background::start(
        task,
        &background_key(id),
        &format!("the checks of milestone {id}"),
        "validate_milestone",
        serde_json::json!({ "milestone": id }),
        command,
        None,
    )?;
    Ok(serde_json::json!({
        "started": id,
        "expected": crate::background::expected(&task.state()?, "checks"),
        "next": "the milestone's checks run in the background: their result comes to your inbox. Do not ask again; go on with other work.",
    }))
}

/// The end of a background validation: the leader hears how it went.
pub fn finish_background(task: &Task, id: &str, outcome: &Result<Evidence>) -> Result<()> {
    let message = match outcome {
        Ok(evidence) => format!(
            "Milestone {id} {} its checks: {}. application_workflow milestones has the details.",
            if evidence.passed() {
                "passed"
            } else {
                "failed"
            },
            crate::check_profiles::summary(&evidence.phases)
        ),
        Err(error) => format!("Milestone {id} could not be validated: {error:#}"),
    };
    crate::background::finish(task, &background_key(id), message)
}

fn background_key(id: &str) -> String {
    format!("validate {id}")
}

pub fn validate(task: &Task, id: &str) -> Result<Evidence> {
    let _operation = task.control_lock()?;
    let state = task.state()?;
    let milestone = ready_to_validate(&state, id)?;
    let config = task.config()?;
    let selected = profiles(&state.application, milestone, &config.check_profiles)?;
    let captured = code(task)?;
    let signature = configuration(task)?;
    let directory = task.dir().join("milestone-checks").join(format!(
        "{id}-{}",
        chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
    ));
    std::fs::create_dir_all(&directory)?;
    // No mutable task/merge operation runs while the final snapshot is captured.
    let mut workspaces = Vec::new();
    for (repo_name, profiles) in selected {
        let repo = config
            .repos
            .iter()
            .find(|repo| repo.name == repo_name)
            .with_context(|| {
                format!("milestone {id} checks repo {repo_name}, which the task does not have")
            })?;
        let generation = directory
            .file_name()
            .context("missing validation generation")?
            .to_string_lossy();
        let worker = format!("milestone-{generation}-{repo_name}");
        crate::runner::prepare(task, &worker, &repo.worktree, false)?;
        let definitions = config
            .check_profiles
            .get(&repo_name)
            .with_context(|| format!("repo {repo_name} has no named checks for milestone {id}: configure its check profiles"))?;
        for (lane, names) in placements(definitions, &profiles) {
            let checks = definitions.for_lane(lane.as_deref());
            for (name, profile, environment) in crate::check_profiles::named(&checks, names)? {
                let label = lane
                    .as_ref()
                    .map_or_else(|| name.clone(), |lane| format!("{lane}:{name}"));
                workspaces.push((worker.clone(), lane.clone(), label, profile, environment));
            }
        }
    }
    drop(_operation);
    let mut phases = Vec::new();
    for (index, (worker, lane, name, profile, environment)) in workspaces.into_iter().enumerate() {
        phases.push(crate::check_profiles::run_container_profile(
            task,
            crate::check_profiles::Container {
                agent: &worker,
                lane: lane.as_deref(),
                targets: &[],
            },
            &name,
            &profile,
            &environment,
            &directory,
            index,
        )?);
    }
    let evidence = Evidence {
        baseline: state.application.revision,
        version: milestone.version.clone(),
        milestone: milestone.clone(),
        contracts: milestone
            .required
            .iter()
            .map(|id| (id.clone(), state.application.items[id].clone()))
            .collect(),
        code: captured,
        configuration: signature,
        phases,
    };
    let _control = task.control_lock()?;
    ensure!(
        code(task)? == evidence.code
            && configuration(task)? == evidence.configuration
            && task.state()?.application.revision == evidence.baseline,
        "the code, check configuration or plan changed while milestone {id} was validated: validate it again"
    );
    std::fs::write(
        directory.join("evidence.json"),
        serde_json::to_vec_pretty(&evidence)?,
    )?;
    task.transaction(|tx| {
        for item in &milestone.required {
            validate_item(&tx.state, item)?;
        }
        tx.state
            .milestone_evidence
            .insert(id.into(), evidence.clone());
        // Checked by the machines: now the user checks it.
        if evidence.passed() && crate::slices::card_ready(&mut tx.state, id, crate::log::now()) {
            tx.state.notify(format!("Slice {id}'s work passed its checks: its check card is with the user (Yes, Change or No). Go on with work it does not hold."));
            // The user reads the whole document, Telegram sends this copy.
            if let Err(error) = crate::check_doc::keep(task, &tx.state, id) {
                tx.state.notify(format!(
                    "Slice {id}'s check document could not be written ({error:#}): the user has its short card only."
                ));
            }
        }
        Ok(())
    })?;
    Ok(evidence)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn leader_messages(task: &Task) -> Vec<String> {
        task.state()
            .unwrap()
            .queue
            .iter()
            .filter(|message| message.to == crate::state::LEADER)
            .map(|message| message.text.clone())
            .collect()
    }

    fn phase(
        profile: &str,
        outcome: crate::check_profiles::Outcome,
    ) -> crate::check_profiles::Phase {
        crate::check_profiles::Phase {
            profile: profile.into(),
            outcome,
            exit_code: Some(0),
            seconds: 1,
            diagnostic: String::new(),
            log: "check.log".into(),
        }
    }

    // A milestone's checks take minutes; run inside the leader's call they
    // held its tools, one call at a time, so a preview waited behind them.
    // One pass decides every milestone: the board asks it each reading, so
    // the tree and configuration are read once, yet still compared.
    #[test]
    fn ready_milestones_are_those_whose_passing_evidence_matches_the_code_now() {
        use crate::check_profiles::Outcome;
        let directory = tempfile::TempDir::new().unwrap();
        let (_home, _devws, task, repo) = crate::board::tests::started(&directory);
        let mut application = crate::execution::Application {
            approved_revision: Some(1),
            confirmed_revision: Some(1),
            ..crate::execution::tests::baseline()
        };
        let mut milestone = application.milestones["M01"].clone();
        milestone.required.clear();
        application
            .milestones
            .insert("M01".into(), milestone.clone());
        application
            .milestones
            .insert("M02".into(), milestone.clone());
        let evidence = |outcome| Evidence {
            baseline: 1,
            version: "0.1.0".into(),
            milestone: milestone.clone(),
            contracts: BTreeMap::new(),
            code: code(&task).unwrap(),
            configuration: configuration(&task).unwrap(),
            phases: vec![phase("backend", outcome)],
        };
        let (passed, failed) = (evidence(Outcome::Passed), evidence(Outcome::TestFailure));
        task.transaction(|tx| {
            tx.state.application = application;
            tx.state.milestone_evidence.insert("M01".into(), passed);
            tx.state.milestone_evidence.insert("M02".into(), failed);
            Ok(())
        })
        .unwrap();

        let ready = ready_ones(&task, &task.state().unwrap()).unwrap();
        assert_eq!(ready.into_iter().collect::<Vec<_>>(), ["M01"]);

        crate::checks::tests::commit_file(repo.path(), "src/later.rs", "later\n", "later");
        assert!(
            ready_ones(&task, &task.state().unwrap())
                .unwrap()
                .is_empty(),
            "new code: its evidence no longer holds"
        );
    }

    #[test]
    fn a_milestone_validates_in_the_background_and_its_outcome_comes_to_the_leader() {
        use crate::check_profiles::Outcome;
        let directory = tempfile::TempDir::new().unwrap();
        let (_home, _devws, task, _repo) = crate::board::tests::started(&directory);

        let refused = validate_in_background(&task, "M01", "true")
            .unwrap_err()
            .to_string();
        assert!(
            refused.contains("not approved"),
            "refused at once: {refused}"
        );

        task.transaction(|tx| {
            let mut application = crate::execution::Application {
                approved_revision: Some(1),
                confirmed_revision: Some(1),
                ..crate::execution::tests::baseline()
            };
            // Its items' acceptance is validate_item's, tested on its own.
            application
                .milestones
                .get_mut("M01")
                .unwrap()
                .required
                .clear();
            tx.state.application = application;
            Ok(())
        })
        .unwrap();
        let unknown = validate_in_background(&task, "M09", "true")
            .unwrap_err()
            .to_string();
        assert!(unknown.contains("unknown milestone M09"), "{unknown}");

        let started = validate_in_background(&task, "M01", "true").unwrap();
        assert_eq!(started["started"], "M01");
        assert!(started["next"].as_str().unwrap().contains("inbox"));
        assert!(
            task.state()
                .unwrap()
                .background_runs
                .contains_key("validate M01")
        );
        let again = validate_in_background(&task, "M01", "true")
            .unwrap_err()
            .to_string();
        assert!(again.contains("already running"), "{again}");

        let evidence = |phases| Evidence {
            baseline: 1,
            version: "0.1.0".into(),
            milestone: crate::execution::tests::baseline().milestones["M01"].clone(),
            contracts: BTreeMap::new(),
            code: BTreeMap::new(),
            configuration: String::new(),
            phases,
        };
        finish_background(
            &task,
            "M01",
            &Ok(evidence(vec![
                phase("backend", Outcome::Passed),
                phase("e2e", Outcome::TestFailure),
            ])),
        )
        .unwrap();
        assert!(task.state().unwrap().background_runs.is_empty());
        let said = leader_messages(&task).join("\n");
        assert!(
            said.contains("Milestone M01 failed its checks: backend passed, e2e testfailure"),
            "{said}"
        );

        validate_in_background(&task, "M01", "true").unwrap();
        finish_background(
            &task,
            "M01",
            &Ok(evidence(vec![phase("backend", Outcome::Passed)])),
        )
        .unwrap();
        assert!(
            leader_messages(&task)
                .join("\n")
                .contains("Milestone M01 passed its checks: backend passed")
        );

        validate_in_background(&task, "M01", "true").unwrap();
        finish_background(&task, "M01", &Err(anyhow::anyhow!("the runner is gone"))).unwrap();
        assert!(
            leader_messages(&task)
                .join("\n")
                .contains("Milestone M01 could not be validated: the runner is gone")
        );
    }

    #[test]
    fn a_milestone_runs_its_items_profiles_and_their_interface_checks() {
        let mut application = crate::execution::tests::baseline();
        application
            .items
            .get_mut("S01-B01")
            .unwrap()
            .provides
            .push("notes-api".into());
        application.interfaces.insert(
            "notes-api".into(),
            crate::execution::Interface {
                version: 1,
                owner: "S01-B01".into(),
                kind: crate::execution::InterfaceKind::Http,
                spec: "GET /notes".into(),
                check: Some("contract".into()),
            },
        );
        let selected = profiles(
            &application,
            &application.milestones["M01"],
            &BTreeMap::new(),
        )
        .unwrap();
        assert_eq!(
            selected["app"],
            BTreeSet::from(["backend".to_string(), "contract".to_string()])
        );
    }

    #[test]
    fn a_milestone_runs_its_repos_system_checks_and_other_repos_do_not() {
        let application = crate::execution::tests::baseline();
        let system = |names: &[&str]| crate::check_profiles::RepositoryChecks {
            system: names.iter().map(|name| name.to_string()).collect(),
            ..Default::default()
        };
        let checks = BTreeMap::from([
            ("app".to_string(), system(&["e2e"])),
            ("elsewhere".to_string(), system(&["other-e2e"])),
        ]);
        let selected = profiles(&application, &application.milestones["M01"], &checks).unwrap();
        assert_eq!(
            selected["app"],
            BTreeSet::from(["backend".to_string(), "e2e".to_string()])
        );
        assert!(!selected.contains_key("elsewhere"), "not in this milestone");
    }

    #[test]
    fn a_check_runs_only_in_the_images_of_the_lanes_that_define_it() {
        let profile = |command: &str| crate::check_profiles::Profile {
            command: command.into(),
            environment: "testing".into(),
            timeout_seconds: 60,
            requires: Vec::new(),
            test_evidence: false,
        };
        let lane = |names: &[&str]| {
            names
                .iter()
                .map(|name| (name.to_string(), profile(name)))
                .collect::<BTreeMap<_, _>>()
        };
        let definitions = crate::check_profiles::RepositoryChecks {
            checks: lane(&["build", "test", "docs"]),
            lanes: BTreeMap::from([
                ("back".to_string(), lane(&["test"])),
                ("front".to_string(), lane(&["build", "test"])),
            ]),
            ..Default::default()
        };
        let names =
            |names: &[&str]| -> Vec<String> { names.iter().map(|name| name.to_string()).collect() };
        let set = |list: &[&str]| -> BTreeSet<String> { names(list).into_iter().collect() };
        let placed = placements(&definitions, &set(&["build", "docs", "test"]));
        assert_eq!(
            placed,
            BTreeMap::from([
                (None, names(&["docs"])),
                (Some("back".to_string()), names(&["test"])),
                (Some("front".to_string()), names(&["build", "test"])),
            ]),
            "build only where its tools are; test in each lane, not again in the repo's image"
        );
        let plain = crate::check_profiles::RepositoryChecks {
            checks: lane(&["test"]),
            ..Default::default()
        };
        assert_eq!(
            placements(&plain, &set(&["test"])),
            BTreeMap::from([(None, names(&["test"]))]),
            "a repo without lanes runs in its own image"
        );
    }

    fn audit() -> State {
        serde_json::from_value(json!({
            "application": {"items": {"audit": {"role": "planner"}}},
            "steps": [{"id": "audit", "title": "Audit", "status": "accepted", "attempts": 1}],
            "agents": [{
                "id": "planner-1", "role": "planner", "agent": "codex", "repo": "notes",
                "session": "dev-notes", "pane": "%3", "writes": false, "live": false, "ready": true
            }],
            "orders": [{
                "id": "o1", "step": "audit", "agent": "planner-1", "text": "Audit",
                "allowed": [], "forbidden": [], "base": "base", "status": "closed", "delivered": true
            }]
        })).unwrap()
    }

    #[test]
    fn a_milestone_records_what_it_did_not_verify() {
        let mut state = audit();
        state
            .application
            .milestones
            .insert("m1".into(), crate::execution::Milestone::default());
        record_unverified(
            &mut state,
            "m1",
            &[
                " not run on macOS ".into(),
                "".into(),
                "mock firmware stays 1.0.0".into(),
            ],
        )
        .unwrap();
        assert_eq!(
            state.milestone_unverified["m1"],
            ["not run on macOS", "mock firmware stays 1.0.0"],
            "trimmed, blanks dropped"
        );
        record_unverified(&mut state, "m1", &[]).unwrap();
        assert!(
            !state.milestone_unverified.contains_key("m1"),
            "an empty list clears it"
        );
        let unknown = record_unverified(&mut state, "m9", &["x".into()]).unwrap_err();
        assert!(
            unknown.to_string().contains("unknown milestone m9"),
            "{unknown}"
        );
    }

    #[test]
    fn a_completed_read_only_audit_does_not_require_a_merge() {
        let mut state = audit();
        validate_item(&state, "audit").unwrap();
        state.steps[0].status = StepStatus::Reported;
        assert!(validate_item(&state, "audit").is_err());
        state.steps[0].status = StepStatus::Accepted;
        state.orders[0].delivered = false;
        assert!(validate_item(&state, "audit").is_err());
    }

    #[test]
    fn a_past_writer_still_requires_integration_after_read_only_reassignment() {
        let mut state = audit();
        let mut writer = state.agents[0].clone();
        writer.id = "executor-1".into();
        writer.role = "executor".into();
        writer.writes = true;
        let mut writing_order = state.orders[0].clone();
        writing_order.id = "o0".into();
        writing_order.agent = writer.id.clone();
        state.agents.push(writer);
        state.orders.insert(0, writing_order);
        let error = validate_item(&state, "audit").unwrap_err().to_string();
        assert!(error.contains("lacks reviewed integration"), "{error}");
        assert!(
            error.contains("audit: writer order o0 by executor-1 was never integrated"),
            "the error names the step, the order and its agent: {error}"
        );
    }

    #[test]
    fn diagnose_shows_the_records_behind_an_items_verdict() {
        let mut state = audit();
        state.agents[0].role = "ui-designer".into();
        let report = diagnosis(&state, "audit").unwrap();
        assert_eq!(report["item"], "audit");
        assert_eq!(report["step"]["status"], "accepted");
        assert_eq!(report["plan_role"], "planner");
        assert_eq!(report["integration"], serde_json::Value::Null);
        assert_eq!(report["orders"][0]["id"], "o1");
        assert_eq!(report["orders"][0]["agent"], "planner-1");
        assert_eq!(report["orders"][0]["role"], "ui-designer");
        assert_eq!(report["orders"][0]["writes"], false);
        let verdict = report["verdict"].as_str().unwrap();
        assert!(
            verdict.contains("the plan gives it to planner"),
            "the same reason validate_milestone gives: {verdict}"
        );
        assert!(
            diagnosis(&state, "nothing").is_err(),
            "an unknown item says so"
        );

        state.agents[0].role = "planner".into();
        assert_eq!(diagnosis(&state, "audit").unwrap()["verdict"], "ok");
    }

    #[test]
    fn a_read_only_order_in_another_role_names_the_plans_role() {
        let mut state = audit();
        state.agents[0].role = "ui-designer".into();
        let error = validate_item(&state, "audit").unwrap_err().to_string();
        assert!(
            error.contains(
                "audit: the plan gives it to planner, but its last order o1 was planner-1's (ui-designer)"
            ),
            "{error}"
        );
    }
}
