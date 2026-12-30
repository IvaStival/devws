//! The team board: one view of where the team stands (`devagentics board`).
//! `Board` is plain data built from the task's state, the roles and what devws
//! says about each pane; `render` draws it.

use crate::board_usage::{LEADER_NAME, TeamUsage};
use crate::devws::{Devws, PaneState, Usage};
use crate::log::Kind;
use crate::roles::{Group, Role, Roles};
use crate::state::LEADER;
use crate::state::{Effect, LeaderWait, PermissionStatus, Step, StepStatus};
use crate::task::Task;
use anyhow::{Context, Result};
use std::collections::{BTreeMap, BTreeSet};

/// A running preview in one line: its addresses and the time it has left.
/// A designer's references waiting for your answer (references.rs).
#[derive(Clone, Debug, PartialEq)]
pub struct ReferencesRow {
    pub step: String,
    pub agent: String,
    pub round: u32,
    pub items: Vec<ReferenceItem>,
    /// A designer's round straight to the user: any answer goes, and its
    /// contact sheet pops up once.
    pub direct: bool,
    pub sheet: Option<std::path::PathBuf>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ReferenceItem {
    pub id: String,
    pub note: String,
    /// The file on this machine; drawn in the terminal when it is an image.
    pub file: std::path::PathBuf,
    pub is_image: bool,
}

fn references_rows(task: &Task, state: &crate::state::State) -> Vec<ReferencesRow> {
    crate::references::waiting(state)
        .into_iter()
        .map(|set| ReferencesRow {
            step: set.step.clone(),
            agent: set.agent.clone(),
            round: set.round,
            items: set
                .items
                .iter()
                .map(|item| ReferenceItem {
                    id: item.id.clone(),
                    note: item.note.clone(),
                    file: set.folder(task).join(&item.file),
                    is_image: item.kind.is_image(),
                })
                .collect(),
            direct: set.direct,
            sheet: set.sheet.as_ref().map(|sheet| set.folder(task).join(sheet)),
        })
        .collect()
}

/// A set of previews the team published, newest first on the board.
#[derive(Clone, Debug, PartialEq)]
pub struct PreviewsRow {
    pub id: String,
    pub step: String,
    pub agent: String,
    pub captured_at: u64,
    pub summary: String,
    /// How many times the user sent notes on it.
    pub notes_sent: usize,
    /// Each image, its caption as its note.
    pub items: Vec<ReferenceItem>,
}

/// How many sets of previews the board lists.
const PREVIEWS_SHOWN: usize = 3;

fn previews_rows(task: &Task, state: &crate::state::State) -> Vec<PreviewsRow> {
    crate::previews::recent(state, PREVIEWS_SHOWN)
        .into_iter()
        .map(|set| PreviewsRow {
            id: set.id.clone(),
            step: set.step.clone(),
            agent: set.agent.clone(),
            captured_at: set.captured_at,
            summary: set.summary.clone(),
            notes_sent: set.notes.len(),
            items: set
                .items
                .iter()
                .map(|item| ReferenceItem {
                    id: item.id.clone(),
                    note: item.caption.clone(),
                    file: set.folder(task).join(&item.file),
                    is_image: true,
                })
                .collect(),
        })
        .collect()
}

/// The team's page on the devws page.
fn references_page(task: &Task) -> Option<String> {
    task.config()
        .ok()
        .map(|config| crate::web::team_url(&config.id))
}

/// A plan revision only you may approve: why it is yours, and what it changes
/// (`execution::changes`), so the question never rests on a summary alone.
#[derive(Clone, Debug, PartialEq)]
pub struct Approval {
    pub revision: u64,
    pub why: String,
    pub changes: Vec<String>,
}

/// The revision waiting for you, if one is: a proposal whose approval is
/// yours (`execution::user_approval_needed`) and not given yet.
pub fn approval(state: &crate::state::State) -> Option<Approval> {
    let proposal = state.application_proposal.as_ref()?;
    if proposal.approved_revision == Some(proposal.revision) {
        return None;
    }
    let why = crate::execution::user_approval_needed_in(state, proposal)?;
    Some(Approval {
        revision: proposal.revision,
        why,
        changes: crate::execution::changes(&state.application, proposal),
    })
}

pub fn preview_line(preview: &crate::preview::Preview) -> String {
    let minutes = preview.until.saturating_sub(crate::log::now()) / 60;
    format!(
        "{} · {}h{:02} left",
        preview.urls().join(" · "),
        minutes / 60,
        minutes % 60
    )
}

#[derive(Debug, PartialEq)]
pub struct Board {
    pub task: String,
    pub branch: String,
    pub summary: String,
    pub phase: String,
    pub leader: String,
    pub leader_pane: Option<String>,
    /// What the leader's pane is doing; `None` without a pane.
    pub leader_state: Option<PaneState>,
    pub leader_usage: Option<Usage>,
    /// The leader's effective repository access, sandbox and approval mode.
    pub leader_permissions: String,
    /// The leader's other program and whether it runs now:
    /// `codex · gpt-5.5 · standby`; `None` without a `[fallback]`.
    pub leader_fallback: Option<String>,
    pub approved: bool,
    pub paused: bool,
    /// The leader's external or destructive calls waiting for your approval.
    pub permissions: Vec<PermissionRow>,
    pub steps: Vec<StepRow>,
    /// The plan's parts and their items in plain words: the PLAN view.
    pub plan: Vec<crate::board_plan::PlanPart>,
    /// The preview the team started for you: where to open it and how long
    /// it has left (`http://127.0.0.1:13000 · 3h40 left`).
    pub preview: Option<String>,
    /// The plan revision waiting for your yes or no, with what it changes.
    pub approval: Option<Approval>,
    /// Designers' references waiting for your answer.
    pub references: Vec<ReferencesRow>,
    /// The references page, where you give images and answer the
    /// designers: its address, or why it is not open.
    pub references_page: Option<String>,
    /// How many images you gave the designers.
    pub given_references: usize,
    /// The newest sets of previews: finished work to look at.
    pub previews: Vec<PreviewsRow>,
    /// Full context keyed by stable row identity; presentation never truncates this.
    pub details: BTreeMap<String, String>,
    /// Steps the floor no longer gets: `expert`, `pair with the user` once
    /// every try is used, or `pairing` while the user and the leader work on
    /// it (failures::next_worker).
    pub step_next: BTreeMap<String, &'static str>,
    /// Each open step's tries: `(failed, allowed)`, the failures that count
    /// (failures::work_failures) and its attempt limit.
    pub step_tries: BTreeMap<String, (u32, u32)>,
    pub accounts: Vec<Account>,
    /// Every registered account, and whether this task may start agents on
    /// it (the ACCOUNTS card).
    pub switches: Vec<AccountSwitch>,
    /// Why new agents wait for this machine (`host_load`); None with room.
    pub host_busy: Option<String>,
    /// Slices waiting for the user: to start, answers, or their check.
    pub slices: Vec<crate::slices::Card>,
    /// A reviewed task: Codex leads and writes only with its Codex team on.
    pub reviewed: bool,
    /// The user put this task's whole team on Codex (`task codex-team`).
    pub codex_team: bool,
    /// "Leader approves" is on (`approvals.rs`).
    pub leader_approves: bool,
    /// What the leader approved in the user's place, not checked yet,
    /// newest first.
    pub approvals: Vec<crate::approvals::Approval>,
    /// OpenCode master and worker-group switches shown in the account panel.
    pub opencode: crate::opencode::OpencodeSettings,
    /// The models the user picked on the board for this task: group →
    /// account → model.
    pub group_models: BTreeMap<Group, BTreeMap<String, String>>,
    /// The models a group's agents start with on an account when none is
    /// picked: group → account → models (each role's, or its program's own).
    pub default_models: BTreeMap<Group, BTreeMap<String, Vec<String>>>,
    /// Every role there is, running or not, by group: the CTO, the seniors,
    /// the factory floor.
    pub roles: Vec<RoleRow>,
    /// Questions not answered yet: `q7 executor-1 → planner-1: …`.
    pub questions: Vec<String>,
    /// What the leader asked the user and is still waiting on.
    pub leader_question: Option<String>,
    /// Steps the leader is acting on: reported, failed, blocked or sent back.
    pub leader_review: Vec<StepRow>,
    /// Steps the leader left: waiting longer than `STALE_REVIEW_SECS` while it
    /// is not working: the LEADER BACKLOG card.
    pub stale_review: Vec<StaleReview>,
    /// Orders waiting to be typed into an agent.
    pub queue: Vec<QueueRow>,
    pub done: Vec<StepRow>,
    /// What the PROGRESS bar counts.
    pub progress: Progress,
    /// The specs whose steps are all accepted, newest first: DONE's rows.
    pub done_specs: Vec<SpecRow>,
    /// The leader and each agent: what they used.
    pub usage: Vec<(String, Usage)>,
    /// The team's whole use from every log, the workers' too (`devws usage
    /// team`); None until devws has answered.
    pub team_history: Option<crate::board_usage::TeamHistory>,
}

/// The work done out of the work there is. A reviewed task counts its
/// baseline's items, so the leader's own plans, preflights and corrections
/// (`helpers`) never look like progress; a legacy task counts its steps.
#[derive(Debug, Default, PartialEq)]
pub struct Progress {
    pub done: u32,
    pub total: u32,
    pub helpers: u32,
}

impl Progress {
    fn of(state: &crate::state::State) -> Self {
        // A closed step needs no more work: it counts as done.
        let accepted =
            |step: &Step| matches!(step.status, StepStatus::Accepted | StepStatus::Closed);
        if state.workflow != crate::execution::Workflow::Reviewed {
            return Self {
                done: state.steps.iter().filter(|step| accepted(step)).count() as u32,
                total: state.steps.len() as u32,
                helpers: 0,
            };
        }
        let items = &state.application.items;
        Self {
            done: state
                .steps
                .iter()
                .filter(|step| items.contains_key(&step.id) && accepted(step))
                .count() as u32,
            total: items.len() as u32,
            helpers: state
                .steps
                .iter()
                .filter(|step| !items.contains_key(&step.id))
                .count() as u32,
        }
    }
}

/// How long a step may wait for an idle leader before it needs you.
pub const STALE_REVIEW_SECS: u64 = 600;

#[derive(Debug, PartialEq)]
pub struct StaleReview {
    pub step: StepRow,
    /// Seconds it has waited; `None` when it was saved without a time.
    pub waiting: Option<u64>,
}

#[derive(Debug, PartialEq)]
pub struct Account {
    pub name: String,
    pub five_hour: Option<u32>,
    pub week: Option<u32>,
    /// A prepaid account's (opencode Zen), which has no plan limits.
    pub credit: Option<crate::devws::Credit>,
}

#[derive(Debug, PartialEq)]
pub struct AccountSwitch {
    pub name: String,
    pub enabled: bool,
    pub five_hour: Option<u32>,
    pub week: Option<u32>,
    /// The leader runs on it now.
    pub leader_on: bool,
    /// Each group's own switch, whatever `enabled` says.
    pub leader: bool,
    pub senior: bool,
    pub floor: bool,
    /// Its program may lead this task (LEADER ACCOUNTS lists only those).
    pub can_lead: bool,
    /// The program it runs. An opencode account is offered to the floor
    /// only, and the home-wide OpenCode switches decide where it runs.
    pub kind: crate::providers::Kind,
}

impl AccountSwitch {
    /// The group's own switch.
    pub fn group_on(&self, group: Group) -> bool {
        match group {
            Group::Cto => self.leader,
            Group::Senior => self.senior,
            Group::Floor => self.floor,
        }
    }

