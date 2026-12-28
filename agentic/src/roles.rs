use crate::home::Home;
use crate::providers::Kind;
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

/// The leader and the designer are built in: every other role is the
/// user's own file. `roles/samples/` holds examples to copy.
const BUILTIN: [(&str, &str); 2] = [("leader", LEADER), ("designer", DESIGNER)];

/// The built-in designer: quick rounds of looks, straight to the user.
pub const DESIGNER: &str = include_str!("../roles/designer.md");

/// The built-in leader role.
pub const LEADER: &str = include_str!("../roles/leader.md");

/// The workflow part a role keeps in its prompt. Every other part, such as
/// `accounts`, is left out and read on demand with `guide`.
fn workflow_part(workflow: crate::execution::Workflow) -> &'static str {
    match workflow {
        crate::execution::Workflow::Reviewed => "reviewed",
        crate::execution::Workflow::Legacy => "legacy",
    }
}

fn part_start(line: &str) -> Option<&str> {
    line.trim()
        .strip_prefix("<!-- part:")
        .and_then(|rest| rest.strip_suffix("-->"))
        .map(str::trim)
}

fn is_part_end(line: &str) -> bool {
    line.trim() == "<!-- /part -->"
}

/// A role's text as its prompt for a task on `workflow`: what is outside any
/// part, plus that workflow's part. A role with no parts is unchanged.
pub fn for_workflow(instructions: &str, workflow: crate::execution::Workflow) -> String {
    let keep = workflow_part(workflow);
    let mut current: Option<&str> = None;
    let mut lines = Vec::new();
    for line in instructions.lines() {
        if let Some(name) = part_start(line) {
            current = Some(name);
        } else if is_part_end(line) {
            current = None;
        } else if current.is_none_or(|name| name == keep) {
            lines.push(line);
        }
    }
    lines.join("\n")
}

/// The names of a role's parts, in order.
pub fn parts(instructions: &str) -> Vec<&str> {
    instructions.lines().filter_map(part_start).collect()
}

/// One part of a role, without its markers.
pub fn part(instructions: &str, name: &str) -> Option<String> {
    let mut lines = instructions
        .lines()
        .skip_while(|line| part_start(line) != Some(name))
        .skip(1)
        .take_while(|line| !is_part_end(line));
    let first = lines.next()?;
    Some(
        std::iter::once(first)
            .chain(lines)
            .collect::<Vec<_>>()
            .join("\n"),
    )
}

/// The sample roles, which the tests install into a home as the user's own.
#[cfg(test)]
pub const SAMPLES: [(&str, &str); 2] = [
    ("planner", include_str!("../roles/samples/planner.md")),
    ("executor", include_str!("../roles/samples/executor.md")),
];

/// Where a role came from. A repo's own beats the user's, which beats the
/// ones shipped in the binary.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Source {
    Builtin,
    Home,
    Repo,
}

impl Source {
    pub fn label(self) -> &'static str {
        match self {
            Source::Builtin => "built in",
            Source::Home => "~/.devagentics/roles",
            Source::Repo => ".devws/roles",
        }
    }
}

/// Where a role sits in the team. The CTO (the leader) runs everything;
/// seniors plan the work and answer questions about it, and never write the
/// repo; the factory floor writes it, and only runs steps from a senior's
/// accepted plan.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Group {
    Cto,
    Senior,
    Floor,
}

impl Group {
    pub fn label(self) -> &'static str {
        match self {
            Group::Cto => "CTO",
            Group::Senior => "Seniors",
            Group::Floor => "Factory floor",
        }
    }

    /// The group workspace its agents open in; the CTO is the team's own
    /// workspace.
    pub fn workspace(self) -> &'static str {
        match self {
            Group::Cto => "CTO",
            Group::Senior => "Seniors",
            Group::Floor => "Floor",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Group::Cto => "cto",
            Group::Senior => "senior",
            Group::Floor => "floor",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Role {
    pub name: String,
    /// A `DEVWS_AGENTS` name: `claude`, `codex`, `claude_work`…
    pub agent: String,
    pub model: Option<String>,
    pub effort: Option<String>,
    /// Whether the role changes the repo it works in.
    pub writes: bool,
    pub group: Group,
    pub sandbox: Option<String>,
    pub approvals: Option<String>,
    /// One line for the board: what the role is for.
    pub description: Option<String>,
    pub instructions: String,
    pub source: Source,
    /// Preferred alternative program for the same role.
    pub fallback: Option<Fallback>,
    #[serde(default)]
    pub alternatives: Vec<Fallback>,
    /// Shows the user design references, and plans only from the ones they
    /// approve (references.rs).
    #[serde(default)]
    pub shows_references: bool,
    /// Shows its rounds straight to the user and takes their quick answer,
    /// with no plan step and the leader only informed (references.rs): the
    /// built-in designer.
    #[serde(default)]
    pub direct_rounds: bool,
    /// Where its commands run: `design`, the built-in design image
    /// (images::DESIGN); none, the task's runner image.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runner: Option<String>,
    /// Skills it always carries: their text is added to its instructions
    /// when it starts (skills.rs).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skills: Vec<String>,
}

/// Another program for the same role: `[fallback]` in a role's settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fallback {
    pub agent: String,
    pub model: Option<String>,
    pub effort: Option<String>,
    /// Its own: the role's suit the role's program, not this one.
    pub approvals: Option<String>,
    pub sandbox: Option<String>,
}

/// A floor agent's model on `kind`: the one named when it is of the floor's
/// family on that program (its provider's floor: any Sonnet, any Luna…), else
/// the floor's; a program with no floor family keeps the one named.
pub(crate) fn floor_model(kind: Kind, named: Option<&str>) -> Option<String> {
    let Some((family, model)) = kind.provider().floor() else {
        return named.map(str::to_string);
    };
    Some(match named {
        Some(named) if named.contains(family) => named.to_string(),
        _ => model.to_string(),
    })
}

