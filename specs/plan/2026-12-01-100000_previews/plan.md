# Previews: screenshots of finished front-end work, for you to follow and note

**Status:** Built. Deviations: the board's menu is its own `PreviewsPicker`, not `ReferencesPicker` with verdicts turned off (a menu with no approve/reject reads more simply on its own); the carousel has its own small script (`previews.js`) rather than reusing `review.js`, whose verdicts and attachments it does not have; the web routes live in `web_previews.rs`.

## Context

You want to follow the front-end as it gets built, by looking at it, without
being asked anything. Today that only happens by hand:
- The leader invents a capture step each time (CURRENT-SHOTS, FR-PREVIEW-SHOTS).
- A worker commits the PNGs into the project's `docs/`.
- To see them, you need the leader to put them on the page through the
  "images to approve" flow, which is built for approval and blocks planning.

What you asked for:
- **A team skill.** The leader knows when and how to have finished pages
  captured.
- **Visible in two places.** The screenshots land on the devws page and in
  the board's info panel.
- **For following, not approving.** Nothing waits on them. You can add notes
  when something looks wrong.

Your choices:
- **When:** the leader decides when to capture.
- **Notes:** you write them on several images, then send them together.

## In plain words

1. **When the team captures.** The leader orders a capture after accepting
   a step that changes how a page looks, and always when a milestone with
   front-end work closes. Small changes can wait and be captured together.
   This is the "skill": a guide topic the leader reads, plus one tool for
   the worker.
2. **How a worker captures.**
   - It runs the app the way the project already does in its container
     (offline, generated data, a fixed clock). For publisherProvider that's
     the V1 target and its capture script.
   - It photographs the pages and states it was told to, then calls
     `previews_publish` with the images, a caption on each, and a short
     summary that includes anything that looks broken.
   - It commits nothing to your project unless the leader asks.
3. **What you see.** A set of previews is one capture, numbered P1, P2…
   - **On the devws page** (team page): a PREVIEWS section, newest first.
     Each set shows its step, date, who captured it, the number of images,
     a strip of thumbnails and "notes sent" when you've sent some.
   - **Opening a set:** the same carousel as the approval images, one image
     at a time, with ← →, zoom, and a note box per image. There's no
     approve or reject. The last slide has a general note and **Send**.
   - **On the board:** a PREVIEWS section in the info panel (not in NEEDS
     YOU, since nothing waits on you): one line per recent set. Enter opens
     the image menu:
     - Enter shows the image in the dialog;
     - `n` writes a note on that image, `N` a general note;
     - `s` sends; `y` copies the page link.
4. **The leader is told twice:**
   - **When a set is published,** in one fixed sentence to pass on: *"New
     previews of FR-PREVIEW-SHOTS (14 images): http://127.0.0.1:13100/team/…/previews/P3.
     Nothing waits on you; add notes if something looks wrong."*
   - **When you send notes,** it gets them all together, each with its
     image and caption. It treats them as findings: it looks at the image
     and decides the fix, like any other finding.
5. **Agents can look at the images too.** The leader's `previews` tool and a
   worker's `image_view` open any preview image (`P3/p4`).

### What you'd see

```
devws page · feat-system-observer
PREVIEWS
  P3 · FR-PREVIEW-SHOTS · 1 Dec 10:42 · hammer-101 · 14 images      [ Open → ]
     [▢][▢][▢][▢][▢][▢] …
     "RabbitMQ, Webhooks, Team agents: Live and History, 1440 and 1280.
      Inspector clips the payload at 1280."
  P2 · FR-WEBHOOKS-LIVE · 29 Nov · 6 images · notes sent             [ Open → ]
```
Carousel slide:
```
P3 · FR-PREVIEW-SHOTS · 4 of 14        ● ● ● ◉ ○ ○ …        ← →
[                    the screenshot, as large as the window                ]
/rabbitmq · Live · Inspector open · 1440×900
Your note: [ the payload is cut off on the right                        ]
```
Board:
```
PREVIEWS
◆ P3 · FR-PREVIEW-SHOTS · 14 images · 2h ago   ▸ Enter: see them
◆ P2 · FR-WEBHOOKS-LIVE · 6 images · notes sent
```

## Implementation (`agentic/`, tests first)

**1. Storage: `src/previews.rs` (new)**
- **Data.** `State.previews: Vec<PreviewSet>`, with
  `#[serde(default, skip_serializing_if = "Vec::is_empty")]`.
  - `PreviewSet { id: "P3", step, agent, captured_at, summary, items: Vec<PreviewItem>, notes: Vec<SentNotes> }`.
  - `PreviewItem { id: "p4", file, kind, caption }`.
  - `SentNotes { at, general: Option<String>, per_item: BTreeMap<id, String> }`, one per send.
  - Files go in `<task>/previews/P3/p4.png`.
- **Reuse from `references.rs`:**
  - `FileKind` and `read_reference` (pictures only here: PNG, JPEG, WebP);
  - `write_file` and `scratch_file`.
