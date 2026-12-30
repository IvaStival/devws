# Plan: token_cache.pl reads growing transcripts incrementally

- **Date:** 21-12-2026
- **Branch:** fix/token-cache-incremental
- **Status:** Executed
- **Commits:** `41895a9`

## Context

Implements `spec.md` in this folder. A live transcript currently gets a full
re-parse on every header refresh, which takes 27 s on a 150 MB log. After this
change, a log that only grew is read from its cached offset.

## Step 1 — Branch

**Actions:**
- Create `fix/token-cache-incremental` from `main`. Leave the existing
  uncommitted changes (`CLAUDE.md`, `README.md`, `.claude/` and the other
  specs folder) as they are, uncommitted.

**Verification:**
- `git branch --show-current` prints `fix/token-cache-incremental`.

## Step 2 — Failing regression tests first (TDD)

**Files:**
- `scripts/test_token_cache.py`

**Actions:** Add tests that use the existing helpers (`write`, `run_tokens`
and `parses`, extended to return the byte counts):
- `test_append_reads_only_new_bytes`: after a first run, append one record of
  B bytes. The second run's metrics line is `parse B`, and the output equals
  that of a run with the cache disabled
  (`DEVWS_TOKEN_CACHE_DISABLE=1`).
- `test_incomplete_tail_is_read_once_completed`: append half a record, then
  the rest. The final parse covers only the completed line, never bytes from
  before the cached offset, and the output is correct.
- `test_prefix_rewrite_forces_full_parse`: rewrite an earlier record so the
  file grows but its start differs, which is a rewrite rather than an append.
  The run records a parse of the full size and gives the right output.
- `test_resume_is_fast_on_large_log`: build a log of about 50 MB, mostly
  tool-output lines without usage, as a real transcript is. Run once, append
  one record, and assert that the second run reads only the appended bytes
  and finishes in under 1 s.

**Verification:**
- `scripts/test_token_cache.sh`: the new tests fail, with metrics showing
  full-size parses. The existing tests still pass.

## Step 3 — Implement the resume in token_cache.pl

**Files:**
- `config/tmuxinator/token_cache.pl`

**Actions:**
- `parse_records($path, $start)`: seek to `$start` on plain files. Stop
  consuming at the last complete line: a final chunk without `\n` is not
  counted in the returned offset, and its record is not emitted. Return
  `($records, $offset)`. Record `parse <bytes read>` in the metrics.
- `tail_checksum($path, $offset)`: the SHA-256 of the up to 4 KiB that end at
  `$offset` (using `Digest::SHA`, which is core Perl).
- `records_for`: when a cache entry exists with the `v5` key but its
  fingerprint differs, resume from it if all of these hold: the path is not
  `.zst`; the device and inode are the same; the size is at least the cached
  offset; and `tail_checksum` matches. On a resume, the records are the
  cached ones plus those parsed from the offset. Otherwise, do a full parse
  from 0.
- Store `{fingerprint, device, inode, offset, tail_checksum, records}`.
  Change the key to `v5`. Keep the atomic write and the guard that the file
  did not change while it was being read.

**Verification:**
- `scripts/test_token_cache.sh`: all tests pass, old and new.

## Step 4 — Measure on a real-sized log

**Actions:**
- Copy a large synthetic or real transcript into the scratchpad, run a cold
  parse, append a line, and time the warm resume, with metrics on.

**Verification:**
- The resume takes well under 1 s and records only the appended bytes. The
  output equals a run with `DEVWS_TOKEN_CACHE_DISABLE=1`.

## Step 5 — Lessons, full check, install

**Files:**
- `docs/LESSONS.md`

**Actions:**
- Add a lessons row with the **lessons** skill. Covers: a cache keyed on a
  fingerprint never hits for a growing file; the 150 MB transcript; load 61;
  resume from the offset.
- Run `scripts/check.sh`, then `./install.sh </dev/null` so the live header
  uses the fix.

**Verification:**
- `scripts/check.sh` passes.
- After the install, `pgrep -fl token_cache.pl` no longer shows long-running
  parses, and the load drops.

## Final Verification

1. `scripts/test_token_cache.sh` passes, including the new regression tests.
2. `scripts/check.sh` passes.
3. The live header stops re-reading `dev-Roboto`'s 150 MB transcript: there
   are no `perl token_cache.pl` processes lasting seconds.
4. The commit is made with the **commit** skill.
