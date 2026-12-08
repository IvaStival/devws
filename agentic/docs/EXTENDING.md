# Architecture: Extending devAgentics

Most of devAgentics is generic: roles are files, checks are per repo, AI
programs sit behind one trait, and devws is reached through another. This
page says what you can change without touching the rules, and, for each kind
of extension, the exact files to change and the tests to add. Every recipe
ends with `scripts/check.sh` passing.

---

## Overview

```mermaid
flowchart TB
    accTitle: Where devAgentics can be extended
    accDescr: Roles, check profiles and settings are data a user or repo can add without code. AI programs, leader tools, worker actions, workflow actions, state fields and board views are code, each with one place to add it and a test that fails when a second place is forgotten.

    subgraph data["Data: no code change"]
        role["A role<br/>~/.devagentics/roles/ or .devws/roles/"]
        checks["A check profile<br/>configure_checks, task.toml"]
        setting["A value of an existing setting<br/>task.toml, devagentics task …"]
    end

    subgraph code["Code: one place, one test"]
        program["An AI program<br/>providers/&lt;kind&gt;.rs + devws module"]
        tool["A leader tool<br/>mcp.rs"]
        action["A worker action<br/>worker_tools.rs"]
        workflow["A workflow action<br/>workflow.rs"]
        field["A state field<br/>state.rs, execution.rs"]
        view["A board view<br/>board_view.rs"]
        new_setting["A new setting<br/>task.rs, main.rs"]
    end

    gate["scripts/check.sh passes"]

    data --> gate
    code --> gate
```

---

## Why this approach?

| Need | What the design does |
| --- | --- |
| Each project has its own specialists | Roles are Markdown files; a repo's own win over the user's, which win over the samples |
| Each repo has its own build and tests | Checks are named profiles per repo (and per lane), set by the leader, not built in |
| A new AI program comes out | One module on each side, behind `Provider` and devws's hooks; a test pairs them |
| A rule must hold whatever the model does | Tools and actions check the rule in code; a new one gets a refusal test |
| Old tasks must keep working after an upgrade | State fields default when missing; unknown top-level fields survive an older build |

---

## What is generic and what is fixed

| Part | Generic: change it as data | Fixed: change it in code |
| --- | --- | --- |
| Roles | Program, model, effort, group, `writes`, instructions, fallbacks | The leader's role is built in (`roles::LEADER`); `code-reviewer`, `infra` and `expert` have behavior tied to their names |
| Checks | Commands, environments, which profiles run per order, per candidate, per milestone, per lane | Evidence binding, the limits in `check_profiles::validate` |
| Runner | Image, source and protected paths, memory, CPUs, lane images | No network, no live project mounts, the isolation preflight |
| Programs | Which account each role runs on, per group | How each program is launched (`Provider::arguments`) and whether reviewed tasks may run it (`ReviewedAdapter`) |
| Workflow | The plan, its items, milestones and slices | Step and agent states, who approves what, the review and merge rules |

---

## Practical guides

### How to add a role

A generic role needs no code.

1. Write `<name>.md`. The name uses lowercase letters, digits, `-` and `_`.
   It starts with TOML between `+++` lines, then the instructions, which
   must not be empty:

   ```text
   +++
   agent = "codex"
   group = "floor"
   writes = true
   description = "One line for the board"
   +++
   You are …
   ```

   The keys are those of `FrontMatter` in `roles.rs`: `agent` (required),
   `model`, `effort`, `writes`, `group` (`cto`, `senior` or `floor`),
   `sandbox`, `approvals`, `description`, `fallback`, `alternatives`,
   `references`. An unknown key is an error.
1. Respect the group rules in `roles::parse`: a senior never writes (only
   the `expert` is a senior that writes); the floor always writes; only
   workers take `alternatives`. With no `group`, a role that writes is floor
   and one that doesn't is senior.
1. Put it where it applies:

   | Place | Applies to |
   | --- | --- |
   | `~/.devagentics/roles/<name>.md` | Every task of this user |
   | `<repo>/.devws/roles/<name>.md` | Tasks on that repo; wins over the user's |
   | `agentic/roles/samples/<name>.md` | A sample shipped with devAgentics |

1. To install a sample on every new reviewed task, add it to the list in
   `roles::provision_specialists` with the standards it gets
   (`roles/standards/`). It never overwrites a file the user has.
1. A floor role runs on its program's floor family (`roles::floor_model`,
   `Role::worker_candidates`): another model named there is replaced.
1. Tests in `roles.rs`: load it with `home_with` and `Roles::load`, and
   assert its group and `writes`; `only_the_leader_is_built_in_and_the_samples_parse`
   and `a_senior_never_writes_and_the_floor_always_does` must still pass.

### How to add an AI program

1. **devws:** add `config/tmuxinator/agents/<n>-<kind>/agent.sh` with the
   required hooks (`program`, `default_home`, `launch`, `interrupt_keys`)
   and the optional ones that apply. See
   [`INTEGRATION.md`](INTEGRATION.md).
