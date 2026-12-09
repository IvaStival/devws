# devws team page: a "Needs you" list with dialogs, and small reference thumbnails

**Status:** Built. Deviations:
- The list and dialogs live in a module of their own, `web_needs.rs`, not in `web_team.rs`, which was already 1,240 lines.
- `needs_you::collect` builds the list from its parts, so each kind is tested without a full task; `needs_you::items` gathers them from the task.
- `needs_you::answer` does what `POST tell` does: a revision has no subject in `leader::tell`, so its number goes in the words ("Yes: I approve plan revision 248.").
- The page's reload stamp also covers every Needs you item. Before, a new slice, permission, revision or question only showed after a manual reload.
- The question dialog is titled "The leader's question to you", with the question whole below, rather than repeating its first line.
- The unused `.attention` styles and `waiting_card` were removed; the images dialog reuses `.thumbs`.

## Context

The team page (`http://127.0.0.1:13100/team/<task>/`, `agentic/src/web_team.rs`) is hard to read:

- **Your reference images** show as big tiles (`.grid`, min 210 px, 4:3), and a click opens the raw file in a new tab.
- **What needs you is incomplete and unstyled.** The page only has "Images to approve" and "Slices". The slice cards (`web_slices.rs::card_html`) use `.card` with no padding, bare `h4`/`ul`, an unstyled textarea and plain buttons. The board's NEEDS YOU also holds the leader's question, plan approvals, permission requests and agents waiting for you (`board_view.rs::overview`, ~1645). None of those are on the page.

What you asked for: every NEEDS YOU item as one list, with a click opening a dialog to read and act, with fields to write in; your reference images as small thumbnails that open in a viewer on the page (← → to browse, with the note); and everything easy to see and understand.

## In plain words

1. **"Needs you" goes first on the page, as one list.** One row per thing waiting, newest at the bottom:
   ```
   Needs you · 4
   ┌─────────────────────────────────────────────────────────────────┐
   │ [Slice]      SL1D · RabbitMQ: wider gaps…   waits for your check ›│
   │ [Question]   The leader asks: Should the preview run…  12 min  ›│
   │ [Approval]   Revision 248 changes the plan (3 changes)          ›│
   │ [Permission] p7762 · application_workflow · preview_start       ›│
   └─────────────────────────────────────────────────────────────────┘
   ```
   Each row has a coloured kind tag, a short title and how long it has waited. With nothing waiting, the section says "Nothing needs you".
2. **A click opens a dialog** with the whole item and what you can do, always with a field to write in:
   - **Slice to start:** its card (Open, Do, Expect, assumed, not verified) and a note field, plus **Grill me**, **Add a note** and **Go**.
   - **Slice to check:** the card, a "what to change" field, plus **Yes**, **Change** and **No** (No asks for confirmation).
   - **Images to approve:** small thumbnails, who made them, and **Review them** (the existing carousel).
   - **The leader's question:** the full question, then "Your answer" and **Send to the leader**.
   - **Plan approval:** why it needs you and each change, then a field, with **Approve**, **Don't approve** and **Send** (your words go with the choice).
   - **Permission:** tool, effect and exact arguments, then a field, with **Allow this call**, **Deny** and **Send**.
   - **Agent waiting or gone:** who, its role and step, then a field and **Send to the leader**.

   Everything you write goes to the leader exactly as the board's message box does (`leader::tell`), with what it's about. After sending, a green banner says "Your answer on … went to the leader."
3. **Your reference images become small thumbnails** (about 96 px squares, in a row that wraps). A click opens a viewer on the page:
   ```
   ┌──────────────── u3 · 3 of 7 ───────────────── ✕ ┐
   │   ‹            [ the image, fitted ]          ›  │
   │  u3 · your note: "spacing like this, dark…"     │
   │                                    Remove image  │
   └──────────────────────────────────────────────────┘
   ```
   ← and → move through your images, Esc closes, and the note shows under the image. The Remove button moves into the viewer, which keeps the thumbnails small.
4. **The page stops reloading while a dialog is open,** so what you're writing is never lost. Today it only waits while a field has focus.

## Approach

### Shared data, not a second copy of the board

