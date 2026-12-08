# Spec: devAgentics phase 4: dispatcher off the board, smaller state, reviewer logs, doc fixes

- **Date:** 08-12-2026
- **Branch:** `feat/agentic-architecture`, stacked on `feat/agentic-warm-reviewers`
- **Status:** Executed

## Context

Phase 4 of the devAgentics improvement roadmap:

- **4a, the dispatcher depends on the board.** The dispatcher ran as a thread of the board, so quitting the board (`q`) or closing its pane stopped the whole team. `devagentics watch` never handed the leader over.
- **4b, `state.json` is mostly history.** In `main-2`, 4.4 MB of the 10 MB state was `application_revisions`: 38 full copies of past plans. Every reader parses it, and no code ever reads those copies back.
- **4c, the reviewer can't read check logs.** It got only the check outcomes and diagnostics. The leader can already read candidate logs (`read_check_log` with `of: candidate`), so the docs claiming nobody can were out of date.
- **4d, doc mismatches.**
  - `max_agents` defaulted to 3 in a new task but 6 when the key was missing.
  - `usage.md` omitted the plan view and described the OpenCode switches inconsistently.

## Requirements

1. **The dispatcher runs as its own process, `devagentics watch <task>`.**
   - The board starts it in its own session when nobody holds `watch.lock`, and shows what it last wrote in `dispatcher.status`: an error, or that it does not run or has stopped answering.
   - Quitting the board leaves it running.
   - It hands the leader over every minute, or at once when asked.
   - It becomes the new build after a reinstall.
   - It ends when `dispatcher.stop` asks it to, or when its task folder loses `task.toml`.
   - `task archive` stops it before taking the lock.
2. **Dropped: plan revisions out of `state.json`.** PR #79 does it better (each revision in its own file, a pointer kept in the state, verified 290 MB → 33 MB), so this phase's version (`revisions.jsonl`) was removed from the branch.
3. **A reviewer's `worker` tool has `check_log`.** It reads the order's checks, or the merge check of exactly the candidate under review (by tree).
4. **Docs and the `max_agents` default match the code:** 3 everywhere.

## Constraints

- **One dispatcher per task**, still guaranteed by `watch.lock`. Two boards may both try to start one; the second fails on the lock and exits.
- **A stop never interrupts a pass**: the dispatcher reads the stop request between passes.
- **No new settings.**
- **Not done: persisted stall and idle clocks.** The roadmap planned to save them in the state. The dispatcher now restarts only after a reinstall or a crash, and saving the clocks would write the state every time an agent goes idle, so they stay in memory. KNOWN_LIMITS keeps the note.

## Files Involved

| File | Action |
| ---- | ------ |
| `agentic/src/watch.rs` | Status, stop and the ensure-running supervisor; handover and reinstall in `run` |
| `agentic/src/board_tui.rs` | A supervisor thread instead of the dispatch thread |
| `agentic/src/archive.rs` | Stop the dispatcher first |
| `agentic/src/check_logs.rs`, `worker_tools.rs` | `read_for_review`, the `check_log` action |
| `agentic/src/start.rs` | One `max_agents` default |
| `agentic/docs/*` | DISPATCHER, BOARD_AND_WEB, STATE, ARCHITECTURE, GLOSSARY, LEADER, usage, CONFIGURATION, WORKERS, REVIEW_AND_MERGE |

## Success Criteria

- [x] `a_dispatcher_for_good_reports_hands_over_and_stops_when_asked`, `a_dispatcher_ends_when_its_task_is_archived`, `the_leader_is_handed_over_when_asked_or_every_minute` and `the_board_says_when_the_dispatcher_is_down_or_stuck` pass.
- [x] `a_reviewer_reads_the_merge_check_of_its_own_candidate` passes.
- [x] `test_agentic_cross` passes with a real board starting the dispatcher in the background, a second dispatcher is refused, and no process is left behind.
- [x] `scripts/check.sh` exits 0.
