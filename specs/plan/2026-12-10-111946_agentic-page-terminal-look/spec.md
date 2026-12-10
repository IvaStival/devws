# Spec: devws page, terminal look from the user's reference images

- **Date:** 10-12-2026
- **Branch:** feat/agentic-page-terminal-look
- **Status:** Executed

## Context

The user gave three reference images of the devAgentics team page (the devws
page, `http://127.0.0.1:13100/team/<task>/`): the page, a slice's check dialog,
and the image viewer. They are drawn with large type. The user wants:

- **The art and design** of the images: a terminal look. The colours are near-black navy, a mint
  accent, amber for what waits, and coral for what is destructive. Monospace
  labels, thin square-ish frames, headings followed by a rule line, outlined
  buttons, a `>_ devws` mark.
- **Today's font sizes**, not the images' (body 14px, page title 22px,
  section titles 15px, mono 12.5px, as `web_design::STYLE` has them).

The look is one stylesheet (`web_design::STYLE`) shared by every devws page;
the markup is in `web_team.rs`, `web_needs.rs`, `web_slices.rs`,
`web_previews.rs`, `web_files.rs` and `web.rs`.

**The user's decisions:**

- **Scope: all devws pages.** The team page and its dialogs follow the images
  closely; the teams list, the image review carousel, history, previews and
  file pages take the same tokens, fonts, frames and buttons.
- **Names:** "Needs you" stays (the board's and docs' word). "Team" becomes
  **Agent roster**, "Your reference images" becomes **Reference images**, and History stays.
- **Upload:** a framed strip of thumbnails with an **Add reference images**
  button replaces the big drop zone. Dropping onto the strip and Ctrl+V anywhere
  still work, and the files you choose show with their note fields before sending.
- **Header:** a status pill from the team's real state, then `N agents |
  Leader · <program>`, a one-line subtitle, and a faint circuit-line
  decoration on the right, hidden on narrow screens.

## Requirements

1. **Tokens and type (`web_design::STYLE`).**
   - **Colours.** New colour tokens: background `#0a1016`, surfaces `#0e161d` and `#121c24`,
     border `#22303a`, text `#e6edf3`, muted `#93a1ad`, accent mint `#6ee7b7`
     (soft `#0f2a22`), warn amber `#f2b84f` (soft `#211a0c`), bad coral
     `#f2777a` (soft `#2a1214`).
   - **Fonts.**
     - **Body and labels:** monospace (`--mono`), as the images use it for
       labels, tables, meta and buttons.
     - **Headings:** a geometric sans stack (`--display`), using fonts already on the system.
     - **No web fonts:** the page is local and never calls out.
   - **Sizes:** every font size stays what it is today.
   - **Corners:** radii of 4 to 6px, square-ish.
2. **Frame (`web_design::page`).**
   - **Top bar:** a mint `>_` prompt mark before `devws`, mint crumbs links, and `● Live`.
   - **Section heading:** the title (and count) followed by a thin rule line to the right edge. The aside moves under it as a muted line.
3. **Team page head (`web_team::team_page`).**
   - **Title row:** the task id.
   - **Status row:**
     - a status pill, **Running** (mint) when its dispatcher holds the lock (`watch::is_running`), else **Stopped** (grey);
     - `N agents`;
     - `Leader · <leader program>`;
     - separators drawn as thin bars.
   - **Subtitle:** "What the team is doing, and what waits for you."
   - **Decoration:** an inline SVG circuit line, `aria-hidden`, hidden under 760px.
4. **Needs you (`web_needs`).**
   - **Each item is an amber-framed row:**
     - on the left, a warning icon and a label for its kind:
       - slice check: "Needs your review";
       - slice start: "Ready to start";
       - questions open: "Grilling";
       - question: "The leader asks";
       - approval: "Needs your approval";
       - permission: "Needs your permission";
       - images: "Images to approve";
       - agent: "Agent <state>";
     - after a thin bar, its title and a mono meta line (`<ID> · <Kind>`, and how long it waited);
     - on the right, an outlined mint button: "Review slice →", "Answer →", "Open →".
   - **Unchanged:** the button opens the same dialog; the routes and fields stay the same.