    pub fn set_group_on(&mut self, group: Group, on: bool) {
        match group {
            Group::Cto => self.leader = on,
            Group::Senior => self.senior = on,
            Group::Floor => self.floor = on,
        }
    }
}

#[derive(Debug, PartialEq)]
pub struct RoleRow {
    pub name: String,
    pub group: Group,
    /// Effective repository access, sandbox and provider approval mode.
    pub permissions: String,
    /// The program and how it is set: `claude · high`.
    pub program: String,
    pub description: Option<String>,
    pub agents: Vec<AgentRow>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AgentRow {
    /// The key that shows it (1–9), in the board's order.
    pub number: Option<u8>,
    pub id: String,
    pub pane: String,
    /// The lane it writes in.
    pub lane: Option<String>,
    pub state: PaneState,
    /// The step it has an order for.
    pub now: Option<String>,
    /// The account and model it was started on, which may not be its
    /// role's: `claude_work · sonnet · high` for a role on Codex that fell
    /// back to Claude.
    pub program: String,
    /// The steps ordered for it that it has not been told yet.
    pub next: Vec<String>,
    /// What it used, as far as devws knows.
    pub usage: Option<Usage>,
    /// Steps it was given that are now accepted.
    pub accepted: u32,
    /// Orders it got for a step after its first one there.
    pub retries: u32,
}

#[derive(Debug, PartialEq)]
pub struct StepRow {
    pub id: String,
    pub title: String,
    pub status: StepStatus,
    pub attempts: u32,
}

/// A finished spec: a plan part whose steps are all accepted.
#[derive(Debug, PartialEq)]
pub struct SpecRow {
    /// The leader's name for it: `H2f`, `v80`.
    pub id: String,
    /// Its release, by the order specs started: `1.78.0` (specs.rs).
    pub version: String,
    /// Its oldest step's title.
    pub title: String,
    /// Its steps, oldest first.
    pub steps: Vec<StepRow>,
}

impl SpecRow {
    /// The orders its steps took after their first.
    pub fn retries(&self) -> u32 {
        self.steps
            .iter()
            .map(|step| step.attempts.saturating_sub(1))
            .sum()
    }
}

/// The finished specs, newest first by their latest step.
fn finished_specs(steps: &[Step], step_row: impl Fn(&Step) -> StepRow) -> Vec<SpecRow> {
    let versions = crate::specs::versions(steps);
    let mut specs: Vec<(String, usize, Vec<&Step>)> = Vec::new();
    for (index, step) in steps.iter().enumerate() {
        let id = crate::specs::spec_of(step);
        match specs.iter_mut().find(|(known, _, _)| *known == id) {
            Some((_, latest, members)) => {
                *latest = index;
                members.push(step);
            }
            None => specs.push((id, index, vec![step])),
        }
    }
    specs.retain(|(_, _, members)| {
        members
            .iter()
            .all(|step| step.status == StepStatus::Accepted)
    });
    specs.sort_by_key(|(_, latest, _)| std::cmp::Reverse(*latest));
    specs
        .into_iter()
        .map(|(id, _, members)| SpecRow {
            version: versions
                .iter()
                .find(|(spec, _)| *spec == id)
                .map(|(_, version)| version.clone())
                .unwrap_or_else(|| id.clone()),
            id,
            title: members[0].title.clone(),
            steps: members.into_iter().map(&step_row).collect(),
        })
        .collect()
}

/// One exact leader call, held until you approve or deny it.
#[derive(Clone, Debug, PartialEq)]
pub struct PermissionRow {
    pub id: String,
    pub tool: String,
    pub effect: Effect,
    /// What it asks for, for someone who does not know the team's tools.
    pub title: String,
    pub facts: Vec<String>,
    pub asked_at: Option<u64>,
    /// The call's arguments as compact JSON, exactly as it was asked.
    pub arguments: String,
}

#[derive(Debug, PartialEq)]
pub struct QueueRow {
    pub id: String,
    pub label: String,
}

/// What `group`'s agents start with on each account when the user picked
/// nothing: each of the group's roles that runs there (its own program, or a
/// fallback or alternative) brings its model, the floor's rule applied, and a
/// role that names none its program's own (`devws agent default-models`). An
/// account no role runs on shows what one would: the floor's model, or its
/// program's own.
fn default_models(
    devws: &dyn Devws,
    roles: &Roles,
    switches: &[AccountSwitch],
) -> Result<BTreeMap<Group, BTreeMap<String, Vec<String>>>> {
    // Informational: a program whose default cannot be read shows none.
    let program = devws.default_models().unwrap_or_default();
    let mut groups = BTreeMap::new();
    for group in crate::accounts::GROUPS {
        let mut accounts = BTreeMap::new();
        // A program on its own switches has its model chosen there (its own
        // row).
        for switch in switches
            .iter()
            .filter(|switch| !switch.kind.provider().own_switches())
        {
            let mut models: Vec<String> = Vec::new();
            for role in roles.all().iter().filter(|role| role.group == group) {
                let Some(kind) = crate::providers::Kind::parse(&role.agent)
                    .or_else(|| devws.agent_kind(&role.agent).ok())
                else {
                    continue;
                };
                for candidate in role.worker_candidates(kind) {
                    if candidate.agent != switch.name {
                        continue;
                    }
                    if let Some(model) = candidate
                        .model
                        .or_else(|| program.get(&switch.name).cloned())
                        && !models.contains(&model)
                    {
                        models.push(model);
                    }
                }
            }
            if models.is_empty() {
                // A floor agent there would still run the floor's model.
                models.extend(match group {
                    Group::Floor => crate::roles::floor_model(switch.kind, None),
                    _ => program.get(&switch.name).cloned(),
                });
            }
            accounts.insert(switch.name.clone(), models);
        }
        groups.insert(group, accounts);
    }
    Ok(groups)
}

fn program(role: &Role) -> String {
    let mut parts = vec![role.agent.clone()];
    parts.extend(role.model.clone());
    parts.extend(role.effort.clone());
    parts.join(" · ")
}

impl Board {
    pub fn build(task: &Task, devws: &dyn Devws, roles: &Roles, usage: TeamUsage) -> Result<Self> {
        let config = task.config()?;
        let state = task.state()?;
        let opencode = crate::opencode::OpencodeSettings::load(&crate::home::Home::from_env()?)?;
        let step_title = |id: &str| {
            let row_title = state
                .steps
                .iter()
                .find(|step| step.id == id)
                .map_or_else(|| id.to_string(), |step| format!("{id} {}", step.title));
            // A helper or a test item names the item it works for.
            match crate::board_plan::serves(&state, id) {
                Some((item, item_title)) => format!("{row_title} · for {item}: {item_title}"),
                None => row_title,
            }
        };

        let mut rows: Vec<RoleRow> = roles
            .all()
            .iter()
            .map(|role| {
                let fallback = role.on_fallback();
                let effective = if role.name == "leader"
                    && fallback.as_ref().is_some_and(|fallback| {
                        state.leader_agent.as_deref() == Some(fallback.agent.as_str())
                    }) {
                    fallback.as_ref().unwrap_or(role)
                } else {
                    role
                };
                RoleRow {
                    name: role.name.clone(),
                    group: role.group,
                    permissions: format!(
                        "{} · {} · {}",
                        if role.writes {
                            "order-scoped write"
                        } else {
                            "read-only"
                        },
                        crate::providers::sandbox_label(effective),
                        crate::providers::approvals_label(effective),
                    ),
                    // A leader on its fallback (leader.rs) shows the program it
                    // runs now.
                    program: match role.on_fallback() {
                        Some(fallback)
                            if state.leader_agent.as_deref() == Some(fallback.agent.as_str())
                                && fallback.agent != role.agent =>
                        {
                            format!("{} · fallback", program(&fallback))
                        }
                        _ => program(role),
                    },
                    description: role.description.clone(),
                    agents: Vec::new(),
                }
            })
            .collect();
        let mut working = 0;
        // An agent is reserved in the state before its pane opens: until then
        // it has no pane to ask about, and devws refuses an empty pane id.
        let starting = |agent: &crate::state::Agent| agent.pane.is_empty();
        // Every agent's pane in one devws call.
        let asked: Vec<String> = state
            .agents
            .iter()
            .filter(|agent| agent.live && !agent.lost && !agent.paired && !starting(agent))
            .map(|agent| agent.pane.clone())
            .collect();
        let mut pane_states = devws.pane_states(&asked)?.into_iter();
        for agent in state.agents.iter().filter(|agent| agent.live) {
            let pane_state = if agent.lost {
                PaneState::Gone
            } else if agent.paired {
                // No panel: the leader works through it with the user.
                PaneState::Working
            } else if starting(agent) {
                PaneState::Waiting
            } else {
                pane_states.next().context("a pane's state is missing")?
            };
            if pane_state == PaneState::Working {
                working += 1;
            }
            let next = state
                .queue
                .iter()
                .filter(|message| message.to == agent.id)
                .filter_map(|message| message.order.as_deref())
                .filter_map(|order_id| state.orders.iter().find(|order| order.id == order_id))
                .map(|order| step_title(&order.step))
                .collect();
            // An agent's orders by step: the steps it got accepted, and every
            // order after its first on a step a retry.
            let mut steps_given: BTreeMap<&str, u32> = BTreeMap::new();
            for order in state.orders.iter().filter(|order| order.agent == agent.id) {
                *steps_given.entry(order.step.as_str()).or_default() += 1;
            }
            let accepted = steps_given
                .keys()
                .filter(|step| {
                    state
                        .steps
                        .iter()
                        .any(|known| known.id == **step && known.status == StepStatus::Accepted)
                })
                .count() as u32;
            let retries = steps_given.values().map(|orders| orders - 1).sum();
            // What it was started on: the launch's pick (a fallback, a
            // group's model), else its role's when it runs the role's program.
            let launched = state
                .worker_launches
                .get(&agent.id)
                .and_then(|launch| launch.selected.as_ref());
            let program = match launched {
                Some(chosen) => {
                    let mut parts = vec![agent.agent.clone()];
                    parts.extend(chosen.model.clone());
                    parts.extend(chosen.effort.clone());
                    parts.join(" · ")
                }
                None => match roles.get(&agent.role) {
                    Some(role) if role.agent == agent.agent => program(role),
                    _ => agent.agent.clone(),
                },
            };
            let row = AgentRow {
                program,
                usage: usage.by_agent.get(&agent.id).copied(),
                accepted,
                retries,
                number: None,
                id: agent.id.clone(),
                pane: agent.pane.clone(),
                lane: agent.place(),
                state: pane_state,
                now: state
                    .open_order_of(&agent.id)
                    .filter(|order| order.delivered)
                    .map(|order| step_title(&order.step)),
                next,
            };
            // A role removed after its agent started still shows, as itself.
            if let Some(role) = rows.iter_mut().find(|role| role.name == agent.role) {
                role.agents.push(row);
            } else {
                rows.push(RoleRow {
                    name: agent.role.clone(),
                    group: agent.group(),
                    permissions: if agent.writes {
                        "order-scoped write · recorded role settings"
                    } else {
                        "read-only · recorded role settings"
                    }
                    .to_string(),
                    program: agent.agent.clone(),
                    description: None,
                    agents: vec![row],
                });
            }
        }

        rows.sort_by(|a, b| (a.group, &a.name).cmp(&(b.group, &b.name)));
        for (number, agent) in rows
            .iter_mut()
            .flat_map(|row| row.agents.iter_mut())
            .filter(|agent| agent.state != PaneState::Gone)
            .take(9)
            .enumerate()
        {
            agent.number = Some(number as u8 + 1);
        }

        let accounts: BTreeSet<_> = state
            .agents
            .iter()
            .filter(|agent| agent.live)
            .map(|agent| agent.agent.clone())
            .chain(
                state
                    .leader_agent
                    .clone()
                    .or_else(|| roles.get("leader").map(|role| role.agent.clone())),
            )
            .collect();
        let leader_account = state
            .leader_agent
            .clone()
            .or_else(|| roles.get("leader").map(|role| role.agent.clone()));
        let registered = devws.accounts()?;
        // Every account's limits at once: Codex's alone can take seconds.
        let mut names: Vec<String> = accounts.iter().cloned().collect();
        for (name, _) in &registered {
            if !names.contains(name) {
                names.push(name.clone());
            }
        }
        let limits: std::collections::BTreeMap<String, crate::devws::Limits> = names
            .iter()
            .cloned()
            .zip(devws.limits_of(&names)?)
            .collect();
        let mut account_rows = Vec::new();
        for name in accounts {
            let used = limits[&name];
            // Informational, as usage: an unreadable credit never stops the board.
            let credit = devws.credit(&name).ok().flatten();
            account_rows.push(Account {
                name,
                five_hour: used.five_hour,
                week: used.week,
                credit,
            });
        }
        let mut switches = Vec::new();
        for (name, kind) in registered {
            let used = limits[&name];
            switches.push(AccountSwitch {
                enabled: crate::accounts::is_enabled(&state, &name),
                leader_on: leader_account.as_deref() == Some(name.as_str()),
                leader: crate::accounts::is_group_switch_on(&state, &name, Group::Cto),
                senior: crate::accounts::is_group_switch_on(&state, &name, Group::Senior),
                floor: crate::accounts::is_group_switch_on(&state, &name, Group::Floor),
                can_lead: crate::leader::may_lead(kind, state.workflow, state.codex_team),
                kind,
                five_hour: used.five_hour,
                week: used.week,
                name,
            });
        }

        let default_models = default_models(devws, roles, &switches)?;

        let done: Vec<StepRow> = state
            .steps
            .iter()
            .rev()
            .filter(|step| step.status == StepStatus::Accepted)
            .map(step_row)
            .collect();
        let done_specs = if state.workflow == crate::execution::Workflow::Reviewed {
            let mut milestones = Vec::new();
            let ready = crate::milestones::ready_ones(task, &state)?;
            for (id, milestone) in &state.application.milestones {
                if ready.contains(id) {
                    milestones.push(SpecRow {
                        id: id.clone(),
                        version: milestone.version.clone(),
                        title: format!("Milestone ready: {}", milestone.title),
                        steps: state
                            .steps
                            .iter()
                            .filter(|step| milestone.required.contains(&step.id))
                            .map(step_row)
                            .collect(),
                    });
                }
            }
            milestones
        } else {
            finished_specs(&state.steps, step_row)
        };
        let queue = state
            .queue
            .iter()
            .filter(|message| message.to != LEADER)
            .filter_map(|message| {
                let order = state
                    .orders
                    .iter()
                    .find(|order| Some(&order.id) == message.order.as_ref())?;
                Some(QueueRow {
                    id: order.id.clone(),
                    label: format!("{}  for {}", step_title(&order.step), message.to),
                })
            })
            .collect();

        let plan = if !task.dir().join("plan.md").is_file() {
            "No plan yet."
        } else if state.approved {
            "Plan approved."
        } else {
            "Plan written; it waits for your approval."
        };
        let mut summary = vec![plan.to_string()];
        if working > 0 {
            summary.push(format!("{working} working."));
        }
        if !state.steps.is_empty() {
            summary.push(format!(
                "{} of {} steps accepted.",
                done.len(),
                state.steps.len()
            ));
        }
        let for_leader = state
            .queue
            .iter()
            .filter(|message| message.to == LEADER)
            .count();
        if for_leader > 0 {
            summary.push(format!("{for_leader} to tell the leader."));
        }
        let questions: Vec<String> = state
            .questions
            .iter()
            .filter(|question| question.answer.is_none())
            .map(|question| {
                format!(
                    "{} {} → {}: {}",
                    question.id, question.from, question.to, question.text
                )
            })
            .collect();
        if !questions.is_empty() {
            summary.push(format!("{} open questions.", questions.len()));
        }
        if state.paused {
            summary.push("Paused.".to_string());
        }

        let log = task.log_lines()?;
        let skills = order_skills(&log);
        let mut details = BTreeMap::new();
        if state.workflow == crate::execution::Workflow::Reviewed {
            details.insert(
                "workflow".into(),
                serde_json::to_string_pretty(&crate::workflow::status(task)?)?,
            );
            summary.push(format!(
                "{} pending independent reviews.",
                state
                    .reviews
                    .iter()
                    .filter(|review| crate::reviews::is_open(&state, review))
                    .count()
            ));
        }
        for agent in state.agents.iter().filter(|agent| agent.live) {
            let order = state.open_order_of(&agent.id);
            let mut text = format!(
                "{}\nRole: {}\nRepository: {}\nLane: {}\nReady: {}",
                agent.id,
                agent.role,
                agent.repo,
                agent.place().as_deref().unwrap_or("—"),
                agent.ready
            );
            if let Some(order) = order {
                text.push_str(&format!(
                    "\nOrder: {} · {}\nDelivered: {} · Stalled: {}\n\n{}",
                    order.id,
                    step_title(&order.step),
                    order.delivered,
                    order.stalled,
                    order.text
                ));
            }
            details.insert(format!("agent:{}", agent.id), text);
        }
        for order in &state.orders {
            details.insert(
                format!("queue:{}", order.id),
                format!(
                    "Order {} → {}\n{}\nDelivered: {} · Stalled: {}\n\n{}",
                    order.id,
                    order.agent,
                    step_title(&order.step),
                    order.delivered,
                    order.stalled,
                    order.text
                ),
            );
        }
        for step in &state.steps {
            let mut text = format!(
                "{} {}\nStatus: {:?} · Orders: {}\n{}",
                step.id,
                step.title,
                step.status,
                step.attempts,
                tries_line(&state, &step.id, config.max_attempts)
            );
            if let Some(line) = skills_line(
                &skills,
                state
                    .orders
                    .iter()
                    .filter(|order| order.step == step.id)
                    .map(|order| order.id.as_str()),
            ) {
                text.push_str(&format!("\n{line}"));
            }
            for order in state.orders.iter().filter(|order| order.step == step.id) {
                text.push_str(&format!(
                    "\n\nOrder {} → {} · {:?}\nDelivered: {} · Stalled: {}\n{}",
                    order.id, order.agent, order.status, order.delivered, order.stalled, order.text
                ));
            }
            details.insert(format!("step:{}", step.id), text);
        }
        let leader_program = rows
            .iter()
            .find(|row| row.group == Group::Cto)
            .map(|row| row.program.clone())
            .unwrap_or_else(|| "unknown".into());
        let leader = match &state.leader_switch {
            Some(reason) => format!("{leader_program} · handover pending: {reason}"),
            None => leader_program,
        };
        let mut leader_permissions = rows
            .iter()
            .find(|row| row.name == "leader")
            .map(|row| row.permissions.clone())
            .unwrap_or_else(|| "unknown".into());
        if state.workflow == crate::execution::Workflow::Reviewed {
            leader_permissions="MCP-only coordinator; project tools are autonomous, external/destructive actions require exact user approval".into();
        }
        let leader_fallback = roles.get("leader").and_then(|role| {
            let fallback = role.on_fallback()?;
            let active = state.leader_agent.as_deref() == Some(fallback.agent.as_str())
                && fallback.agent != role.agent;
            let mark = if active { "active" } else { "standby" };
            Some(format!("{} · {mark}", program(&fallback)))
        });
        let permissions = pending_permissions(&state);
        let leader_pane = devws.pane_with_role(&config.workspace, "agent")?;
        let leader_state = match &leader_pane {
            Some(pane) => Some(devws.pane_state(pane)?),
            None => None,
        };
        let (leader_review, stale_review) =
            split_reviews(&state.steps, leader_state, crate::log::now());
        Ok(Self {
            phase: if state.paused {
                "Paused"
            } else if state.approved {
                "Approved"
            } else if task.dir().join("plan.md").is_file() {
                "Awaiting approval"
            } else {
                "Planning"
            }
            .into(),
            leader,
            leader_pane,
            leader_state,
            leader_usage: usage.by_agent.get(LEADER_NAME).copied(),
            leader_permissions,
            leader_fallback,
            approved: state.approved,
            paused: state.paused,
            permissions,
            progress: Progress::of(&state),
            steps: state.steps.iter().map(step_row).collect(),
            step_tries: state
                .steps
                .iter()
                .filter(|step| !matches!(step.status, StepStatus::Accepted | StepStatus::Closed))
                .map(|step| {
                    (
                        step.id.clone(),
                        (
                            crate::failures::work_failures(&state, &step.id),
                            crate::orders::attempt_limit(&state, &step.id, config.max_attempts),
                        ),
                    )
                })
                .collect(),
            step_next: state
                .steps
                .iter()
                .filter(|step| !matches!(step.status, StepStatus::Accepted | StepStatus::Closed))
                .map(|step| {
                    let paired = state.orders.iter().any(|order| {
                        order.step == step.id
                            && state
                                .agent(&order.agent)
                                .is_some_and(|agent| agent.live && agent.paired)
                    });
                    let next = if paired {
                        "pairing"
                    } else {
                        crate::failures::next_worker(&state, &step.id, config.max_attempts)
                    };
                    (step.id.clone(), next)
                })
                .filter(|(_, next)| *next != "floor")
                .collect(),
            plan: crate::board_plan::parts_with_reports(&state, &log),
            preview: state.preview.as_ref().map(preview_line),
            approval: approval(&state),
            references: references_rows(task, &state),
            references_page: references_page(task),
            given_references: state.user_references.len(),
            previews: previews_rows(task, &state),
            details,
            task: config.id,
            branch: config.branch,
            summary: summary.join(" "),
            accounts: account_rows,
            switches,
            host_busy: crate::host_load::busy_now(&config.host),
            slices: crate::slices::cards(&state),
            reviewed: state.workflow == crate::execution::Workflow::Reviewed,
            codex_team: state.codex_team,
            leader_approves: state.leader_approves,
            approvals: crate::approvals::to_check(&state)
                .into_iter()
                .cloned()
                .collect(),
            opencode,
            group_models: state.group_models.clone(),
            default_models,
            roles: rows,
            questions,
            leader_question: leader_question(&log, state.leader_wait),
            leader_review,
            stale_review,
            queue,
            done,
            done_specs,
            team_history: usage.history.clone(),
            usage: usage.by_role,
        })
    }
}

fn step_row(step: &crate::state::Step) -> StepRow {
    StepRow {
        id: step.id.clone(),
        title: step.title.clone(),
        status: step.status,
        attempts: step.attempts,
    }
}

/// A step's tries in words: what failed of what is allowed, and the
/// factory floor's and the expert's share once an expert is involved.
fn tries_line(state: &crate::state::State, step: &str, max_attempts: u32) -> String {
    let failed = crate::failures::work_failures(state, step);
    let allowed = crate::orders::attempt_limit(state, step, max_attempts);
    let mut line = format!(
        "Tries: {failed} failed of {allowed} allowed (stale checks, resets and the environment do not count)"
    );
    let next = crate::failures::next_worker(state, step, max_attempts);
    if next != "floor" {
        line.push_str(&format!(
            "\nFactory floor: {} failed of {} · Expert: {} failed (it has the rest)",
            crate::failures::floor_failures(state, step),
            crate::failures::FLOOR_TRIES,
            crate::failures::expert_failures(state, step)
        ));
    }
    if next == crate::failures::PAIR {
        line.push_str(
            "\nEvery try is used: you pair with the leader. It shows you what was tried, you agree on a fix, it edits while you watch in its pane",
        );
    }
    line.push_str("\n+ on the step gives it one more try");
    line
}

/// The leader's latest escalation while it waits on the user, but not a
/// permission request: those have rows of their own.
/// The skills offered to each order and those its agent read, from the
/// log's skill lines (skills.rs, the leader's send_order).
#[derive(Debug, Default, PartialEq)]
pub struct OrderSkills {
    pub offered: Vec<String>,
    pub read: Vec<String>,
}

fn order_skills(log_lines: &[String]) -> BTreeMap<String, OrderSkills> {
    let mut by_order: BTreeMap<String, OrderSkills> = BTreeMap::new();
    for line in log_lines {
        let Ok(entry) = serde_json::from_str::<crate::log::Entry>(line) else {
            continue;
        };
        if entry.kind != crate::log::Kind::Skill {
            continue;
        }
        if let Some((order, names)) = entry
            .text
            .strip_prefix("skills offered to ")
            .and_then(|rest| rest.split_once(": "))
        {
            by_order.entry(order.into()).or_default().offered =
                names.split(", ").map(String::from).collect();
        } else if let Some((name, order)) = entry
            .text
            .split_once(" read skill ")
            .and_then(|(_, rest)| rest.split_once(" for "))
        {
            let read = &mut by_order.entry(order.into()).or_default().read;
            if !read.iter().any(|known| known == name) {
                read.push(name.into());
            }
        }
    }
    by_order
}

/// `Skills: offered a, b · read a` for a step's orders; None without any.
fn skills_line<'a>(
    skills: &BTreeMap<String, OrderSkills>,
    orders: impl Iterator<Item = &'a str>,
) -> Option<String> {
    let mut offered: Vec<&str> = Vec::new();
    let mut read: Vec<&str> = Vec::new();
    for order in orders {
        if let Some(found) = skills.get(order) {
            for name in &found.offered {
                if !offered.contains(&name.as_str()) {
                    offered.push(name);
                }
            }
            for name in &found.read {
                if !read.contains(&name.as_str()) {
                    read.push(name);
                }
            }
        }
    }
    if offered.is_empty() && read.is_empty() {
        return None;
    }
    let listed = |names: &[&str]| {
        if names.is_empty() {
            "none".to_string()
        } else {
            names.join(", ")
        }
    };
    Some(format!(
        "Skills: offered {} · read {}",
        listed(&offered),
        listed(&read)
    ))
}

fn leader_question(log_lines: &[String], wait: LeaderWait) -> Option<String> {
    leader_question_entry(log_lines, wait).map(|entry| entry.text)
}

/// The leader's open question to the user, as it was logged (when, and its
/// words); `None` when it waits for nothing.
pub(crate) fn leader_question_entry(
    log_lines: &[String],
    wait: LeaderWait,
) -> Option<crate::log::Entry> {
    if wait == LeaderWait::No {
        return None;
    }
    log_lines
        .iter()
        .rev()
        .filter_map(|line| serde_json::from_str::<crate::log::Entry>(line).ok())
        .filter(|entry| entry.kind == Kind::Escalate && entry.agent.as_deref() == Some(LEADER))
        .find(|entry| !is_permission_request(&entry.text))
}

/// The leader's calls waiting for your permission.
pub(crate) fn pending_permissions(state: &crate::state::State) -> Vec<PermissionRow> {
    state
        .permissions
        .iter()
        .filter(|request| request.status == PermissionStatus::Pending)
        .map(|request| {
            let said = crate::permission_text::explain(
                &request.tool,
                &request.arguments,
                state.runner.as_ref(),
            );
            PermissionRow {
                id: request.id.clone(),
                tool: request.tool.clone(),
                effect: request.effect,
                title: said.title,
                facts: said.facts,
                asked_at: request.asked_at,
                arguments: request.arguments.to_string(),
            }
        })
        .collect()
}

/// `Permission p148 requested for …`, as `mcp.rs` logs a permission request.
fn is_permission_request(text: &str) -> bool {
    text.strip_prefix("Permission p")
        .is_some_and(|rest| rest.contains(" requested for "))
}

/// The steps waiting for the leader, split into those it is on and those it
/// left: waiting past `STALE_REVIEW_SECS` (or since an unknown time) while
/// the leader is not working.
fn split_reviews(
    steps: &[crate::state::Step],
    leader_state: Option<PaneState>,
    now: u64,
) -> (Vec<StepRow>, Vec<StaleReview>) {
    let leader_working = leader_state == Some(PaneState::Working);
    let mut leader_review = Vec::new();
    let mut stale_review = Vec::new();
    for step in steps.iter().filter(|step| step.status.waits_for_leader()) {
        let waiting = step.review_since.map(|since| now.saturating_sub(since));
        let left = waiting.is_none_or(|seconds| seconds > STALE_REVIEW_SECS);
        if left && !leader_working {
            stale_review.push(StaleReview {
                step: step_row(step),
                waiting,
            });
        } else {
            leader_review.push(step_row(step));
        }
    }
    (leader_review, stale_review)
}

#[cfg(test)]
pub(crate) mod tests {
    #[test]
    fn a_steps_details_name_the_skills_offered_and_read() {
        let entry = |text: &str| {
            serde_json::to_string(&crate::log::Entry::new(
                crate::log::Kind::Skill,
                Some("hammer-1"),
                None,
                text,
            ))
            .unwrap()
        };
        let log = vec![
            entry("skills offered to o3: firmware, acceptance-tests"),
            entry("hammer-1 read skill firmware for o3"),
            entry("hammer-1 read skill firmware for o3"),
            entry("skills offered to o9: docs"),
            "not json".to_string(),
        ];
        let skills = order_skills(&log);
        assert_eq!(
            skills_line(&skills, ["o3"].into_iter()).as_deref(),
            Some("Skills: offered firmware, acceptance-tests · read firmware")
        );
        assert_eq!(
            skills_line(&skills, ["o9"].into_iter()).as_deref(),
            Some("Skills: offered docs · read none")
        );
        assert_eq!(skills_line(&skills, ["o1"].into_iter()), None);
    }

