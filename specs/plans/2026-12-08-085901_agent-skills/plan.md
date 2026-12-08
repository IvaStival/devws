# Plan: Skills for the team's agents

- **Date:** 08-12-2026
- **Branch:** feat/agent-skills
- **Status:** Executed
- **Spec:** `spec.md` in this folder

## Context

A new module, `skills.rs`, loads skills from three sources, validates them
and matches them to an order. Then it is wired in:

- the leader's `send_order` (the index);
- the worker tool (`skill` action);
- roles (the `skills` key, and provisioning);
- the leader's guide;
- the CLI;
- the board (from the log).

The standards move into built-in skills, and three new built-in skills come
from the lessons. Each step is written test first and ends with
`cargo test` passing.

## Step 1: `skills.rs`: a skill, its sources, its rules (tests first)

**Files:** `agentic/src/skills.rs` (new), `agentic/src/main.rs` (`mod skills`),
`agentic/src/home.rs` (`skills_dir()`)

**Actions:**
- `pub struct Skill { name, description, roles, lanes, paths, body, source }`
  and `pub enum Source { BuiltIn, User, Repo }`.
- `parse(name, text, source) -> Result<Skill>` validates:
  - the TOML front matter between `+++` lines, with
    `#[serde(deny_unknown_fields)]`;
  - the name (lowercase letters, digits, hyphens);
  - the description (required, at most 200 characters);
  - the body (at most 16 KB).

  Each refusal names the file, the rule and the fix.
- `Skills::load(home, repo) -> Result<Skills>`: built-in skills, then the
  user's, then the repo's, by name, a later source replacing an earlier one.
- `Skills::get(name)` and `Skills::names()`.
- `Skills::fitting(role, lane, paths) -> Vec<&Skill>`: every set rule must
  match. Paths are matched with the glob matching the runner already uses;
  find it and reuse it.
- `index_block(&[&Skill]) -> String`: a fenced block of one line per skill
  (`name: description`), and how to read one (`worker action=skill
  name=…`). Use `notes::fenced`.
- Tests:
  - parsing, and each refusal's wording;
  - the source order (repo over user over built in);
  - matching by role, lane and paths, and with no rules;
  - the index block.

**Verification:** `cargo test --bin devagentics skills::`

## Step 2: The built-in skills, the standards included (tests first)

**Files:**
- `agentic/skills/shared-standards.md`, `backend-standards.md` and
  `frontend-standards.md`: moved from `agentic/roles/standards/*.md`, with
  front matter added;
- `agentic/skills/acceptance-tests.md`, `reviewing-a-candidate.md`,
  `runner-images.md`: new;
- `agentic/src/skills.rs`: the `BUILT_IN` list, using `include_str!`;
- `agentic/src/worker_tools.rs`: `turn_text` takes the `shared-standards`
  skill's body;
- `agentic/src/roles.rs`: `provision_specialists`.

**Actions:**
- `git mv` the three standards into `agentic/skills/`, adding front matter:
  - a description;
  - `roles` for the domain ones: `backend-standards` for backend-data,
    api-integration, code-reviewer and expert; `frontend-standards` for
    frontend-ui, code-reviewer and expert.
- Write the three new skills, short and concrete, from the lessons:
  - `acceptance-tests`: for the floor roles, the expert and the
    code-reviewer;
  - `reviewing-a-candidate`: for the code-reviewer;
  - `runner-images`: for infra.
- In `turn_text`, the shared standards come from the winning
  `shared-standards` skill (loaded once per panel). The existing
  "role already holds it" check stays.
- `provision_specialists` writes each template with `skills = [...]` in its
  front matter instead of pasting the standards. Installed files are not
  touched (`create_new`, as today).
- Tests:
  - every built-in skill parses;
  - the provisioned roles name their skills and no longer paste them;
  - a repo `backend-standards` replaces the built-in one;
  - the existing turn-text tests pass (the shared standards appear exactly
    once).

**Verification:** `cargo test --bin devagentics -- skills roles worker_tools`

## Step 3: Roles carry skills (tests first)

**Files:** `agentic/src/roles.rs`

**Actions:**
- `FrontMatter` and `Role` gain `skills: Vec<String>`. An empty list is the
  default, so old role files still load.
