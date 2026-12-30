# Architecture: Validation

Merged work is not finished work. A **milestone** is validated on the
integrated code of the task branch, with what its checks did not cover
written down. With validated slices on, a milestone is a small **slice** that
ends in a check card you do in five minutes, and your verdict decides what
happens next. Design references, previews and draft pull requests carry the
same idea to the screen and to the end of the task: you see the result, and
what was not verified is said out loud.

---

## Overview

```mermaid
flowchart TB
    accTitle: How work is validated, from a slice start to the pull requests
    accDescr: You start a visible slice with Grill me, Add a note or Go. Its items are ordered, reviewed and accepted. The leader validates the milestone on the integrated code; when its checks pass, the check card goes to you. Yes lets what builds on it start. Change adds a follow-up slice. No reverts its merges and starts it again. Design references and previews show you the front-end along the way. Each Yes is pushed to a draft pull request with a Not verified section; it is marked ready when everything is done.

    map["Slice map<br/>approved with the baseline"]
    start["You start the slice<br/>slices::start: Grill me, Add a note, Go"]
    hold["Hold rules<br/>slices::hold in Application::ready"]
    work["Items ordered, reviewed, accepted<br/>REVIEW_AND_MERGE.md"]
    refs["Design references<br/>references.rs: you approve before a designer plans"]
    previews["Previews<br/>screenshots and a live preview"]
    validate["validate_milestone<br/>milestones::validate on the task branch"]
    unverified["milestone_unverified<br/>what the checks did not cover"]
    card["Check card to you<br/>slices::card_ready"]
    verdict["Your verdict<br/>slices::verdict"]
    revert["No: merges reverted<br/>integration::revert_merges"]
    followup["Change: follow-up slice<br/>follows_change"]
    prs["Draft pull request, updated on each Yes<br/>prs::publish, Not verified"]

    map --> start
    start --> hold
    hold --> work
    refs --> work
    work --> previews
    work --> validate
    validate --> unverified
    validate -->|"checks passed"| card
    card --> verdict
    verdict -->|"Yes"| start
    verdict -->|"Change"| followup
    followup --> start
    verdict -->|"No"| revert
    revert --> start
    validate -->|"every milestone ready"| prs
```

---

## Why this approach?

| Problem or Alternative | Problem | What the design does |
| --- | --- | --- |
| Trust each step's own checks | Steps pass alone and break together | A milestone runs its items' checks, their interface checks and the system checks on the integrated code |
| Evidence that never expires | Code changes after validation and nobody notices | Milestone evidence is bound to code tree hashes, contracts and check configuration |
| Passing checks read as "it works" | A mock or a skipped platform hides what wasn't tested | The leader writes what the checks did not verify; it shows on the card and in each pull request |
| Validate at the end of a large milestone | A wrong requirement is found after everything is built on it | Slices of at most 3 items, checked by you in five minutes before what builds on them starts |
| The leader decides what you meant | The requirement comes from the leader's assumptions | You start each slice: be grilled, add a note, or let it go on its recommendations, shown as assumptions |
| Store your answers in the plan | Every answer forces a revision and every verdict stales milestone evidence | Runtime slice data lives in `State.slices`, outside the plan |
| A wrong slice is fixed by more work on top | Fixes pile onto a wrong base | No reverts that slice's merges on the task branch, all or nothing |
| Silence as approval | Work goes on built on something nobody looked at | What builds on a visible slice waits for your Yes or Change; at most 2 slices wait for you at once |
| Designers plan from words | The UI is wrong in ways words didn't catch | A designer shows 2 or 3 images first and plans only from those you approved |

---

## Milestones

A milestone (`execution::Milestone`) groups baseline items validated
together: `title`, `version`, `required` items, `dependencies` on other
milestones, and an optional `slice`.

### Validation