    use super::*;
    use crate::devws::Limits;
    use crate::devws::fake::FakeDevws;
    use crate::home::Home;
    use crate::providers::Kind as Program;
    use crate::start::start_task;
    use crate::team::Team;
    use std::fs;
    use tempfile::TempDir;

    #[test]
    fn a_reviewed_task_counts_baseline_items_and_its_helper_steps_apart() {
        let step = |id: &str, status| Step {
            id: id.into(),
            title: id.into(),
            status,
            attempts: 1,
            spec: None,
            review_since: None,
        };
        let mut state = crate::state::State {
            application: crate::execution::tests::baseline(),
            steps: vec![
                step("S01-B01", StepStatus::Accepted),
                step("S01-B01-plan", StepStatus::Accepted),
                step("preflight", StepStatus::Blocked),
            ],
            ..Default::default()
        };
        state.workflow = crate::execution::Workflow::Reviewed;
        let items = state.application.items.len() as u32;
        assert_eq!(
            Progress::of(&state),
            Progress {
                done: 1,
                total: items,
                helpers: 2
            }
        );
        state.workflow = crate::execution::Workflow::Legacy;
        assert_eq!(
            Progress::of(&state),
            Progress {
                done: 2,
                total: 3,
                helpers: 0
            }
        );
    }