- When an agent starts, the role's instructions get the full text of each
  named skill. Find where a worker's role text is assembled for its launch
  (`worker_launches`, `Team::spawn_agent_on`) and do it there, once per
  start.
- An unknown name refuses the start: `role backend-data names skill
  backend-standarts, which is not in agentic's built-ins,
  ~/.devagentics/skills or <repo>/.devws/skills: fix the name in the
  role's skills = [...]`.
- Tests: a role's skills are appended at start; an unknown name is refused
  with that wording; a role without `skills` is unchanged.

**Verification:** `cargo test --bin devagentics roles`

## Step 4: Orders list the fitting skills; workers read them (tests first)

**Files:** `agentic/src/mcp.rs`, `agentic/src/worker_tools.rs`,
`agentic/src/log.rs`

**Actions:**
- In the leader's `send_order` (`Server::call_inner`), right after the area
  knowledge block: load the skills, take the ones fitting the agent's role,
  its lane and the order's paths, and append `index_block`. Skills a role
  already carries are left out of the index.
- Log one line for the order: `skills offered to o<id>: a, b`. Use a new
  `Kind::Skill` (add it to `log.rs`) for both this line and the reads.
- In the worker tool:
  - a `skill` action (input `name`) for every role, returning the body;
  - an unknown name answers `no skill <name>; skills: a, b, c`;
  - each read logs `<agent> read skill <name> for o<id>`;
  - the action is added to the catalog text the worker sees, and to
    `worker_operation`.
- Tests:
  - an order gets the index of exactly the fitting skills, and none when
    nothing fits;
  - carried skills are not repeated;
  - the `skill` action's text and its log line;
  - the unknown-name answer;
  - the action is in the catalog for a Claude, a Codex and an OpenCode
    worker.

**Verification:** `cargo test --bin devagentics -- mcp worker_tools skills`

## Step 5: The leader's skills (tests first)

**Files:** `agentic/src/workflow.rs`

**Actions:**
- `guide` with a topic that isn't a built-in part looks for a skill whose
  `roles` include `leader` and serves its body.
- The unknown-topic answer lists both the parts and the leader skills.
- Tests: a leader skill is served; one meant for other roles is not; the
  topic list.

**Verification:** `cargo test --bin devagentics workflow`

## Step 6: `devagentics skill list|show` (tests first)

**Files:** `agentic/src/main.rs`

**Actions:**
- A `Skill` subcommand with:
  - `list [--repo <path>]`: name, source, description and rules, one per
    line;
  - `show <name> [--repo <path>]`: the full file.
- Test: the CLI integration test (`tests/flow.rs`, or the `main.rs` tests)
  lists a built-in skill and shows it.

**Verification:** `cargo test`

## Step 7: The board shows the skills (tests first)

**Files:** `agentic/src/board.rs`, `agentic/src/board_view.rs`,
`agentic/src/board_view_tests.rs`

**Actions:**
- When the board loads the log (as it does for reports), it collects for
  each order the skills offered and the skills read, from `Kind::Skill`
  lines.
- A step's details on the board show `Skills: offered a, b · read a`.
- Tests: the details line; no line for a step without skills.

**Verification:** `cargo test --bin devagentics board`

## Step 8: Docs

**Files:** `agentic/docs/usage.md`, `agentic/roles/samples/*.md` (only if
a template mentions the standards).

**Actions:**
- A **Skills** section in `usage.md`:
  - what a skill is, its front matter and the three sources;
  - how orders list skills and workers read them;
  - roles that carry skills, and the leader's skills;
  - the built-in skills;
  - `skill list|show`;
  - where the board shows them.
- Once #75 is merged: `WORKERS.md` (the action), `CONFIGURATION.md` (the
  role key), `CLI.md` and `EXTENDING.md` ("How to add a skill"). That goes
  in this PR or a follow-up, whichever lands second.

## Final Verification

1. `cd agentic && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test`.
1. `./scripts/check.sh` passes.
1. By hand, with a temporary `DEVAGENTICS_HOME` and a repo holding
   `.devws/skills/`:
   - `devagentics skill list` shows built-in, user and repo skills, the
     override applied;
   - `devagentics skill show backend-standards` shows the repo's version.
1. Commit, push, open the PR.

## Commits

- `a505ade` skills, the standards among them, and roles that carry them
- `7a0fa57` orders list the skills that fit, workers and the leader read them
- `500f3a0` skills in usage.md
