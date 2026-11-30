# The devws page: a team page with image approval

**Status:** Built. Deviations: no lock file (binding the port is the lock:
a second `devagentics web` finds it taken); the refresh reloads the page
when `state.json`'s stamp changes, rather than rebuilding sections; the
board's image marks use `▣`, not 🖼, which terminals draw at varying widths;
`references_port` is read from older task files but never written.

## Context

The design references work (PR #44) does what it should, but it is hard to
follow:
- **Hard to notice.** The leader mentions "references" in passing, and the
  board's line doesn't look like images waiting for you.
- **Goes down with the board.** The page lives inside each team's board, so
  it disappears or goes stale whenever the board restarts.
- **Hard to open.** Its address must end in a long key; the plain address
  says "not found".
- **Hard to answer.** All the images are on one long page you scroll through.

You want this to become part of devws: one devws page (teams now, workspaces
later). It should show the team, the images waiting for your approval (one
at a time, in a carousel) and your own reference images. The leader and the
board should say plainly that images are waiting and that nothing is planned
until you answer.

## In plain words

1. **When.** Every step a designer plans starts with 2–3 images. Nothing is
   planned until you answer (as today).
2. **You're told twice:**
   - **The leader** always says it in one fixed sentence: *"designer-12 made 6
     images for TEAM-ORG-DESIGN. Nothing is planned until you approve them:
     http://127.0.0.1:13100/team/feat-system-observer/review/TEAM-ORG-DESIGN"*.
   - **The board** puts a clearly marked line at the top of NEEDS YOU.
3. **You look and answer:**
   - **In the browser:** a carousel, one image filling the page. ← → move
     between images. Each image has Approve, Reject and an optional comment.
     Click an image to zoom. A last slide sums up your answers, with a
     general note and a **Send** button. Everything goes to the leader in one
     send.
   - **In the terminal:** Enter on the board line opens a menu of the images.
     Enter on an image shows it in the dialog; `a`/`r` approve or reject;
     `s` sends; `y` copies the page link.
4. **Your own images.** On the team page you upload examples of what you
   like, with an optional note on each image. The leader and the designers
   see them.
5. **The page.** One plain address for the machine, http://127.0.0.1:13100,
   with no key.
   - It answers only your own user: other accounts on the machine are
     turned away.
   - It runs on its own, so restarting a board doesn't touch it.
   - It shows every team. Each team's page has:
     - images to approve, at the top and in evidence;
     - the team: the leader, seniors and floor, each worker with its role,
       state, current step, program and model;
     - your reference images;
     - a small history log (step · date · round · result). Clicking an entry
       shows the images you approved.
   - The team page updates every few seconds, but never while you're in the
     carousel.

### What you'd see

```
devws · teams                       http://127.0.0.1:13100
  feat-system-observer   ● 6 images to approve   leader: claude · 9 agents
```
```
feat-system-observer
┌ IMAGES TO APPROVE ───────────────────────────────────────────┐
│ TEAM-ORG-DESIGN · designer-12 · 6 images   [ Review them → ] │
│ Nothing is planned until you approve them.                   │
└──────────────────────────────────────────────────────────────┘
TEAM
  CTO      leader         claude · opus 5.5   working    FR-DESIGN
  Seniors  designer-12    codex · gpt-6.1     waits for you  TEAM-ORG-DESIGN
  Floor    hammer-64      claude · sonnet     idle
YOUR REFERENCE IMAGES        [drop / paste / choose]
  [img] u2 "the cards on the left"   [img] u3 (no note)   Remove
HISTORY
  TEAM-ORG-DESIGN · 2026-11-28 · round 1 · approved r2, r5  ▸
```
Carousel (one slide):
```
TEAM-ORG-DESIGN · 3 of 6        ● ● ◉ ○ ○ ○        ← →
[            the image, as large as the window            ]
Live view, current agents only (the designer's note)
( ) Approve  ( ) Reject     Comment: [___________________]
```
Board:
```
NEEDS YOU
▣ 🖼 6 IMAGES TO APPROVE · TEAM-ORG-DESIGN  ▸ Enter: see them
```

## Implementation (`agentic/`, tests first)

**1. A machine-wide web server: `devagentics web`** (new `src/web.rs`, built
on `references_page.rs`'s HTTP code).
- **Listening.** One process on `127.0.0.1:13100` (`DEVAGENTICS_WEB_PORT`
  overrides it), serving every task under `~/.devagentics/tasks`.
  - Every board starts it, detached (`setsid`), if the port is free. It
    keeps running after the board quits.
  - A lock file stops a second copy.
  - `devws` can start it later, for workspaces.
- **Access: no key, plain address.**
  - It listens on 127.0.0.1 only, so nothing on your network reaches it.
  - The other accounts on this machine (aiplatform is one) can reach
    127.0.0.1 too. Without a key, they could open the page and approve
    images for you. To stop that without a key, the server looks up who
    owns each connection (Linux lists the owner of every local connection
    in `/proc/net/tcp`). It answers only your own user. Your browser over
    the SSH tunnel counts as you, because your own sshd process makes that
    connection. Anyone else gets "this page belongs to another user".
  - The key, the cookie and the `/r/<key>/` addresses go away.
  - Keep today's headers (CSP, no-referrer, no-store) and the sandboxed
    mockup frames.
- **Routes:**
  - `/`: the teams;
  - `/team/<task>/`: the team page;
  - `/team/<task>/review/<step>`: the carousel;
  - `/team/<task>/file/...` and `/team/<task>/user/...`;
  - POSTs for answer, upload and remove;
  - `/team/<task>/state.json`, for the refresh.
- **Moving the existing parts.**
  - The per-task server goes: `references_page::serve_in_background` and
    its calls in `board_tui::dispatch` and `Command::Watch`.
  - The request parsing, multipart, escape and file-route code moves into
    `web.rs`.
  - `references_port` stays readable in task.toml (the config is
    `deny_unknown_fields`) but is ignored, and documented as replaced.
- **The team view** reads the team the way the board does. It reuses
  `board.rs`'s `AgentRow`/`RoleRow` reading, so the states match the board.
  The program and model come from the agent's role, group model and leader
  pick, as `team_status` reports them.

**2. Page content** (static HTML plus one script file, as now).
- **Team page.** The sections are those in the mockup.
  - The refresh script polls `state.json` every 5 s and rebuilds the team
    and "images to approve" sections.
  - Uploads take several images with an optional note on each.
    `references::give_bytes` already takes one note per image; the form
    sends `note_<n>` per file.
- **Carousel.** One slide per image.
  - The slide has radios and a comment box (`v_rN`, `c_rN`) plus the
    designer's note. Zoom shows the image at its real size in a scrollable
    overlay. Keys are ← → and Esc.
  - The dots show which images are answered. The summary slide lists each
    verdict and comment, has the general note (`comment`) and Send.
  - One form posts everything once, to the existing `references::answer`.
    The per-image attached example stays as it is.
- **History.** One line per answered round (step, date, round, approved
  ids), opening the approved images.
  - This needs a date: `ReferenceSet` gets `answered_at: Option<u64>`,
    which `answer()` sets.

**3. The leader says it plainly.**
- **The message.** `references::submit` and `references::show` write the
  leader one fixed message with the exact sentence to pass on, including the
  carousel's plain link: *"Tell the user now, in these words: …"*.
- **The role.** `roles/leader.md`: pass that sentence to the user first,
  word for word, before anything else in that reply. Never approve in chat.
- **The address.** `design_references` lists the team page's address, not
  the keyed one. The leader never needs the key.

**4. The board's NEEDS YOU line** (`board_view.rs`, `board_tui.rs`).
- **The line.** `▣ 🖼 6 IMAGES TO APPROVE · <step>  ▸ Enter: see them`,
  first in NEEDS YOU.
- **Link look.** A new `Tone::Link` (underlined, in the accent colour) marks
  lines you can open. The DESIGN REFERENCES line uses it too, now showing
  "◆ devws page http://127.0.0.1:13100 · y: copy link · i: images".
- **The menu.** `ReferencesPicker` opens with two plain lines: who made the
  images, and that nothing is planned until you answer. Then come the 🖼
  rows:
  - Enter shows an image (the existing `terminal_image::show` dialog);
  - `a`/`r` approve or reject; `s` sends;
  - `y` copies the carousel link (`copy_text`).

**5. Docs and plan.**
- `docs/user/devagentics-execution.md`: rewrite the design references
  section around the devws page and the carousel.
- `agentic/docs/usage.md`: `devagentics web`, and remove `references url`'s
  per-task port.
- Plan file under `specs/plan/`, status kept current.

## Tests

- **Web server:**
  - the owner of a connection is read from a `/proc/net/tcp` sample: your
    uid is answered, another uid gets the refusal page, and an unknown
    owner is refused;
  - routes refuse an unknown task;
  - a second server sees the lock and exits.
- **Team page:** lists the agents with role, state, step, program and
  model; `state.json` matches.
- **Carousel:** one slide per image, then a summary slide; the posted form
  answers the round. A partial answer comes back with why, and with what you
  had typed kept.
- **Upload:** a note per file, optional, and the notes land on the right
  images.
- **History:** an answered round is listed with its date and approved ids.
- **Leader message:** `submit` and `show` write the fixed sentence with the
  plain link.
- **Board:**
  - the NEEDS YOU line text and its `Link` tone;
  - the menu opens with the two plain lines; `y` copies the carousel link.

## Verification

- `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`,
  `cargo test`, `scripts/check.sh --quick`.
- **Live, on a scratch task:**
  - `devagentics web`; open the plain address; `sudo -u aiplatform curl`
    only if you allow it, otherwise check the refusal through the unit test;
  - screenshot the team page and a carousel slide (headless Firefox);
  - post an answer with `curl`; check the history line.
- **On your team:** install, restart the board (the web server then starts
  and stays up), and open http://127.0.0.1:13100.
