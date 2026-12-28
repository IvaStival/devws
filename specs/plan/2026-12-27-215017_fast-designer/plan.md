# Plan: A fast designer for devAgentics teams

- **Date:** 27-12-2026
- **Branch:** feat/fast-designer
- **Status:** Executed (not committed yet; the end-to-end check is left)

## Context

In the Games workspace a direct Claude agent runs quick design rounds. You ask
for "different design styles". It draws 10–12 tries with code (Python SVG,
Godot 3D renders, ImageMagick filters), labels them with letters that continue
across rounds (A–J, then K–V), builds a contact sheet with headless Chrome,
opens it on your screen and lists each letter in a table. You answer in a few
words ("keep J and E, try new ones", "Q is good", "C for the boss"), sometimes
with a pasted image. The next round starts at once, and a round takes minutes.

In devAgentics the same thing is slow and full of breaks:
- **Rounds are tied to planning.** References exist (`references.rs`), but only
  for the step of the designer's open order. They gate `plan_write`, and each
  item must be answered on its own.
- **The leader is in the middle.** `references::submit` tells the leader to
  "tell the user now", and in feat-merge-gpxs-app every round went planner →
  previews → leader → you → leader → planner, at about 15–30 minutes a round.
- **The team's designer can't show rounds.** Your own `ui-designer` role (Codex)
  has no `references = true`, so the planner fell back to previews.
- **Drawing tools depend on the project.** They come from the project's runner
  image, so one team had to build `roboto:design` itself.
- **HTML isn't shown everywhere.** An HTML mockup can't appear on Telegram or
  in the terminal.

**What you decided:**
- **Rounds start anytime, on request.** The leader starts them from a brief.
- **Rounds go straight between the designer and you.** The leader is only
  informed: one line per round, and the approved result at the end.
- **The designer is a built-in role on Claude Opus 5.6.**
- **Drawing tools come from one built-in design image per machine.**
- **You see and answer each round in three places:** Telegram, the devws page
  and board (the references menu, as today), and the terminal.

## Approach

### 1. Design briefs: rounds without a plan step
- New leader MCP tool `design_request(title, brief, images?)` in `mcp.rs`. It
  creates a step of kind `design` (no plan, no `plan_write` gate), opens the
  `designer` senior or reuses an idle one, and orders it on that step. The
  order carries the brief and the user's given images (`references::user_folder`).
- `references::add` / `submit` keep keying rounds by the order's step. A design
  step skips `plan_refusal`. When you approve, the brief closes and the leader
  gets `plan_section(set)`, the approved images and notes, to plan the build
  from.
- The leader still decides when design is needed. You can ask it in words on
  Telegram or in its pane, which works today.

### 2. Rounds go straight to you; the leader is only informed
- On a design step, `references::submit` no longer sends `tell_the_user` to the
  leader. It sends the round to every surface (step 3) and puts one line in the
  leader's log and inbox digest: "designer round 2: K–V wait for the user".
- `references::answer` accepts a quick answer: a free comment, plus optional
  per-letter marks (keep / drop / approve) and an optional example image. No
  longer every item must be answered. An answer that approves at least one
  letter and says "use it" closes the brief. Any other answer is typed straight
  into the designer (as today), which starts the next round right away.
- Letters continue across rounds of one brief (A–J, then K–V). The item id is
  the letter.
- `MAX_PER_ROUND` goes from 8 to 12, the size of the Games rounds.

### 3. Every round shows up in three places at once
- **Contact sheet:** devAgentics builds `sheet.png` for each round in the design
  image (`magick montage`, letter labels), next to the items, so every surface
  has one picture to show.
- **Telegram** (`telegram.rs`, `telegram_view.rs`): the sheet as a photo, then
  the items as albums of at most 10. Buttons: **Use this design** (asks which
  letters), **Another round**, **Stop**. A text reply or a photo reply in the
  team's topic becomes the round's quick answer, not a message to the leader.
  Reuse `self.api.photo` and the existing button and topic code.
- **Board and devws page:** the round appears in NEEDS YOU and on the
  references page as today (`ReferencesPicker`, `web_team.rs`). The picker
  gains the quick answer (comment for the whole round, letters optional).
- **Terminal:** when a round arrives, the board opens the sheet in a popup
  through `terminal_image::show` (kitty graphics in Ghostty), once per round.
- Every item must be a picture (PNG, JPEG or WebP) on a design step. The
  designer renders HTML to PNG itself with Chrome, in the design image.

### 4. Built-in `designer` role on Opus 5.6
- New built-in `agentic/roles/designer.md`, compiled in like `leader.md`
  (`roles.rs`):
  - `agent = "claude"`, `model = "claude-opus-5-6"`, `group = "senior"`,
    `references = true`, `runner = "design"` (step 5).
  - A user or repo role of the same name still overrides it, as today.
- Its instructions follow the Games flow:
  - Read the brief and your images, and its own earlier rounds and your answers
    (`references_status`).
  - Draw 8–12 tries that differ in kind, not only in colour (2D, 2.5D, 3D,
    pixel, old, modern…), in code. Render each to PNG.
  - Make each new round's letters continue the last one's.
  - `references_add` each try with its note (style, what it borrows, what it
    means for the build), then `references_submit`.
  - Never wait for the leader. When your answer arrives, start the next round
    at once.
  - When you approve, write the approved direction down for the builders.
