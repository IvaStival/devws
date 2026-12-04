# Spec: review_diff reads a large change in parts

- **Date:** 03-12-2026
- **Branch:** feat/review-diff-paging
- **Status:** Executed

## Context

A code reviewer reads the change under review with the worker action
`review_diff`. It returns the review, the plan, the check results and the
**whole** `git diff` of the review range in one response
(`agentic/src/worker_tools.rs`, `"review_diff"`). It takes no other input.

On PortfolioBook a frontend split was 159 KB of diff (55 files, +2207 −1088).
The response was too large for the reviewer to read, and the `path`/`offset`
it tried were silently ignored, so the review could not happen. The leader's
only alternatives were to redo the work as smaller items or ask for a fix.
Every large change would hit the same wall.

`result_read` already pages large output (`RESULT_PAGE`, `next_offset`, cut
on a UTF-8 boundary) and is the pattern to follow.

## Requirements

1. **Always a file list.** `review_diff` returns `files`: every changed path
   with lines added and removed (`git diff --numstat`, binary marked), and
   the total diff size in bytes.
2. **Small diffs unchanged.** When the whole diff fits one page
   (`DIFF_PAGE`, 48 KB), `diff` holds all of it, as today.
3. **Large diffs in pages.** Otherwise `diff` holds the first page, cut at a
   UTF-8 boundary and preferably at a line end, with `offset`,
   `next_offset` (absent on the last page) and a `note` saying to page with
   `input.offset` or narrow with `input.path`.
4. **`input.path`** limits the diff to a file or folder of the change (git
   pathspec after `--`, literal). A path that is not in the change is an
   error listing what is. Paging works within it.
5. **`input.offset`** pages through the (possibly narrowed) diff; past the
   end is an error.
6. The review, the plan and the checks are only returned on the first page
   (`offset` 0) so later pages stay small.
7. The worker tool description and the reviewer's instructions
   (`reviews.rs`) say how to read a large diff: start from `files`, then
   `path` / `offset`.

## Constraints

- The review range, the reviewer check (`foreign review`) and what is
  diffed (`--no-ext-diff --no-textconv`) do not change.
- `path` is treated as a literal pathspec (`:(literal)`), never a glob or
  an option; absolute paths and `..` are refused.
- No change to how reviews are submitted or judged.

## Files Involved

| File | Action |
| ---- | ------ |
| `agentic/src/worker_tools.rs` | Modify — `review_diff` input, file list, pages; tool text |
| `agentic/src/reviews.rs` | Modify — reviewer instructions mention `files`, `path`, `offset` |
| `agentic/docs/how-it-works.md` | Modify — `review_diff` row |

## Success Criteria

- [ ] Tests: a small diff comes whole with `files`; a diff larger than a page comes in pages whose concatenation equals the full diff, each ending on a line end where possible; `path` narrows to one file; an unknown path and an offset past the end are errors; later pages omit the review, plan and checks.
- [ ] `cargo fmt --check`, clippy (apart from the known `idle.rs` lint) and `cargo test` pass.
- [ ] After install, the PortfolioBook reviewer can read the 159 KB review by `files` and pages.
