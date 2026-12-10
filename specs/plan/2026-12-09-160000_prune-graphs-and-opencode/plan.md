# `task prune` also removes old code graphs and stopped workers' opencode copies

**Status:** Built. On the live task the dispatcher's prune at its restart freed 19.2 GB (196 old graphs, 25 opencode copies): 24 GB → 4.1 GB. Deviations:
- `runner::prune` returns `Pruned` (forgotten workers, graphs and opencode copies removed, their bytes) and `Pruned::summary` is the one line `task prune` prints and the dispatcher logs.
- Two prunes at once (a manual one while the dispatcher restarts after an install) both remove the same old graphs. It worked here, and their counts overlap.

## Context

`~/.devagentics/tasks/feat-system-observer` holds 24 GB, and `devagentics task prune` frees none of it:

- `graphs/<repo>/<tree>/`: **18 GB**, 201 code graphs (Graphify), one per source tree since Nov 15, about 90 MB each. `graph::graph` reuses one only when the code is at exactly that tree again; nothing ever removes one. A rebuild takes 15 s (median of 205 builds; p90 21 s).
- `workers/<agent>/control/opencode-isolated/`: **about 3.5 GB**, opencode's private runtime (about 180 MB) per worker that ran on opencode (`opencode_worker::Adapter::prepare`). It stays after the worker stops. `runner::forget` removes only `source-*` and `scratch`, and only for agents still listed in `runner_workspaces`/`runner_identities`, so workers forgotten earlier keep theirs.

The dispatcher already runs `runner::prune_at_start` whenever it starts, so cleanup added to `prune` runs by itself.

## In plain words

1. **Old graphs go.** For each repo, prune keeps the 5 newest graphs and removes the rest. An agent that later asks about an older version waits about 15 s while its graph is rebuilt. A graph still being built (its `…building-…` staging folder) is never touched.
2. **Stopped workers' opencode copies go.** For every worker folder whose agent can't run again (the rule prune already uses for code copies: not live, lost, unavailable or waiting for another account), `control/opencode-isolated` is removed. Its turns log, results and identity stay.
3. **It says what it freed.** `devagentics task prune` prints, and the dispatcher logs, for example: "Forgot the sources of 0 finished workers; removed 0 review checkouts, 0 settled candidate refs, 196 old code graphs and 19 opencode copies (21.4 GB)."

On this machine that frees about 21 GB at once, and the folder stays small afterwards.

## Approach

- `graph.rs`: `pub fn prune(task, keep: usize) -> Result<Removed>`. Per repo under `graphs/`, list the finished graph folders (named by a hex tree; skip names with an extension, which are staging folders), sort by modification time, and remove all but the newest `keep`. It counts folders and bytes.
- `runner.rs`:
  - `prune` reuses its `can_run` rule for every folder under `workers/` (not only those in the state's maps) and removes `control/opencode-isolated` through `remove_tree`, which handles read-only folders.
  - It returns a summary with the graph and opencode counts and bytes.
  - `prune_at_start` logs it when anything was removed.
- `main.rs`: `task prune` prints the new counts and the size freed.
- Docs: what prune removes (wherever `task prune` is described in `agentic/docs`).

## Tests first

- graphs: with 7 finished graph folders of different ages plus one staging folder, prune with keep 5 leaves the 5 newest and the staging folder; with 3 folders, it removes nothing; a missing `graphs/` is fine.
- opencode: a stopped worker's `control/opencode-isolated` is removed while its `turns.jsonl` stays; a live worker keeps its copy; a worker not in the state's maps is cleaned too.
- the printed summary names both counts.

## Verification

`cargo test`, then `scripts/check.sh`; install, run `devagentics task prune feat-system-observer`, and compare `du -sh` of the task folder before and after.