- **Functions:**
  - `publish(task, agent, images: &[(PathBuf, caption)], summary)` stores
    the images, says the fixed sentence to the leader, and logs it. Limits:
    at most 40 images, 10 MB each. A caption is required.
  - `send_notes(task, set, general, per_item)` needs at least one note. It
    writes the leader one message: each note with its image id and caption,
    then the general note.
  - `tell_the_user(task_id, agent, set)` gives the fixed sentence;
    `file_of(task, "P3/p4")`; `recent(state, n)`.
- **Image paths.** A worker's image may be a `/scratch` file or a committed
  repo path at its order's head. The second case reuses
  `code_access::read_image`, as `image_view` does. That way a capture step
  that commits PNGs, like FR-PREVIEW-SHOTS, can publish them as they are.

**2. Worker tool** (`worker_tools.rs`)
- **`previews_publish`.**
  - Input: `images: [{file, caption}]` and `summary`.
  - Any agent with an open order can use it. Read-only agents usually will,
    since nothing is written to the project.
  - It answers with the set id and "report your order done".
- **`image_view`** also takes `P3/p4`.
- The description, action list and telemetry names are updated.

**3. Leader** (`mcp.rs`, `roles/leader.md`)
- **New `previews` tool:** with no input it lists the sets and the page
  address; `view=P3/p4` returns the image (`image_content`).
- **New guide topic `previews`** (the skill), in `<!-- part:previews -->`,
  plus two lines in the main role pointing to it. It covers:
  - **When:** after accepting a step that changes how a page looks; always
    when a milestone with front-end work closes; batch small changes; never
    for steps nobody can see.
  - **How to order:**
    - a read-only worker if the app can be served in its container;
    - the project's own capture tooling and memory notes;
    - which pages, states and viewports;
    - viewport PNGs; offline; a fixed clock; generated data;
    - publish with `previews_publish`; commit nothing unless asked;
    - report anything that looks broken.
  - **After:** pass the fixed sentence on in one line, and close the
    read-only step.
  - **Your notes:** each one is a finding. Look at the image, decide the
    fix, and tell the user in a line what will change.

**4. The devws page** (`web_team.rs`)
- **Team page:** a PREVIEWS section (newest first, the latest 10, then
  "older" folded), and the thumbnails strip. It's included in the
  `state.json` stamp so the page refreshes.
- **Routes:**
  - `GET /team/<id>/previews/<P>`: the carousel;
  - `GET /team/<id>/preview-file/<P>/<name>`: the image;
  - `POST /team/<id>/previews/<P>/notes`: sends the notes, and goes back to
    the team page with "Notes sent".
- **The carousel** reuses REVIEW_SCRIPT and its markup (slides, dots, zoom,
  summary slide), with the verdict radios left out. The note fields are
  `n_<id>` and `general`. An empty send comes back with why, keeping what
  was typed, as in the approval carousel.

**5. The board** (`board.rs`, `board_view.rs`, `board_tui.rs`)
- **Data:** `board.previews` has the latest 3 sets (id, step, count,
  `captured_at`, notes sent).
- **View:** a PREVIEWS section after BUILDING, one `Tone::Link` line per
  set (`◆ P3 · step · 14 images · 2h ago ▸ Enter: see them`).
- **Menu:** Enter opens the image menu. It reuses `ReferencesPicker` with
  verdicts turned off: no `a`/`r`. Keys are Enter (view the image in the
  dialog), `n` (note on an image), `N` (general note), `s` (send) and `y`
  (copy the link). A new `Action::SendPreviewNotes` calls
  `previews::send_notes`.

**6. Docs and plan**
- `docs/user/devagentics-execution.md`: a Previews section.
- `agentic/docs/usage.md`: the tool and the routes.
- `specs/plan/2026-12-01-…_previews/plan.md`, with its status kept current.

## Tests

- **`previews`:**
  - `publish` stores files and captions, and gives the leader the fixed
    sentence with the page link;
  - it refuses an image with no caption, a non-picture, more than 40
    images, and an agent without an open order;
  - `send_notes` writes one message with each note's id and caption plus
    the general note, refuses an empty send, and keeps each send;
  - a committed repo PNG is accepted at the order's head.
- **Worker tool:** `previews_publish` round trip; `image_view P3/p4`.
- **Leader tool:** listing and `view`; the `previews` guide topic exists.
- **Page:**
  - the team page lists sets newest first, with thumbnails;
  - the carousel has one slide per image plus a summary, and no verdict
    radios;
  - posting notes reaches the leader, and an empty post comes back with
    why;
  - the stamp changes when a set is published.
- **Board:**
  - the PREVIEWS lines and their tone;
  - the menu has no `a`/`r`, `n` and `s` send the notes, and `y` copies
    the link.

## Verification

- `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`,
  `cargo test`, `scripts/check.sh --quick`.
- **Live, on a scratch task:**
  - publish 3 PNGs through the worker tool;
  - open the team page and carousel (headless Firefox screenshots);
  - send notes with `curl` and check the leader's inbox;
  - check the board's PREVIEWS line and menu in a private tmux.
- **On your team:**
  - install;
  - FR-PREVIEW-SHOTS (hammer-101, capturing now) can publish its PNGs with
    `previews_publish` once its MCP server picks up the new binary (it
    does that on its own);
  - restart the board to see the section.
