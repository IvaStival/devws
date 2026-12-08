# Plan: devAgentics v1.0 developer documentation

## Context

devAgentics is reaching v1.0, and the user wants one complete description, for developers, of how the agent team works today. The scope is devAgentics only.

Today the documentation is spread over 11 files, written up to four times over, and partly stale:
- `agentic/docs/{how-it-works,usage,design}.md`
- `docs/architecture/{devagentics-execution,team-navigation,agent-modules}.md`
- `docs/user/devagentics-{execution,bench,hybrid}.md`
- `agentic/README.md`

Recent work is barely covered:
- slices: `usage.md` and `leader.md` only;
- host load and pairing: one paragraph each;
- the runner on macOS and its image preflight: not described;
- references and account checks: not covered.

Some docs contradict the code. Examples:
- `usage.md` still describes the legacy approval flow;
- `max_agents` defaults to 6 in the docs but 3 in practice;
- the leader's tool lists are incomplete;
- `agentic/README.md` says it was "not yet run with real agents".

The user's choices:
- **Readers:** developers.
- **Scope:** devAgentics only.
- **Form:** Markdown in the repo, plus a published visual overview page.
- **Existing docs:** consolidated into one source of truth.

**Rule for every page:** the code is the truth. Each statement is checked against the source and cites `file.rs:fn`. Where the old docs and the code disagree, the code wins, and the PR lists what changed.

## Where it lives (modeled on giacomeli/unni-team's docs)

`agentic/docs/`, one topic per file, named in UPPER_SNAKE like unni-team. English first; a Portuguese translation follows in `agentic/docs/pt-BR/` once the English set is approved.