    /// A started task on a repo, with a claude agent that has 40% of its five
    /// hours used.
    pub(crate) fn started(dir: &TempDir) -> (Home, FakeDevws, Task, tempfile::TempDir) {
        let home = Home::at(dir.path().join("home"));
        let repo = crate::checks::tests::repo();
        crate::checks::tests::run(repo.path(), &["checkout", "-q", "-b", "feat/x"]);
        let devws = FakeDevws::new(&dir.path().join("w"))
            .with_kind("claude", Program::Claude)
            .with_limits(
                "claude",
                Limits {
                    five_hour: Some(40),
                    week: None,
                },
            );
        start_task(&home, &devws, repo.path(), "d", None).unwrap();
        let task = Task::open(&home, "feat-x").unwrap();
        (home, devws, task, repo)
    }

    #[test]
    fn every_role_is_listed_and_a_running_agent_shows_under_its_role() {
        let dir = TempDir::new().unwrap();
        fs::create_dir_all(dir.path().join("home/roles")).unwrap();
        fs::write(
            dir.path().join("home/roles/tester.md"),
            "+++\nagent = \"codex\"\ndescription = \"Runs the tests\"\n+++\nTest it.\n",
        )
        .unwrap();
        let (home, devws, task, _repo) = started(&dir);
        let team = Team {
            task: &task,
            home: &home,
            devws: &devws,
        };
        let planner = team.spawn_agent("planner", None).unwrap();
        devws.set_state(&planner.pane, PaneState::Working);

        let roles = Roles::load(&home, None).unwrap();
        let board = Board::build(&task, &devws, &roles, TeamUsage::default()).unwrap();
        let names: Vec<_> = board.roles.iter().map(|role| role.name.as_str()).collect();
        assert_eq!(
            names,
            ["leader", "designer", "planner", "tester", "executor"],
            "by group: the built-in designer is a senior"
        );
        let tester = &board.roles[3];
        assert_eq!(tester.program, "codex");
        assert_eq!(tester.permissions, "read-only · read-only · on-request");
        assert_eq!(tester.description.as_deref(), Some("Runs the tests"));
        assert!(tester.agents.is_empty());
        let running = &board.roles[2].agents[0];
        assert_eq!(running.number, Some(1), "the first agent is key 1");
        assert_eq!(
            (running.id.as_str(), running.state),
            ("planner-1", PaneState::Working)
        );
        assert_eq!(
            board.accounts,
            [Account {
                name: "claude".into(),
                five_hour: Some(40),
                week: None,
                credit: None
            }]
        );
        assert_eq!(board.summary, "No plan yet. 1 working.");
        assert_eq!(
            running.program, board.roles[2].program,
            "without a launch record, its role's program"
        );

        // Started on another program than its role's (a fallback, a group's
        // model): the agent shows what it runs, the role what it is set to.
        let role = roles.get("planner").unwrap().clone();
        task.transaction(|tx| {
            let mut launch = crate::worker::LaunchState::new(
                &role,
                Program::Claude,
                &crate::opencode::OpencodeSettings::default(),
            );
            launch.selected = Some(crate::roles::Fallback {
                agent: "claude".into(),
                model: Some("sonnet".into()),
                effort: Some("high".into()),
                approvals: None,
                sandbox: None,
            });
            tx.state.worker_launches.insert("planner-1".into(), launch);
            Ok(())
        })
        .unwrap();
        let board = Board::build(&task, &devws, &roles, TeamUsage::default()).unwrap();
        assert_eq!(board.roles[2].agents[0].program, "claude · sonnet · high");
    }

