# Plan: A complete check document for every slice the user checks

- **Date:** 29-12-2026
- **Branch:** feat/check-document (worktree `~/Projects/devws-checkdoc`, from origin/main)
- **Status:** Executed (not committed yet; the check on a real team is left)

## Context

See `spec.md`. The builder writes a test guide, committed as
`docs/checks/<slice>.md`. Review follows it step by step. devAgentics
assembles a full document from the guide and its own records when the
slice's card goes to the user. The document is shown on the page, sent on
Telegram and linked from the board.

**One simplification against the spec:** the guide is the committed file
itself. `report` gains no new field. Instead, a done report on a visible
slice's step is refused unless the order's commits contain
`docs/checks/<slice>.md` with the four required headings. devAgentics reads
the guide from git, so there is one copy, and it is the one that ships with
the code.

## Step 0 — Baseline

**Actions:**
- In the worktree, run `cd agentic && cargo test -q` on the untouched branch.

**Verification:**
- It passes. A red baseline is fixed first.

## Step 1 — The guide format and its reader (`check_doc.rs`, part 1)

**Files:** `agentic/src/check_doc.rs` (new), `agentic/src/main.rs` (`mod check_doc;`)

**Actions:**
- `pub fn guide_path(slice) -> String`: `docs/checks/<slice>.md`.
- `pub struct Guide { does, before, steps: Vec<GuideStep { action, expect }>, limits }`.
- `pub fn parse(markdown) -> Result<Guide>`:
  - The required headings are `## What it does`, `## Before you start`,
    `## Steps` (a numbered list, each item an action and a `→ expect` line)
    and `## Limits`.
  - A missing heading or an empty Steps list is an error naming what is
    missing.
- `pub fn read(task, repo, commit, slice) -> Result<Option<Guide>>`: reads it
  with `git show <commit>:<path>`.

**Verification:**
- Tests: a full guide parses. Each missing heading is named in the error. A
  step without `→` is refused. A commit without the file gives `None`.

## Step 2 — The builder must commit the guide

