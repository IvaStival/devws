# Plan: devAgentics phase 6a: the leader router

- **Date:** 08-12-2026
- **Branch:** feat/agentic-router
- **Status:** Executed
- **Spec:** `spec.md` in this folder

## Step 1: Routes on messages (tests first)

**Files:** `state.rs`
- Add `Route {Act, Urgent, Notice, Review{order}, Accept{step}}`, defaulting to `Act`, and `Message.route` with `#[serde(default)]`, skipped when `Act`.
- Add `say_routed(to, text, route)` and `notify(text)`; `enqueue` takes the route.
- Tests: an old message loads as `Act`; a route round-trips.

## Step 2: Settings (tests first)

**Files:** `task.rs`
- Add `Router {enabled, settle_seconds, auto_review, auto_accept}` with `#[serde(default)]` in `TaskConfig`.
- Add `router::is_on(config)`, which reads `DEVAGENTICS_ROUTER`.
- Test: a `task.toml` without `[router]` gets the defaults.

## Step 3: Batching (tests first)

**Files:** `watch.rs`
- `nudge_the_leader` counts only waking messages, through `router::wakes(state, config, now)`:
  - with the router on: `act` and `urgent`, held for settle and capped;
  - with the router off: every message at once.
- The log line counts by route.
- Tests:
  - a notice alone doesn't nudge;
  - an act waits for settle, and the cap overrides it;
  - an urgent one nudges at once;
  - with the router off, a nudge happens at once.

## Step 4: The router pass (tests first)

**Files:** `router.rs` (new), `watch.rs`, `workflow.rs`, `mcp.rs`, `log.rs`
- `router::settle(task, command)` takes each routed message and turns it into a `notice` or an `act` under a new id.
  - **Review:** `reviews::start` with `idle_reviewer`, under the light, latest-order and `auto_review` checks.
  - **Accept:** `background::start` with `route_accept`.
- `Dispatcher::tick` calls it before `nudge_the_leader`, for reviewed tasks with the router on.
- `workflow route_accept`:
  - runs `router::accept(task, devws, step)`, which `mcp accept_step` shares (accept, decision note, lessons);
  - ends with `background::finish_routed` (a notice on success, an act with the error on failure).
- `leader_inbox` hides `review` and `accept` messages.
- Add `Kind::Route`.
- Tests:
  - a review goes to the idle reviewer and becomes a notice;
  - no idle reviewer gives an act;
  - a light step gives an act;
  - `auto_accept` off gives an act;
  - the inbox hides routed messages.

## Step 5: Tag the call sites

**Files:** `orders.rs`, `reviews.rs`, `leader.rs`, `slices.rs`, `milestones.rs`, `accounts.rs`, `worker_tools.rs`, `state.rs`, `watch.rs`
- Tag each message as the spec lists.
- Tests:
  - `report_as` with passing checks queues a review route;
  - a clean approval queues an accept route;
  - an approval with questions or a second opinion stays `act`;
  - the merge check passing is a notice.

## Step 6: Bench, rules, docs

**Files:** `bench.rs`, `roles/leader.md`, `agentic/docs/{LEADER,DISPATCHER,CONFIGURATION,GLOSSARY,REVIEW_AND_MERGE}.md`, `usage.md`, `docs/LESSONS.md`
- Bench counts nudges and routed moves from the log.

## Final Verification

1. `cd agentic && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test`
2. `./scripts/check.sh`
3. Commit, push, open the PR on `feat/agentic-ci`.