    #[test]
    fn an_agent_reserved_before_its_pane_opens_does_not_stop_the_board() {
        let dir = TempDir::new().unwrap();
        let (home, devws, task, _repo) = started(&dir);
        task.transaction(|tx| {
            tx.state.agents.push(
                serde_json::from_value(serde_json::json!({
                    "id": "planner-1", "role": "planner", "agent": "claude",
                    "repo": "x", "session": "", "pane": "", "writes": false,
                    "live": true, "unavailable": false, "ready": false, "lost": false
                }))
                .unwrap(),
            );
            Ok(())
        })
        .unwrap();
        let roles = Roles::load(&home, None).unwrap();

        let board = Board::build(&task, &devws, &roles, TeamUsage::default()).unwrap();

        let planner = board
            .roles
            .iter()
            .flat_map(|role| &role.agents)
            .find(|agent| agent.id == "planner-1")
            .expect("the starting agent is listed");
        assert_eq!(planner.state, PaneState::Waiting);
    }

    #[test]
    fn each_group_s_default_model_on_an_account_is_its_roles_or_the_program_s() {
        let dir = TempDir::new().unwrap();
        let (home, devws, task, _repo) = started(&dir);
        let devws = devws
            .with_kind("codex", Program::Codex)
            .with_kind("claude_work", Program::Claude)
            .with_default_model("claude", "opus")
            .with_default_model("claude_work", "opus")
            .with_default_model("codex", "gpt-6.2-sol");
        let roles = Roles::load(&home, None).unwrap();
        let board = Board::build(&task, &devws, &roles, TeamUsage::default()).unwrap();
        let defaults = |group: Group, account: &str| board.default_models[&group][account].clone();
        assert_eq!(
            defaults(Group::Senior, "claude"),
            ["claude-opus-5-6", "opus"],
            "the built-in designer names Opus 5.6; the planner names none: Claude's own"
        );
        assert_eq!(
            defaults(Group::Senior, "codex"),
            ["gpt-6.1-sol"],
            "the planner's fallback names one"
        );
        assert_eq!(
            defaults(Group::Floor, "claude"),
            [crate::providers::FLOOR_CLAUDE_MODEL],
            "the floor's rule"
        );
        assert_eq!(
            defaults(Group::Floor, "codex"),
            [crate::providers::FLOOR_CODEX_MODEL]
        );
        assert_eq!(
            defaults(Group::Senior, "claude_work"),
            ["opus"],
            "no role runs there: its program's own"
        );
        assert_eq!(
            defaults(Group::Floor, "claude_work"),
            [crate::providers::FLOOR_CLAUDE_MODEL],
            "no role runs there: the floor's would"
        );
    }

