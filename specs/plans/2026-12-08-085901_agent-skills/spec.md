# Spec: Skills for the team's agents

- **Date:** 08-12-2026
- **Branch:** feat/agent-skills
- **Status:** Specified

## Context

Agents re-learn the same project know-how on every order: how to build and
test the firmware or the Tauri app, which check runs what, what "done"
means for a test, what to look for when reviewing pairing or auth code. In
real runs, only 48% of steps were accepted on the first try, and
reviewers found 9 weakened tests on one team. A missing tool in an image
(`shellcheck`) blocked work that a written recipe would have prevented.

Claude Code's own skills can't help here, and shouldn't:

- Workers and the leader start with `--tools ""`, `--setting-sources ""`
  and `--disable-slash-commands` (`worker_tools.rs`). That's what keeps the
  guarantees.
- A native skill can bring scripts and tools.
- The user's personal skills would leak into every project.
- Native skills work only for Claude, not for Codex or OpenCode.

devAgentics already has the pattern skills use, and this change adds one
more case of it:

- **Roles** (always loaded);
- **standards** (always loaded, by role);
- **the leader's guides**, loaded on demand: a short index, and the full text
  when needed (`application_workflow action=guide`);
- **area knowledge**, attached to each order (`notes::knowledge_for` in the
  leader's `send_order`).

A **skill** is a Markdown file of know-how that devAgentics offers to the
agents it fits, which read it in full only when they need it.

## Requirements

1. **A skill is a Markdown file with front matter,** like a role:

   ```markdown
   +++
   description = "Build and test the ESP-IDF firmware: idf.py targets, the test runner, its flags"
   roles = ["executor", "code-reviewer"]   # optional: only these roles
   lanes = ["firmware"]                     # optional: only orders in these lanes
   paths = ["firmware/**"]                  # optional: orders whose files match
   +++
   How to build the firmware…
   ```

   - The name is the file name (`esp-idf-firmware.md` is `esp-idf-firmware`):
     lowercase letters, digits and hyphens.
   - `description` is required, one line of at most 200 characters.
   - The body is at most 16 KB.
   - An unknown key, a bad name or a missing description is refused with a
     message that names the file, the rule it breaks and the fix.

2. **Three sources.** Each overrides the one before when a skill has the
   same name:
   - **built in**: shipped with devAgentics in `agentic/skills/`, compiled
     into the program;
   - **the user's**: `~/.devagentics/skills/`;
   - **the repo's**: `.devws/skills/`, read from the task's primary repo, as
     repo roles are.

   So a project can replace a built-in skill, its standards included.

3. **An order lists the skills that fit it.** When the leader's
   `send_order` runs, devAgentics picks the skills whose rules all match:
   - the role of the agent it goes to, when `roles` is set;
   - the agent's lane, when `lanes` is set;
   - at least one of the order's `allowed`, `read` or item files, when
     `paths` is set.

   A skill with no rules fits every order. The fitting skills are appended
   to the order as a short fenced index: one line each, the name and the
   description, and how to read them. The full text is not appended.

4. **A worker reads a skill when it needs it:** `worker` action `skill`
   with `name`. It's open to every role, and works the same for Claude,
   Codex and OpenCode workers.
   - It returns the skill's full text.
   - Asking for a skill that doesn't exist answers with the names that do.
   - Each read is a line in `log.jsonl` (who read which skill, for which
     order), so a run shows which skills are used.

5. **A role can always carry skills:** `skills = ["esp-idf-firmware"]` in a
   role's front matter appends those skills' full text to the role's
   instructions when the agent starts, like the standards. An unknown name
   refuses the start with a message naming the missing skill and where
   skills are looked up.

6. **The standards become built-in skills.**
   - `roles/standards/shared.md`, `backend.md` and `frontend.md` become the
     built-in skills `shared-standards`, `backend-standards` and
     `frontend-standards`.
   - Today `shared.md` is appended to every worker's turn
     (`worker_tools::turn_text`). That text now comes from the
     `shared-standards` skill, from whichever source wins, and is still
     left out when the role already holds it.
   - `provision_specialists` writes new role files with
     `skills = ["backend-standards"]` (and so on) instead of pasting the
     standards in.
   - Role files already installed keep their pasted copy and are not
     rewritten.
   - The proposal example JSON files stay where they are: they're not
     know-how for an agent.

7. **devAgentics ships a few skills of its own**, from what went wrong in
   real runs (see `agentic/docs/LESSONS.md` on #75):
   - `acceptance-tests`: what "done" means for a test, protected tests, and
     never weakening an assertion to make a check pass. For writers and the
     code-reviewer.
   - `reviewing-a-candidate`: the reviewer's checklist (the contract, the
     tests, integration, the error paths) and how to write a finding. For
     the code-reviewer.
   - `runner-images`: how to build a lane image that has every tool its
     checks call, and try it before handing it over. For infra.

8. **The board shows the skills.**
   - When `send_order` offers skills, the log gets one line naming them.
   - Each read gets its own line.
   - A step's details on the board show `Skills: offered a, b · read a`.
     The board reads this from the log, as it already does for reports.
   - The Activity view shows both lines.

9. **The leader has skills too.** Skills with `roles = ["leader"]`:
   - are listed in the leader's `application_workflow action=guide` index;
   - are read with `action=guide topic=<skill name>`, next to the built-in
     guide parts.

10. **CLI:**
   - `devagentics skill list [--repo <path>]` lists each skill: its name,
     source, description and rules.
   - `devagentics skill show <name> [--repo <path>]` prints it.

## Constraints

- **Text only.** A skill never adds a tool, a script, a network access or a
  file to the container snapshot. The leader keeps no shell, and the sealed
  runner is unchanged.
- **Nothing is stored in the task state:** skills are read from their files
  when an order is sent or a worker asks.
- **No change for tasks without skills:** no skill block in orders, and
  roles unchanged.
- **Role files already installed are not rewritten:** they keep their
  pasted standards. Only new installs use `skills = [...]`.

## Files Involved

| File | Action |
| ---- | ------ |
| `agentic/src/skills.rs` | Create: parse, validate, load (built in, user, repo), match an order, the index block |
| `agentic/skills/*.md` | Create: `shared-standards`, `backend-standards`, `frontend-standards` (moved from `roles/standards/`), `acceptance-tests`, `reviewing-a-candidate`, `runner-images` |
| `agentic/roles/standards/*.md` | Delete the three Markdown files (moved); the proposal JSON files stay |
| `agentic/roles/samples/*.md` | Modify: the specialists' front matter names their skills |
| `agentic/src/board.rs`, `agentic/src/board_view.rs` | Modify: a step's details show the skills offered and read, from the log |
| `agentic/src/home.rs` | Modify: `skills_dir()` |
| `agentic/src/mcp.rs` | Modify: the leader's `send_order` appends the fitting skills' index |
| `agentic/src/worker_tools.rs` | Modify: the `skill` worker action, and its catalog text |
| `agentic/src/roles.rs` | Modify: the role front-matter `skills` key; append the skills' text at start; `provision_specialists` writes `skills = [...]` |
| `agentic/src/workflow.rs` | Modify: the leader's `guide` lists and serves leader skills |
| `agentic/src/main.rs` | Modify: `devagentics skill list|show` |
| `agentic/src/log.rs` | Modify: a log kind for a skill read, if none fits |
| `agentic/docs/usage.md` | Modify: a Skills section |

## Success Criteria

- [ ] A skill file is parsed and validated; each refusal names the file, the
      rule and the fix (tests).
- [ ] The repo's skill wins over the user's of the same name (test).
- [ ] `send_order` appends the index of exactly the skills that fit: by
      role, lane and paths; nothing when none fits (tests).
- [ ] `worker action=skill` returns the text, logs the read, and answers an
      unknown name with the list (tests). It works from a Codex and an
      OpenCode worker's catalog too.
- [ ] A role with `skills = [...]` starts with their text; an unknown skill
      refuses the start (tests).
- [ ] The leader's guide index lists leader skills and serves them (test).
- [ ] The standards come from the built-in skills. A repo skill named
      `backend-standards` replaces the built-in one for that task (test).
      A worker's turn still carries the shared standards exactly once (the
      existing tests keep passing).
- [ ] The three new built-in skills load, and match the roles they name
      (test).
- [ ] A step's details on the board show the skills offered and read
      (test).
- [ ] `devagentics skill list|show` work, and the docs test
      (`test_agentic_docs.sh`, once #75 lands) covers the new command.
- [ ] `./scripts/check.sh` passes.
