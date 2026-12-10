# Plan: devws page, terminal look from the user's reference images

- **Date:** 10-12-2026
- **Branch:** feat/agentic-page-terminal-look
- **Status:** Executed

Spec: `specs/plan/2026-12-10-111946_agentic-page-terminal-look/spec.md` (written; it records the user's four decisions).
Branch: `feat/agentic-page-terminal-look` from `main` (47e0bf9). The user's uncommitted `CLAUDE.md`, `README.md` and `.claude/` are never staged.

## Context

The user gave three reference images of the devAgentics team page: the page, the slice check dialog and the image viewer. They want that design (a terminal look: navy black, a mint accent, amber for what waits, coral for what is destructive, monospace labels, square-ish frames, headings followed by a rule, outlined buttons, a `>_ devws` mark). The font sizes stay today's, not the images' large type.

**Decided with the user:**
- **Scope:** all devws pages.
- **Names:** "Needs you" stays; "Team" becomes **Agent roster**; "Your reference images" becomes **Reference images**.
- **Upload:** a thumbnail strip with an **Add reference images** button, plus drop and paste.
- **Header:** a status pill (Running or Stopped) from `watch::is_running`, then `N agents | Leader · <program>`, a subtitle, and a circuit-line decoration.

Today's page, for comparison: a scratchpad screenshot of `/team/feat-system-observer/`. It shows a plain dark theme with a blue accent and sans text.

## Step 1: Tokens, type and frame (`agentic/src/web_design.rs`)

- **`:root` tokens:**
  - **Colours:**
    - `--bg #0a1016`, `--surface #0e161d`, `--surface-2 #121c24`, `--border #22303a`;
    - `--text #e6edf3`, `--muted #93a1ad`, `--faint #66737e`;
    - `--accent #6ee7b7`, `--accent-text #06231a`, `--accent-soft #0f2a22`;
    - `--good` = accent, `--warn #f2b84f` (soft `#211a0c`, line `#6b5121`);
    - `--bad #f2777a` (soft `#2a1214`);
    - `--stage #070c11`.
  - **Fonts:** `--display: "Space Grotesk", "Avenir Next", "SF Pro Display", system-ui, sans-serif` and the mono stack, both system-only.
  - **Body:** `body` set in mono at **14px** (today's size). Headings (`h1`, `h2`, `h3`) use `--display`.
- **Sizes:** keep every font size as it is: h1 22, h2 15, mono 12.5, meta 12.5 and 13.
- **Shapes:** radii of 4 to 6px; 1px borders in `--border`; mint and coral outlines for buttons.
- **Components rewritten in STYLE:**
  - **Buttons:** `.button` (outlined mint), `.button.primary` (mint filled), `.button.ghost` (outlined text), `.button.danger` (coral outline).
  - **Pills:** with a dot, a 1px tinted border and a soft fill.
  - **Section heads:** `.section-head` with an `::after` rule line (`flex: 1; height: 1px; background: var(--border)`), and the aside in `.section-note` beneath.
  - **Rest of the page:** tables, dialogs (mint border), the viewer, the strip, history rows, banners, `.need` amber rows, the checklist (`.checklist` with a mint-outlined number box), and `.files-box`.
  - **Mapped as they are:** the teams cards, the review carousel (its hardcoded `#12161c` and similar colours become tokens) and the file prose.
- **`page()`:** the brand becomes `<span class="mark">&gt;_</span>devws`, with the mark in mint mono and no box. Crumbs and Live stay.
- **Narrow screens:** the `@media (max-width: 760px)` block hides `.circuit`, stacks the `.need` grid and the slice columns, and makes the roster table scroll inside its card.
- **Verify:** `cargo test web_design`. Screenshot the teams page (Step 6 tool).

## Step 2: Team page head, roster, history (`agentic/src/web_team.rs`)

- **`section()`** gains the rule and moves `aside` into `<p class="section-note">`. It is shared by `web_needs` and `web_previews`, so no call site changes.
- **`team_page` head:**
  - **Markup:** `<h1>`, then `<div class="status-row">` holding:
    - a pill `Running` (`good`) or `Stopped` (plain), from `crate::watch::is_running(task)` (an error reads as Stopped);
    - a `<span class="sep">` bar;
    - `agents(n)`;
    - another bar;
    - `Leader · <leader_agent or "nothing yet">`.
  - **Subtitle:** `<p class="subtitle">What the team is doing, and what waits for you.</p>`.
  - **Decoration:** an inline `<svg class="circuit" aria-hidden="true">`: a polyline with two small squares, stroke `var(--accent)` at 0.35 opacity, absolutely placed top right.
- **Roster:**
  - **Section:** "Agent roster" with the count.
  - **Columns:** Agent (`<strong>id</strong> <span class="muted">role</span>`), Group (plain mono label, no tag box), Model (`program · model`), State (`state_pill`), Step.
  - **`state_pill`:** adds `done` and `idle` as good. Check what states `members()` produces before mapping.
- **History:**
  - **Rows:** each answered round becomes `<li><a class="history-row" href=…><strong>STEP</strong><span class="sep"></span><span>Round N · <b class="good|bad|muted">Approved|Rejected|Withdrawn</b></span><span class="meta">when · approved ids</span><span class="chevron">›</span></a></li>`.
  - **Empty:** the text stays.
- **Round history page (`history_page`):** keeps its content and takes the classes.
- **Verify:** update the existing `web_team` tests that assert the old markup ("Team", the tag, history pills) to the new labels. New tests:
  - a Running pill when the watch lock is held, otherwise Stopped (follow how the watch tests hold `watch.lock`);
  - the roster has its five columns;
  - a history row links and shows Round N and the verdict.

## Step 3: Reference images strip and viewer (`web_team.rs`, `TEAM_SCRIPT`)

- **Section:** "Reference images" with the count; the old aside becomes the note under it.
- **Strip:**
  - **Markup:** `<div id="drop" class="strip card">`, holding `.thumbs-small` (existing `.thumb` buttons, now 4:3 tiles of about 150×112) or `<p class="empty">No images yet: add, drop or paste one</p>`, then `<span class="sep">` and `<label class="button">Add reference images<input id="image" type="file" … hidden></label>`.
  - **What it replaces:** the dashed `.drop` and the "Drop images here" text. `#chosen` and `#give` (now `button primary`) stay under the strip.
- **`TEAM_SCRIPT`:**
  - **Kept:** the `zone` drag, drop and paste handlers; `zone` is still `#drop`, now the strip.
  - **Click:** the strip click is narrowed: only a click on the strip's empty area opens the picker. Thumbs keep opening the viewer, and the label opens the picker by itself.
  - **Unchanged:** everything else, including the refresh guard.
- **Viewer dialog:**
  - **Header:** `<h3>Reference image</h3><span class="sep"></span><span id="viewer-title" class="mono">`, with the script writing `<id in mint> · n of total` through `textContent` on two spans (no innerHTML), then ✕.
  - **Arrows:** `.arrow` becomes an outlined mint square.
  - **Footer:** `#viewer-note`, where the script's fallback becomes "No note"; Remove becomes `button danger`.
- **Verify:** tests for the strip with and without images (Add button present, empty text), the viewer header markup, and `TEAM_SCRIPT` still naming `drop`, `image`, `chosen` and `give`.

## Step 4: Needs you rows and dialogs (`agentic/src/web_needs.rs`)

- **`row()`:**
  - **Markup:** `<li><button class="need need-<kind>" data-dialog=…>`, holding:
    - `<span class="need-flag">⚠ <b>LABEL</b></span>`;
    - `<span class="sep">`;
    - `<span class="need-what"><span class="need-title">title</span><span class="meta">ID · Kind · waited</span></span>`;
    - `<span class="button">ACTION →</span>`.
  - **Frames:** each row is its own amber-framed card (warn border, warn-soft gradient), not rows of one card.
- **Labels and actions:** a new `fn label(item) -> (&str, &str)`:
  - Slice check: "Needs your review" / "Review slice";
  - Slice start: "Ready to start" / "Start slice";
  - Questions open: "Grilling" / "Open";
  - Question: "The leader asks" / "Answer";
  - Approval: "Needs your approval" / "Review";
  - Permission: "Needs your permission" / "Review";
  - Images: "Images to approve" / "Review images";
  - Agent: `Agent <state>` / "Open".
  - **Data:** the slice kind comes from `Card.kind` (`CardKind::Start`, `Questions`, `Check`), and the meta ID from the item id after `:`, or the slice id.
- **`dialog()`:**
  - **Header:** `<span class="dialog-kicker"><b>ID</b> · Kind review</span>` and `<button class="close">✕ Close</button>`.
  - **Title:** `<h2 class="dialog-title">` set in `--display` at 22px.
  - **Other bodies:** unchanged; `tell_form` buttons map to the new classes (Send is `primary`; choice buttons get ghost or primary as today).
- **Verify:** update `each_thing_waiting_is_a_row_that_opens_its_dialog_with_a_field_to_answer` to the new markup, still checking 4 rows, 4 dialogs, escaping, routes and textareas. Add a check of each kind's label and action.

## Step 5: The slice dialog (`agentic/src/web_slices.rs`)

- **`dialog_body`**, for the Check kind:
  - **Warnings:** first the `unverified` lines as `<p class="warning">⚠ line</p>`.
  - **Columns:** `<div class="slice-columns">`, then:
    - **Files:** `<section><h4>Files</h4><ul class="files-box">` with one link per file, or "No files named" when there are none;
    - **Review checklist:** `<section><h4>Review checklist</h4><ol class="checklist">`, one `<li><span class="n">1</span>step</li>` per step, each through `linked()`.
  - **Below:** Open, Expect and "The leader assumed (look at these)" as today's `list()`.
  - **Form:**
    - **Label:** "What should change?".
    - **Buttons:** `<div class="actions split">` with **No: revert it** (`button danger`, left, its confirm kept), then **Change** (`ghost`) and **Yes** (`primary`).
- **Start kind:** the same columns (Files, and the checklist of how it will be checked), then its form with Grill me (`ghost`), Go (`ghost`) and Add a note (`primary`).
- **Questions kind:** unchanged text.
- **Verify:** update the `web_slices` tests for the new markup and add tests that:
  - the steps render numbered;
  - files are in the Files box;
  - an unverified line is a warning;
  - the verdict routes and confirm are unchanged.

## Step 6: Other pages and a visual check

- **Other pages:** `web.rs` (teams list cards with the status pill: Running from the existing `runs` test, or "Not running"), `web_previews.rs`, `web_files.rs` and `review_page` keep their markup but get class tweaks only where a removed class was used (`.tag`, `.drop`, the hardcoded toolbar colours).
- **Screenshots, on a throwaway branch:**
  1. Add a temporary `#[ignore]` test, not committed, that builds the `waiting_team()` fixture (`web_team.rs`).
  2. Add to that fixture a slice to check with files and an unverified line, two agents, three user images and two answered rounds.
  3. Write `team_page`, the teams page and a file page to the scratchpad as HTML. Serve them with `python3 -m http.server` from the scratchpad, which is needed for the images.
  4. Screenshot at 1440 and 375 wide with `Google Chrome --headless=new --screenshot`. The dialogs come from a `?open=need-0` variant made in the temporary test by adding `open` to the dialog.
  5. Compare side by side with the three images, adjust STYLE, and take the screenshots again.
- **Live check:** the running page on 13100 is the user's; it only picks up the change after `./install.sh`, which runs when the user asks.

## Step 7: Docs, lessons, commit

- **Docs:**
  - `agentic/docs/BOARD_AND_WEB.md`: the devws page sections (Agent roster, Reference images, the strip and Add button, the status row) and the slice dialog layout.
  - `agentic/docs/usage.md`: mentions of the "Team" section and the drop zone.
  - Grep the docs for "Your reference images" and "Drop images here".
- **`docs/LESSONS.md` row:** reference images were drawn at a large size; only the art was taken, and type sizes were pinned to today's.
- **Spec status:** set `spec.md` to Executed, and save this plan as `plan.md` in the spec folder with its commits.
- **Commit:** with the commit skill: `feat(agentic): the devws page takes the terminal look of the reference images`.

## Verification

1. `cd agentic && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test`.
2. `scripts/check.sh`.
3. Screenshots, at 1440 and 375 px:
   - the team page, the slice dialog and the viewer, compared with the three images;
   - the teams list, review carousel and file page in the same look.
   - At 375px: no horizontal scroll, and the decoration is hidden.
4. With approval: `./install.sh </dev/null`, then a screenshot of the live `http://127.0.0.1:13100/team/feat-system-observer/`.