    #[test]
    fn each_agent_shows_what_it_used_got_accepted_and_retried() {
        let dir = TempDir::new().unwrap();
        let (home, devws, task, _repo) = started(&dir);
        let team = Team {
            task: &task,
            home: &home,
            devws: &devws,
        };
        team.spawn_agent("planner", None).unwrap();
        let order = |id: &str, step: &str| crate::state::Order {
            read: Vec::new(),
            targets: Vec::new(),
            id: id.into(),
            step: step.into(),
            agent: "planner-1".into(),
            text: String::new(),
            allowed: vec![],
            forbidden: vec![],
            check: None,
            base: String::new(),
            status: crate::state::OrderStatus::Closed,
            delivered: true,
            stalled: false,
            plan: None,
        };
        task.transaction(|tx| {
            for (id, status, attempts) in [
                ("s1", StepStatus::Accepted, 1),
                ("s2", StepStatus::Accepted, 3),
                ("s3", StepStatus::Ordered, 1),
            ] {
                tx.state.steps.push(crate::state::Step {
                    id: id.into(),
                    title: format!("title {id}"),
                    status,
                    attempts,
                    spec: None,
                    review_since: None,
                });
            }
            tx.state.orders.extend([
                order("o1", "s1"),
                order("o2", "s2"),
                order("o3", "s2"),
                order("o4", "s2"),
                order("o5", "s3"),
            ]);
            Ok(())
        })
        .unwrap();
        let used = |input| Usage {
            input,
            output: 1,
            cache: 0,
            cost: 0.5,
            unpriced: false,
        };
        let mut usage = TeamUsage::default();
        usage.by_agent.insert("planner-1".into(), used(700));
        usage.by_agent.insert(LEADER_NAME.into(), used(9000));
        let roles = Roles::load(&home, None).unwrap();
        let board = Board::build(&task, &devws, &roles, usage).unwrap();
        let planner = &board
            .roles
            .iter()
            .find(|role| role.name == "planner")
            .unwrap()
            .agents[0];
        assert_eq!(planner.usage.map(|usage| usage.input), Some(700));
        assert_eq!(planner.accepted, 2, "s1 and s2 are accepted");
        assert_eq!(planner.retries, 2, "s2 took three orders");
        assert_eq!(board.leader_usage.map(|usage| usage.input), Some(9000));
    }

