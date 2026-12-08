# Spec: devAgentics phase 3a: reuse reviewers instead of starting one per review

- **Date:** 08-12-2026
- **Branch:** `feat/agentic-warm-reviewers`, stacked on `feat/agentic-measurement`
- **Status:** Executed

## Context

`main-2` started 54 code-reviewers for 88 reviews; 37 of them did exactly one review. Steps waited about 15 hours for review, against about 51 hours of worker turns. Every new reviewer re-learns the project before it reviews.

Three things caused it:

- **Reviewers closed fast.** A reviewer closed after 5 idle minutes (`idle::REVIEWER_IDLE`).
- **The leader's rules said to stop them.** `roles/leader.md` told the leader to stop a reviewer once its review was in.
- **`review_request` needed a named reviewer.** The leader had to name one, so starting a new one was the easy path.

## Requirements

1. `review_request` takes an optional `reviewer`. Without one, devAgentics picks a reviewer that meets all of these:
   - a live, read-only `code-reviewer`;
   - not the order's author;
   - no review pending, no turn running, and no merge check waiting for it.

   The one that reviewed most recently comes first. If none is free, the request is refused with what to do: spawn one.
2. A reviewer stays idle up to 15 minutes, up from 5.
3. The leader's rules ask it to keep a reviewer whose review is in, and to spawn one only when none is free.

## Constraints

- **Independence still holds:** the author never reviews its own work, and every review is bound to its exact candidate as before.
- **No new settings.** The pool is bounded by `max_agents` for read-only agents and by the idle close.
- **Reviewers are not kept alive while steps merely wait for the leader.** That wait can last hours, and the reviewer would hold memory the whole time.

## Files Involved

| File | Action |
| ---- | ------ |
| `agentic/src/reviews.rs` | `idle_reviewer` and its test |
| `agentic/src/workflow.rs` | optional reviewer in `review_request` |
| `agentic/src/idle.rs` | `REVIEWER_IDLE` 15 minutes |
| `agentic/src/mcp.rs` | tool description |
| `agentic/roles/leader.md` | reuse reviewers |
| `agentic/docs/REVIEW_AND_MERGE.md`, `DISPATCHER.md`, `WORKERS.md`, `usage.md` | docs |

## Success Criteria

- [x] `a_second_review_reuses_an_idle_reviewer` passes.
- [x] `cargo test`, clippy and the docs test pass, and `scripts/check.sh` exits 0.
- [ ] Phase 3b, run by the user: a new task, worked with slices on this build, compared with `devagentics bench compare <new> main-2` on reviewer count (54), review wait (14h53m), first pass (48%) and corrective orders (51).
