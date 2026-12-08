//! Skills: Markdown know-how devAgentics offers to the agents it fits, which
//! read it in full only when they need it. A skill is text only: it never
//! adds a tool, a script or a file to a container, so the sealed runner and
//! the leader's lack of a shell stay as they are. Built-in skills ship with
//! the program; the user's (`~/.devagentics/skills/`) replace them by name,
//! and the repo's (`.devws/skills/`) replace both.
use crate::home::Home;
use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

/// Skills shipped with devAgentics: name and file.
const BUILT_IN: &[(&str, &str)] = &[
    (
        "shared-standards",
        include_str!("../skills/shared-standards.md"),
    ),
    (
        "backend-standards",
        include_str!("../skills/backend-standards.md"),
    ),
    (
        "frontend-standards",
        include_str!("../skills/frontend-standards.md"),
    ),
    (
        "acceptance-tests",
        include_str!("../skills/acceptance-tests.md"),
    ),
    (
        "reviewing-a-candidate",
        include_str!("../skills/reviewing-a-candidate.md"),
    ),
    ("runner-images", include_str!("../skills/runner-images.md")),
];

/// The standards every worker's turn carries (worker_tools::turn_text).
pub const SHARED_STANDARDS: &str = "shared-standards";

const FENCE: &str = "+++";
const DESCRIPTION_LIMIT: usize = 200;
const BODY_LIMIT: usize = 16 * 1024;

/// Where a skill comes from; a later source replaces an earlier one's skill
/// of the same name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Source {
    BuiltIn,
    User,
    Repo,
}