- New module `agentic/src/needs_you.rs`: `pub fn items(task: &Task, state: &State, members: &[Member]) -> Result<Vec<Item>>`. An `Item` is a `kind`, an `id` such as `slice:SL1D`, `title`, `since` and its details. It's built from the functions the board already uses:
  - slices: `slices::cards(state)`
  - images: `references::waiting(state)`
  - question: `board::leader_question(&task.log_lines()?, state.leader_wait)` (made `pub(crate)`)
  - approval: `board::approval(state)`
  - permissions: the board's pending-permission rows, taken out of `Board::build` (`board.rs` ~934) into `pub(crate) fn pending_permissions(state) -> Vec<PermissionRow>`, which the board then calls too
  - agents: `web_team::members(...)` with state "waits for you" or gone

  The board's dispatcher-problem row is the board's own process state and stays on the board.
- `board_view::message_about` (`board_view.rs` ~3066) moves to `leader.rs` as `About::from_id`. Both the board and the page then turn an item id into what the message is about.

### Page (`web_team.rs`, `web_slices.rs`, `web_design.rs`)

- `team_page`: a "Needs you" section first. The "Images to approve" and "Slices" sections go, because their content now lives in the dialogs. Each row is a `<button>` that opens a native `<dialog id="need-…">` rendered right after the list.
- `web_slices.rs`: `card_html` renders the dialog body with styled lists, a textarea and `.button` buttons. The POST routes (`slice/<id>/start`, `slice/<id>/verdict`) stay the same.
- New route `POST tell` (fields `about`, `text`, and `choice` for approval/permission buttons). It calls `leader::tell(task, &About::from_id(about)?, text)` and returns to the page with a banner. With a choice, the text becomes "Approve revision 248. <your words>" or "Allow p7762. <your words>", so the leader's records stay exactly as when you answer in its pane.
- Reference images: `.thumbs-small` tiles (`<button data-index>` with a small `object-fit: cover` image) and one `<dialog id="viewer">` holding the image, its id, the "n of m" count, the note, ‹ › buttons and the Remove form.
- `TEAM_SCRIPT`: open and close dialogs (row click, Esc, backdrop click); the viewer's ← → and wrap-around; and `busy` also true while any `dialog[open]` exists.
- `web_design.rs` `STYLE`: `.needs` list rows (kind tags with tones: slice blue, question/approval amber, permission red, agent grey), `dialog` (dark surface, max 720 px, scrolls inside), dialog section headings and lists, `.thumbs-small`, and the viewer layout. Everything uses the existing tokens and `.button`/`.pill` classes.

## Files

- `agentic/src/needs_you.rs` (new), `agentic/src/main.rs` (`mod needs_you`)
- `agentic/src/web_team.rs`: page, route, script
- `agentic/src/web_slices.rs`: dialog body
- `agentic/src/web_design.rs`: styles
- `agentic/src/board.rs`: `pending_permissions`, `leader_question` made `pub(crate)`
- `agentic/src/leader.rs`, `agentic/src/board_view.rs`, `agentic/src/board_tui.rs`: `About::from_id` moves
- `agentic/docs/` page doc (whichever describes the devws page, e.g. `USAGE.md`/`WEB.md`): the list, dialogs and viewer

## Tests first

- `needs_you.rs`: a state with a slice to check, a waiting image set, a pending permission, a plan revision that needs the user and a leader escalation lists each once, with its kind, id and title. An empty state lists nothing.
- `web_team.rs`:
  - the page shows "Needs you" first, with one row and one dialog per item;
  - each dialog has its field and buttons (slice → its POST action, permission → `about=permission:p1`);
  - text is escaped;
  - "Nothing needs you" when empty.
- `POST tell`: queues "The user says…" for the leader with its subject. Approve/Allow put the choice first. An empty text with no choice is refused (400). An unknown `about` is refused.
- Reference images render as `.thumbs-small` with one viewer, each thumbnail carrying its index, note and source.
- The board's existing NEEDS YOU and message tests still pass after the moves.

## Verification

1. `cd agentic && cargo test`, then `scripts/check.sh`.
2. `./install.sh`, restart the page server (`devagentics web`, or restart the board, which starts it). Open `http://127.0.0.1:13100/team/feat-system-observer/`:
   - with a slice waiting, open its row, type a multi-line note and press Change; the banner shows and the leader's inbox has it;
   - click a reference thumbnail; ← → move and the note shows; Esc closes;
   - leave a dialog open longer than 5 s; the page doesn't reload.
3. Take a screenshot of both dialogs to check the look.