1. **devAgentics:** add `agentic/src/providers/<kind>.rs` implementing
   `Provider`, then in `providers/mod.rs` a `Kind` variant, its line in
   `Kind::provider` and its place in `Kind::ALL`. The place follows the
   module folder's number.
1. Decide whether reviewed tasks may run it. `reviewed_worker` and
   `reviewed_leader` default to `None`: the program then runs only in legacy
   tasks, as Antigravity does. A new `ReviewedAdapter` also needs its turn in
   `worker_tools.rs` (beside `claude_turn`, `codex_turn`, `opencode_turn`)
   and its leader arguments in `start.rs`.
1. Prices for its models, if it reports usage, go in
   `config/tmuxinator/agent_prices.tsv`; an unlisted model stays unpriced.
1. Tests:

   | Test | Fails when |
   | --- | --- |
   | `providers::tests::devws_has_a_module_for_every_provider` | The two sides list different programs |
   | `providers::tests::every_kind_is_known_by_its_provider_s_name` | `Kind::parse` does not find it |
   | `scripts/test_agent_modules.sh` | A hook is missing, or a shared script branches on the program |
   | A suite of its own, like `scripts/test_antigravity.sh` | Its hooks misbehave |
   | A settings test in `roles.rs`, like `antigravity_settings_are_agy_s_models_efforts_and_modes` | Its models, efforts or modes are wrong |

### How to add a leader tool

1. In `mcp.rs`, `tools()`: add `tool(name, description, properties, required)`.
   The description is what the leader reads: say when to use it and what
   it refuses.
1. In `mcp.rs`, `effect()`: name its effect. `System` stays in the project
   and runs at once. `External` needs the user's approval for that exact
   call (`Server::authorized_call`, then `authorize_action`). A tool missing
   here fails `every_leader_tool_has_an_effect`; without the test it would
   run unlabelled, and telemetry would count it as `unknown_tool`
   (`leader_operation`).
1. In `Server::call_inner`: a match arm that calls the module that does the
   work. Keep the arm thin; the rule lives in that module.
1. In `agentic/roles/leader.md`: when the leader should use it, in the
   reviewed part if it is for reviewed tasks.
1. No permission list changes: each program allows the whole
   `devagentics` server (`worker_tools::leader_arguments` for Claude, the
   `devagentics_*` rule in `opencode_worker.rs`).
1. Tests:
   - add its name at its place in `mcp::tests::it_lists_the_leaders_tools_with_their_schemas`;
   - call it through the fixture (`Fixture::call`) for success and for each
     refusal, asserting the wording;
   - for a core tool, add it to
     `roles::tests::the_leader_knows_its_tools_and_the_executor_its_report`.
1. Document it in [`LEADER.md`](LEADER.md).

### How to add a worker action

1. In `worker_tools::call`: a match arm. Guard it by role first with
   `ensure!` on `worker.writes` or `worker.role`, as `plan_write`,
   `report` and `image_build` do. An unknown action is refused with "action
   is not in the worker capability catalog".
