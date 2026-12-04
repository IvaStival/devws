# Plan: review_diff reads a large change in parts

- **Date:** 03-12-2026
- **Branch:** feat/review-diff-paging
- **Status:** Executed

## Context

Implements `spec.md` in this folder: `review_diff` always lists the changed
files, pages a large diff, and narrows it to a path, so a reviewer can read a
change of any size.

## Step 1 — A pure page cutter (tests first)

**Files:** `agentic/src/worker_tools.rs`

**Actions:**
- `const DIFF_PAGE: usize = 48 * 1024;`
- `fn diff_page(diff: &str, offset: usize) -> Result<(&str, Option<usize>)>`:
  error past the end; up to `DIFF_PAGE` bytes from `offset`, moved back to a
  char boundary, then to the last `\n` in the page when there is one; next
  offset `None` on the last page.
- Tests: small diff → whole, no next; large diff → pages concatenate to the
  original, each non-last page ends with `\n`; multibyte text never splits a
  char; a single line longer than a page still advances; offset past end errors.

**Verification:** `cargo test worker_tools::` passes after failing first.

## Step 2 — Path, file list and the response

**Files:** `agentic/src/worker_tools.rs`

**Actions:**
- Validate `input.path`: relative, no `..` segment, not starting with `-`;
  pathspec `:(literal)<path>` after `--`.
- `files` from `git diff --numstat -z`-free plain `--numstat` of the range
  (and the path): `{path, added, removed}` (`binary: true` for `-`).
- An empty `files` with a path → error naming the changed files (from the
  unnarrowed numstat).
- Response: `files`, `bytes` (whole narrowed diff), `offset`, `diff` (the
  page), `next_offset` + `note` when more; `review`, `plan`, `checks` only
  when `offset` is 0.
- Test with a real repo (existing review fixtures in the tests module): a
  review whose diff spans two files; `path` returns one; unknown path errors;
  a large generated file pages and later pages omit `review`.

**Verification:** `cargo test`.

## Step 3 — Tell the reviewer

**Files:** `agentic/src/worker_tools.rs`, `agentic/src/reviews.rs`, `agentic/docs/how-it-works.md`

**Actions:**
- Tool text: `review_diff (input.review; files lists every changed file; a
  large diff comes in pages: input.offset from next_offset, input.path for a
  file or folder; …)`.
- Reviewer order text in `reviews.rs`: "for a large change read `files`
  first, then by `path` and `offset`".
- Docs: the `review_diff` row says the same.

**Verification:** read the strings; existing tests that match reviewer text still pass.

## Final Verification

1. `cd agentic && cargo fmt --check`, clippy (only the known `idle.rs` lint),
   `GIT_CONFIG_GLOBAL=/dev/null cargo test`.
2. Install; restart the PortfolioBook leader and board as before so the team
   runs the new build; tell the leader option 1 is done and to request a
   fresh review; watch the reviewer read the change by `files` and pages.
3. Mark Executed, commit, push and open a PR.