5. **Dialogs (every `dialog.sheet`).**
   - **Frame:** a mint border, a mono header (`<ID> · <kind> review`, for example `SL3 · Slice review`), and "✕ Close".
   - **Title:** large, in the display font at today's 22px (the page title's size).
   - **Slice check dialog (`web_slices::dialog_body`):**
     - **Warnings:** each "Not verified by the checks" line as a ⚠ warning line under the title.
     - **Columns:** **Files** (framed list of file links), then **Review checklist**: the card's `steps` numbered in mint-outlined boxes.
     - **Below the columns:** Open, Expect and "The leader assumed" as lists.
     - **Answer:** "What should change?" with its textarea.
     - **Buttons:** **No: revert it** (coral outline, left, keeps its confirm), **Change** (outlined), **Yes** (mint filled).
     - **Start kind:** keeps Grill me / Go / Add a note with the same styles.
   - **Other dialogs** (question, approval, permission, agent, images) take the frame and button styles with no change of content.
6. **Agent roster.**
   - **Columns:** Agent (id bold, role muted), Group, Model (`program · model` mono), State (pill with dot, mint for working and done, amber for waits for you, coral for lost or closed), Step (mono).
   - **Frame:** a framed table with a header row.
7. **Reference images.**
   - **Strip:** one framed strip of 4:3 thumbnails, then a thin bar and an outlined **Add reference images** button that opens the file picker.
   - **Empty:** an empty strip says "No images yet: add, drop or paste one".
   - **Adding:** dropping on the strip and pasting work. Chosen files list under it with their note fields and **Give these images to the team**, as today.
   - **Viewer:**
     - **Header:** "Reference image | <id> · <n> of <total>" (id in mint) and ✕.
     - **Arrows:** outlined mint arrow buttons on each side.
     - **Footer:** the note ("No note" when none) and **Remove image** in coral outline.
8. **History.**
   - **Each answered round is a framed row and a link:** the step in bold mono, a thin bar, `Round N · Approved` (mint), `Rejected` (coral) or `Withdrawn` (muted), when it was answered, and a chevron.
9. **Other pages** (teams list, review carousel, round history, previews, file page) use the new tokens and components. Their content stays the same.
10. **Unchanged behaviour:**
    - routes, form fields, the dialog script, the 5-second refresh and its "never while busy" rule;
    - escaping and the phone-width layout (no horizontal scroll at 375px).

## Constraints

- **Look only.** Every request, form, route and state is unchanged.
- **The board (TUI) is untouched.**
- **No external fonts, scripts or images.** The page stays self-contained.
- **Font sizes stay today's.** Only family, colour, weight and spacing change.
- **Scope.** No renaming beyond Agent roster and Reference images. Docs that name the sections or describe the page are updated (`BOARD_AND_WEB.md`, `usage.md`).

## Files Involved

| File | Action |
| ---- | ------ |
| `agentic/src/web_design.rs` | Rewrite STYLE (tokens, components); `page` top bar mark; section-head rule |
| `agentic/src/web_team.rs` | Page head (status, leader, subtitle, decoration), roster, reference strip, viewer, history rows, script for the Add button and the strip as drop target; tests |
| `agentic/src/web_needs.rs` | Amber rows with kind label and action button; dialog header; tests |
| `agentic/src/web_slices.rs` | Slice dialog layout: warnings, Files and Review checklist columns, answer; tests |
| `agentic/src/web_previews.rs`, `web_files.rs`, `web.rs` | Class names kept or adapted to the new components |
| `agentic/docs/BOARD_AND_WEB.md`, `agentic/docs/usage.md` | Section names and the new layout |
| `docs/LESSONS.md` | A row |

## Success Criteria

- [ ] Headless Chrome screenshots of a fixture team (a slice to check with files and unverified lines, two agents, reference images, two history rounds) match the three images in layout and art, at today's font sizes.
- [ ] The slice dialog and the viewer screenshots match images 2 and 3.
- [ ] The teams list, review carousel and file page take the same look (screenshots).
- [ ] At 375px wide: no horizontal scroll, the decoration hidden, the rows stack.
- [ ] Every web test passes, updated to the new markup. New tests cover the Running and Stopped pill, the kind labels and action buttons, the numbered checklist, the Add button and the empty strip.
- [ ] `cargo fmt --check`, `clippy -D warnings`, `cargo test` and `scripts/check.sh` pass.
