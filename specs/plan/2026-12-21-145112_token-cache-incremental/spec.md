# Spec: token_cache.pl reads growing transcripts incrementally

- **Date:** 21-12-2026
- **Branch:** fix/token-cache-incremental
- **Status:** Executed

## Context

The tmux header shows each workspace agent's token usage. It gets it from
`header_tokens.sh`, which runs `config/tmuxinator/token_cache.pl` over the
agent's transcript. The cache is keyed on the file's fingerprint (device,
inode, size, mtime, ctime), so it is useless for a live transcript: every new
line is a miss, and a miss re-parses the whole file.

On 21-12-2026, a Claude transcript in `dev-Roboto` reached 150 MB. One full
parse took 11 s of CPU and 27 s of wall time. The header ticker runs
`update_tokens` again as soon as the previous run ends, and each refresh reads
the transcript up to three times (`session`, `agent_model.sh` `model-info`,
`agent_cli.sh` `usage`). The result was three `perl` processes at about 75%
CPU each, without a break. Together with swapping on an 8 GB Mac, the load
average reached 61 and all of devws felt slow.

Each JSONL line becomes its compact record independently of the others
(`compact_record`). That means the records of a file that only grew are the
cached records plus those of the appended lines.

## Requirements

1. When a plain `.jsonl` transcript only grew since its cache entry was
   written, `token_cache.pl` reads only the bytes after the cached offset and
   appends their compact records to the cached ones.
2. The cached offset always ends on a line boundary. An incomplete last line,
   with no trailing newline, is not consumed: it is read again once the file
   grows. This is today's "an incomplete JSONL tail is retried" behavior.
3. A resume is used only when the file is still the one that was cached: the
   same device and inode, a size of at least the cached offset, and an
   unchanged checksum of the bytes just before the offset (a short window,
   for example the last 4 KiB). Anything else gets a full parse: truncation,
   replacement, a same-size rewrite, an inode change, or an older cache entry
   without these fields.
4. Output is identical to a full parse of the same file, in every mode
   (`session`, `usage`, `model`, `limits`, `costs`).
5. `.zst` logs are still parsed whole. They are finished sessions, so they
   don't grow.
6. `DEVWS_TOKEN_CACHE_METRICS` keeps recording one `parse <bytes>` line per
   read, with `<bytes>` being the bytes actually read. A resume therefore
   records only the appended bytes, which lets the tests prove it.

## Constraints

- Change only `token_cache.pl` and its tests. Don't change the header ticker,
  how often it refreshes, or how many times it calls `header_tokens.sh` per
  refresh. Once a resume costs milliseconds, those don't matter, and they're
  separate concerns.
- Keep the cache's guarantees: entries are written atomically (temp file and
  rename), the cache directory is 0700, nothing from prompts or tool output is
  stored, there's a fallback when the cache is unusable, and old entries are
  pruned.
- Bump the cache schema key (`v4` to `v5`) so old entries are never misread.
- No new Perl modules beyond core Perl. It must keep working on macOS's
  system Perl and on Linux.
- The first parse of a huge file still costs a full read. Making that faster
  is out of scope.

## Files Involved

| File | Action |
| ---- | ------ |
| `config/tmuxinator/token_cache.pl` | Modify: store `offset` and `tail_checksum` with the records, resume from the offset when it is valid, and bump the schema to `v5` |
| `scripts/test_token_cache.py` | Modify: add regression tests for resumed reads, an incomplete tail at the offset, a same-size rewrite and a rewrite that keeps the size growing, and a large log |
| `docs/LESSONS.md` | Modify: add a row for this fix |

## Success Criteria

- [ ] After a first parse, appending N bytes and asking again records
      `parse N`, not the whole file, and returns the same output as a full
      parse.
- [ ] An appended incomplete line is not counted until it is completed, and
      the completed line is then read once.
- [ ] A rewrite of the prefix (same size, larger size, or truncation) and a
      replaced file each trigger a full parse with correct output.
- [ ] All existing tests in `scripts/test_token_cache.sh` pass unchanged.
- [ ] Measured on a synthetic log of about 100 MB: a resume after a small
      append finishes in well under 1 s.
- [ ] `scripts/check.sh` passes.
