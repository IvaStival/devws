# Spec: devAgentics built-in `grilling` skill

- **Date:** 09-12-2026
- **Branch:** feat/agentic-grilling-skill
- **Status:** Specified

## Context

Local Claude has a `grilling` skill (`~/.agents/skills/grilling`, called by
`grill-me`): interview the user as a design tree, one round per frontier, each
question numbered with a recommendation, until nothing is silently assumed.

devAgentics grills the user in two places, but only through a few lines in
`roles/leader.md`:

- **Whole-system grilling**: a read-only planner interviews the user before
  the first plan, its questions relayed by the leader (`ask_user`).
- **Slice "Grill me"**: the leader asks at most 7 questions in its pane,
  recorded with `slice_grill` / `slice_answer`.

The model already has the tree (decisions with `prerequisites`, `round`,
`one_way`, `interview_frontier`, `assumed_decisions`). What is missing is the
method written down for the agents that grill.

User decisions: the planner and the leader get it; the text is adapted to
devAgentics's rules, not copied verbatim.

## Requirements

1. A built-in skill `grilling` (`agentic/skills/grilling.md`), with
   `roles = ["leader", "planner"]`. It holds the local skill's method, adapted:
   - the design tree, frontier and rounds; a question whose answer depends on
     another open question waits for a later round;
   - the round format: numbered `❓ **Q1** - **title**: body`, then
     `➡️ recommendation`, worded so "yes" accepts it;
   - facts are the agent's job, never the user's: the planner reads the repo
     itself; the leader reads files or orders a read-only step, and asks the
     questions that don't depend on it meanwhile;
   - devAgentics's limits: each question is recorded as a decision with its
     `prerequisites`; only `one_way` decisions wait for the user, reversible
     ones take their recommendation and are named at confirmation; a slice's
     grilling stays at most 7 questions (`GRILL_QUESTIONS`), recorded with
     `slice_grill` / `slice_answer` in the user's words;
   - done when the frontier is empty and the user confirms the shared
     understanding; nothing is acted on before.
2. The planner sample (`roles/samples/planner.md`, via `provision_specialists`)
   carries `grilling`, so its text is in the planner's instructions at start.
   An unedited installed planner is updated, as for other samples.
3. The leader reads it on demand: `roles/leader.md` tells it to read
   `application_workflow action=guide topic=grilling` before the whole-system
   interview and before a slice's Grill me. The leader's guide lists it under
   `topic=skills`.
4. A repo (`.devws/skills/grilling.md`) or the user (`~/.devagentics/skills/`)
   can replace it, as with every skill.

## Constraints

- No new mechanism: the leader's existing skill reading and the roles'
  `skills = [...]` are enough. (The question offered "carry from start" for
  the leader; on-demand reading through the guide gives the same text with no
  new code, so this spec uses it.)
- The 7-question cap, `slice_grill`, `ask_user` and the decision model don't
  change.
- No `grill-me` alias: in devAgentics, "Grill me" is already the slice start
  choice.
- Docs examples keep the privacy rules (no costs, tokens, ids, home paths).

## Files Involved

| File | Action |
| ---- | ------ |
| `agentic/skills/grilling.md` | Create: the skill |
| `agentic/src/skills.rs` | Modify: add to `BUILT_IN`; tests |
| `agentic/src/roles.rs` | Modify: planner sample carries `grilling`; test |
| `agentic/roles/leader.md` | Modify: read the skill before grilling (whole-system and slice parts) |
| `agentic/src/workflow.rs` | Test: the leader's guide serves `grilling` |
| `agentic/docs/usage.md`, `VALIDATION.md`, `LEADER.md`, `GLOSSARY.md` | Modify: name the skill |
| `docs/LESSONS.md` | Add a row |

## Success Criteria

- [ ] `devagentics skill list` shows `grilling` (built in, roles leader, planner).
- [ ] A newly installed planner's instructions contain the grilling text.
- [ ] `guide topic=skills` lists `grilling` and `guide topic=grilling` returns it.
- [ ] A repo's `.devws/skills/grilling.md` replaces it.
- [ ] `leader.md` points to it in both grilling places.
- [ ] `cargo fmt --check`, `clippy -D warnings`, `cargo test` and `scripts/check.sh` pass.