    fn waiting(id: &str, status: StepStatus, since: Option<u64>) -> crate::state::Step {
        crate::state::Step {
            id: id.into(),
            title: format!("title {id}"),
            status,
            attempts: 1,
            review_since: since,
            spec: None,
        }
    }

    #[test]
    fn the_leader_question_is_its_latest_escalation_but_a_permission() {
        let line = |kind: &str, agent: &str, text: &str| {
            serde_json::json!({"at": 1, "kind": kind, "agent": agent, "text": text}).to_string()
        };
        let lines = vec![
            line("escalate", "leader", "old question"),
            line("escalate", "leader", "Which runner, A or B?"),
            line("report", "hammer-1", "done"),
            line(
                "escalate",
                "leader",
                "Permission p148 requested for application_workflow (external)",
            ),
            "not json".to_string(),
        ];
        assert_eq!(
            leader_question(&lines, LeaderWait::Shown).as_deref(),
            Some("Which runner, A or B?")
        );
        assert_eq!(leader_question(&lines, LeaderWait::No), None, "answered");
        assert_eq!(
            leader_question(&lines[2..], LeaderWait::Asked),
            None,
            "only a permission"
        );
    }

    #[test]
    fn only_a_revision_that_is_yours_waits_on_the_board_with_its_changes() {
        let mut state = crate::state::State {
            application: crate::execution::tests::baseline(),
            ..Default::default()
        };
        state.application.revision = 6;
        state.application.approved_revision = Some(6);
        let mut proposal = state.application.clone();
        proposal.revision = 7;
        proposal.approved_revision = None;
        let milestone = proposal.milestones.keys().next().unwrap().clone();
        let mut item = proposal.items.values().next().unwrap().clone();
        item.title = "One more fix".into();
        proposal.items.insert("R10".into(), item);
        proposal
            .milestones
            .get_mut(&milestone)
            .unwrap()
            .required
            .push("R10".into());
        state.application_proposal = Some(proposal.clone());
        assert_eq!(
            approval(&state),
            None,
            "more work in a milestone is the leader's"
        );

        proposal.goal = "Another goal".into();
        state.application_proposal = Some(proposal.clone());
        let waiting = approval(&state).expect("a new goal is yours");
        assert_eq!(waiting.revision, 7);
        assert!(waiting.why.contains("changes the plan"), "{}", waiting.why);
        assert!(
            waiting
                .changes
                .contains(&"Changes the goal to: Another goal".to_string())
        );
        assert!(
            waiting
                .changes
                .iter()
                .any(|line| line.starts_with("Adds R10 "))
        );

        proposal.approved_revision = Some(7);
        state.application_proposal = Some(proposal);
        assert_eq!(approval(&state), None, "once approved it no longer waits");
    }

    #[test]
    fn a_review_the_idle_leader_left_behind_needs_you() {
        let now = 10_000;
        let steps = [
            waiting("fresh", StepStatus::Reported, Some(now - 60)),
            waiting(
                "old",
                StepStatus::Reported,
                Some(now - STALE_REVIEW_SECS - 1),
            ),
            waiting("unknown", StepStatus::Failed, None),
            waiting("work", StepStatus::Ordered, None),
            waiting("done", StepStatus::Accepted, None),
        ];
        let (leader, stale) = split_reviews(&steps, Some(PaneState::Done), now);
        let ids = |rows: Vec<&str>| rows.into_iter().map(str::to_string).collect::<Vec<_>>();
        assert_eq!(
            leader.iter().map(|row| row.id.clone()).collect::<Vec<_>>(),
            ids(vec!["fresh"])
        );
        assert_eq!(
            stale
                .iter()
                .map(|review| (review.step.id.clone(), review.waiting))
                .collect::<Vec<_>>(),
            [
                ("old".to_string(), Some(STALE_REVIEW_SECS + 1)),
                ("unknown".to_string(), None),
            ],
            "a step saved without a report time counts as long left"
        );
    }

    #[test]
    fn a_working_leader_keeps_its_reviews_however_old() {
        let steps = [waiting("old", StepStatus::Reported, Some(0))];
        let (leader, stale) = split_reviews(&steps, Some(PaneState::Working), 10_000);
        assert_eq!(leader.len(), 1);
        assert!(stale.is_empty());
    }