impl Role {
    /// The same role on its fallback's agent, model and effort.
    pub fn on_fallback(&self) -> Option<Role> {
        let fallback = self.fallback.as_ref()?;
        Some(self.with_program(fallback))
    }

    pub fn program(&self) -> Fallback {
        Fallback {
            agent: self.agent.clone(),
            model: self.model.clone(),
            effort: self.effort.clone(),
            approvals: self.approvals.clone(),
            sandbox: self.sandbox.clone(),
        }
    }

    pub fn with_program(&self, program: &Fallback) -> Role {
        Role {
            agent: program.agent.clone(),
            model: program.model.clone(),
            effort: program.effort.clone(),
            approvals: program.approvals.clone(),
            sandbox: program.sandbox.clone(),
            fallback: None,
            alternatives: Vec::new(),
            ..self.clone()
        }
    }

    /// Explicit alternatives replace defaults, preserving the preferred program.
    /// The floor's run on Claude Sonnet or Codex Luna only.
    pub fn worker_candidates(&self, kind: Kind) -> Vec<Fallback> {
        let mut candidates = vec![self.program()];
        let explicit = self.fallback.iter().chain(&self.alternatives);
        for candidate in explicit {
            if !candidates.iter().any(|existing| {
                existing.agent == candidate.agent && existing.model == candidate.model
            }) {
                candidates.push(candidate.clone());
            }
        }
        if self.fallback.is_none() && self.alternatives.is_empty() {
            candidates.push(kind.provider().default_fallback());
        }
        if self.group == Group::Floor {
            for (place, candidate) in candidates.iter_mut().enumerate() {
                // The role's own program is of `kind`; an alternative is
                // known by its name, and an account name devws alone knows
                // (`claude_work`) keeps what it names.
                let candidate_kind = if place == 0 {
                    Some(kind)
                } else {
                    Kind::parse(&candidate.agent)
                };
                if let Some(candidate_kind) = candidate_kind {
                    candidate.model = floor_model(candidate_kind, candidate.model.as_deref());
                }
            }
        }
        candidates
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FrontMatter {
    agent: String,
    model: Option<String>,
    effort: Option<String>,
    #[serde(default)]
    writes: bool,
    group: Option<Group>,
    sandbox: Option<String>,
    approvals: Option<String>,
    description: Option<String>,
    fallback: Option<Fallback>,
    #[serde(default)]
    alternatives: Vec<Fallback>,
    #[serde(default)]
    references: bool,
    #[serde(default)]
    direct_rounds: bool,
    runner: Option<String>,
    #[serde(default)]
    skills: Vec<String>,
}

const FENCE: &str = "+++";

/// The senior that changes code (roles/samples/expert.md).
pub const EXPERT: &str = "expert";

/// A role file: a TOML block between `+++` lines, then the instructions.
pub(crate) fn parse(name: &str, text: &str, source: Source, origin: &str) -> Result<Role> {
    let rest = text
        .strip_prefix(FENCE)
        .and_then(|rest| rest.strip_prefix('\n'))
        .with_context(|| format!("{origin}: a role starts with a {FENCE} line and its settings"))?;
    let end = rest
        .find(&format!("\n{FENCE}\n"))
        .with_context(|| format!("{origin}: the settings do not end with a {FENCE} line"))?;
    let front: FrontMatter = toml::from_str(&rest[..end])
        .with_context(|| format!("{origin}: the settings are wrong"))?;
    let instructions = rest[end + FENCE.len() + 2..].trim().to_string();
    if instructions.is_empty() {
        bail!("{origin}: the role has no instructions");
    }
    // Old role files have no group: the leader is the CTO, a role that writes
    // is on the floor, any other is a senior.
    let group = front.group.unwrap_or(if name == "leader" {
        Group::Cto
    } else if front.writes {
        Group::Floor
    } else {
        Group::Senior
    });
    match group {
        // The expert is the one senior that changes code: it takes over the
        // steps the floor keeps failing (failures::ensure_may_take).
        Group::Senior if front.writes && name != EXPERT => bail!(
            "{origin}: a senior plans and answers but never writes the repo (writes = false, or group = \"floor\"); only the {EXPERT} role is a senior that writes"
        ),
        Group::Floor if !front.writes => bail!(
            "{origin}: the factory floor writes the repo (writes = true, or group = \"senior\")"
        ),
        _ => {}
    }
    if name == "leader" && !front.alternatives.is_empty() {
        bail!("{origin}: alternatives are for workers; the leader uses [fallback]");
    }
    Ok(Role {
        name: name.to_string(),
        agent: front.agent,
        model: front.model,
        effort: front.effort,
        writes: front.writes,
        group,
        sandbox: front.sandbox,
        approvals: front.approvals,
        description: front.description,
        instructions,
        source,
        fallback: front.fallback,
        alternatives: front.alternatives,
        shows_references: front.references,
        direct_rounds: front.direct_rounds,
        runner: front.runner,
        skills: front.skills,
    })
}

/// The roles a task can use, by name.
pub struct Roles {
    roles: Vec<Role>,
}

impl Roles {
    /// The built-in roles, overridden by name by the user's
    /// (`~/.devagentics/roles/*.md`), then by the repo's (`.devws/roles/`).
    pub fn load(home: &Home, repo: Option<&Path>) -> Result<Self> {
        let mut roles = Vec::new();
        for (name, text) in BUILTIN {
            roles.push(parse(
                name,
                text,
                Source::Builtin,
                &format!("the built-in {name} role"),
            )?);
        }
        Self::overlay(&mut roles, &home.roles_dir(), Source::Home)?;
        if let Some(repo) = repo {
            Self::overlay(&mut roles, &repo.join(".devws").join("roles"), Source::Repo)?;
        }
        roles.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(Self { roles })
    }

    fn overlay(roles: &mut Vec<Role>, dir: &Path, source: Source) -> Result<()> {
        let Ok(entries) = fs::read_dir(dir) else {
            return Ok(());
        };
        for entry in entries {
            let path = entry?.path();
            if path.extension().is_none_or(|extension| extension != "md") {
                continue;
            }
            let name = path
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            if name.is_empty()
                || !name
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
            {
                bail!(
                    "{}: a role's file name uses lowercase letters, digits, - and _",
                    path.display()
                );
            }
            let text =
                fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
            let role = parse(&name, &text, source, &path.display().to_string())?;
            roles.retain(|existing| existing.name != name);
            roles.push(role);
        }
        Ok(())
    }

    pub fn get(&self, name: &str) -> Option<&Role> {
        self.roles.iter().find(|role| role.name == name)
    }

    pub fn all(&self) -> &[Role] {
        &self.roles
    }
}

/// A setting of a role that `devagentics role set` (the devws menu's Team
/// roles) changes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Setting {
    Model,
    Effort,
    Approvals,
}

impl Setting {
    pub fn key(self) -> &'static str {
        match self {
            Setting::Model => "model",
            Setting::Effort => "effort",
            Setting::Approvals => "approvals",
        }
    }

