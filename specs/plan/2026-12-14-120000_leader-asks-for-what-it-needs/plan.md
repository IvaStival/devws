# The leader gets what its runner lacks, with the user's yes

**Status:** Built. Differences from the plan, found in Owl's records:
writers and checks already had a writable `/workspace`, but Owl's image puts
`CARGO_TARGET_DIR` in `/tmp`, and its 900 s timeout cap was too short for a
cold Rust build. So `scratch_gb` gives *every* container `/scratch` (a writer
keeps its own across commands, a check's goes with its run, `TMPDIR=/scratch`),
and `timeout_seconds` now goes to 3600, past 900 only with the user's yes. The
Docker test proves a program built in `/scratch` runs, the folder goes, and a
run past its size is stopped.

## Context

Owl's leader (task `feat-refactor`) is blocked on two things its tools can't do:

1. **The old front-end files for its container.** It wants an archive of
   PublisherProvider's pages (`git archive` at `74765a17c0`, prefix
   `owl-reference/`) committed to Owl's repo, only so a builder can copy it
   into the runner image. `image_build` takes `context_files` from the task's
   own repos only.
2. **A writable folder that can run programs.** Every check container runs
   with `--read-only` and `--tmpfs=/tmp:rw,noexec,nosuid,size=64m`
   (`runner.rs:1609`). Compiling Rust (Tauri) needs about 12 GB of writable
   space that can run build scripts, so every compile or test fails.

The user wants the leader to be able to get these itself, but only after the
user says yes. devAgentics already has that mechanism: a call "outside the
project" (`provision_roles`, `preview_start`, a `runner_configure` that changes
`docker_host`) is refused with a request id, the leader asks the user, records
the yes with `authorize_action`, and retries that exact call once
(`mcp.rs` ~750–865).

## In plain words

1. **A scratch disk for checks, with your yes.** The runner gets a setting
   `scratch_gb` (1–64). With it, every check container gets a fresh, empty
   folder at `/scratch` that can be written and can run programs, and
   `TMPDIR=/scratch`. It lives on this machine's disk (in the task's folder),
   not in memory, and is deleted when the container ends. A run whose folder
   grows past its size is stopped and reported as "used more than N GB of
   scratch". Before starting, the runner checks the disk has that much free.
   - The leader asks with `runner_configure` (`"scratch_gb": 16`). Because it
     takes your disk, it's refused until you approve that exact call, as a
     `docker_host` change is today. Lowering or removing it needs no yes.
   - Everything else stays as it is: no network, the image read-only, `/tmp`
     still small and noexec.
2. **Another project's files in an image, with your yes.** `image_build` gets
   `reference_files`: `{repo: "feat-system-observer/publisherProvider",
   commit, paths, prefix}`. The builder archives those committed files (the
   same read rules as `read_file`: never `.env`, keys, data or dependency
   folders) into the build context as `reference.tar`, for the Dockerfile to
   `ADD`. Nothing is added to Owl's git history.
   - A build with `reference_files` needs your yes for that exact call; a
     build without them is unchanged.

For Owl that's two approvals: "16 GB of scratch for checks" and "build the
image with PublisherProvider's `frontend/` at 74765a17c0".

## Approach

- `runner.rs`
  - `Configuration.scratch_gb: Option<u32>` (serde default, skipped when
    None so existing evidence signatures stay), validated 1..=64.
  - `container_arguments`: with scratch, `--mount
    type=bind,src=<task>/scratch/<container name>,dst=/scratch` (no
    `noexec`), `--env=TMPDIR=/scratch`. The folder is made before the run
    and removed after it, also on failure and timeout.
  - The run's wait loop also checks the folder's size every few seconds and
    stops the container past the limit, with that reason in its output.
  - Before the run: refuse with a clear message when free disk is below
    `scratch_gb`.
- `mcp.rs`: `needs_authorization` also when `runner_configure` raises
  `scratch_gb` above the current value, or when `image_build` has
  `reference_files`. The tool descriptions and the leader's role say so.
- `images.rs`: `BuildRequest.reference_files: Option<ReferenceFiles>`;
  `copy_context` writes `git archive --prefix <prefix> <commit> -- <paths>`
  from the reference repo (resolved by `reference_repos`, read rules
  applied: a refused path fails the build before it starts).
- Docs: `agentic/docs/RUNNER_AND_CHECKS.md` (scratch), `LEADER.md`
  (`image_build` reference files, which calls need the user).

## Tests first

- Container arguments: no scratch → unchanged (still `/tmp` noexec 64m); with
  scratch → the bind mount to `/scratch` without `noexec` and `TMPDIR`.
- A run with scratch can run a program from `/scratch`, and the folder is gone
  afterwards (needs Docker; skipped like the other container tests when it
  isn't there).
- A run past its scratch size is stopped with "used more than".
- `scratch_gb` out of range is refused; too little free disk is refused.
- MCP: raising `scratch_gb` returns "Permission required" and changes
  nothing; after `authorize_action` the same call applies; lowering it needs
  no approval. `image_build` with `reference_files` needs approval; without,
  it doesn't.
- `reference_files` with `.env` or a path outside the repo is refused; a good
  one puts a tar with the prefix in the context.

## Verification

1. `cd agentic && cargo test`, then `scripts/check.sh`.
2. Install. Tell Owl's leader it can now ask for both. Approve its two
   requests when they come, and see its project-skeleton check compile.