- The old `samples/designer.md` (Codex, plan-gated) stays for interface
  planning. The leader's role text learns to use `design_request` for "show me
  styles / references" and the sample designer only for interface plans.

### 5. Built-in design image, built once per machine
- A Dockerfile shipped in the binary, `agentic/runner/design.Dockerfile`:
  Debian slim, python3 with pillow, numpy and cairosvg, ImageMagick, Chromium
  (headless, for HTML/SVG → PNG), and common fonts. It is tagged
  `devws-runner/design:<hash of the Dockerfile>`.
- `images.rs` gains `ensure_design_image()`. The first `design_request` on a
  machine builds it in the background on the rootless daemon, with the same
  caps as `image_build`. Later briefs reuse it, and a changed Dockerfile gets a
  new tag.
- The designer's containers run on it: a role setting `runner = "design"` picks
  this image instead of the task's (`runner.rs` already has per-lane images;
  add a per-role choice). It's read-only, with `/scratch` and no network, like
  any senior.
- 3D in the project's own engine (Godot, Blender): the brief can say
  `runner = "project"` so the designer uses the task's image instead. That
  covers your Games-style real 3D renders when the project image has the
  engine.

## Critical files

| File | Change |
| --- | --- |
| `agentic/src/references.rs` | Design-step rounds: no plan gate, letters across rounds, quick answers, 12 a round, sheet, inform-only leader line |
| `agentic/src/mcp.rs` | `design_request` tool for the leader |
| `agentic/src/state.rs`, `task.rs` | Step kind `design`; brief on the order |
| `agentic/src/telegram.rs`, `telegram_view.rs` | Send a round (sheet + albums), buttons, reply → answer |
| `agentic/src/board_tui.rs`, `board_view.rs`, `web_team.rs` | Quick answer in the picker and on the page; sheet popup on a new round |
| `agentic/src/roles.rs`, `agentic/roles/designer.md`, `agentic/roles/leader.md` | Built-in designer; leader uses `design_request` |
| `agentic/src/images.rs`, `runner.rs`, `agentic/runner/design.Dockerfile` | Built-in design image; per-role runner choice |
| `agentic/docs/` (LEADER, WORKERS, BOARD_AND_WEB, VALIDATION, CONFIGURATION), `docs/guide/agentic.md`, `docs/LESSONS.md` | Docs and the lesson |

Reuse: `references::{add, submit, answer, show, plan_section, user_folder}`,
`telegram.rs` `photo()` and its topic/button code, `terminal_image::show`,
`images.rs` build path and caps, `runner.rs` lane-image plumbing, and
`roles.rs` built-in loading (`LEADER`).

## Execution order (TDD, one PR)

0. Save this as `specs/plan/<timestamp>_fast-designer/{spec,plan}.md` on a
   `feat/fast-designer` worktree from `origin/main`.
1. State and references: a design step, letters across rounds, quick answers,
   12 a round, no plan gate, an inform-only leader line. Tests in
   `references.rs`.
2. `design_request` tool and the built-in `designer` role. Tests: the role
   loads with the Claude/5.6 defaults, the tool opens or reuses a designer, and
   an approval hands the result to the leader.
3. Design image and the per-role runner. Tests: the tag comes from the
   Dockerfile hash, the role picks the image, and `runner = "project"` keeps
   the task's.
4. Contact sheet and the surfaces: Telegram send and reply, the board picker's
   quick answer and popup, the page's quick answer. Tests with the existing
   Telegram fake API and `board_view_tests.rs`.
5. Leader role text, docs, lessons row, then `scripts/check.sh`.

## Verification

- `cd agentic && cargo test`, `cargo fmt --check`,
  `cargo clippy -- -D warnings`, then `scripts/check.sh`.
- **End to end** on a throwaway task (`feat-test-agentic` exists):
  1. Ask the leader "show me 3 different styles for the main screen".
  2. Check that a designer opens on `claude-opus-5-6`, the design image builds
     once, and a round of letter-labelled PNGs plus a sheet arrives on
     Telegram, on the board (with the popup) and on the page.
  3. Reply "keep B, more like it" on Telegram. The designer starts round 2
     right away, with no leader relay; the leader's log shows only the
     one-liners.
  4. Tap **Use this design** with B. The brief closes, and the leader receives
     B with its notes.
- Time a round: from `design_request`, or from your answer, to the next round
  on Telegram. Aim for under 10 minutes for 8–12 tries, without counting the
  one-time image build.

## How it was built

Simpler than planned, in two places:

- **No new step kind.** A brief is an ordinary order on a `design-<title>`
  step. The designer role's `direct_rounds` flag, copied onto the agent,
  switches its rounds to direct.
- **The designer makes the contact sheet.** It passes the sheet to
  `references_submit` as `input.sheet`, because it already has ImageMagick in
  the design image; devAgentics does not build it.

On Telegram, **Stop** was left out: a brief ends when you take a try, and the
leader can withdraw it. **📷 Each try** sends every try as a photo when you
ask, instead of albums every round.

The end-to-end check on a real team (step "Verification") is still to do,
after merge and install.