    /// The values the role's program takes; for a model, the known ones, as
    /// any other may be typed (new models come out faster than this list).
    pub fn choices(self, kind: Kind) -> &'static [&'static str] {
        let provider = kind.provider();
        match self {
            Setting::Model => provider.models(),
            Setting::Effort => provider.efforts(),
            Setting::Approvals => provider.approval_modes(),
        }
    }
}

/// Changes settings of the role `name` in the file it comes from (the user's
/// roles, or the repo's): each named key's line is rewritten, added at the end
/// of the settings, or, for an empty value, removed, so the program's default
/// applies. Everything else in the file stays as it was. `kind` is the role's
/// program. Returns the file it changed.
pub fn set(
    home: &Home,
    repo: Option<&Path>,
    name: &str,
    kind: Kind,
    changes: &[(Setting, String)],
) -> Result<PathBuf> {
    if name == "leader" {
        bail!("the leader's program changes with Switch leader model, not here");
    }
    let roles = Roles::load(home, repo)?;
    let role = roles
        .get(name)
        .with_context(|| format!("no role is named {name}"))?;
    let path = match (role.source, repo) {
        (Source::Repo, Some(repo)) => repo.join(".devws").join("roles"),
        _ => home.roles_dir(),
    }
    .join(format!("{name}.md"));
    let mut text =
        fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
    for (setting, value) in changes {
        if *setting != Setting::Model && !value.is_empty() {
            let choices = setting.choices(kind);
            if !choices.contains(&value.as_str()) {
                bail!(
                    "{name}'s program takes {} {}, not {value}",
                    setting.key(),
                    choices.join(", ")
                );
            }
        }
        text = with_setting(&text, setting.key(), value);
    }
    parse(name, &text, role.source, &path.display().to_string())?;
    fs::write(&path, text).with_context(|| format!("writing {}", path.display()))?;
    Ok(path)
}

/// `text`, a role file, with `key = "value"` in its settings: in place of the
/// key's line, else after the last top-level setting; none for an empty value.
fn with_setting(text: &str, key: &str, value: &str) -> String {
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    let end = lines
        .iter()
        .skip(1)
        .position(|line| line == FENCE)
        .map_or(lines.len(), |index| index + 1);
    // A [table] (the leader's [fallback]) ends the top-level settings.
    let top_end = lines[1..end]
        .iter()
        .position(|line| line.trim_start().starts_with('['))
        .map_or(end, |index| index + 1);
    let is_key = |line: &String| {
        line.split_once('=')
            .is_some_and(|(name, _)| name.trim() == key)
    };
    let replacement = format!("{key} = {}", toml::Value::String(value.to_string()));
    match lines[1..top_end]
        .iter()
        .position(is_key)
        .map(|index| index + 1)
    {
        Some(index) if value.is_empty() => {
            lines.remove(index);
        }
        Some(index) => lines[index] = replacement,
        None if value.is_empty() => {}
        None => lines.insert(top_end, replacement),
    }
    let mut changed = lines.join("\n");
    if text.ends_with('\n') {
        changed.push('\n');
    }
    changed
}

/// The last line of an installed sample: the hash of the text above it, so a
/// later version can tell a copy nobody edited (replace it) from one the user
/// changed (never touch it).
const SAMPLE_STAMP: &str = "<!-- devagentics-sample: ";

fn stamp_of(body: &str) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(body.as_bytes())
        .iter()
        .take(8)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn stamped(body: &str) -> String {
    format!("{body}\n{SAMPLE_STAMP}{} -->\n", stamp_of(body))
}

/// The text of an installed sample nobody edited since it was installed:
/// its stamp still matches it. None for an edited or unstamped file.
fn unedited_body(installed: &str) -> Option<&str> {
    let (body, last) = installed.trim_end_matches('\n').rsplit_once('\n')?;
    let hash = last.strip_prefix(SAMPLE_STAMP)?.strip_suffix(" -->")?;
    (stamp_of(body) == hash).then_some(body)
}

/// Shell commands only a legacy pane has: a reviewed worker has its `worker`
/// tool instead, and a role that names them sends it looking for a shell.
const LEGACY_COMMANDS: [&str; 5] = [
    "devagentics plan show",
    "devagentics plan write",
    "devagentics ask",
    "devagentics answer",
    "devagentics report",
];

