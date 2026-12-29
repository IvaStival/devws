# Spec: A fast designer for devAgentics teams

- **Date:** 27-12-2026
- **Branch:** feat/fast-designer
- **Status:** Executed

## Context

In the Games workspace a direct Claude agent runs quick design rounds: 10–12
tries drawn in code, labelled with letters that continue across rounds, a
contact sheet opened on screen, and short answers from the user ("keep J and
E, try new ones"). A round takes minutes.

In devAgentics the same thing is slow:
- References only exist for the step of the designer's open order, gate
  `plan_write`, and need an answer for every item.
- `references::submit` tells the leader to relay the round; in
  feat-merge-gpxs-app each round took 15–30 minutes through the leader.
- The user's `ui-designer` role has no `references = true`.
- Drawing tools come from each project's runner image.
- HTML mockups cannot be shown on Telegram or in the terminal.

## Requirements

1. The leader starts a design brief at any time (`design_request`), with no
   plan step; it opens or reuses a built-in designer.
2. Rounds go straight to the user and answers straight back to the designer;
   the leader gets one line per round and the approved result at the end.
3. A quick answer: a free comment, optional per-letter marks, an optional
   example image. Approving letters closes the brief.
4. Letters continue across rounds of a brief; up to 12 a round; every item on
   a design step is a picture.
5. Each round is shown on Telegram (sheet + albums, buttons, reply = answer),
   on the board and page (references menu with the quick answer) and in the
   terminal (sheet popup).
6. A built-in `designer` role: Claude, `claude-opus-5-6`, senior, references,
   following the Games flow.
7. A built-in design image (python3, pillow, numpy, cairosvg, ImageMagick,
   Chromium, fonts), built once per machine; the designer runs on it, or on
   the project's image when the brief needs the project's engine.

## Constraints

- The leader still decides when design is needed; the user only answers.
- Interface planning with `samples/designer.md` and its plan gate keeps working.
- Seniors stay read-only, with `/scratch` and no network.
- No new Rust image crate: the sheet is made in the design image.

## Files Involved

| File | Action |
| ---- | ------ |
| `agentic/src/references.rs` | Modify — design rounds, letters, quick answers, sheet |
| `agentic/src/mcp.rs` | Modify — `design_request` |
| `agentic/src/state.rs`, `agentic/src/task.rs` | Modify — design steps |
| `agentic/src/telegram.rs`, `agentic/src/telegram_view.rs` | Modify — rounds and replies |
| `agentic/src/board_tui.rs`, `agentic/src/board_view.rs`, `agentic/src/web_team.rs` | Modify — quick answer, popup |
| `agentic/src/roles.rs`, `agentic/roles/designer.md`, `agentic/roles/leader.md` | Create/Modify — built-in designer |
| `agentic/src/images.rs`, `agentic/src/runner.rs`, `agentic/runner/design.Dockerfile` | Create/Modify — design image |
| `agentic/docs/*`, `docs/guide/agentic.md`, `docs/LESSONS.md` | Modify — docs |

## Success Criteria

- [ ] A leader's `design_request` opens a designer on `claude-opus-5-6` with no plan step.
- [ ] A submitted round reaches Telegram, the board and the page without the leader relaying it.
- [ ] A Telegram reply becomes the round's answer and the designer starts the next round.
- [ ] Approving letters closes the brief and hands the leader the approved images and notes.
- [ ] `scripts/check.sh` passes.
