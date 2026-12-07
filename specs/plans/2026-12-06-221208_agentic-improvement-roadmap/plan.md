# Plan: devAgentics improvement roadmap

- **Date:** 06-12-2026
- **Branch:** one per phase, from `main` (P1: `fix/green-baseline`)
- **Status:** Executed (PRs #56–#63, stacked)
- **Spec:** `spec.md` in this folder

## Context

Eight phases from the spec, each its own PR. P1 is planned in full here;
P2–P8 are milestones, each gets a short spec/plan of its own when it starts
(file-level detail depends on what the previous phase changed).

## P1 — Green baseline (`fix/green-baseline`)

### Step 1.1 — The four shell suites that fail on macOS

**Files:** `scripts/test_system_workspace.sh`, `scripts/test_workspace_template.sh`,
`scripts/test_agent_cli.sh`, `scripts/test_devws_menu.sh`,
`config/tmuxinator/workspace_template.sh`

**Causes found:**
- macOS `$TMPDIR` ends in `/`: suites built `…/T//devws-…` paths that never
  equal the normalized ones → trim it (`${tmp_dir%/}`, as `test_header.sh`).
- `/var` is a link to `/private/var`: tmux and devws report real paths →
  `test_devws_menu.sh` uses a real `TEST_ROOT` (`pwd -P`, as other suites);
  `test_workspace_template.sh` compares the opened folder by its real path.
- **Product bug:** saving a template compared tmux's real pane folder with a
  root given through a link, so a plain shell was saved as `cd /private/…`.
  `workspace_template.sh` now compares against the root's real path
  (regression: the template suite runs with its root under the `/var` link).
- `test_agent_cli.sh` used GNU `sed -i`; now `perl -pi`.

**Verification:** each suite passes alone on macOS. ✅

### Step 1.2 — clippy

**Files:** `agentic/src/idle.rs` — `nonminimal_bool` rewritten as clippy
suggests. **Verification:** `cargo clippy --all-targets -- -D warnings`. ✅

### Step 1.3 — Tests independent of the user's git config

**Files:** `agentic/src/checks.rs` (test `repo()`): each test repo sets
`core.excludesFile=/dev/null`, so a global ignore of `.env` no longer drops
the files tests commit. **Verification:** `cargo test` passes without
`GIT_CONFIG_GLOBAL=/dev/null`. ✅

### Step 1.4 — Make the check the merge gate

**Files:** `CLAUDE.md` (fill "How to run / test" with `./scripts/check.sh`),
`README.md` contributing note if there is one.

**Actions:** document that `./scripts/check.sh` must pass before a merge, and
that a failing suite on `main` is fixed first, not ignored.

**Verification:** read the docs.

### P1 Final Verification

1. `./scripts/check.sh` exits 0 on `main`'s branch on this Mac, with the
   user's real git config.
2. The other macOS `$TMPDIR` constructions (≈30 suites) are left as they are
   unless they fail: they pass today and changing them is churn.
3. Commit, push, PR.

## P2 — macOS parity (milestone)

- `executable.rs`: detect a reinstall on macOS (compare the running binary's
  inode/mtime with the installed path instead of Linux's " (deleted)").
- Sweep `agentic/src` and `config/tmuxinator` for `/proc`, `XDG_*`, GNU-only
  flags (`sed -i`, `date -d`, `stat -c`, `readlink -f`); fix with a test each.
- Done when: reinstalling hands the web server over on macOS; the sweep list
  is empty or each hit has a macOS path.

## P3 — Explained refusals and `diagnose` (milestone)

- House rule in `docs/how-it-works.md`: a refusal names item, rule, fix.
- Audit `bail!`/`ensure!` on leader- and worker-facing paths (milestones,
  reviews, integration, execution, runner); fix the vague ones with tests.
- Read-only leader tool `diagnose` (milestone, review, integration records
  for one item), in the leader catalog and `mcp.rs` text.
- Done when: an m1-desktop-style error is solved by the leader alone.

## P4 — Load-aware admission (milestone)

- `host_load.rs`: CPU load per core and free memory (macOS `sysctl`/`vm_stat`,
  Linux `/proc`), thresholds in the task config with defaults.
- Admission: new agents and check containers wait while the host is over the
  thresholds (on top of `max_agents`); the board shows "waiting on the host".
- Tool calls that run long report progress or fail with a reason before the
  46-minute kind of silent hang.

## P5 — Risk-tiered approvals (milestone)

- Classify revision diffs: bookkeeping (drop/reorder accepted or dead items,
  no contract/check/role change) applies with a notice and an undo window;
  everything else asks as today.
- Batch the leader's related questions into one board card.
- Never auto: contracts, check commands, host/network/GitHub, destructive.

## P6 — Fewer switches (milestone)

- One Codex-lead switch (folds Codex team into the account's leader switch,
  asking once with the trade-off).
- An "advanced" board view for rare settings (compact-at, routing, graph,
  leader CLI, Codex reviewers).

## P7 — Honest milestones (milestone)

- A milestone carries "not verified" notes (platform not run, mock limits),
  set by the leader or workers; shown on the board and in the PR body.

## P8 — Measure the design (milestone)

- Per step: leader context spent, worker tokens, retries, wall time.
- Board usage view + `devagentics report` comparing delegated and
  leader-solved steps.

## Final Verification (whole roadmap)

1. Each phase's PR passes `./scripts/check.sh`.
2. Each phase's success criterion from the spec is checked and noted here
   with its PR number.

## Outcome (07-12-2026)

| Phase | PR | Notes |
| ----- | -- | ----- |
| P1 Green baseline | #56 | `check.sh` passes on macOS; found a real template-save bug under linked folders |
| P2 macOS parity | #57 | Reinstall handover verified live; containers now counted against Docker Desktop's VM (4.8 GB, it had been overcommitted up to 4× 4 GB) |
| P3 Explained refusals | #58 | `diagnose` leader tool; every milestone refusal names item, rule, fix (includes #54) |
| P4 Load-aware admission | #59 | New agents wait past `[host]` limits; HOST board card; `DEVAGENTICS_HOST_CHECK=off` for integration tests. Progress for long tool calls left for later |
| P5 Risk-tiered approvals | #60 | Accepted items may leave a milestone without the user; questions were already batched |
| P6 Fewer switches | #61 | One Space lets Codex lead (includes #55); "off in ACCOUNTS above"; no advanced view needed (rare settings are CLI-only) |
| P7 Honest milestones | #62 | `milestone_unverified`, PLAN row, PR "Not verified" section |
| P8 Measure the design | #63 | `task report` / `delegation_report`; Roboto: 48% of steps accepted first try, 3-attempt steps cost ~2× tokens. Leader context per step not recorded |