/// The roles whose prompt in a reviewed task still names legacy-only
/// commands: their text outside a `legacy` part does.
pub fn naming_legacy_commands(roles: &Roles) -> Vec<String> {
    roles
        .all()
        .iter()
        .filter(|role| role.name != "leader")
        .filter(|role| {
            let prompt = for_workflow(&role.instructions, crate::execution::Workflow::Reviewed);
            LEGACY_COMMANDS
                .iter()
                .any(|command| prompt.contains(command))
        })
        .map(|role| role.name.clone())
        .collect()
}

/// Installs the specialist samples, each naming the skills it carries
/// (skills.rs) instead of holding their text, so a repo's own standards
/// replace the built-in ones. A role the user does not have is written; one
/// installed earlier and never edited is replaced by the new sample; one the
/// user edited, or wrote, is never touched.
pub fn provision_specialists(home: &Home) -> Result<()> {
    use std::io::Write;
    let folder = home.roles_dir();
    fs::create_dir_all(&folder)?;
    let expert_skills = [
        "backend-standards",
        "frontend-standards",
        "acceptance-tests",
    ];
    for (name, template, skills) in [
        (
            "planner",
            include_str!("../roles/samples/planner.md"),
            &[][..],
        ),
        (
            "backend-data",
            include_str!("../roles/samples/backend-data.md"),
            &["backend-standards", "acceptance-tests"][..],
        ),
        (
            "api-integration",
            include_str!("../roles/samples/api-integration.md"),
            &["backend-standards", "acceptance-tests"][..],
        ),
        (
            "frontend-ui",
            include_str!("../roles/samples/frontend-ui.md"),
            &["frontend-standards", "acceptance-tests"][..],
        ),
        (
            "documentation",
            include_str!("../roles/samples/documentation.md"),
            &[][..],
        ),
        (
            "code-reviewer",
            include_str!("../roles/samples/code-reviewer.md"),
            &[
                "backend-standards",
                "frontend-standards",
                "acceptance-tests",
                "reviewing-a-candidate",
            ][..],
        ),
        (
            "infra",
            include_str!("../roles/samples/infra.md"),
            &["runner-images"][..],
        ),
        (
            "expert",
            include_str!("../roles/samples/expert.md"),
            &expert_skills[..],
        ),
    ] {
        let path = folder.join(format!("{name}.md"));
        let body = with_skills(template, skills);
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(mut file) => file.write_all(stamped(&body).as_bytes())?,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                let installed = fs::read_to_string(&path)
                    .with_context(|| format!("reading role {}", path.display()))?;
                if unedited_body(&installed).is_some_and(|old| old != body) {
                    crate::task::write_atomically(&path, stamped(&body).as_bytes())?;
                }
            }
            Err(error) => {
                return Err(error).with_context(|| format!("installing role {}", path.display()));
            }
        }
    }
    Ok(())
}