    #[test]
    fn steps_split_into_done_and_what_needs_the_leader() {
        let dir = TempDir::new().unwrap();
        let (home, devws, task, _repo) = started(&dir);
        task.transaction(|tx| {
            for (id, status) in [
                ("s1", StepStatus::Accepted),
                ("s2", StepStatus::Reported),
                ("s3", StepStatus::Accepted),
                ("s4", StepStatus::Ordered),
            ] {
                tx.state.steps.push(crate::state::Step {
                    id: id.into(),
                    title: format!("title {id}"),
                    status,
                    attempts: 1,
                    spec: None,
                    review_since: (status == StepStatus::Reported).then(crate::log::now),
                });
            }
            tx.state.say(LEADER, "x".into());
            tx.state.paused = true;
            Ok(())
        })
        .unwrap();
        let roles = Roles::load(&home, None).unwrap();
        let board = Board::build(&task, &devws, &roles, TeamUsage::default()).unwrap();
        let ids = |rows: &[StepRow]| rows.iter().map(|row| row.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(&board.done), ["s3", "s1"], "newest first");
        assert_eq!(
            ids(&board.leader_review),
            ["s2"],
            "the leader is reviewing it"
        );
        assert!(board.stale_review.is_empty());
        assert_eq!(
            board.summary,
            "No plan yet. 2 of 4 steps accepted. 1 to tell the leader. Paused."
        );
    }

    #[test]
    fn an_order_not_yet_typed_in_is_the_agents_next_and_in_the_queue() {
        let dir = TempDir::new().unwrap();
        let (home, devws, task, _repo) = started(&dir);
        let team = Team {
            task: &task,
            home: &home,
            devws: &devws,
        };
        let planner = team.spawn_agent("planner", None).unwrap();
        task.transaction(|tx| {
            tx.state.steps.push(crate::state::Step {
                id: "s1".into(),
                title: "add a file".into(),
                status: StepStatus::Ordered,
                attempts: 1,
                spec: None,
                review_since: None,
            });
            tx.state.orders.push(crate::state::Order {
                read: Vec::new(),
                targets: Vec::new(),
                id: "o1".into(),
                step: "s1".into(),
                agent: planner.id.clone(),
                text: "do it".into(),
                allowed: vec![],
                forbidden: vec![],
                check: None,
                base: "abc".into(),
                status: crate::state::OrderStatus::Open,
                delivered: false,
                stalled: false,
                plan: None,
            });
            let number = tx.state.next_number();
            tx.state.queue.push(crate::state::Message {
                response_probe: false,
                id: number,
                to: planner.id.clone(),
                text: "ORDER o1".into(),
                order: Some("o1".into()),
                route: Default::default(),
            });
            Ok(())
        })
        .unwrap();
        let roles = Roles::load(&home, None).unwrap();
        let board = Board::build(&task, &devws, &roles, TeamUsage::default()).unwrap();
        let row = &board
            .roles
            .iter()
            .find(|role| role.name == "planner")
            .unwrap()
            .agents[0];
        assert_eq!(row.now, None, "not told yet");
        assert_eq!(row.next, ["s1 add a file"]);
        assert_eq!(
            board.queue,
            [QueueRow {
                id: "o1".into(),
                label: "s1 add a file  for planner-1".into()
            }]
        );
        assert!(board.details["queue:o1"].contains("do it"));
        assert!(board.details["agent:planner-1"].contains("Delivered: false"));
        assert!(board.details["step:s1"].contains("Order o1"));
        assert!(
            board.details["step:s1"].contains("Tries: 0 failed of "),
            "{}",
            board.details["step:s1"]
        );
    }

    #[test]
    fn the_leader_shows_its_permissions_fallback_task_state_and_pending_calls() {
        let dir = TempDir::new().unwrap();
        let (home, devws, task, _repo) = started(&dir);
        let request = |id: &str, effect, status| crate::state::PermissionRequest {
            id: id.into(),
            tool: "spawn_agent".into(),
            arguments: serde_json::json!({"role": "executor"}),
            effect,
            status,
            asked_at: None,
        };
        let roles = Roles::load(&home, None).unwrap();
        let board = Board::build(&task, &devws, &roles, TeamUsage::default()).unwrap();
        assert!(board.permissions.is_empty(), "nothing pending yet");
        assert!(!board.approved && !board.paused);
        let fallback = board.leader_fallback.clone().unwrap();
        assert!(
            fallback.starts_with("codex") && fallback.ends_with("· standby"),
            "{fallback}"
        );

        task.transaction(|tx| {
            tx.state.approved = true;
            tx.state.paused = true;
            tx.state.leader_agent = Some("codex".into());
            tx.state.permissions.extend([
                request("p1", Effect::External, PermissionStatus::Consumed),
                request("p2", Effect::External, PermissionStatus::Pending),
                request("p3", Effect::Destructive, PermissionStatus::Denied),
            ]);
            Ok(())
        })
        .unwrap();
        let board = Board::build(&task, &devws, &roles, TeamUsage::default()).unwrap();
        assert!(board.approved && board.paused);
        assert!(
            board
                .leader_fallback
                .as_deref()
                .unwrap()
                .ends_with("· active"),
            "the leader runs on its fallback"
        );
        let leader_row = board.roles.iter().find(|row| row.name == "leader").unwrap();
        assert_eq!(board.leader_permissions, leader_row.permissions);
        assert_eq!(
            board.permissions,
            [PermissionRow {
                id: "p2".into(),
                tool: "spawn_agent".into(),
                effect: Effect::External,
                title: "Run spawn agent".into(),
                facts: vec![],
                asked_at: None,
                arguments: r#"{"role":"executor"}"#.into(),
            }],
            "only pending requests"
        );
    }

    #[test]
    fn done_shows_each_finished_spec_once_newest_first() {
        let step = |id: &str, status, attempts, spec: Option<&str>| Step {
            id: id.into(),
            title: format!("title {id}"),
            status,
            attempts,
            spec: spec.map(str::to_string),
            review_since: None,
        };
        let accepted = StepStatus::Accepted;
        let steps = [
            step("H2e.1", accepted, 1, None),
            step("H2f-execution", accepted, 1, None),
            step("H2f.1", accepted, 3, None),
            step("replay-contracts", accepted, 1, None),
            step("H2e.2", accepted, 2, None),
            step("H2g.1", StepStatus::Ordered, 1, None),
            step("H2g-execution", accepted, 1, None),
            step("pf", accepted, 1, Some("H2f")),
            step("s1", accepted, 1, None),
            step("RP-B3", accepted, 1, None),
            step("RP-B3-support", accepted, 2, None),
            step("general-observation-model", accepted, 1, None),
        ];
        let row = |step: &Step| StepRow {
            id: step.id.clone(),
            title: step.title.clone(),
            status: step.status,
            attempts: step.attempts,
        };
        let specs = finished_specs(&steps, row);
        let ids: Vec<_> = specs.iter().map(|spec| spec.id.as_str()).collect();
        let versions: Vec<_> = specs.iter().map(|spec| spec.version.as_str()).collect();
        assert_eq!(
            ids,
            [
                "general-observation-model",
                "RP-B3",
                "s1",
                "H2f",
                "H2e",
                "replay-contracts"
            ],
            "by their latest step; H2g still has a step at work"
        );
        let h2f = &specs[3];
        let members: Vec<_> = h2f.steps.iter().map(|step| step.id.as_str()).collect();
        assert_eq!(members, ["H2f-execution", "H2f.1", "pf"], "oldest first");
        assert_eq!(h2f.title, "title H2f-execution");
        assert_eq!(h2f.retries(), 2);
        assert_eq!(
            versions,
            ["1.7.0", "1.6.0", "1.5.0", "1.2.0", "1.1.0", "1.3.0"],
            "numbered by when each started, H2g (1.4.0) too"
        );
        assert_eq!(specs[1].steps.len(), 2, "RP-B3-support is RP-B3's");
        assert_eq!(specs[4].retries(), 1);
    }
}