`milestones::validate` (the leader's `application_workflow
validate_milestone`). The leader's call answers at once
(`milestones::validate_in_background`): the validation runs in a process of
its own (`background.rs`), because the leader's tools answer one call at a
time, and `milestones::finish_background` tells the leader how it went.

| Step | What it checks or does |
| --- | --- |
| Plan | The baseline is approved at its current revision |
| Items | Each required item is `accepted` with an approved review on the candidate it merged, or, for findings-only work, delivered and closed orders by its planned role (`milestones::validate_item`) |
| Dependencies | Each milestone it depends on has passing evidence |
| Profiles | Per repo: the items' own profiles, the checks of the interfaces they provide, and the repo's `system` profiles (`milestones::profiles`) |
| Placement | Each profile runs in the image of every lane that defines it, else in the repo's image (`milestones::placements`) |
| Run | In a runner snapshot of each repo's task worktree, outside the control lock, logs in `milestone-checks/<id>-<time>/` |
| Bind | Under the lock, the code, configuration and plan revision must be unchanged since the snapshot; else "validate it again" |
| Store | `Evidence` in `State.milestone_evidence`; when every phase passed and the milestone is a visible slice, its check card goes to you |

### Evidence bound to code trees

`milestones::Evidence` holds the baseline revision, the milestone, its
items' contracts, a **code fingerprint** per repo, the check configuration
and the phases. `milestones::code` hashes `git ls-tree -r HEAD` of each repo,
minus `.devagentics/history/`, so history commits never make it stale.

`milestones::ready` is true only while all of these still hold: the same
milestone and contracts, every item still valid, the same code fingerprint
and configuration, and every phase passed. A reverted slice drops its
evidence.

### What the checks did not verify

| Piece | Behavior | Code |
| --- | --- | --- |
| `milestone_unverified` | The leader records what a milestone's checks did not verify (not run on the target platform, a mock's limits). `[]` clears it | `milestones::set_unverified` |
| Storage | `State.milestone_unverified`, by milestone | `state.rs` |
| Check card | Shown as "Not verified by the checks" | `slices::cards` |
| Pull requests | A `## Not verified` section in each one, added once | `prs::publish` |

No real task has recorded one yet, so this example is illustrative. The
leader calls `application_workflow` with `action: milestone_unverified`:

```json
{"milestone": "M03",
 "notes": ["Not run on macOS: the runner is Linux",
           "Discovery was checked against the mock device, not a real board"]}
```

`state.json` then holds, and the log gets "milestone M03 did not verify: …":

```json
"milestone_unverified": {
  "M03": ["Not run on macOS: the runner is Linux",
          "Discovery was checked against the mock device, not a real board"]
}
```

Each pull request gets this section (`prs::not_verified_section`):

```markdown
## Not verified

The checks passed, but they did not cover:

- M03: Not run on macOS: the runner is Linux
- M03: Discovery was checked against the mock device, not a real board
```

### Diagnosing a refusal

`application_workflow diagnose` with `input.item` (`milestones::diagnose`)
returns the records behind an item's milestone verdict: its step, planned
role, merge journal, orders with each agent's role and whether it writes,
reviews, and the verdict with every reason. It is read-only.

---

## Validated slices

A slice is a milestone with `slice` set. The plan side is in
`execution.rs`; the run side is `State.slices` (`slices.rs`).

### The plan side

| Type | Field | Meaning |
| --- | --- | --- |
| `Slice` | `internal` | Nothing you would see (refactors, test setup, images): checks and reviewers validate it, you are not asked |
| `Slice` | `check` | The `CheckCard` |
| `Slice` | `follows_change` | The slice whose Change note this one answers |
| `CheckCard` | `open` | What to open: a preview link, `apps/desktop/dev.sh`, screenshots |
| `CheckCard` | `steps` | What to do, at most `CHECK_STEPS` (5) |
| `CheckCard` | `expect` | What you should see; required |

### The check document

The check card is written in the plan, before the work exists, so it cannot
say what was built, where it is or what was proven. When a visible slice's
card goes to you, devAgentics also builds its whole document
(`check_doc.rs`):

| Part | Who writes it | Where it comes from |
| --- | --- | --- |
| The test guide | The builder of each step | `docs/checks/<slice>/<step>.md`, committed with the work. Its headings: What it does, Before you start, Steps (each `action → what you see`), Limits. A done report without it is refused (`orders::ensure_guide`), at no attempt's cost |
| The guide's results | The reviewer | `review_submit`'s `guide`: one `followed`, `failed` or `cannot_run` per step. A failed step is a blocking finding; a step it cannot run goes under What nobody verified |
| Everything else | devAgentics | The plan, the builders' last reports, the merges and the files they changed, the worktree, the checks, the reviews, the leader's assumptions |

Its 8 sections: What this slice is, What the team made, Where it is, How to
test it, What was already proven, What nobody verified, What the leader
assumed for you, and How to answer. You read it on the devws page
(`/team/<task>/check/<slice>`, linked from NEEDS YOU, with Yes / Change / No
at its foot), on Telegram (sent as a file before the card) and from the
board (its link in the slice's entry). A slice finished before the guides
existed gets a document from the records alone, which says so.

`Application::validate` enforces: a visible slice has at most `SLICE_ITEMS`
(3) items; an item is in one slice only; a slice depends on the slices its
items build on; a `follows_change` slice follows a slice and depends on it.

No real task has run slices yet, so the examples in this section are
illustrative, built from the code's types. They follow one slice, `M03`, of
a desktop app. This is the slice in the baseline, under `milestones`:

```json
"M03": {
  "version": "1.2.0",
  "title": "Device list",
  "description": "The desktop app lists the boards on the network, online and offline.",
  "required": ["core-discovery", "desktop-devices"],
  "dependencies": ["M02"],
  "release_record": null,
  "slice": {
    "internal": false,
    "check": {
      "open": ["apps/desktop/dev.sh"],
      "steps": ["Start the mock device: apps/mock-device/run.sh",
                "Open the app on the Devices screen",
                "Stop the mock device and wait 10 seconds"],
      "expect": ["The board appears within 5 seconds",
                 "Once stopped, it turns grey and says Offline"]
    }
  }
}
```

With `State.validated_slices` on, `execution::unsliced` refuses a proposal
whose open milestones are not all slices. A new reviewed task starts with it
on (`start.rs`). `devagentics task slices <task> on|off` switches it
(`slices::set_enabled`); on, the leader is told to plan the remaining work as
slices.

### The run side

`slices::Record`, one per slice in `State.slices`:

| Field | Meaning |
| --- | --- |
| `round` | Starts at 0; each No starts a new round |
| `start` | Your `Start`: the `Choice` (`Grill`, `Note`, `Go`), the note, the time |
| `questions` | The leader's `Question`s: id, question, recommendation, your answer |
| `grilled_at` | When the last question was answered |
| `first_order_at` | When its first item was ordered (`slices::stamp_first_order`) |
| `card_at` | When its check card went to you |
| `verdicts` | Each `VerdictRecord`: verdict, note, time, round, seconds it waited, merges reverted |

### Starting a slice

| Choice | What you give | What the leader does | Rule |
| --- | --- | --- | --- |
| Grill me | Nothing | Asks at most `GRILL_QUESTIONS` (7) in its pane, one decision each with its recommendation; records them with `slice_grill` and each answer with `slice_answer`, in your words | The slice holds until all are answered |
| Add a note | The note (required) | Starts it; the note goes into the slice's orders | `slices::guidance` adds it to each writer's order |
| Go | Nothing | Records the recommendations it goes on with `slice_grill` | Shown on the check card as assumptions |

`slices::start` records your choice once a round and tells the leader.
Questions can be replaced until work is ordered (`slices::record_questions`).

When you choose Grill me on `M03`, the leader hears:

```text
The user wants to be grilled before slice M03: ask at most 7 questions in your pane, one decision each with your recommendation, record them with application_workflow slice_grill and each answer with slice_answer. The slice starts once all are answered.
```

After it asked two questions in its pane and recorded your answers, the
slice's `slices::Record` in `State.slices` is:

```json
"M03": {
  "round": 0,
  "start": {"choice": "grill", "at": 1796500000},
  "questions": [
    {"id": "q1", "question": "Should an offline board stay in the list?",
     "recommendation": "Yes, greyed out, so you still see it exists",
     "answer": "Yes, but at the bottom of the list"},
    {"id": "q2", "question": "How often should the list look for boards?",
     "recommendation": "Every 5 seconds while the screen is open",
     "answer": "Every 5 seconds is fine"}
  ],
  "grilled_at": 1796500900,
  "first_order_at": null,
  "card_at": null,
  "verdicts": []
}
```

Each writer's order of `M03` then ends with your answers
(`slices::guidance`):

```text
Slice M03: what the user said (it decides over your own reading):
- Should an offline board stay in the list? → Yes, but at the bottom of the list
- How often should the list look for boards? → Every 5 seconds is fine
```

### Hold rules

`slices::hold` runs inside `Application::ready`, so `send_order` and a
pairing refuse an item it holds. An item waits, in this order:

| Rule | Message starts with |
| --- | --- |
| A visible slice it builds on (an ancestor milestone) has no Yes or Change this round | "waits for the user's check of slice" |
| Internal slices stop here: they wait only for their ancestors | |
| Its slice has not started and `IN_FLIGHT` (2) visible slices already wait for your check (ordered, no Yes or Change) | "slice … waits: 2 slices already wait" |
| You have not started it | "waits for the user to start it" |
| You chose Grill me and the leader has recorded no questions | "the user asked to be grilled" |
| Questions are unanswered | "waits for the user's answers" |

`application_workflow slices` (`slices::overview`) shows each slice with the
reason it waits.

The full texts, in the same order, with the illustrative slices `M03` and
`M04` (`M04` builds on `M03`):

```text
desktop-firmware waits for the user's check of slice M03 (Device list), which slice M04 builds on
slice M05 waits: 2 slices already wait for the user's check (M03, M04), at most 2 at once
slice M03 (Device list) waits for the user to start it: Grill me, Add a note or Go (the board, the devws page or `devagentics slice start`)
slice M03: the user asked to be grilled: ask your questions in your pane (at most 7, each with your recommendation) and record them with slice_grill
slice M03 waits for the user's answers to 2 of your questions (slice_answer)
```

### The check card

When `milestones::validate` passes on a visible slice, `slices::card_ready`
sets `card_at` once a round, and the leader is told to go on with work the
slice does not hold. The card appears only after the leader runs
`validate_milestone`, which it does once the slice's items are accepted.

`slices::cards` builds a `Card` for each visible slice that needs you:

| `CardKind` | When | You see |
| --- | --- | --- |
| `Start` | Not started, and only your start holds its items | Grill me, Add a note, Go |
| `Questions(n)` | You chose Grill me and `n` questions wait | A pointer to the leader's pane |
| `Check` | The card is out and not answered this round | Yes, Change, No |

Each card carries `open`, `steps`, `expect`, `assumed` (the questions and
recommendations, after Go) and `unverified`.

On the board, `M03`'s card shows in NEEDS YOU as
`◆ check slice M03: Device list  ▸ Enter: Yes, Change or No`. Its detail
(`board_view::slice_entry`), with the unverified notes from the example
above, reads:

```text
Slice M03 · Device list

Its work passed its checks. Check it yourself, in five minutes:
Open
- apps/desktop/dev.sh

Do
- Start the mock device: apps/mock-device/run.sh
- Open the app on the Devices screen
- Stop the mock device and wait 10 seconds

Expect
- The board appears within 5 seconds
- Once stopped, it turns grey and says Offline

Not verified by the checks
- Not run on macOS: the runner is Linux
- Discovery was checked against the mock device, not a real board

Yes: what builds on it may start · Change: your note becomes a small follow-up slice · No: it is reverted and starts again
Enter: answer · or `devagentics slice verdict <task> M03 yes|change|no [--note "…"]`
```

After Go instead of Grill me, a section "The leader assumed (look at these)"
lists each recorded question with its recommendation.

### Verdicts

`slices::verdict` (and `slices::record_verdict`) takes one verdict per round,
only after the card went out:

| Verdict | Needs | Effect |
| --- | --- | --- |
| Yes | | The slice is validated: what builds on it may start |
| Change | A note | Validated too. The leader adds one small follow-up slice right after it (`follows_change`, a dependency on it). Adding it is the leader's to approve (`slices::asked_changes`); nothing done is reset |
| No | | `slices::no`: the slice's merges are reverted, its steps reset, a new round waits for your start |

What each verdict leaves in `M03`'s record, and what the leader hears
(illustrative; the texts are `slices::verdict`'s and `slices::no`'s).

**Yes.** One verdict; the log gets "the user said Yes to slice M03".

```json
"verdicts": [{"verdict": "yes", "at": 1796510240, "round": 0, "waited": 240}]
```
```text
The user said Yes to slice M03: what builds on it may start.
```

**Change.** The verdict keeps your note. The leader adds a follow-up slice
(`follows_change: "M03"`); nothing is reset.

```json
"verdicts": [{"verdict": "change", "note": "Sort the online boards by name",
              "at": 1796510240, "round": 0, "waited": 240}]
```
```text
The user said Change to slice M03: Sort the online boards by name. Add one small follow-up slice for it right after M03 (amend: a milestone with slice.follows_change M03 that depends on M03); it is yours to approve, and nothing done is reset.
```

**No.** The verdict keeps the merge commits it reverted, and a new round
starts with no start, no questions and no card.

```json
"M03": {"round": 1, "start": null, "questions": [], "grilled_at": null,
        "first_order_at": null, "card_at": null,
        "verdicts": [{"verdict": "no", "at": 1796510240, "round": 0, "waited": 240,
                      "reverted": ["8c1f0a2…", "41d9e77…"]}]}
```
```text
The user said No to slice M03. Its 2 merge(s) are reverted on the task branch, its steps reset (no attempt used). Wait for the user's new start choice (Grill me, Add a note or Go) before you order it again: it was wrong, so look at the requirements again.
```

**No, step by step:**

1. Refused before anything changes when the card was not shown, the round
   already has a verdict, an order of its items is still open, or one of
   them is mid-merge (`slices::revert_blocker`).
1. `slices::slice_merges` collects the merge commits per repo, newest first,
   from `State.merges`, or from accepted journals for older steps.
1. `integration::revert_merges` reverts them all or none (`git revert -m 1`).
   A conflict refuses the No: answer Change instead.
1. `slices::record_no` keeps the verdict with the reverted commits, resets
   the items with `execution::reset_steps` and `slice_rejected` (no
   attempt), drops the milestone evidence, and starts a new round.
1. The leader is told to wait for your new start choice and look at the
   requirements again.

### Who changes the slice map

`execution::milestones_changed` decides whether a revision needs you. Adding,
removing or reshaping a slice (its `internal` or `follows_change`) is yours.
A new slice that follows your own Change, and depends on it, is the
leader's. Sharpening a check card is the leader's.

### Where you answer

| Surface | Start | Verdict | Code |
| --- | --- | --- | --- |
| Board NEEDS YOU | Enter, then `g` Grill me, `n` note, `o` Go | `y` Yes, `c` Change with a note, `n` twice for No | `board_view::slice_entry`, `board_tui::SlicePicker` |
| devws page | Needs you, the slice's dialog: a note, then Grill me, Go or Add a note | Its dialog: what to change, then Yes, Change or No (No asks to confirm) | `web_slices::dialog_body`, `web_slices::respond` |
| CLI | `devagentics slice start <task> <milestone> --grill \| --note "…" \| --go` | `devagentics slice verdict <task> <milestone> yes\|change\|no [--note "…"]` | `slices::choice_of`, `main.rs` |

`devagentics slice list <task>` prints `slices::overview`. The leader's rules
for slices are the `part:slices` section of
[`../roles/leader.md`](../roles/leader.md).

---

## Design references

Before a designer plans an interface step, you approve what it should look
like (`references.rs`). Only you answer: the leader has no tool for it.

| Piece | Behavior | Code |
| --- | --- | --- |
| Who waits | A role with `references = true` in its front matter (the sample `designer`) gets `shows_references`. Its `plan_write` is refused until you approve one of its references for the step | `references::plan_refusal` |
| Drafting | `references_add` copies an image or a static HTML page from `/scratch` into `references/<step>/<round>/`, with a note; at most 12 a round | `references::add` |
| Showing | `references_submit` marks the round `Waiting` and gives the leader one sentence to pass on with the link | `references::submit`, `references::tell_the_user` |
| The leader's own | `design_references show` puts images the team made (files of this task only) up as a round | `references::show` |
| Answering | Each reference approved or rejected, with comments, an example image of yours, and a note on the round. One approval: `Approved`; none: `Rejected`, and the designer makes a new round | `references::answer` |
| Withdrawing | The leader takes a round back with why; a round whose step is accepted or closed is withdrawn by the dispatcher | `references::withdraw`, `references::of_finished_steps` |
| Your images | Images you give, with a note, in `references/user/`, read by every designer | `references::give`, `references::give_bytes` |

### Quick rounds: the built-in designer

For "show me some looks" the leader does not plan a step: it calls
`design_request` with a title and a brief (`design::request`). That starts
the built-in `designer` (`roles/designer.md`: Claude Opus 5.6, a senior with
`direct_rounds`), or gives the brief to an idle one, as an order on a new
`design-<title>` step. Its rounds go straight to you and your answers
straight back to it, without the leader, as in a direct design session:

| Piece | Behavior | Code |
| --- | --- | --- |
| Tries | Pictures only (PNG, JPEG, WebP), 8 to 12 a round, named by letters that go on across rounds: A–J, then K–V | `references::add`, `references::letter` |
| Contact sheet | `references_submit` takes `input.sheet`, one picture of the whole round; it is what pops up on the board and goes first to Telegram | `references::submit_with_sheet` |
| The leader | Gets one notice per round, nothing to pass on; the rounds never gate a plan | `references::submit_with_sheet`, `references::plan_refusal` |
| Your answer | Any answer goes: a note alone, a comment on one try, or the tries you take. A comment on a try you did not mark goes in the note, named by its letter | `references::answer`, `references::quick_answer` |
| Another round | Nothing taken: the designer gets your words and starts the next round at once | `references::told_direct_designer` |
| Taken | One try approved closes the brief: the designer writes the direction down and reports, and the leader gets your choice with its notes, to plan the build from | `references::conclude`, `references::plan_section` |
| Its tools | Its commands run in the built-in design image (Python with Pillow and NumPy, cairosvg, ImageMagick, headless Chromium with `render-html`, fonts), built once per machine on the first brief; a role with `runner = "project"` keeps the task's image | `images::ensure_design_image`, `runner::role_runner`, `runner/design.Dockerfile` |

You answer on Telegram (the sheet as a photo, **✅ Take…**, **🔁 Another
round…**, **📷 Each try**, or a plain reply), on the board's answer menu,
or on the devws page.

Set statuses: `Drafting`, `Waiting`, `Approved`, `Rejected`, `Withdrawn`
(`references::SetStatus`). The approved round becomes a References section in
the designer's plan (`references::plan_section`).

A real round from `State.references`, trimmed to 3 of its 8 references. The
leader put up 8 HTML mockups for the step `desktop-design`; you approved two,
so the round is `approved`. The files are in
`references/desktop-design/1/`.

```json
{
  "step": "desktop-design", "agent": "leader", "round": 1, "status": "approved",
  "items": [
    {"id": "r2", "file": "r2.html", "kind": "html",
     "note": "Password prompt with 'remember in Keychain' and the wrong-password error.",
     "verdict": "approved", "comment": "But the same design problem"},
    {"id": "r3", "file": "r3.html", "kind": "html",
     "note": "No app found: retry, or set up a new one.",
     "verdict": "approved", "comment": "But the same design problem"},
    {"id": "r6", "file": "r6.html", "kind": "html",
     "note": "Dark theme proposal, using the device web page's colours. Do you want dark mode too, or only one theme?",
     "verdict": "rejected", "comment": "same the last one. But I liked the dark theme"}
  ],
  "answered_at": 1796323827
}
```

Until a round is approved, a designer's `plan_write` is refused with
(`references::plan_refusal`, here after a rejected round):

```text
your role plans only from references the user approved; the user rejected the last round: read their comments (references_status) and show a new one
```

Where you see them: the board's NEEDS YOU line, the page
`/team/<task>/review/<step>` on the devws page (a carousel, `web_team.rs`),
and `devagentics references url|list|give|show|withdraw|view|answer`. Every
devws page uses one stylesheet and frame from `web_design.rs`
(`web_design::page`).

---

## Previews

Two kinds, both for you to look at; neither holds work back.

### Screenshot sets

| Piece | Behavior | Code |
| --- | --- | --- |
| Publish | A worker's `previews_publish`: PNG, JPEG or WebP images with a caption each (page, state, viewport), at most `MAX_PER_SET` (40), and a summary naming anything broken. Copied into `previews/P<n>/` | `previews::publish` |
| Tell | The leader gets one sentence with the link to pass on | `previews::tell_the_user` |
| Your notes | Per image and general, sent together; the leader takes each as a finding | `previews::send_notes` |
| Where | The team page's Previews section and carousel; the board's PREVIEWS section; the leader's `previews` tool and a worker's `image_view` on `P3/p4` | `web_previews::section`, `web_previews::respond` |

When to capture is the leader's call (`part:previews` of
[`../roles/leader.md`](../roles/leader.md)).

### A live preview

`application_workflow preview_start` runs an application image for you,
after you approve that exact call (`preview.rs`):

| Aspect | Behavior |
| --- | --- |
| Container | `--network=none`, `--read-only`, capped memory, CPUs and processes, a runner snapshot of the first repo's task worktree mounted read-only at `workdir` |
| Access | The application listens on unix sockets in `/run/preview` (`PREVIEW_SOCKET_DIR`); `devagentics preview-forward` opens one `127.0.0.1` port per socket (`preview::forward`) |
| Lifetime | At most `MAX_HOURS` (8); ends at its time, on `preview_stop`, when its container exits, or when the task is cancelled. The dispatcher stops one whose time is up (`preview::expire`) |
| Status | `preview_status` and the board's PREVIEW section: addresses and minutes left (`preview::status`) |

---

## Draft pull requests

`prs::publish` runs on the leader's `open_prs` and, while the task's
`publish` setting is on (the default for a new task), after each slice's Yes
in the background (`prs::publish_in_background`). With `publish` off,
`open_prs` is an external action you approve and a Yes publishes nothing.

1. Refused while the runner is unverified, before any step is `accepted`,
   while a repo's task worktree has uncommitted changes, and, before any
   push, when the task works on the default branch itself (a pull request
   needs a branch of its own; pushing it would land the work unreviewed).
1. For each repo: `git push -u origin <branch>`, never forced: a remote that
   moved fails with git's reason, for you to sort out. Then `gh pr view`,
   else `gh pr create --draft --base <default branch> --fill`, the default
   branch from `gh repo view` (main when it says nothing). A second run keeps
   the existing PR.
1. With more than one repo, each PR's body links the others ("Part of the
   task … with"), once.
1. The `## Not verified` section from `State.milestone_unverified` is added
   to each PR once.
1. A `## Progress` section between `<!-- devagentics:status -->` markers
   lists each slice and its status (each step, in a task without slices),
   rewritten on every publish.
1. Once everything is done, each draft is marked ready (`gh pr ready`), and
   never set back to draft. Done means every slice checked (a Change once its
   follow-up is planned); without slices, every step accepted or closed and, in a
   reviewed task, every milestone `milestones::ready`.

A background publish tells the leader the links or why it failed; a Yes
during one publishes again when it ends (`State.publish_again`).

`gh` can be replaced with `DEVAGENTICS_GH` (`prs::gh_command`). Opening a PR
never tags, publishes or deploys.

---

## Practical guides

### How to see why a slice waits

```bash
devagentics slice list <task>      # each slice: its card, start, questions, verdicts, waits
```

### How to answer a slice from the terminal

```bash
devagentics slice start <task> M03 --note "keep the old filters"
devagentics slice verdict <task> M03 change --note "the totals row is missing"
```

### How to find why a milestone is not ready

1. `devagentics workflow <task> milestones`: each milestone's state.
1. `devagentics workflow <task> diagnose --input '{"item":"S01-B01"}'`
   with the item the refusal names.
1. `~/.devagentics/tasks/<task>/milestone-checks/<id>-<time>/evidence.json`:
   the phases and their logs.

### How to add a field to the check card

1. Add it to `CheckCard` in `execution.rs`, with its validation in
   `Application::validate`.
1. Carry it in `slices::Card` and `slices::cards`.
1. Show it in `board_tui::SlicePicker::lines`, `board_view::slice_entry` and
   `web_slices::card_html`.
1. Add tests in `slices.rs` and `board_view_tests.rs`.

---

## References

| File | Responsibility |
| --- | --- |
| [`../src/milestones.rs`](../src/milestones.rs) | Milestone evidence, readiness, unverified notes, diagnose |
| [`../src/slices.rs`](../src/slices.rs) | Slice runs: start, questions, hold, cards, verdicts, revert on No |
| [`../src/execution.rs`](../src/execution.rs) | `Slice`, `CheckCard`, slice validation, who approves map changes |
| [`../src/web_slices.rs`](../src/web_slices.rs) | The devws page's Slices section |
| [`../src/board_tui.rs`](../src/board_tui.rs) | The board's `SlicePicker` |
| [`../src/references.rs`](../src/references.rs) | Design references and your images |
| [`../src/web_team.rs`](../src/web_team.rs) | The team page and the references carousel |
| [`../src/web_design.rs`](../src/web_design.rs) | The devws page's stylesheet and frame |
| [`../src/previews.rs`](../src/previews.rs) | Screenshot sets and your notes |
| [`../src/web_previews.rs`](../src/web_previews.rs) | Previews on the devws page |
| [`../src/preview.rs`](../src/preview.rs) | The live preview container and its forwarder |
| [`../src/prs.rs`](../src/prs.rs) | Draft pull requests |
| [`../roles/samples/designer.md`](../roles/samples/designer.md) | The sample designer role |
| [`../roles/leader.md`](../roles/leader.md) | The leader's rules: `part:slices`, `part:previews` |
| [`REVIEW_AND_MERGE.md`](REVIEW_AND_MERGE.md) | Reviews, merges and `revert_merges` |
| [`../../specs/plans/2026-12-07-103302_validated-slices/spec.md`](../../specs/plans/2026-12-07-103302_validated-slices/spec.md) | Why validated slices exist |