1. If it needs devws (the team's memory), route it in `worker_tools::call_in`.
1. Describe it in the `worker` tool's description in `worker_tools::mcp`.
1. Add it to `worker_operation`, or telemetry counts it as
   `unknown_worker_action`.
1. Tell the roles that use it, in `agentic/roles/samples/` or
   `agentic/roles/standards/`.
1. Tests in `worker_tools.rs`: the allowed role succeeds; another role is
   refused with the rule in the message.

### How to add an `application_workflow` action

1. In `workflow::call`: a match arm. An unknown action is refused with
   "unknown workflow action".
1. Describe it in the `application_workflow` description in `mcp::tools`.
1. If it reaches outside the project (writes devAgentics's home, opens a
   port, changes the Docker daemon), add it to `Server::leaves_project`, so
   it needs the user's approval for that exact call.
1. For an action read often, give it its own name in `mcp::leader_operation`,
   so the bench counts it apart.
1. Tell the leader in `agentic/roles/leader.md`.
1. Test in `workflow.rs`: `call(&task, "<action>", &json!({…}))`, for the
   result and each refusal.

### How to add a state field safely

1. Add it to `State` in `state.rs`. `State` is `#[serde(default)]`, so a
   `state.json` without it loads; the type needs a `Default`. Leave empty
   collections out of the file with `skip_serializing_if`, as `previews`
   does.
1. An older build that saves the state keeps a top-level field it does not
   know: it lands in `newer_fields` (`#[serde(flatten)]`) and is written
   back. `task::tests::a_transaction_keeps_the_fields_a_newer_build_wrote`
   covers this.
1. Nested types are stricter. `Application`, `Contract`, `Decision`,
   `Milestone`, `Slice`, `CheckCard` (`execution.rs`) and the runner's
   `Configuration` (`runner.rs`) are `deny_unknown_fields`: an older build
   cannot read a state where one of them has a field it doesn't know. Give a
   new nested field `#[serde(default, skip_serializing_if = …)]`, so it is
   absent until used, and expect an older build to fail once it is written.
1. Write state only inside `Task::transaction`.
1. Test that a `state.json` written without the field loads, and that the
   field round-trips. Document it in [`STATE.md`](STATE.md).

### How to add a check profile for a repo

The leader does this with `configure_checks` (`check_profiles::configure`);
it is stored in `task.toml` under `[check_profiles.<repo>]`.

1. Write a `RepositoryChecks`:

   ```json
   {
     "environments": {"testing": {}},
     "checks": {
       "lint": {"command": "npm run lint", "environment": "testing", "timeout_seconds": 180},
       "test": {"command": "npm test", "environment": "testing", "test_evidence": true}
     },
     "selected": ["lint", "test"],
     "candidate": ["lint"]
   }
   ```

   | Key | Meaning |
   | --- | --- |
   | `checks` | Named profiles: `command`, `environment`, `timeout_seconds` (900 by default), `requires`, `test_evidence` |
   | `environments` | Variables by name: `values`, and `sources` naming a parent variable |
   | `selected` | Profiles each order runs |
   | `candidate` | Profiles each merge candidate runs before its review |
   | `system` | Profiles that start the application for a milestone |
   | `lanes` | A lane's own commands for profile names |

1. `check_profiles::validate` refuses: more than 32 selected or candidate
   profiles, more than 8 system ones, a name outside 1 to 64 letters,
   digits, `-` and `_`, an unknown environment, `DEVAGENTICS_RESULT` as a
   variable. A lane in `lanes` must exist (`add_lane` first).
1. A profile with `test_evidence` must write the JSON test counts to
   `$DEVAGENTICS_RESULT`.
1. Once the baseline is approved, the checks must equal the baseline's
   `check_configuration`: change them through a revision first.
1. Without `candidate` profiles, reviewed work is first tested together at
   the milestone; `application_workflow status` warns about it.

`agentic/bench/fixtures/publisher-gaps/checks.json` is a working example.

### How to add a board view

1. In `board_view.rs`: a `View` variant, its place in `View::ALL` and its
   name in `View::name`. Tab cycles `View::ALL`; `devagentics board --view`
   takes the name (clap `ValueEnum`).
1. Its rows in `board_view::entries`, and its caption in `header`'s match.
   Row ids must be stable, so a refresh keeps the selection.
1. The data it needs: a field of `Board`, filled in `Board::build`
   (`board.rs`). Put its logic in a module of its own when it grows, as
   `board_plan.rs` and `board_usage.rs` do.
1. Keys of its own go in `board_tui.rs`.
1. Tests in `board_view_tests.rs`: build `board()`, set the fields, assert
   on `entries(&board, View::…, …)`. `a_narrow_header_still_names_every_view`
   checks it appears in the header.

### How to add a setting

| Kind | Files | Test |
| --- | --- | --- |
| A `task.toml` key | A field of `TaskConfig` in `task.rs` with `#[serde(default = …)]` and a `DEFAULT_` constant; the struct literals the compiler then lists (`start::start_task_with_workflow` and test helpers) | A task file without the key loads with the default |
| A per-task switch the user flips | A `TaskAction` variant in `main.rs`, changing the config (like `Routing`) or the state in a transaction (like `LeaderCli`) | The command changes the value and refuses where it must |
| An environment variable | Read it at the boundary, named `DEVAGENTICS_*`, like `DEVAGENTICS_HOME` in `home.rs` | A test with the variable set and unset |
| A setting in devws's menu | devws's scripts and `docs/guide/` | `scripts/test_guide.sh` fails until the guide names it |

Then document it in [`CONFIGURATION.md`](CONFIGURATION.md) and, when users
set it, in [`usage.md`](usage.md). An older build that rewrites `task.toml`
drops keys it does not know: `TaskConfig` keeps no unknown fields.

---

## References

| File | Responsibility |
| --- | --- |
| [`../src/roles.rs`](../src/roles.rs) | Role files, groups, the writes rule, `provision_specialists` |
| [`../roles/samples/`](../roles/samples/) | The sample roles |
| [`../src/providers/mod.rs`](../src/providers/mod.rs) | `Kind`, `Provider`, `ReviewedAdapter`, the pairing test |
| [`../src/mcp.rs`](../src/mcp.rs) | The leader's tools, effects and dispatch |
| [`../src/worker_tools.rs`](../src/worker_tools.rs) | The worker tool and its actions |
| [`../src/workflow.rs`](../src/workflow.rs) | `application_workflow` actions |
| [`../src/state.rs`](../src/state.rs) | `State` and `newer_fields` |
| [`../src/execution.rs`](../src/execution.rs) | The baseline types and their strict fields |
| [`../src/check_profiles.rs`](../src/check_profiles.rs) | Check profiles and their validation |
| [`../src/board_view.rs`](../src/board_view.rs) | Board views and rows |
| [`../src/task.rs`](../src/task.rs) | `task.toml` settings |
| [`INTEGRATION.md`](INTEGRATION.md) | devws's side of an AI program |
| [`TESTING.md`](TESTING.md) | How to run the tests each recipe adds |
