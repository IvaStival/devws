# Spec: devAgentics phase 6b: reviewer timeouts

- **Date:** 08-12-2026
- **Branch:** `feat/agentic-review-timeouts` (from `feat/agentic-router`, #85)
- **Status:** Executed

## Context

A pending review whose reviewer never submits stays pending forever.

- Stall detection covers only orders (`watch_for_a_stall`).
- `idle::has_nothing_open` keeps the reviewer open, and `idle_reviewer` skips it.
- `stop_agent` leaves the review pending.
- Nobody is told, and the step waits.

On `main-2`, review waits added up to 14h53m.

The user's decision: remind the reviewer at 20 minutes, and move the review at
40 minutes, or at once when the reviewer is lost or stopped.

## Requirements

1. **An abandoned review.**
   - Stored in `State.abandoned_reviews` (id to reason, time and who took it over). It is not a field of `Review`, which refuses unknown fields, so an older build still loads the state.
   - It isn't pending (`reviews::is_open`): its reviewer is free and may be closed when idle.
   - It can't be submitted.
   - The gate reads the newest review that was not abandoned (`reviews::deciding`, used by `require_approval` and `lanes::merge_into_task`).
2. **The dispatcher watches pending reviews** (`Dispatcher::watch_pending_reviews`, in `tick`, reviewed tasks, not paused):
   - **in a turn, or its merge check still runs:** nothing;
   - **no turn for `nudge_minutes`** since the request or its last turn (its usage ledger): reminded once with the review's resumption text;
   - **no turn for `reassign_minutes`, or the reviewer is lost, stopped or gone:** abandoned, then moved to another idle code-reviewer (`reviews::start`, merge check again). The leader gets a notice. With no reviewer free, the leader gets an act asking it to spawn one; the dispatcher never spawns;
   - **its order was superseded or its step moved on:** abandoned without a word.
3. **Settings:** `[reviews] nudge_minutes = 20, reassign_minutes = 40`, where 0 turns a limit off.
4. **Bench** counts `reviews_abandoned`, and abandoned reviews are not review rounds.
5. **Docs:** REVIEW_AND_MERGE, DISPATCHER, CONFIGURATION, GLOSSARY, usage and the leader's rules.

## Constraints

- No `Verdict` variant and no new `Review` field, so older builds keep loading the state.
- The dispatcher never spawns or stops an agent.
- History is unchanged: it copies only the reviews of accepted integrations.

## Success Criteria

- [x] A quiet reviewer is reminded once, then its review moves to an idle one; the leader gets a notice (test).
- [x] A reviewer in a turn is never quiet (test).
- [x] A gone reviewer's review moves at once; with nobody free the leader is asked to spawn one, and nothing is spawned (test).
- [x] A review of a step that moved on ends quietly (test).
- [x] Quiet counts from the last turn; 0 is off; an abandoned review is not pending and the gate looks past it (test).
- [x] `cargo test`, clippy, the docs test and `scripts/check.sh` pass.
