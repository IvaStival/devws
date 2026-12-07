# Spec: devAgentics improvement roadmap

- **Date:** 06-12-2026
- **Branch:** one branch per phase (`fix/green-baseline`, …), each from `main`
- **Status:** Specified

## Context

A critical review of devAgentics (06-12-2026) found the design sound (isolated
workers, reviewed merges, durable state, restartable leader) and kept its
core idea: **a leader that points small-context agents at focused problems**,
so no single session carries the whole task. The weak points, all seen in
real use this week:

1. **Red baseline.** `scripts/check.sh` fails on `main` (clippy
   `nonminimal_bool` in `agentic/src/idle.rs:32`); four shell suites fail on
   `main` on macOS (system_workspace, workspace_template, agent_cli,
   devws_menu); four tests fail when the user's global gitignore ignores
   `.env`. There is no CI. New failures hide among old ones.
2. **macOS drift.** devAgentics was built on Linux; macOS broke on Docker
   Desktop, `XDG_RUNTIME_DIR`, `/proc/net/tcp`, compressed Codex logs, and
   still breaks reinstall detection (`executable.rs` relies on Linux's
   " (deleted)" suffix).
3. **Refusals that don't explain themselves.** The image preflight (fixed in
   #47) and the milestone check (#54) refused without naming the item or the
   reason; the leader cannot read the records behind its own errors and asks
   the user to report to devAgentics.
4. **Host overload.** Checks ran 3–4× slower, a worker's tool call hung
   46 minutes, frontend tests timed out: agents and check containers compete
   for a laptop's CPU. Admission is a fixed `max_agents`.
5. **Approval load.** Plan revisions, check-command changes, PRs and
   questions all wait on the user, including bookkeeping (dropping a dead
   step). Approval fatigue weakens the approvals that matter.
6. **Too many switches.** Global and per-group account switches, Codex team,
   Codex reviewers, leader CLI, compact-at, routing, graph, per-group models;
   the user could not find how to let Codex lead.
7. **Checks ≠ product.** Milestones validate on the team's checks while the
   real product is unverified (a native app nobody ran; a mock that makes the
   firmware update time out), and nothing says so.
8. **No evidence for the design.** Nothing measures whether small-context
   workers beat the leader doing a step itself.

## Requirements

Delivered as six phases, each its own spec → plan → PR, in this order:

1. **Green baseline (P1).** `check.sh` passes on `main` on macOS and Linux:
   fix the clippy error, the four failing suites (or prove them
   environment-only and make them skip with a reason), and isolate tests from
   the user's global git config. A `scripts/check.sh` run is required before
   every merge (documented; CI optional).
2. **macOS parity (P2).** Reinstall detection works on macOS; a sweep for
   other Linux-only assumptions (`/proc`, `XDG_*`, GNU tool flags) with a test
   per fix.
3. **Explained refusals (P3).** Every refusal a leader or worker can hit
   names the item, the rule, and the fix (house rule, documented in
   `agentic/docs/how-it-works.md`, enforced by tests on the main refusal
   paths). The leader gets a read-only `diagnose` tool over the records
   behind milestone, review and integration refusals.
4. **Load-aware admission (P4).** New agents and check containers start only
   while the host has headroom (CPU load and memory, macOS and Linux), on top
   of `max_agents`; the board shows when work waits on the host. Long tool
   calls report progress or fail early instead of hanging.
5. **Risk-tiered approvals (P5).** Classify approvals: bookkeeping (plan
   changes that only drop or reorder accepted/dead items, no contract change)
   applies with a notice; anything that changes contracts, checks, runs
   outside containers, or reaches the network/GitHub still asks. Related
   questions reach the user batched in one card.
6. **Fewer switches (P6) and honest milestones (P7, small).** Fold the
   Codex team into the Codex account's leader switch (turning Codex on to
   lead asks once, with the trade-off); hide rare settings behind an
   "advanced" view; a milestone lists what it did **not** verify (not run on
   the target platform, mock limits), shown on the board and in the PR.
7. **Measure the design (P8).** Per step, record leader context spent,
   worker tokens, retries and time; a board/usage view and a short report
   comparing delegated steps with leader-solved ones, to tune when the leader
   should delegate.

## Constraints

- Keep the security model: no host execution by agents, no network for
  workers, reviewed merges. No phase loosens isolation.
- Keep the small-context design; P8 measures it, it does not replace it.
- One concern per phase and PR; each phase ships with its regression tests.
- P5 never auto-approves contract, check-command, external or destructive
  changes.
- No big-file refactor as its own phase; split files only where a phase
  already edits them (e.g. the worker tool description in
  `worker_tools.rs`).

## Files Involved (by phase, indicative)

| Phase | Main files |
| ----- | ---------- |
| P1 | `agentic/src/idle.rs`, `scripts/test_*.sh` (failing four), test git env, `scripts/check.sh`, `CLAUDE.md`/README |
| P2 | `agentic/src/executable.rs`, sweep across `agentic/src`, `config/tmuxinator/*.sh` |
| P3 | `milestones.rs`, `reviews.rs`, `execution.rs`, `mcp.rs` (diagnose tool), `docs/how-it-works.md` |
| P4 | `orders.rs`/`team.rs` admission, new `host_load.rs`, `runner.rs` check starts, `board_view.rs` |
| P5 | `execution.rs` revisions, `workflow.rs`, `mcp.rs`, board approval cards |
| P6/P7 | `accounts.rs`, `board_view.rs`, `board_tui.rs`, `milestones.rs`, `prs.rs` |
| P8 | `performance.rs`, usage records, `board_view.rs` usage view |

## Success Criteria

- [ ] P1: `./scripts/check.sh` exits 0 on `main` on this Mac.
- [ ] P2: reinstalling devagentics hands the web server over on macOS; no
      `/proc` or `XDG_RUNTIME_DIR` use without a macOS path.
- [ ] P3: the leader can resolve the m1-desktop kind of error alone, via
      `diagnose`, without the user relaying it.
- [ ] P4: with the host saturated, new work waits (visible on the board)
      instead of timing out.
- [ ] P5: dropping a dead step from a milestone needs no user approval; a
      contract change still does.
- [ ] P6/P7: letting Codex lead is one switch; a milestone shows its
      unverified parts.
- [ ] P8: the board shows per-step delegation cost, and a report compares it.
