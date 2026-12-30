# Spec: A complete check document for every slice the user checks

- **Date:** 29-12-2026
- **Branch:** feat/check-document
- **Status:** Executed

## Context

When a slice's work is done, NEEDS YOU shows a check card: at most 5 steps,
what to open and what to expect (`execution::CheckCard`, `slices::cards`). The
user finds it hard to understand what to do and what was made. A real card
today (feat-merge-gpxs-app, app-look):

- "Open `desktop/mockup/index.html` in a browser": no folder, no branch, no
  word on where the file lives or how to open it.
- No account of what the team built: which steps, which files, which commits.
- No account of what was proven: which checks passed, what the reviewers
  looked at and sent back.
- "Nobody has opened the page in a browser yet": the only hint of what was
  not verified.

The card is written by the leader in the plan, before the work exists, so it
cannot say what was actually built or how to reach it.

**What the user decided:**
- The document is for **a slice waiting for the user's check** (Yes / Change /
  No). Starts, questions and plan revisions stay as they are.
- It is read **on the devws page, as a file in the repo, and on Telegram**.
- **The builder writes the "how to test" part, and review checks it.** The
  facts (files, commits, checks, reviews) are filled in by devAgentics.

## Requirements

1. **The builder writes a test guide with its work.** The executor's report on
   an order of a visible slice's step carries a guide:
   - **What it does**, in two or three plain sentences for the user.
   - **Before you start:** what to install or run first (e.g.
     `npm --prefix desktop install`), and how long it takes.
   - **Steps:** each with the exact action (a command with the folder it runs
     in, or what to click) and what the user should see.
   - **Limits:** what does not work yet, or works only in part.
   A report on such an order without a guide is refused, with a message that
   says what is missing.
2. **The guide is a file in the repo.** The builder commits it as
   `docs/checks/<slice-id>.md` with the work, so it travels with the branch
   and the merge. Several steps of one slice add to the same file.
3. **Review follows the guide.** The reviewer runs every guide step it can in
   its environment and says, per step, *followed*, *failed* or *cannot run
   here* (a GUI, a device, a printer), with a reason. A step that fails, or is
   too unclear to follow, is a blocking finding, so the work goes back to the
   builder like any other.
4. **devAgentics assembles the check document** when the slice's card goes to
   the user (`slices::card_ready`). Sections, in this order:
   1. **What this slice is**: its title and description (`Milestone.description`).
   2. **What the team made**: per step, its title, the builder's summary, the
      files changed (with added/removed line counts) and the merge commit.
   3. **Where it is**: the repo, branch, commit, and the absolute folder on
      this machine to run things from.
   4. **How to test it**: the builder's guide, with every command shown with
      its folder (`cd <folder> && <command>`), followed by the plan's own
      check card (open / steps / expect) where it adds something.
   5. **What was already proven**: the checks that passed (name, result,
      time) and the reviews (reviewer, verdict, what they sent back and how
      it was fixed).
   6. **What nobody verified**: the slice's unverified list, and every guide
      step review marked *cannot run here*. This is what the user's own test
      must cover.
   7. **What the leader assumed for you**, when the slice went on its
      recommendations.
   8. **How to answer**: what Yes, Change and No each do (No reverts the
      named merge commits and starts the slice again).
5. **The page shows it whole.** The slice's NEEDS YOU item opens the document
   on its own page (`/team/<task>/check/<slice>`), with the Yes / Change / No
   answer at its foot. The short card stays as the item's summary.
6. **Telegram sends it.** The check card message carries the document as a
   Markdown file, plus a short summary (what it is, the first guide step,
   what nobody verified) and the existing Yes / Change / No buttons.
7. **The board points to it.** The board's NEEDS YOU entry for a slice check
   names the page link, so the user can open it from the terminal.
8. **Older slices still work.** A slice whose work finished before this change
   has no guide: its document is built from the facts alone and says the
   guide is missing.

## Constraints

- Only slice checks change. Starts, questions, plan revisions, images and
  previews stay as they are.
- Facts come from devAgentics' own records (state, reviews, checks, git), never
  from an agent's words.
- The repo file holds only what stays true with the code (what it does, how
  to test it, limits). Facts that change after the commit (checks, reviews,
  merges) live in the assembled document on the page and Telegram, not in the
  repo.
- No new agent and no extra turn for the leader: the builder writes, the
  reviewer checks, devAgentics assembles.
- Internal slices (`Slice.internal`) are never shown to the user and need no
  guide.
- macOS and Linux both: paths by their real form.

## Files Involved

| File | Action |
| --- | --- |
| `agentic/src/check_doc.rs` | Create: assemble the document from state, reviews, checks and git; render Markdown and HTML |
| `agentic/src/worker_tools.rs` | Modify: `report` takes the guide on a visible slice's order; review submit takes the per-step guide results |
| `agentic/src/orders.rs`, `agentic/src/state.rs` | Modify: keep the guide with the order's report |
| `agentic/src/reviews.rs` (or where findings are recorded) | Modify: a failed or unclear guide step is a blocking finding |
| `agentic/src/slices.rs` | Modify: the card names its document; older slices without a guide |
| `agentic/src/web_team.rs`, `agentic/src/web.rs` | Modify: the document page and its route; NEEDS YOU links to it |
| `agentic/src/telegram.rs`, `agentic/src/telegram_view.rs` | Modify: send the document as a file with the check card |
| `agentic/src/board_view.rs` / `board_tui.rs` | Modify: the slice check entry names the page link |
| Executor and code-reviewer role texts (samples and worker tool descriptions) | Modify: write the guide; follow it in review |
| `agentic/docs/` (VALIDATION, WORKERS, BOARD_AND_WEB, TELEGRAM), `docs/LESSONS.md` | Docs and the lesson |

## Success Criteria

- [ ] An executor's report on a visible slice's step without a guide is refused; with one, it is kept and `docs/checks/<slice>.md` is in its commit.
- [ ] A review that marks a guide step *failed* sends the work back; *cannot run here* lands in "What nobody verified".
- [ ] The assembled document has all 8 sections, with absolute folders, real files, commits, checks and reviews from state.
- [ ] The page `/team/<task>/check/<slice>` shows it, and Yes / Change / No there records the verdict as today.
- [ ] Telegram's check card message carries the document file and the buttons still work.
- [ ] The board names the page link for a slice check.
- [ ] A slice finished before the change gets a document from the facts, saying its guide is missing.
- [ ] `scripts/check.sh` passes.