impl Source {
    pub fn label(self) -> &'static str {
        match self {
            Source::BuiltIn => "built in",
            Source::User => "yours",
            Source::Repo => "the repo's",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Skill {
    pub name: String,
    pub description: String,
    /// Only agents of these roles; empty means every role.
    pub roles: Vec<String>,
    /// Only orders in these lanes; empty means every lane.
    pub lanes: Vec<String>,
    /// Only orders whose files match one of these globs; empty means any.
    pub paths: Vec<String>,
    pub body: String,
    pub source: Source,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FrontMatter {
    description: Option<String>,
    #[serde(default)]
    roles: Vec<String>,
    #[serde(default)]
    lanes: Vec<String>,
    #[serde(default)]
    paths: Vec<String>,
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.chars().all(|character| {
            character.is_ascii_lowercase() || character.is_ascii_digit() || character == '-'
        })
}

/// A skill file: a TOML block between `+++` lines, then its text. `origin`
/// names the file in refusals.
pub fn parse(name: &str, text: &str, source: Source, origin: &str) -> Result<Skill> {
    ensure!(
        valid_name(name),
        "{origin}: a skill's file name is its name, in lowercase letters, digits and hyphens: rename it (for example esp-idf-firmware.md)"
    );
    let rest = text
        .strip_prefix(FENCE)
        .and_then(|rest| rest.strip_prefix('\n'))
        .with_context(|| {
            format!("{origin}: a skill starts with a {FENCE} line, its settings (description = \"…\") and another {FENCE} line")
        })?;
    let end = rest.find(&format!("\n{FENCE}\n")).with_context(|| {
        format!("{origin}: the settings do not end with a {FENCE} line: add one before the text")
    })?;
    let front: FrontMatter = toml::from_str(&rest[..end]).with_context(|| {
        format!(
            "{origin}: the settings are wrong: a skill takes description, roles, lanes and paths"
        )
    })?;
    let description = front
        .description
        .map(|description| description.trim().to_string())
        .filter(|description| !description.is_empty())
        .with_context(|| {
            format!("{origin}: a skill needs description = \"…\": one line saying what it is for, so agents know when to read it")
        })?;
    ensure!(
        !description.contains('\n') && description.chars().count() <= DESCRIPTION_LIMIT,
        "{origin}: the description is one line of at most {DESCRIPTION_LIMIT} characters: shorten it and move the rest into the text"
    );
    let body = rest[end + FENCE.len() + 2..].trim().to_string();
    ensure!(
        !body.is_empty(),
        "{origin}: the skill has no text after its settings"
    );
    ensure!(
        body.len() <= BODY_LIMIT,
        "{origin}: the text is {} bytes, more than {BODY_LIMIT}: split it into smaller skills",
        body.len()
    );
    crate::checks::glob_set(&front.paths)
        .with_context(|| format!("{origin}: paths holds a pattern that is not a glob"))?;
    Ok(Skill {
        name: name.to_string(),
        description,
        roles: front.roles,
        lanes: front.lanes,
        paths: front.paths,
        body,
        source,
    })
}

/// Every skill an agent of a task may see, by name.
#[derive(Clone, Debug, Default)]
pub struct Skills {
    by_name: BTreeMap<String, Skill>,
}

impl Skills {
    /// The built-in skills, then the user's, then the repo's: a later one
    /// replaces an earlier one of the same name.
    pub fn load(home: &Home, repo: Option<&Path>) -> Result<Self> {
        let mut skills = Skills::default();
        for (name, text) in BUILT_IN {
            skills.add(parse(
                name,
                text,
                Source::BuiltIn,
                &format!("built-in skill {name}"),
            )?);
        }
        skills.add_folder(&home.skills_dir(), Source::User)?;
        if let Some(repo) = repo {
            skills.add_folder(&repo.join(".devws/skills"), Source::Repo)?;
        }
        Ok(skills)
    }

    fn add(&mut self, skill: Skill) {
        self.by_name.insert(skill.name.clone(), skill);
    }

    fn add_folder(&mut self, folder: &Path, source: Source) -> Result<()> {
        let Ok(entries) = fs::read_dir(folder) else {
            return Ok(());
        };
        let mut paths: Vec<_> = entries
            .filter_map(|entry| entry.ok().map(|entry| entry.path()))
            .filter(|path| path.extension().is_some_and(|extension| extension == "md"))
            .collect();
        paths.sort();
        for path in paths {
            let name = path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .unwrap_or_default()
                .to_string();
            let text = fs::read_to_string(&path)
                .with_context(|| format!("reading skill {}", path.display()))?;
            self.add(parse(&name, &text, source, &path.display().to_string())?);
        }
        Ok(())
    }

    pub fn get(&self, name: &str) -> Option<&Skill> {
        self.by_name.get(name)
    }

    pub fn all(&self) -> impl Iterator<Item = &Skill> {
        self.by_name.values()
    }

    /// `devagentics skill list`: one skill a line, its source, its rules
    /// and what it is for.
    pub fn listing(&self) -> String {
        let mut text = String::new();
        for skill in self.all() {
            let mut rules = Vec::new();
            for (name, values) in [
                ("roles", &skill.roles),
                ("lanes", &skill.lanes),
                ("paths", &skill.paths),
            ] {
                if !values.is_empty() {
                    rules.push(format!("{name} {}", values.join(",")));
                }
            }
            let rules = if rules.is_empty() {
                "every order".to_string()
            } else {
                rules.join(" · ")
            };
            text.push_str(&format!(
                "{:<24} {:<10} {} ({rules})\n",
                skill.name,
                skill.source.label(),
                skill.description
            ));
        }
        text
    }

    /// `devagentics skill show`: a skill as its file would read.
    pub fn show(&self, name: &str) -> Result<String> {
        let Some(skill) = self.get(name) else {
            bail!("no skill {name}; skills: {}", self.names().join(", "));
        };
        Ok(format!(
            "{} ({}): {}\n\n{}\n",
            skill.name,
            skill.source.label(),
            skill.description,
            skill.body
        ))
    }

    pub fn names(&self) -> Vec<&str> {
        self.by_name.keys().map(String::as_str).collect()
    }

    /// The skills whose every set rule matches: the agent's role, its lane,
    /// and at least one of the order's files.
    pub fn fitting(&self, role: &str, lane: Option<&str>, paths: &[String]) -> Vec<&Skill> {
        self.all()
            .filter(|skill| skill.roles.is_empty() || skill.roles.iter().any(|name| name == role))
            .filter(|skill| {
                skill.lanes.is_empty()
                    || lane.is_some_and(|lane| skill.lanes.iter().any(|name| name == lane))
            })
            .filter(|skill| {
                skill.paths.is_empty()
                    || crate::checks::glob_set(&skill.paths)
                        .is_ok_and(|globs| paths.iter().any(|path| globs.is_match(path)))
            })
            .collect()
    }

    /// The text of skills a role always carries, in its order. An unknown
    /// name is refused, naming where skills are looked up.
    pub fn carried(&self, role: &str, names: &[String], repo: Option<&Path>) -> Result<String> {
        let mut text = String::new();
        for name in names {
            let Some(skill) = self.get(name) else {
                bail!(
                    "role {role} names skill {name}, which is not in devAgentics's built-in skills, ~/.devagentics/skills or {}/.devws/skills: fix the name in the role's skills = [...] (skills: {})",
                    repo.map_or_else(|| "<repo>".to_string(), |repo| repo.display().to_string()),
                    self.names().join(", ")
                );
            };
            text.push_str(&format!("\n\n## Skill: {}\n\n{}", skill.name, skill.body));
        }
        Ok(text)
    }
}

/// A task's skills: the built-in ones, the user's (the task's home) and its
/// primary repo's.
pub fn for_task(task: &crate::task::Task) -> Result<Skills> {
    // A task's folder is <home>/tasks/<id>.
    let root = task
        .dir()
        .parent()
        .and_then(Path::parent)
        .context("a task's folder is inside its home's tasks folder")?;
    let repo = task
        .config()?
        .repos
        .first()
        .map(|repo| repo.worktree.clone());
    Skills::load(&Home::at(root.to_path_buf()), repo.as_deref())
}

/// `role` with the text of the skills it carries added to its instructions,
/// for an agent starting now. A role without skills is returned as it is.
pub fn carry(role: &crate::roles::Role, home: &Home, repo: &Path) -> Result<crate::roles::Role> {
    if role.skills.is_empty() {
        return Ok(role.clone());
    }
    let skills = Skills::load(home, Some(repo))?;
    let text = skills.carried(&role.name, &role.skills, Some(repo))?;
    Ok(crate::roles::Role {
        instructions: format!("{}{text}", role.instructions),
        ..role.clone()
    })
}

/// A worker's `skill` action: the skill's text, and a log line saying who
/// read it for which order. An unknown name answers with the names there are.
pub fn read(task: &crate::task::Task, agent: &str, name: &str) -> Result<serde_json::Value> {
    let skills = for_task(task)?;
    let Some(skill) = skills.get(name) else {
        bail!("no skill {name}; skills: {}", skills.names().join(", "));
    };
    let order = task
        .state()?
        .open_order_of(agent)
        .map(|order| order.id.clone());
    task.transaction(|tx| {
        let what = order
            .as_deref()
            .map_or_else(String::new, |order| format!(" for {order}"));
        tx.log(
            crate::log::Kind::Skill,
            Some(agent),
            None,
            &format!("{agent} read skill {name}{what}"),
        );
        Ok(())
    })?;
    Ok(serde_json::json!({
        "name": skill.name,
        "description": skill.description,
        "source": skill.source.label(),
        "text": skill.body,
    }))
}

/// The skills that fit an order, one line each, and how to read one. Empty
/// when none fits.
pub fn index_block(skills: &[&Skill]) -> String {
    if skills.is_empty() {
        return String::new();
    }
    let mut block = String::from(
        "Skills for this order (know-how for this project: read one in full with worker action=skill name=<name> before you work on what it covers)\n<<<skills\n",
    );
    for skill in skills {
        block.push_str(&format!("- {}: {}\n", skill.name, skill.description));
    }
    block.push_str(">>>skills");
    block
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn skill_text(description: &str, rules: &str, body: &str) -> String {
        format!("+++\ndescription = \"{description}\"\n{rules}+++\n{body}\n")
    }

    #[test]
    fn a_skill_is_its_settings_and_its_text() {
        let skill = parse(
            "esp-idf-firmware",
            &skill_text(
                "Build and test the firmware",
                "roles = [\"executor\"]\npaths = [\"firmware/**\"]\n",
                "Run idf.py build.",
            ),
            Source::Repo,
            "f",
        )
        .unwrap();
        assert_eq!(skill.description, "Build and test the firmware");
        assert_eq!(skill.roles, vec!["executor".to_string()]);
        assert_eq!(skill.body, "Run idf.py build.");
    }

    #[test]
    fn a_wrong_skill_is_refused_with_the_rule_and_the_fix() {
        let refusal = |name: &str, text: &str| parse(name, text, Source::User, "x.md").unwrap_err();
        let error = format!("{:#}", refusal("Bad_Name", &skill_text("d", "", "t")));
        assert!(
            error.contains("lowercase letters, digits and hyphens"),
            "{error}"
        );
        let error = format!("{:#}", refusal("a", "no settings"));
        assert!(error.contains("starts with a +++ line"), "{error}");
        let error = format!("{:#}", refusal("a", "+++\nroles = []\n+++\ntext\n"));
        assert!(error.contains("needs description"), "{error}");
        let error = format!(
            "{:#}",
            refusal("a", "+++\ndescription = \"d\"\ncolour = 1\n+++\nt\n")
        );
        assert!(
            error.contains("takes description, roles, lanes and paths"),
            "{error}"
        );
        let long = "x".repeat(201);
        let error = format!("{:#}", refusal("a", &skill_text(&long, "", "t")));
        assert!(error.contains("at most 200 characters"), "{error}");
        let error = format!(
            "{:#}",
            refusal("a", &skill_text("d", "", &"x".repeat(17 * 1024)))
        );
        assert!(error.contains("split it into smaller skills"), "{error}");
        let error = format!("{:#}", refusal("a", &skill_text("d", "", "")));
        assert!(error.contains("has no text"), "{error}");
    }

    #[test]
    fn the_repos_skill_replaces_the_users_of_the_same_name() {
        let home_dir = tempfile::tempdir().unwrap();
        let repo = tempfile::tempdir().unwrap();
        let home = Home::at(home_dir.path().to_path_buf());
        fs::create_dir_all(home.skills_dir()).unwrap();
        fs::write(
            home.skills_dir().join("build.md"),
            skill_text("yours", "", "user text"),
        )
        .unwrap();
        fs::write(
            home.skills_dir().join("mine.md"),
            skill_text("only yours", "", "t"),
        )
        .unwrap();
        fs::create_dir_all(repo.path().join(".devws/skills")).unwrap();
        fs::write(
            repo.path().join(".devws/skills/build.md"),
            skill_text("the repo's", "", "repo text"),
        )
        .unwrap();
        let skills = Skills::load(&home, Some(repo.path())).unwrap();
        let build = skills.get("build").unwrap();
        assert_eq!(
            (build.source, build.body.as_str()),
            (Source::Repo, "repo text")
        );
        assert_eq!(skills.get("mine").unwrap().source, Source::User);
        let without_repo = Skills::load(&home, None).unwrap();
        assert_eq!(without_repo.get("build").unwrap().source, Source::User);
    }

    fn with(skills: &[(&str, &str)]) -> Skills {
        let mut all = Skills::default();
        for (name, rules) in skills {
            all.add(parse(name, &skill_text(name, rules, "t"), Source::Repo, name).unwrap());
        }
        all
    }

    #[test]
    fn an_order_gets_the_skills_whose_every_rule_matches() {
        let skills = with(&[
            ("anyone", ""),
            ("reviewers", "roles = [\"code-reviewer\"]\n"),
            ("firmware", "lanes = [\"firmware\"]\n"),
            ("desktop", "paths = [\"apps/desktop/**\"]\n"),
            ("both", "roles = [\"executor\"]\npaths = [\"apps/**\"]\n"),
        ]);
        let names = |role: &str, lane: Option<&str>, paths: &[&str]| -> Vec<String> {
            let paths: Vec<String> = paths.iter().map(|path| path.to_string()).collect();
            skills
                .fitting(role, lane, &paths)
                .iter()
                .map(|skill| skill.name.clone())
                .collect()
        };
        assert_eq!(
            names("executor", Some("desktop"), &["apps/desktop/src/main.rs"]),
            ["anyone", "both", "desktop"]
        );
        assert_eq!(
            names("code-reviewer", Some("firmware"), &[]),
            ["anyone", "firmware", "reviewers"]
        );
        assert_eq!(names("executor", None, &["docs/a.md"]), ["anyone"]);
    }

    #[test]
    fn the_index_names_each_skill_and_how_to_read_it() {
        let skills = with(&[("firmware", "")]);
        let block = index_block(&skills.all().collect::<Vec<_>>());
        assert!(block.contains("- firmware: firmware"), "{block}");
        assert!(block.contains("worker action=skill name=<name>"), "{block}");
        assert_eq!(index_block(&[]), "");
    }

    #[test]
    fn every_built_in_skill_loads_and_a_repo_can_replace_one() {
        let home_dir = tempfile::tempdir().unwrap();
        let home = Home::at(home_dir.path().to_path_buf());
        let skills = Skills::load(&home, None).unwrap();
        assert_eq!(
            skills.names(),
            [
                "acceptance-tests",
                "backend-standards",
                "frontend-standards",
                "reviewing-a-candidate",
                "runner-images",
                "shared-standards"
            ]
        );
        assert!(skills.get(SHARED_STANDARDS).unwrap().body.contains("SOLID"));
        let reviewer: Vec<&str> = skills
            .fitting("code-reviewer", None, &[])
            .iter()
            .map(|skill| skill.name.as_str())
            .collect();
        assert!(reviewer.contains(&"reviewing-a-candidate"), "{reviewer:?}");
        assert!(!reviewer.contains(&"runner-images"), "{reviewer:?}");

        let repo = tempfile::tempdir().unwrap();
        fs::create_dir_all(repo.path().join(".devws/skills")).unwrap();
        fs::write(
            repo.path().join(".devws/skills/backend-standards.md"),
            skill_text("our backend rules", "", "Use the service layer."),
        )
        .unwrap();
        let skills = Skills::load(&home, Some(repo.path())).unwrap();
        let backend = skills.get("backend-standards").unwrap();
        assert_eq!(
            (backend.source, backend.body.as_str()),
            (Source::Repo, "Use the service layer.")
        );
    }

    #[test]
    fn an_agent_starts_with_its_roles_skills() {
        let home_dir = tempfile::tempdir().unwrap();
        let home = Home::at(home_dir.path().to_path_buf());
        let repo = tempfile::tempdir().unwrap();
        let role = crate::roles::parse(
            "hammer",
            "+++\nagent = \"claude\"\nwrites = true\nskills = [\"acceptance-tests\"]\n+++\nYou build.\n",
            crate::roles::Source::Home,
            "hammer.md",
        )
        .unwrap();
        let started = carry(&role, &home, repo.path()).unwrap();
        assert!(started.instructions.starts_with("You build."));
        assert!(
            started.instructions.contains("## Skill: acceptance-tests"),
            "{}",
            started.instructions
        );
        let plain = crate::roles::Role {
            skills: vec![],
            ..role.clone()
        };
        assert_eq!(carry(&plain, &home, repo.path()).unwrap(), plain);
        let wrong = crate::roles::Role {
            skills: vec!["acceptance-test".into()],
            ..role
        };
        let error = carry(&wrong, &home, repo.path()).unwrap_err().to_string();
        assert!(
            error.contains("role hammer names skill acceptance-test"),
            "{error}"
        );
    }

    #[test]
    fn the_cli_lists_every_skill_and_shows_one() {
        let skills = with(&[("firmware", "lanes = [\"firmware\"]\n"), ("anyone", "")]);
        let listing = skills.listing();
        assert!(
            listing.contains("anyone") && listing.contains("(every order)"),
            "{listing}"
        );
        assert!(
            listing.contains("the repo's") && listing.contains("(lanes firmware)"),
            "{listing}"
        );
        assert!(
            skills
                .show("firmware")
                .unwrap()
                .contains("firmware (the repo's): firmware\n\nt")
        );
        assert!(
            skills
                .show("nope")
                .unwrap_err()
                .to_string()
                .contains("skills: anyone, firmware")
        );
    }

    #[test]
    fn a_role_carries_its_skills_and_an_unknown_one_is_refused() {
        let skills = with(&[("firmware", "")]);
        let text = skills
            .carried("executor", &["firmware".into()], None)
            .unwrap();
        assert!(text.contains("## Skill: firmware\n\nt"), "{text}");
        let error = skills
            .carried("executor", &["firmwear".into()], Some(Path::new("/repo")))
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("role executor names skill firmwear")
                && error.contains("/repo/.devws/skills")
                && error.contains("skills: firmware"),
            "{error}"
        );
    }
}
