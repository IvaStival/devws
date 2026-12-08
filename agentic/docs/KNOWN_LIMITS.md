# Known Limits

What devAgentics does not verify, does not finish, or does only on some
machines, as the code and its tests stand. Each row says what the limit is,
what it means for you, and where it lives. When a limit is lifted, remove its
row in the same pull request.

---

## Overview

```mermaid
flowchart TB
    accTitle: Where the known limits sit
    accDescr: Limits fall into five groups. The machine: resource limits differ by system and are tested with stubs. Programs: some run only in legacy tasks or only on verified versions. Isolation: the real container tests do not run by default. State: older builds and newer files do not always agree. Measurement: costs and counts are lower bounds or subtotals when coverage is incomplete.

    limits["Known limits"]
    machine["The machine<br/>agent resource limits"]
    programs["Programs<br/>adapters and verified versions"]
    isolation["Isolation and checks<br/>what the default tests skip"]
    state["State and settings<br/>older and newer builds"]
    measure["Measurement<br/>usage, cost, bench"]

    limits --> machine
    limits --> programs
    limits --> isolation
    limits --> state
    limits --> measure
```

---

## Why this page?

| Without it | With it |
| --- | --- |
| A limit is found again in a real run, at its cost | It is read before the run |
| "Tested" is read as "tested on a real machine" | Each row says what was actually exercised |
| A workaround in one person's head | The consequence and the file are written down |

---

## The machine

| Limit | Consequence | Where |
| --- | --- | --- |
| Linux agent resource limits (a systemd user scope per agent under `devws-agents.slice`, `MemoryHigh`, `CPUWeight`, optional `CPUQuota`, `MemoryMax` for the slice) are tested only with stub system commands, never on a real Linux machine | The wrapper's command line is verified; whether systemd applies it as intended is not | `config/tmuxinator/agent_limits.sh`, `scripts/test_agent_limits.sh` |
| macOS has no cgroups: agents get a lower priority (`nice` and the utility QoS clamp), no memory cap | A team can still use most of the memory; new agents wait while memory is short, running ones are not held back | `agent_limits.sh` (`agent_limit_wrapper`, `agent_limits_describe`), `host_load.rs` |
| Linux without a systemd user session gets the same lower priority only | No memory cap there either | `agent_limits.sh` (`agent_limit_systemd_ready`) |
| Headless account probes are not wrapped by the limits: `register_agent.sh check` runs the module's `probe` hook directly, not through `agent_runner.sh` | A check's test turn runs at normal priority and without a memory cap | `config/tmuxinator/register_agent.sh` |
| `DEVAGENTICS_HOST_CHECK=off`, and every unit test (`cfg!(test)`), skip the machine-load check | Tests never exercise the real load figures | `host_load::busy_now` |

---

## Programs

| Limit | Consequence | Where |
| --- | --- | --- |
| Antigravity has no reviewed adapter (`reviewed_worker` and `reviewed_leader` are `None`) | It runs only in legacy tasks; a reviewed task refuses it as a worker and as the leader | `providers/antigravity.rs`, `team::reviewed_adapter`, `leader::reviewed_leader_allowed` |
| Codex in a reviewed task needs your opt-in: `task codex-reviewers` for read-only code reviewers, `task codex-team` for every role and the leader | Without it, Codex workers are refused. With it, Codex's read-only shell can still read host files: its native tools are not an isolation boundary | `team::CodexPolicy`, `team::reviewed_adapter` |
| The OpenCode reviewed adapter runs only on OpenCode 1.19.6 | Another version is refused until it is verified | `opencode_worker.rs`, `start.rs` (`OPENCODE_VERIFIED`) |
| The leader's CLI reads run on Claude only on the versions the probe passed (`CLAUDE_VERIFIED`) | After a Claude update the leader falls back to MCP-only reads until `scripts/probe_claude_leader.sh` is run and the version added | `start::verified_version`, `start::confines_leader_reads` |
| OpenCode cannot lead a legacy task (`can_lead` is false); it leads reviewed tasks through its adapter | A legacy task's leader must be Claude, Codex or Antigravity | `providers/opencode.rs`, `leader::may_lead` |
| Antigravity takes no MCP server on its command line; devws's plugin serves it | The leader's tools on Antigravity depend on devws's plugin | `providers/antigravity.rs`, `config/tmuxinator/agents/40-antigravity/` |

---

## Isolation and checks