**The page template** (every topic page, as unni-team's):
1. `# Architecture: <Topic>` and a short intro: what this part is, who owns it.
2. `## Overview`: a Mermaid `flowchart TB` (vertical, readable without side-scrolling) with `accTitle`/`accDescr`.
3. `## Why this approach?`: a table: problem or alternative, then what the design does.
4. The body: sections with tables, each citing the code (`file.rs`, function).
5. `## Practical guides`: "How to …" recipes for developers.
6. `## References`: a table of files and their responsibility.

No emojis, tables with `| --- |`, only paths that exist.

| File | Content |
|---|---|
| `README.md` | Start here (3 pages), the pages by category, where other docs live, how to maintain |
| `ARCHITECTURE.md` | The whole design on one page: the pieces, why, the directory layout (`agentic/`, `~/.devagentics`), the team and roles, the principles with where each is enforced |
| `TASK_FLOW.md` | A task from the workspace to the pull requests; step statuses; agent states |
| `LEADER.md` | Its program and fallback, handover, compaction, every MCP tool, who decides what, accounts |
| `WORKERS.md` | The worker panel, the `worker` tool, lanes and seats, orders and amendments, questions, knowledge, idle close |
| `DISPATCHER.md` | The one-second tick: delivery, nudges, lost or stalled agents, retries, reminders, background runs, recovery |
| `RUNNER_AND_CHECKS.md` | Docker and isolation, preflight, snapshots, execute and checkpoint, check profiles and evidence, images, host slots, host load, agent resource limits |
| `REVIEW_AND_MERGE.md` | Reviews bound to a revision, merge candidates, merge records and reverts, failures and diagnosis, attempts, expert, pairing |
| `VALIDATION.md` | Milestones and "not verified", validated slices, design references, previews, draft PRs |
| `STATE.md` | The task folder, `task.toml`, `state.json`, locks and transactions, forward compatibility, history, memory |
| `BOARD_AND_WEB.md` | The board and the devws page, where their data comes from, how to see a board without a team (`board --once`) |
| `DEVWS_AND_PROGRAMS.md` | The `Devws` bridge, agent panes and the runner script, providers paired with devws agent modules |
| `CONFIGURATION.md` | Every setting and switch |
| `CLI.md` | Every `devagentics` command |
| `TESTING.md` | How devAgentics is tested |
| `LESSONS.md` | What broke and what changed because of it, with ratios from real runs (never token or cost totals) |
| `EXTENDING.md` | How to add a role, an AI program, a leader tool, a worker action, a check profile |
| `BENCH.md` | `devagentics bench` |
| `GLOSSARY.md` | The terms |
| `KNOWN_LIMITS.md` | What isn't verified or isn't finished |
| `overview.html` | The published visual tour |

## Consolidation

| Existing | Becomes |
|---|---|
| `agentic/docs/how-it-works.md`, `design.md` | Folded into 01–09 and 15, then deleted |
| `docs/architecture/devagentics-execution.md`, `team-navigation.md`, `agent-modules.md` | Folded into 05–11, then deleted |
| `docs/user/devagentics-execution.md`, `devagentics-hybrid.md`, `devagentics-bench.md`, `docs/user/README.md` | Internals folded in, then deleted; the bench page moves to 16 |
| `agentic/docs/usage.md` | Stays as the user reference (out of scope), with its stale statements fixed (legacy flow, `max_agents`, tool list) and internals replaced by links |
| `agentic/README.md` | A short entry point linking `agentic/docs/README.md` |
| `docs/.doc-progress.md` | Deleted (a leftover checklist) |
| Links to deleted pages (`README.md`, `docs/guide/agentic.md`, the roles) | Updated |

Left alone: `docs/guide/*` (the user guide shown in the menu), `docs/architecture/agent-performance.md` (devws, not devAgentics), `devws-explained.html`.

## Keeping it true

A new `scripts/test_agentic_docs.sh`, run by `check.sh` in the same style as `test_guide.sh`, fails when:
- an MCP tool dispatched in `mcp.rs` isn't in `LEADER.md`;
- a `devagentics` subcommand in `main.rs` isn't in `CLI.md`;
- a `DEVAGENTICS_*` variable or `task.toml` key in the code isn't in `CONFIGURATION.md`;
- a relative link in `agentic/docs/` doesn't resolve.

## The published page

`agentic/docs/overview.html` is versioned in the repo and published as a private artifact.

It's a visual tour with inline SVG diagrams, in light and dark themes:
- the pieces and how they connect;
- the task lifecycle;
- the leader and worker loops;
- where state lives.

Each section links to its chapter on GitHub. `agentic/docs/README.md` links to the page.

## Execution: three slices you check (wrong small, wrong cheap)

1. **Slice 1: skeleton and story.**
   - Contents: `README.md`, `ARCHITECTURE.md`, `TASK_FLOW.md`, `GLOSSARY.md`, and the published page.
   - **You check:** does the overview and lifecycle match how you understand the system? Is the page's level of detail right?
2. **Slice 2: the topic pages, from `LEADER.md` to `DEVWS_AND_PROGRAMS.md`.**
   - Each one is drafted from the code (one sub-agent per chapter, in parallel, each given the code paths above), then checked against the source by a separate reviewer pass.
   - **You check:** pick two chapters and read them.
3. **Slice 3: reference and consolidation.**
   - Contents: `CONFIGURATION.md`, `CLI.md`, `TESTING.md`, `LESSONS.md`, `EXTENDING.md`, `BENCH.md`, `KNOWN_LIMITS.md`; the docs test; the deletions and link updates; fixes to `usage.md`.
4. **Slice 4: the Portuguese translation** in `agentic/docs/pt-BR/`, once the English set is approved.
   - **You check:** nothing you rely on was lost (the PR lists every deleted file and where its content went).

Each slice is its own commit on the branch `docs/agentic-v1` and is pushed to one PR, so you can review slice by slice.

## Verification

1. `./scripts/check.sh` passes, including `test_agentic_docs.sh`.
2. The docs test is run once with an MCP tool removed from `LEADER.md`, to see it fail.
3. Spot checks: 10 random cited `file.rs:fn` references are opened to confirm they exist and say what the doc claims.
4. `grep` finds no remaining links to deleted files.
5. The published page opens and renders in light and dark mode, and at phone width.
