# Plan revisions live in their own files, not in state.json

**Status:** Built. Deviation: the paths go in a new field,
`application_revision_files`, not in place of `application_revisions`. A
process still running the previous build (the board, the leader's MCP server)
requires `previous` in every `application_revisions` entry and would fail to
read the state at all. So the old field stays for those processes: left out
of the file when empty, emptied into files by the next transaction. A newer
field is one an older build already keeps as it is (`State::newer_fields`).

## Context

`feat-system-observer`'s `state.json` is 290 MB. 203 MB of it is
`application_revisions`: every time the plan is revised, the whole previous
plan (~0.75 MB) is copied into the state, 273 times so far. Every state read
parses all of it (~0.7 s), every write rewrites it, and the board process
spent 25 CPU-hours in 15 hours doing that.

Nothing reads these copies back: `execution.rs:1372` pushes them and no code
reads `application_revisions`. They are a history, kept for people.

What you asked for: store each plan copy in a folder for plans, and keep only
its path in `state.json`.

## In plain words

1. **Where the copies go.** Each task already has a folder,
   `~/.devagentics/tasks/<id>/`. Plan copies go into a new subfolder,
   `application-revisions/`, one JSON file per revision:
   `0247-r246.json` = the 248th revision entry, holding the plan as it was at
   revision 246. The number in front keeps names unique even when one plan
   revision is proposed twice.
2. **What state.json keeps.** Per revision, only the small parts: the file's
   path (relative to the task folder), the reason and the affected items.
   Example:
   ```json
   { "file": "application-revisions/0247-r246.json",
     "reason": "Review r7746: the Webhooks card must reuse …",
     "affected": ["FX2-W2"] }
   ```
3. **Existing tasks move over by themselves.** The first change to a task
   after the upgrade writes every inline copy out to its file and drops it
   from the state. For `feat-system-observer` that's one slow write (it still
   has to read the 290 MB once), after which `state.json` drops to ~60–90 MB
   and reads get about 3–4× faster. Nothing to run by hand.
4. **Safety.** The file is written before the state that points to it, so a
   path never points at nothing. A failed change can leave a spare file
   behind, but never a broken state. A file that cannot be written fails the
   change, with the path in the error.

## Steps

1. **Tests first** (`execution.rs` tests, `task.rs` tests):
   - proposing a revision writes the previous plan to
     `application-revisions/NNNN-rR.json`, equal to the old application, and
     the state holds only `file`, `reason`, `affected`;
   - a `state.json` with inline `previous` copies (the old shape) is moved
     out on the next transaction: files written, state no longer contains
     them, reason/affected kept.
2. **`execution.rs`:** `Revision { file, reason, affected }`; the old inline
   `previous` stays only as an optional field read from old states, never
   written. `propose` writes the file, then pushes the record.
3. **`task.rs`:** after parsing, `transaction` moves inline copies to files
   (one helper in `execution.rs`, called from one place). `Task::state()`
   stays read-only and does not migrate.
4. `cargo fmt`, `clippy -D warnings`, `cargo test`, `scripts/check.sh`.

## Not in this change

- Other large fields (`orders` 8 MB, `check_evidence` 4 MB…) and the
  pretty-printed JSON: separate changes if still needed.
- Showing the board notice for a nudge held by text in the leader's prompt
  (the other follow-up).