| Limit | Consequence | Where |
| --- | --- | --- |
| The tests that run real containers are `#[ignore]` and need `DEVAGENTICS_TEST_IMAGE` and rootless Docker | `cargo test` and `scripts/check.sh` do not exercise the real isolation; CI's `isolation` job runs `runner.rs`'s `docker_tests` on Linux, while `images.rs`'s stay manual | `runner.rs` (`docker_tests`), `images.rs`, `.github/workflows/check.yml` |
| The tests for an installed OpenCode and for the pinned Graphify are `#[ignore]` | The resolved OpenCode permissions and the graph build are not checked by default | `opencode_worker.rs`, `graph.rs` |
| `scripts/check.sh` skips the Rust crates when `cargo` is not found, and `test_agentic_cross.sh` skips without cargo | On such a machine the gate passes without any Rust test | `scripts/check.sh`, `scripts/test_agentic_cross.sh` |
| A suite that fails beside others runs again alone, and passing alone counts | A timing-dependent failure under load is reported but does not fail the gate | `scripts/check.sh` |
| CI runs the gate with `DEVAGENTICS_HOST_CHECK=off`, on GitHub's shared runners | The busy-machine wait is not exercised there; it is tested with stubs | `.github/workflows/check.yml` |
| An approval carried over to a moved base (`[reviews] carry_over`, off by default) is not read again by a reviewer | Only the candidate checks test the new combination; the pull requests list each such step under "Approvals carried over", and `bench` counts them beside escaped defects | `reviews::carry`, `prs::carried_over_section` |
| After a lane's catch-up merge, the order's own check evidence is of the old head | An approval carries over only once the order's checks ran again on the new head; until then the leader gets a fresh review | `reviews::bind`, `reviews::evidence_at` |
| A repo without `candidate` check profiles merges reviewed work untested in combination | Two lanes that pass alone can break together, found only at the milestone; `application_workflow status` warns | `workflow::status`, `check_profiles.rs` |
| The legacy workflow is kept for tasks from before the reviewed one: interactive panes, `devagentics report`, a host check command, merge on accept with no separate review | Old tasks keep weaker guarantees until adopted (`application_workflow adopt`) | `execution::Workflow::Legacy`, `workflow::call` (`adopt`) |

---

## State and settings

| Limit | Consequence | Where |
| --- | --- | --- |
| Only top-level unknown state fields survive an older build (`newer_fields`). `Application`, `Contract`, `Decision`, `Milestone`, `Slice`, `CheckCard` and the runner's `Configuration` deny unknown fields | An older build still running cannot read a state where a newer one wrote a nested field it doesn't know | `state.rs`, `execution.rs`, `runner.rs` |
| The dispatcher keeps its stall and idle clocks in memory (`Dispatcher::done_since`, `idle_since`) | After it restarts (a reinstall, a crash), a stalled agent gets its 2 minutes again and an idle one its full idle time | `watch.rs` |
| `TaskConfig` keeps no unknown keys | An older build that rewrites `task.toml` drops the keys only a newer build knows | `task::Task::write_config` |
| The budget's `max_tokens` counts what the panes report | It is an estimate: programs count tokens differently | `task.rs` (`Budget`) |

---

## Measurement

| Limit | Consequence | Where |
| --- | --- | --- |
| `codex-auto-review` has no published price | Its usage stays unpriced (`+`); a run with it has no cost per integrated success | `config/tmuxinator/agent_prices.tsv`, `bench::CostCoverage` |
| OpenAI contexts over 272K tokens cost more, and the price table does not tell them apart | Costs of such turns are counted at the standard rate: too low | `config/tmuxinator/agent_prices.tsv` |
| A model not in the price table is unpriced | Cost becomes a priced subtotal, marked as incomplete | `agent_prices.tsv`, `bench::CostCoverage` |
| Without `devws usage team` history, earlier leader sessions and stopped workers are absent from the usage readings | Cost then covers only the live panes; with the history, every agent's all-time logs count | `bench::report`, `bench::apply_history` |
| `task report` has no cost per step: the usage ledger holds tokens, and prices stay in devws | Per-step tokens are exact for tasks with a ledger; cost is in `bench report`, per agent and role | `delegation.rs`, `usage_ledger.rs` |
| Escaped defects are a lower bound | A defect caught in another step's check is not traced back to its step | `bench.rs` (`escaped_defects`) |
| Older tasks lack most timing intervals | Their recorded elapsed time is a lower bound | `bench::Report` (`unknown_historical_timing`) |
| Codex's read-only sandbox can refuse the ledger write of a `leader-read` | CLI reads are undercounted unless transcripts are passed with `--leader-transcript` | `telemetry::cli`, `bench::leader_calls` |
| Version 1 Codex worker records can hold cumulative thread counters | Summing them double counts; the delta of a resumed thread is unknown when the previous attempt has no result | `telemetry::worker_usage`, `worker_tools::panel` |
| Risk routing's comparison runs (milestone M8 of the engineering-workflows plan) have not been done | Whether routing pays is not measured yet | [`../../specs/plan/2026-11-22-135300_engineering-workflows/plan.md`](../../specs/plan/2026-11-22-135300_engineering-workflows/plan.md) |

---

## Practical guides

### How to check what limits apply on this machine

```bash
devws agent resources       # the agent resource limits here
devws agent limits <agent>  # an account's usage limits
```

### How to run the checks the default tests skip

```bash
cd agentic
DEVAGENTICS_TEST_IMAGE=sha256:<id> cargo test -- --ignored
scripts/probe_claude_leader.sh            # after a Claude update, from the repo root
```

### How to add or remove a limit here

1. Name the limit as the code shows it, its consequence for the user, and
   the file and function.
1. Remove a row when its limit is lifted, in the same pull request as the
   fix.

---

## References

| File | Responsibility |
| --- | --- |
| [`../../config/tmuxinator/agent_limits.sh`](../../config/tmuxinator/agent_limits.sh) | Agent resource limits per system |
| [`../../config/tmuxinator/agent_prices.tsv`](../../config/tmuxinator/agent_prices.tsv) | API prices and what they leave out |
| [`../src/providers/mod.rs`](../src/providers/mod.rs) | Which programs reviewed tasks may run |
| [`../src/start.rs`](../src/start.rs) | Verified program versions |
| [`../src/state.rs`](../src/state.rs) | `newer_fields` |
| [`../src/bench.rs`](../src/bench.rs) | What the bench can and cannot count |
| [`TESTING.md`](TESTING.md) | What the tests cover |
| [`BENCH.md`](BENCH.md) | How runs are measured |