/// A role template with `skills = [...]` added to its settings.
fn with_skills(template: &str, skills: &[&str]) -> String {
    if skills.is_empty() {
        return template.to_string();
    }
    let names: Vec<String> = skills.iter().map(|name| format!("\"{name}\"")).collect();
    let line = format!("skills = [{}]\n", names.join(", "));
    match template.strip_prefix("+++\n") {
        Some(rest) => format!("+++\n{line}{rest}"),
        None => template.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_leader_prompt_carries_only_its_tasks_workflow() {
        use crate::execution::Workflow;
        let reviewed = for_workflow(LEADER, Workflow::Reviewed);
        let legacy = for_workflow(LEADER, Workflow::Legacy);
        assert!(
            reviewed.contains("For reviewed tasks")
                && !reviewed.contains("How you work (legacy tasks)")
        );
        assert!(
            legacy.contains("How you work (legacy tasks)")
                && !legacy.contains("For reviewed tasks")
        );
        for prompt in [&reviewed, &legacy] {
            assert!(!prompt.contains("<!-- part"), "no markers reach the model");
            assert!(
                !prompt.contains("Account limits: the week"),
                "accounts is read on demand"
            );
            assert!(
                prompt.contains("topic=accounts"),
                "but it says where to read it"
            );
            assert!(prompt.contains("## When to ask the user"));
        }
        assert!(
            reviewed.len() + 6000 < LEADER.len(),
            "{} of {}",
            reviewed.len(),
            LEADER.len()
        );
    }

    // A reviewed task's leader knows the expert and the pairing from its
    // prompt: the legacy part never reaches it.
    #[test]
    fn a_reviewed_leader_is_told_about_the_expert_and_the_pairing() {
        let reviewed = for_workflow(LEADER, crate::execution::Workflow::Reviewed);
        assert!(reviewed.contains("After 3 failures") || reviewed.contains("after 3 failures"));
        assert!(reviewed.contains("`pair` action `story`"));
        assert!(
            reviewed.contains("`reset_seat`"),
            "a stale seat is the leader's"
        );
        let legacy = for_workflow(LEADER, crate::execution::Workflow::Legacy);
        assert!(!legacy.contains("`pair` action"));
    }

    #[test]
    fn every_part_of_the_leader_can_be_read_alone() {
        assert_eq!(
            parts(LEADER),
            ["reviewed", "legacy", "accounts", "slices", "previews"]
        );
        for name in parts(LEADER) {
            let text = part(LEADER, name).unwrap();
            assert!(text.len() > 500 && !text.contains("<!-- "), "{name}");
        }
        assert!(
            part(LEADER, "accounts")
                .unwrap()
                .contains("set_usage_limit_approval")
        );
        assert_eq!(part(LEADER, "nothing"), None);
        assert_eq!(
            for_workflow("Lead.\nNo parts.", crate::execution::Workflow::Legacy),
            "Lead.\nNo parts."
        );
    }
    use crate::agent_args::AUTO;
    use crate::providers::{FLOOR_ANTIGRAVITY_MODEL, FLOOR_CLAUDE_MODEL, FLOOR_CODEX_MODEL};
    use tempfile::TempDir;

    fn home_with(files: &[(&str, &str)]) -> (TempDir, Home) {
        let dir = TempDir::new().unwrap();
        let home = Home::at(dir.path().to_path_buf());
        fs::create_dir_all(home.roles_dir()).unwrap();
        for (name, text) in files {
            fs::write(home.roles_dir().join(name), text).unwrap();
        }
        (dir, home)
    }

    #[test]
    fn the_leader_and_the_designer_are_built_in_and_the_samples_parse() {
        let (_dir, home) = home_with(&[]);
        let roles = Roles::load(&home, None).unwrap();
        let names: Vec<_> = roles.all().iter().map(|role| role.name.as_str()).collect();
        assert_eq!(names, ["designer", "executor", "leader", "planner"]);
        assert_eq!(roles.get("leader").unwrap().source, Source::Builtin);
        assert!(!roles.get("leader").unwrap().writes);
        assert!(roles.get("executor").unwrap().writes);
        assert!(!roles.get("planner").unwrap().writes);
        assert_eq!(roles.get("planner").unwrap().source, Source::Home);
    }

    #[test]
    fn the_built_in_designer_shows_direct_rounds_on_opus_5_6() {
        let (_dir, home) = home_with(&[]);
        let roles = Roles::load(&home, None).unwrap();
        let designer = roles.get("designer").unwrap();
        assert_eq!(designer.source, Source::Builtin);
        assert_eq!(designer.agent, "claude");
        assert_eq!(designer.model.as_deref(), Some("claude-opus-5-6"));
        assert_eq!(designer.group, Group::Senior);
        assert!(!designer.writes);
        assert!(designer.shows_references && designer.direct_rounds);
        assert_eq!(designer.runner.as_deref(), Some("design"));
        assert!(
            designer.instructions.contains("references_submit"),
            "{}",
            designer.instructions
        );
    }

    #[test]
    fn a_users_designer_replaces_the_built_in_one() {
        let (_dir, home) = home_with(&[(
            "designer.md",
            "+++\nagent = \"codex\"\ngroup = \"senior\"\nreferences = true\n+++\nPlan the UI.\n",
        )]);
        let roles = Roles::load(&home, None).unwrap();
        let designer = roles.get("designer").unwrap();
        assert_eq!(designer.source, Source::Home);
        assert!(!designer.direct_rounds);
    }

    #[test]
    fn a_role_may_show_references_before_it_plans() {
        let (_dir, home) = home_with(&[(
            "designer.md",
            "+++\nagent = \"codex\"\ngroup = \"senior\"\nreferences = true\n+++\nPlan the UI.\n",
        )]);
        let roles = Roles::load(&home, None).unwrap();
        assert!(roles.get("designer").unwrap().shows_references);
        assert!(!roles.get("planner").unwrap().shows_references);
    }

    #[test]
    fn a_role_without_a_group_gets_one_from_what_it_does() {
        let (_dir, home) = home_with(&[
            (
                "robson.md",
                "+++\nagent = \"claude\"\ngroup = \"senior\"\n+++\nTest plans.\n",
            ),
            (
                "hammer.md",
                "+++\nagent = \"codex\"\nwrites = true\n+++\nBuild it.\n",
            ),
        ]);
        let roles = Roles::load(&home, None).unwrap();
        let group = |name: &str| roles.get(name).unwrap().group;
        assert_eq!(group("leader"), Group::Cto);
        assert_eq!(group("planner"), Group::Senior);
        assert_eq!(group("executor"), Group::Floor);
        assert_eq!(group("robson"), Group::Senior);
        assert_eq!(group("hammer"), Group::Floor);
    }

    #[test]
    fn the_leader_and_workers_support_compatible_fallbacks() {
        let (_dir, home) = home_with(&[]);
        let roles = Roles::load(&home, None).unwrap();
        let leader = roles.get("leader").unwrap();
        let fallback = leader
            .fallback
            .clone()
            .expect("the built-in leader has one");
        assert_eq!(
            (
                fallback.agent.as_str(),
                fallback.model.as_deref(),
                fallback.effort.as_deref()
            ),
            ("codex", Some("gpt-6.1-sol"), Some("medium"))
        );
        let moved = leader.on_fallback().unwrap();
        assert_eq!(
            (moved.agent.as_str(), moved.model.as_deref()),
            ("codex", Some("gpt-6.1-sol"))
        );
        assert_eq!(
            moved.approvals.as_deref(),
            Some("auto"),
            "the codex leader asks no one"
        );
        assert_eq!(
            moved.instructions, leader.instructions,
            "the same leader, another program"
        );
        assert!(moved.fallback.is_none(), "no fallback of the fallback");

        let (_dir, home) = home_with(&[(
            "leader.md",
            "+++\nagent = \"claude\"\n+++\nLead without a fallback.\n",
        )]);
        assert!(
            Roles::load(&home, None)
                .unwrap()
                .get("leader")
                .unwrap()
                .fallback
                .is_none()
        );

        let (_dir, home) = home_with(&[(
            "hammer.md",
            "+++\nagent = \"claude\"\nwrites = true\n[fallback]\nagent = \"codex\"\n+++\nBuild.\n",
        )]);
        let roles = Roles::load(&home, None).unwrap();
        let worker = roles.get("hammer").unwrap();
        let moved = worker.on_fallback().unwrap();
        assert_eq!(moved.agent, "codex");
        assert!(moved.writes);
        assert_eq!(moved.group, worker.group);
        assert_eq!(moved.instructions, worker.instructions);
    }

    #[test]
    fn worker_candidates_are_ordered_deduplicated_and_do_not_leak_provider_settings() {
        let text = "+++\nagent = \"claude\"\nmodel = \"opus\"\neffort = \"max\"\napprovals = \"acceptEdits\"\n+++\nPlan.\n";
        let role = parse("planner", text, Source::Home, "test").unwrap();
        let candidates = role.worker_candidates(Kind::Claude);
        assert_eq!(candidates.len(), 2);
        assert_eq!(candidates[1].agent, "codex");
        assert_eq!(candidates[1].model.as_deref(), Some("gpt-6.1-sol"));
        assert_eq!(candidates[1].effort.as_deref(), Some("medium"));
        assert_eq!(
            role.with_program(&candidates[1]).instructions,
            role.instructions
        );
        let explicit = text.replace("+++\nPlan.", "[fallback]\nagent = \"claude\"\nmodel = \"sonnet\"\n[[alternatives]]\nagent = \"claude\"\nmodel = \"sonnet\"\n[[alternatives]]\nagent = \"codex\"\nmodel = \"custom\"\n+++\nPlan.");
        let role = parse("planner", &explicit, Source::Home, "test").unwrap();
        let candidates = role.worker_candidates(Kind::Claude);
        assert_eq!(candidates.len(), 3);
        assert_eq!(candidates[1].model.as_deref(), Some("sonnet"));
        assert_eq!(candidates[2].model.as_deref(), Some("custom"));
    }

    #[test]
    fn an_antigravity_floor_agent_runs_a_gemini_flash_then_falls_back_to_codex() {
        let models = |text: &str| {
            parse("hammer", text, Source::Home, "test")
                .unwrap()
                .worker_candidates(Kind::Antigravity)
                .into_iter()
                .map(|candidate| (candidate.agent, candidate.model.unwrap_or_default()))
                .collect::<Vec<_>>()
        };
        let pair = |agent: &str, model: &str| (agent.to_string(), model.to_string());
        let floor = "+++\nagent = \"antigravity\"\nwrites = true\ngroup = \"floor\"\n+++\nBuild.\n";
        assert_eq!(
            models(floor),
            [
                pair("antigravity", FLOOR_ANTIGRAVITY_MODEL),
                pair("codex", FLOOR_CODEX_MODEL)
            ]
        );
        let pro = floor.replace("group", "model = \"gemini-4-carbon-high\"\ngroup");
        assert_eq!(
            models(&pro)[0],
            pair("antigravity", FLOOR_ANTIGRAVITY_MODEL)
        );
        let flash = floor.replace("group", "model = \"gemini-3.8-flash-high\"\ngroup");
        assert_eq!(
            models(&flash)[0],
            pair("antigravity", "gemini-3.8-flash-high"),
            "a Flash the role names stays"
        );
    }

    #[test]
    fn antigravity_settings_are_agy_s_models_efforts_and_modes() {
        assert!(
            Setting::Model
                .choices(Kind::Antigravity)
                .contains(&FLOOR_ANTIGRAVITY_MODEL)
        );
        assert_eq!(
            Setting::Approvals.choices(Kind::Antigravity),
            ["accept-edits", AUTO, "plan"]
        );
        assert!(Setting::Effort.choices(Kind::Antigravity).contains(&"max"));
    }

    #[test]
    fn the_floor_runs_only_on_claude_sonnet_and_codex_luna() {
        let models = |text: &str, kind| {
            parse("hammer", text, Source::Home, "test")
                .unwrap()
                .worker_candidates(kind)
                .into_iter()
                .map(|candidate| (candidate.agent, candidate.model.unwrap_or_default()))
                .collect::<Vec<_>>()
        };
        let pair = |agent: &str, model: &str| (agent.to_string(), model.to_string());
        let floor = "+++\nagent = \"claude\"\nwrites = true\ngroup = \"floor\"\n+++\nBuild.\n";
        assert_eq!(
            models(floor, Kind::Claude),
            [
                pair("claude", FLOOR_CLAUDE_MODEL),
                pair("codex", FLOOR_CODEX_MODEL)
            ],
            "no model named: Sonnet, then Luna"
        );
        let codex = floor.replace("agent = \"claude\"", "agent = \"codex\"");
        assert_eq!(
            models(&codex, Kind::Codex),
            [
                pair("codex", FLOOR_CODEX_MODEL),
                pair("claude", FLOOR_CLAUDE_MODEL)
            ],
            "never Claude's default model, Opus"
        );
        let opus = floor.replace("group", "model = \"opus\"\ngroup");
        assert_eq!(
            models(&opus, Kind::Claude)[0],
            pair("claude", FLOOR_CLAUDE_MODEL)
        );
        let pinned = floor.replace("group", "model = \"claude-sonnet-5-5\"\ngroup");
        assert_eq!(
            models(&pinned, Kind::Claude)[0],
            pair("claude", "claude-sonnet-5-5"),
            "a Sonnet the role names stays"
        );
        let senior = "+++\nagent = \"claude\"\nmodel = \"opus\"\ngroup = \"senior\"\n+++\nPlan.\n";
        assert_eq!(
            models(senior, Kind::Claude)[0],
            pair("claude", "opus"),
            "only the floor"
        );
    }

    #[test]
    fn a_senior_never_writes_and_the_floor_always_does() {
        for (text, wanted) in [
            (
                "+++\nagent = \"claude\"\ngroup = \"senior\"\nwrites = true\n+++\nBody\n",
                "never writes",
            ),
            (
                "+++\nagent = \"claude\"\ngroup = \"floor\"\n+++\nBody\n",
                "writes the repo",
            ),
            (
                "+++\nagent = \"claude\"\ngroup = \"boss\"\n+++\nBody\n",
                "settings are wrong",
            ),
        ] {
            let (_dir, home) = home_with(&[("odd.md", text)]);
            let message = format!("{:#}", Roles::load(&home, None).err().unwrap());
            assert!(message.contains(wanted), "{message} should say {wanted}");
        }
    }

    #[test]
    fn a_finding_is_reported_and_fixed_whole_in_one_round() {
        // A test item that grew one guarantee per review took D2 four
        // rejections (system-observer, 25 Nov): reviewer and leader both
        // handle a finding whole, every guarantee and regime at once.
        let reviewer = include_str!("../roles/samples/code-reviewer.md");
        assert!(reviewer.contains("number every guarantee it breaks"));
        assert!(reviewer.contains("every regime"));
        assert!(LEADER.contains("Fix a finding whole, in one round"));
        assert!(LEADER.contains("order a planner step that lists every guarantee"));
        // A proven plan implements the item twice: only where it pays.
        assert!(LEADER.contains("prove its plan in a prototype (in its `/scratch`"));
        assert!(LEADER.contains("a move, a rename or wiring needs"));
    }

    #[test]
    fn the_leader_knows_its_tools_and_the_executor_its_report() {
        let (_dir, home) = home_with(&[]);
        let roles = Roles::load(&home, None).unwrap();
        let leader = &roles.get("leader").unwrap().instructions;
        for tool in [
            "task_status",
            "spawn_agent",
            "send_order",
            "add_lane",
            "read_plan",
            "answer_question",
            "approve_plan",
            "authorize_action",
            "accept_step",
            "reject_step",
            "close_step",
            "read_check_log",
            "snapshot_path",
            "read_file",
            "search_code",
            "git_log",
            "git_diff",
            "allow_attempts",
            "add_repo",
            "open_prs",
            "escalate",
        ] {
            assert!(
                leader.contains(tool),
                "the leader's instructions do not name {tool}"
            );
        }
        assert!(
            roles
                .get("executor")
                .unwrap()
                .instructions
                .contains("devagentics report done")
        );
        assert!(
            roles
                .get("planner")
                .unwrap()
                .instructions
                .contains("devagentics plan write")
        );
    }

    #[test]
    fn the_users_roles_add_and_override_and_a_repos_win() {
        let (_dir, home) = home_with(&[
            (
                "tester.md",
                "+++\nagent = \"codex\"\nwrites = true\n+++\nWrite the tests.\n",
            ),
            (
                "executor.md",
                "+++\nagent = \"codex\"\nmodel = \"gpt\"\nwrites = true\n+++\nUser executor.\n",
            ),
        ]);
        let repo = TempDir::new().unwrap();
        fs::create_dir_all(repo.path().join(".devws/roles")).unwrap();
        fs::write(
            repo.path().join(".devws/roles/executor.md"),
            "+++\nagent = \"claude_work\"\nwrites = true\n+++\nRepo executor.\n",
        )
        .unwrap();

        let roles = Roles::load(&home, Some(repo.path())).unwrap();
        let tester = roles.get("tester").unwrap();
        assert_eq!(
            (tester.agent.as_str(), tester.source),
            ("codex", Source::Home)
        );
        let executor = roles.get("executor").unwrap();
        assert_eq!(
            (
                executor.agent.as_str(),
                executor.instructions.as_str(),
                executor.source
            ),
            ("claude_work", "Repo executor.", Source::Repo)
        );
        assert_eq!(roles.get("leader").unwrap().source, Source::Builtin);

        let without_repo = Roles::load(&home, None).unwrap();
        assert_eq!(
            without_repo.get("executor").unwrap().model.as_deref(),
            Some("gpt")
        );
    }

    const HAMMER: &str = "+++\n# The floor's first tier.\nagent = \"claude\"\nmodel = \"claude-haiku-5-5\"\nwrites = true\n+++\nBuild one step.\n";

    fn change(setting: Setting, value: &str) -> (Setting, String) {
        (setting, value.to_string())
    }

    #[test]
    fn set_rewrites_adds_and_removes_only_the_named_settings() {
        let (_dir, home) = home_with(&[("hammer.md", HAMMER)]);
        let path = set(
            &home,
            None,
            "hammer",
            Kind::Claude,
            &[
                change(Setting::Model, "claude-sonnet-5-5"),
                change(Setting::Effort, "low"),
            ],
        )
        .unwrap();
        assert_eq!(path, home.roles_dir().join("hammer.md"));
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "+++\n# The floor's first tier.\nagent = \"claude\"\nmodel = \"claude-sonnet-5-5\"\nwrites = true\neffort = \"low\"\n+++\nBuild one step.\n"
        );
        let roles = Roles::load(&home, None).unwrap();
        let hammer = roles.get("hammer").unwrap();
        assert_eq!(
            (hammer.model.as_deref(), hammer.effort.as_deref()),
            (Some("claude-sonnet-5-5"), Some("low"))
        );

        set(
            &home,
            None,
            "hammer",
            Kind::Claude,
            &[change(Setting::Effort, "")],
        )
        .unwrap();
        set(
            &home,
            None,
            "hammer",
            Kind::Claude,
            &[change(Setting::Model, "")],
        )
        .unwrap();
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "+++\n# The floor's first tier.\nagent = \"claude\"\nwrites = true\n+++\nBuild one step.\n",
            "an empty value leaves the program's default"
        );
    }

    #[test]
    fn set_takes_only_values_the_roles_program_knows() {
        let (_dir, home) = home_with(&[("hammer.md", HAMMER)]);
        for (kind, setting, value) in [
            (Kind::Claude, Setting::Approvals, "never"),
            (Kind::Codex, Setting::Approvals, "acceptEdits"),
            (Kind::Claude, Setting::Effort, "minimal"),
        ] {
            let message = format!(
                "{:#}",
                set(&home, None, "hammer", kind, &[change(setting, value)])
                    .err()
                    .unwrap()
            );
            assert!(message.contains(value), "{message}");
            assert!(
                message.contains(setting.choices(kind)[0]),
                "{message} should name the allowed values"
            );
        }
        set(
            &home,
            None,
            "hammer",
            Kind::Codex,
            &[change(Setting::Approvals, "never")],
        )
        .unwrap();
        set(
            &home,
            None,
            "hammer",
            Kind::Claude,
            &[change(Setting::Model, "a-model-from-next-week")],
        )
        .unwrap();
        assert_eq!(
            fs::read_to_string(home.roles_dir().join("hammer.md")).unwrap(),
            "+++\n# The floor's first tier.\nagent = \"claude\"\nmodel = \"a-model-from-next-week\"\nwrites = true\napprovals = \"never\"\n+++\nBuild one step.\n"
        );
    }

    #[test]
    fn set_refuses_the_leader_and_unknown_roles_and_writes_a_repos_own() {
        let (_dir, home) = home_with(&[("hammer.md", HAMMER)]);
        let refusal = |name: &str| {
            format!(
                "{:#}",
                set(
                    &home,
                    None,
                    name,
                    Kind::Claude,
                    &[change(Setting::Model, "x")]
                )
                .err()
                .unwrap()
            )
        };
        assert!(refusal("leader").contains("Switch leader model"));
        assert!(refusal("nobody").contains("no role is named nobody"));

        let repo = TempDir::new().unwrap();
        fs::create_dir_all(repo.path().join(".devws/roles")).unwrap();
        fs::write(repo.path().join(".devws/roles/hammer.md"), HAMMER).unwrap();
        let path = set(
            &home,
            Some(repo.path()),
            "hammer",
            Kind::Claude,
            &[change(Setting::Effort, "high")],
        )
        .unwrap();
        assert_eq!(path, repo.path().join(".devws/roles/hammer.md"));
        assert_eq!(
            fs::read_to_string(home.roles_dir().join("hammer.md")).unwrap(),
            HAMMER,
            "the user's own role is not the one the repo uses"
        );
    }

    #[test]
    fn a_broken_role_names_its_file() {
        for (text, wanted) in [
            ("no settings\n", "starts with a +++ line"),
            ("+++\nagent = \"claude\"\nBody\n", "do not end"),
            ("+++\nmodel = \"x\"\n+++\nBody\n", "settings are wrong"),
            (
                "+++\nagent = \"claude\"\ncolour = \"red\"\n+++\nBody\n",
                "settings are wrong",
            ),
            ("+++\nagent = \"claude\"\n+++\n\n", "no instructions"),
        ] {
            let (_dir, home) = home_with(&[("broken.md", text)]);
            let error = Roles::load(&home, None)
                .err()
                .expect("a broken role must not load");
            let message = format!("{error:#}");
            assert!(message.contains("broken.md"), "{message}");
            assert!(message.contains(wanted), "{message} should say {wanted}");
        }
        let (_dir, home) = home_with(&[("Bad Name.md", "+++\nagent = \"claude\"\n+++\nBody\n")]);
        assert!(Roles::load(&home, None).is_err());
    }

    #[test]
    fn a_reviewed_executor_prompt_names_only_the_worker_tool() {
        let (_dir, home) = home_with(&[]);
        let roles = Roles::load(&home, None).unwrap();
        for name in ["executor", "planner"] {
            let prompt = for_workflow(
                &roles.get(name).unwrap().instructions,
                crate::execution::Workflow::Reviewed,
            );
            assert!(prompt.contains("action="), "{name}: {prompt}");
            for command in LEGACY_COMMANDS {
                assert!(!prompt.contains(command), "{name} names {command}");
            }
        }
    }

    #[test]
    fn a_legacy_executor_prompt_names_the_shell_commands() {
        let (_dir, home) = home_with(&[]);
        let roles = Roles::load(&home, None).unwrap();
        let prompt = for_workflow(
            &roles.get("executor").unwrap().instructions,
            crate::execution::Workflow::Legacy,
        );
        assert!(prompt.contains("devagentics report done"), "{prompt}");
        assert!(!prompt.contains("action=checkpoint"), "{prompt}");
    }

    #[test]
    fn a_role_naming_legacy_commands_in_a_reviewed_task_is_found() {
        let (_dir, home) = home_with(&[(
            "hammer.md",
            "+++\nagent = \"claude\"\nwrites = true\n+++\nReport with `devagentics report done --order <id>`.\n",
        )]);
        let roles = Roles::load(&home, None).unwrap();
        assert_eq!(naming_legacy_commands(&roles), vec!["hammer".to_string()]);
    }

    #[test]
    fn an_unedited_installed_sample_is_refreshed() {
        let (_dir, home) = home_with(&[]);
        let path = home.roles_dir().join("infra.md");
        fs::write(
            &path,
            stamped("+++\nagent = \"claude\"\n+++\nAn older infra sample.\n"),
        )
        .unwrap();

        provision_specialists(&home).unwrap();

        let installed = fs::read_to_string(&path).unwrap();
        assert!(!installed.contains("An older infra sample"), "{installed}");
        assert!(unedited_body(&installed).is_some(), "it is stamped again");
    }

    #[test]
    fn an_edited_role_is_never_overwritten() {
        let (_dir, home) = home_with(&[]);
        let edited = home.roles_dir().join("infra.md");
        let mine = stamped("+++\nagent = \"claude\"\n+++\nThe sample.\n")
            .replace("The sample.", "My own infra rules.");
        fs::write(&edited, &mine).unwrap();
        let unstamped = home.roles_dir().join("planner.md");
        let written = "+++\nagent = \"claude\"\n+++\nMy planner.\n";
        fs::write(&unstamped, written).unwrap();

        provision_specialists(&home).unwrap();

        assert_eq!(fs::read_to_string(&edited).unwrap(), mine);
        assert_eq!(fs::read_to_string(&unstamped).unwrap(), written);
    }
}
