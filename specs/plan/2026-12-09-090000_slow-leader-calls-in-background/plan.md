# The leader's slow calls run in the background, so its tools keep answering

**Status:** Built. The tests sit with the code they test (`milestones.rs`,
`images.rs`) rather than in `workflow.rs`. Also changed: the checks that
refuse a validation or a build before it starts became
`milestones::ready_to_validate` and `images::check_request`, so a bad call
is refused at once rather than from the background; `check_profiles::summary`
phrases check outcomes for both `run_check` and milestones; the leader's guide
(`roles/leader.md`) and the docs say both calls answer at once.

## Context

The leader said: *"the team's tool is still busy with the end-of-slice checks
I started a moment ago, so my preview requests are queued behind them."*

Why: the leader's tool server (`devagentics mcp`) answers one call at a time
(`mcp.rs:541`). Two of its calls do their slow work inside the call:

| Call | What it waits for | How long |
|---|---|---|
| `validate_milestone` (end-of-slice / milestone checks) | the whole check suite, in containers | minutes |
| `image_build` | a Docker image build | up to 30 min |

While one runs, every other call — `preview_start`, `leader_inbox`, `status` —
waits behind it.

devAgentics already solves this for the other slow calls: `run_check` and
`review_request` start their work as a process of its own
(`background.rs`), answer at once, and the result comes to the leader's inbox.
These two calls never moved to it.

## In plain words

1. **What changes for the leader.** `validate_milestone` and `image_build`
   answer at once: *"started: the result comes to your inbox; go on with other
   work."* While the checks run, `preview_start` and everything else answer
   right away.
2. **Where the result goes.** When the run ends, the leader's inbox gets one
   message, for example: *"Milestone SL1D passed its checks: unit passed,
   e2e passed."* or *"Image back built: sha256:…"*. A failure says why, as it
   does now.
3. **Still one at a time per thing.** The same milestone, or the same image
   name, cannot run twice at once: a second call says it is already running
   and for how long. Different ones can run together.
4. **Visible.** `status` lists them under `running_in_background`, as it does
   for checks and reviews today.

### Why not a tool server that runs calls in parallel

It would also unblock the queue, but:
- the leader's turn would still sit waiting minutes for the check's answer;
- a slow call would still die with its server when the leader restarts,
  while a background run outlives it (it has its own session);
- one server writing answers from several threads is a new kind of
  concurrency for little gain, when the background pattern already exists.

## Steps

1. **Tests first** (`workflow.rs` tests):
   - `validate_milestone` answers with `started` and records a background run;
     a second call for the same milestone is refused while it runs;
   - with `background: true` it validates and the leader hears the outcome
     (passed, failed with phases, or could not run);
   - the same two for `image_build`, keyed by image name.
2. **`workflow.rs`**: both actions follow `run_check`'s shape: without
   `background`, start the run and answer; with it, do the work, then
   `background::finish` with the message.
3. **`mcp.rs`**: the descriptions of `validate_milestone` and `image_build`
   say they answer at once and the outcome comes to the inbox.
4. `cargo fmt`, `clippy -D warnings`, `cargo test`, `scripts/check.sh`.

## Not in this change

- `preview_start` itself stays as it is: it starts a container and answers in
  seconds.
- A parallel tool server (see above).
