# Spec: devAgentics phase 6a: the leader router

- **Date:** 08-12-2026
- **Branch:** `feat/agentic-router` (from `feat/agentic-ci`, #84)
- **Status:** Executed

## Context

The leader is the most expensive agent: 48% of `main-2`'s tokens (phase 2's
ledger).

- Every queued leader message makes the dispatcher nudge it
  (`watch.rs:nudge_the_leader`), and each wake rereads its whole context.
- Many messages need nothing from it:
  - "Merge check passed; review handed to r. Wait for its verdict."
  - account and OpenCode probe notices;
  - a refused account's restart;
  - slice Yes;
  - a slice that passed its checks.
- Two others have an answer its rules already fix (`roles/leader.md`):
  - a report whose checks passed goes to `review_request` without a reviewer;
  - an approval with nothing else to answer goes to `accept_step`.

The user's decision: notices don't wake the leader, messages are batched, code
sends a passing report to review itself, and accepting a clean approval is
an opt-in switch. This keeps every guarantee: the same functions run, with
the same checks, and the leader still sees every outcome.

## Requirements

1. **Every message has a route** (`state::Route`, field `route`, defaulting to `act`):
   - `act`: the leader acts on it;
   - `urgent`: never batched;
   - `notice`: read with the next wake, never wakes the leader on its own;
   - `review {order}`: a report for code to send to review;
   - `accept {step}`: a clean approval for code to accept.

   State written by an older build loads with every message as `act`. An
   older build reading a newer state ignores the field.
2. **Urgent:**
   - the user's messages from the board (`leader::tell`);
   - slice verdicts and starts by the user;
   - the budget (`keep_within_budget`);
   - a lost panel (`watch::lose`).
3. **Notice:**
   - a passed merge check handing over a review (`reviews::finish_background`);
   - an account refused at start (`worker_tools::hold_and_restart`);
   - account toggles (`accounts.rs`);
   - a slice whose work passed its checks (`milestones.rs`);
   - an OpenCode probe's result or interruption;
   - each move the router made.
4. **Review:** `orders::report_as` when the checks passed, the task is
   reviewed and the worker writes.
5. **Accept:** a submitted approval with no blocking finding, no second
   opinion advised and no reviewer question.
6. **The router (`router.rs`, a pass in `Dispatcher::tick`)** settles routed
   messages before the leader is nudged.
   - **Review:**
     - When the step is light, the order isn't the step's latest, `auto_review` is off, or no code-reviewer is idle, the message becomes `act` with one line saying why. The router never spawns an agent.
     - Otherwise it runs `reviews::start` with `reviews::idle_reviewer`, exactly as `review_request` without a reviewer does. The message becomes a `notice`: "sent to review by r automatically; the merge check runs in the background".
     - A refusal becomes `act` with the refusal text.
   - **Accept:**
     - When `auto_accept` is on, a background run (`workflow route_accept`) does what the leader's `accept_step` does: the approval check, the merge, the decision note and lessons. Its result is a `notice`, or `act` with the error.
     - When `auto_accept` is off, it becomes `act`.
   - **Requeueing.** A message the router settles is queued again under a new id, so a leader that already read past the old id is still woken.
   - **Hiding.** `leader_inbox` hides `review` and `accept` messages, which last a second at most, so the leader never acts on one the router is handling.
   - **Logging.** Every move is logged as `Kind::Route`.
7. **Batching:**
   - Only `act` and `urgent` messages wake the leader.
   - It is nudged when an urgent one is unread, or the newest is at least `settle_seconds` old (default 30), or the oldest has waited 120 s.
   - The nudge's log line counts the unread messages by route ("nudged to read its inbox: 2 act, 3 notices").
8. **Settings:**
   - A `[router]` table in `task.toml`: `enabled = true`, `settle_seconds = 30`, `auto_review = true`, `auto_accept = false`.
   - `DEVAGENTICS_ROUTER=off` turns it off on the machine.
   - Off means today's behaviour: every message wakes the leader at once, and nothing is routed.
9. **The leader's rules** (`roles/leader.md`, the reviewed part) say:
   - passing reports go to review by themselves;
   - notices arrive without a wake;
   - with `auto_accept`, clean approvals are accepted;
   - never `review_request` an order the router already sent.
10. **Bench** reports `leader_wakes`, `routed_reviews` and `routed_accepts`, and `bench compare` shows them.

## Constraints

- The router never spawns or stops agents, and never decides anything a
  rule can't: every judgment stays the leader's.
- The router uses the same functions the leader's tools call. It skips no
  check, gate or validation.
- Nothing slow runs in the dispatcher's pass: the merge check and the accept
  run in background processes, as the leader's do. `accept_step` takes the
  control lock, which the pass holds.
- No change for legacy tasks, and none with the router off.

## Files Involved

| File | Action |
| ---- | ------ |
| `agentic/src/state.rs` | `Route`, `Message.route`, `say_routed` / `notify` |
| `agentic/src/router.rs` | Create: the pass, the background accept |
| `agentic/src/watch.rs` | Call the router; batching in `nudge_the_leader`; urgent budget and lost |
| `agentic/src/task.rs` | `[router]` settings |
| `agentic/src/workflow.rs` | `route_accept` background action; `leader_inbox` hides routed |
| `agentic/src/mcp.rs` | `accept_step` shares the accept with the router |
| `agentic/src/orders.rs`, `reviews.rs` | Route review and accept; notice on merge check passed |
| `agentic/src/leader.rs`, `slices.rs`, `milestones.rs`, `accounts.rs`, `worker_tools.rs`, `state.rs` | Tag urgent and notice messages |
| `agentic/src/log.rs` | `Kind::Route` |
| `agentic/src/bench.rs` | Wakes and routed counts |
| `agentic/roles/leader.md`, `agentic/docs/*` | Rules and docs |

## Success Criteria

- [x] Old state without `route` loads (test).
- [x] A notice alone never nudges; an act waits `settle_seconds`, capped at 120 s; an urgent one nudges at once (tests).
- [x] A passing report goes to review with an idle reviewer and the leader gets a notice; no idle reviewer, a light step or a refusal gives an act (tests).
- [x] `auto_accept` off gives an act; on, it starts `route_accept` (tests).
- [x] With the router off, nudging is today's (test).
- [x] `cargo test`, clippy, the docs test and `scripts/check.sh` pass.