**Files:** `agentic/src/orders.rs` (`report_as`), `agentic/src/slices.rs`
(helper: the visible slice an order's step belongs to)

**Actions:**
- In `report_as` with `Outcome::Done`, when the order's step belongs to a
  visible slice (`slices::slice_of`, not `internal`), read the guide at the
  order's head.
- If it's missing or fails to parse, refuse the report with a message: "Your
  step belongs to slice X, which the user checks. Commit
  `docs/checks/X.md` with these headings: …, then report again." The message
  includes a template.
- Blocked reports, internal slices and non-slice steps are unchanged.

**Verification:**
- Tests using the existing order fixtures:
  - A done report without the file is refused, and the message names the
    path and the headings.
  - With a valid file, the report is accepted.
  - An internal slice's step, or a blocked report, needs no guide.

## Step 3 — Review follows the guide

**Files:** `agentic/src/reviews.rs` (Review gains `guide: Vec<GuideResult>`),
`agentic/src/worker_tools.rs` (`review_submit` reads `input.guide`)

**Actions:**
- `GuideResult { step: usize, result: followed | failed | cannot_run, reason }`.
- On the review of a slice step whose candidate has a guide:
  - `review_submit` requires one result per guide step.
  - Approval is refused when a result is `failed` without a blocking finding
    about it, so a failed step always sends the work back.
  - `cannot_run` needs a reason.
- The reviewer's review prompt (where the review order text is built) names
  the guide file and asks for these results.
- Reviews of other steps are unchanged; `guide` defaults to empty, so older
  states still load.

**Verification:**
- Tests:
  - A missing result is refused.
  - `failed` with "approved" is refused.
  - `cannot_run` without a reason is refused.
  - Reviews of non-slice steps don't need results.
  - Old review JSON loads.

## Step 4 — Assemble the document (`check_doc.rs`, part 2)

**Files:** `agentic/src/check_doc.rs`

**Actions:**
- `pub fn assemble(task, state, slice) -> Result<Document>` builds the 8
  sections from records only:
  1. Title and `Milestone.description`.
  2. Per required step: title, the builder's last done summary (`notes`), and
     the files changed with line counts (`git diff --numstat base..merge`).
     Merge commits come from `state.merges`.
  3. Repo, branch, the last merge commit, and the absolute worktree folder
     (`repo.worktree`, real path).
  4. The guide, with each command shown as `cd <folder> && <command>` where
     its action is a command. The plan's `CheckCard` (open / steps / expect)
     follows, when it says something the guide doesn't.
  5. `milestone_evidence` phases (name, result, time), and per review: the
     reviewer, the verdict and its blocking findings with their resolution.
  6. `milestone_unverified` plus every `cannot_run` step with its reason.
  7. The assumed recommendations (as in `slices::cards`).
  8. Yes / Change / No and what each does, naming the merges a No reverts
     (`slice_merges`).
- A slice without a guide: section 4 says "The builder wrote no test guide
  for this slice" and shows the plan's check card only.
- Render it with `to_markdown(&Document)` and `to_html(&Document)` (escaped).
- When the card goes out (`milestones.rs`, at `card_ready`), write the
  Markdown to `<task dir>/checks/<slice>.md`.

**Verification:**
- Tests with a fixture state (two steps, merges, evidence, a review with a
  fixed finding, a `cannot_run` step): all 8 sections are present, with the
  real paths and commits, and the no-guide slice gets its line.

## Step 5 — The page

**Files:** `agentic/src/web.rs`, `agentic/src/web_team.rs`

**Actions:**
- New route `/team/<id>/check/<slice>`: the document's HTML, with the
  existing Yes / Change / No form at its foot. It posts to the same handler
  the slice review uses today.
- In NEEDS YOU, a Check slice's item gains "Open the full document →",
  linking to that page. The short card stays as the summary.
- An unknown slice returns 404.

**Verification:**
- Tests in `web_team.rs`:
  - The page shows the 8 section headings, escaped.
  - A Yes posted from it records the verdict.
  - NEEDS YOU links to it.
  - An unknown slice returns 404.

## Step 6 — Telegram

**Files:** `agentic/src/telegram.rs` (`Api::document`), `agentic/src/telegram_view.rs`

**Actions:**
- Add `fn document(&self, chat, thread, file, caption)` to the `Api` trait,
  with a `sendDocument` curl request built like `photo_request`, and to the
  test fake.
- When a Check slice item is pushed:
  - Send `<task dir>/checks/<slice>.md` as a document first.
  - Then send the text message, now a short summary: what it is, the first
    guide step, and "Nobody verified: …".
  - The Yes / Change / No buttons stay as they are.

**Verification:**
- Test with the fake Api: a check card sends the file and then the message
  with its buttons, and a Yes still records the verdict.

## Step 7 — The board

**Files:** `agentic/src/board_view.rs` / `board_tui.rs` (where a slice check
entry is drawn)

**Actions:**
- The slice check entry shows `http://127.0.0.1:<port>/team/<task>/check/<slice>`.
  The port comes from the page server's setting, as other links do.

**Verification:**
- A `board_view_tests.rs` test checks that the entry contains the link.

## Step 8 — Roles and docs

**Files:**
- The executor and code-reviewer texts: the samples in `agentic/roles`, and
  the `report` and `review_submit` descriptions in the worker tool catalog.
- `agentic/docs/VALIDATION.md`, `WORKERS.md`, `BOARD_AND_WEB.md`, `TELEGRAM.md`.
- `docs/LESSONS.md`.

**Actions:**
- Executor: on a slice step, write and commit `docs/checks/<slice>.md`, with
  the template.
- Reviewer: follow the guide, and give one result per step.
- Docs: the guide, the document, the page, Telegram and the board link.
- Add a lessons row: a check written before the work can't say what was
  built or how to reach it.

**Verification:**
- `scripts/test_*` suites that grep the docs and roles pass.

## Final Verification

1. `cd agentic && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test`.
2. `scripts/check.sh` passes.
3. After merge and install, on a real team: the next slice that reaches the
   user has `docs/checks/<slice>.md` in its commit, its review gives per-step
   results, and the page, Telegram and the board all show the document.

## How it was built

- **One guide per step, not per slice:** `docs/checks/<slice>/<step>.md`. Two
  steps of one slice never write the same file, so they never conflict in a
  lane or look like overlapping work.
- **The guide path is added to the order's allowed files** for a visible
  slice's step, and the order text carries the template.
- **A refused report costs nothing:** `orders::ensure_guide` refuses before
  the checks run, the order stays open, and no attempt is counted.
- **Reviews:** `reviews::submit_with_guide` (`submit_with_questions` calls it
  with no results). Guide results are required only when the reviewed source
  has a guide. Each failed step becomes a blocking finding on the guide file.
- **Commands aren't rewritten:** section 4 starts with the exact
  `cd <folder>` to run everything from, instead of guessing which text in a
  step is a command.
- **Telegram:** `Api::document` (sendDocument). If the document can't be
  built, the card says why instead of stopping that team's messages.
- **Left for later:** the check on a real team, once merged and installed.
