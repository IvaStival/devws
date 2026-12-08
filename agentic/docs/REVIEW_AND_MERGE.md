# Architecture: Review and Merge

A reported step is not merged on its author's word. devAgentics builds the
**merge candidate** (the lane's work merged with the task branch), runs its
candidate checks, and asks an independent code-reviewer for a verdict on that
exact revision. Only an approved, still-current candidate merges. When work
fails, the failure is recorded with its kind, the leader diagnoses it before
ordering the step again, and the step moves from the floor to an expert, then
to you and the leader together. This page follows that path through the code.

---

## Overview

```mermaid
flowchart TB
    accTitle: From a reported step to a merge, or back to a new order
    accDescr: A reported step gets a review request. Its merge candidate is built and checked in the background. A failing candidate fails the step. A passing one goes to a code-reviewer, who approves, asks for changes or blocks. An approved review lets the leader accept the step, which merges the exact candidate, records the merge and commits the team's history. A failure is recorded with its kind; the leader diagnoses it and orders the step again. After 3 floor failures an expert takes the step; when every attempt is used, the user and the leader pair on it.

    reported["Step reported<br/>orders::report_as verified it"]
    request["review_request<br/>reviews::start, in the background"]
    candidate["Merge candidate<br/>integration::candidate"]
    checks["Candidate checks<br/>integration::check_candidate"]
    review["Independent review<br/>review_diff, review_submit"]
    accept["accept_step<br/>reviews::require_approval"]
    merge["Merge and record<br/>integration::merge, State.merges"]
    history["Team history<br/>history::save"]
    failure["Failure recorded<br/>failures::record, its kind"]
    diagnosis["Diagnosis<br/>cause, evidence, change"]
    order["New order<br/>orders::send_order"]
    expert["Expert<br/>after FLOOR_TRIES = 3"]
    pair["Pairing<br/>you and the leader, no limit"]

    reported --> request
    request --> candidate
    candidate --> checks
    checks -->|"passed"| review
    checks -->|"INTEGRATION FAILED"| failure
    review -->|"approved"| accept
    review -->|"changes requested or blocked"| failure
    accept --> merge
    merge --> history
    failure --> diagnosis
    diagnosis --> order
    order -->|"floor failed 3 times"| expert
    order -->|"every attempt used"| pair
    order --> reported
```

---

## Why this approach?

| Problem or Alternative | Problem | What the design does |
| --- | --- | --- |
| Merge when the author says done | The author can't see what it broke | The report is verified, the candidate is checked, and a reviewer who did not write it approves it |
| Review a branch name | The branch moves after the review, and the approval follows code nobody read | A review binds the source, target, candidate tree and commit, and both evidence hashes |
| Check each lane alone | Two lanes pass apart and break each other once merged | Candidate checks run on the lane merged with the task branch, before the review |
| Run the merge check inside the leader's tool call | A full suite blocks every other leader tool for minutes | The check runs in a background process; the outcome comes to the leader's inbox |
| Retry what failed | The same mistake costs attempt after attempt | A new order after a failure needs a diagnosis; the same cause with the same approach is refused |
| Count every failure as an attempt | Stale evidence or a broken runner uses up the work's attempts | Each failure kind has a weight: work, ambiguous until diagnosed, or never |
| Let the floor try forever | A step beyond the floor's reach burns its attempts | After 3 floor failures an expert takes it; then you and the leader pair on it |
| Keep the team's record only on one machine | The work can't go on elsewhere | Each accepted step commits the team's history to the task branch |

---

## Reviews bound to a revision

A `Review` (`reviews.rs`) is one code-reviewer's verdict on one exact
candidate. It is never re-pointed: a correction needs a fresh review.

| Field | What it binds |
| --- | --- |
| `order`, `author`, `reviewer` | The order reviewed, who wrote it, who reads it. The reviewer is never the author |
| `baseline_revision`, `order_revision` | The plan revision and the order's revision (an amendment moves it) |
| `base`, `source`, `target` | The order's base, the lane's head, the task branch's head |
| `evidence` | The hash of the order's passing check evidence |
| `candidate` | `integration::Candidate`: source, target, merged tree and commit |
| `candidate_evidence` | The hash of the passing candidate checks; empty when the repo has none |
| `automatic` | Weakened tests devAgentics found in the diff itself (`reviews::weakened_tests`) |
| `verdict`, `findings`, `summary` | The reviewer's answer: `Verdict` is `Approved`, `ChangesRequested` or `Blocked` |
| `requested_at`, `submitted_at` | When it was asked and answered: the `review_wait` interval |

A real review record from `state.json`, with the hashes shortened and the
summary trimmed:

```json
{
  "id": "r377", "order": "o343",
  "author": "executor-32", "reviewer": "code-reviewer-23",
  "baseline_revision": 15, "order_revision": 0,
  "base": "92eff5a…", "source": "19e6d12…", "target": "f5d4f41…",
  "evidence": "912b13e1…",
  "candidate": {"source": "19e6d12…", "target": "f5d4f41…",
                "tree": "99665fb…", "commit": "6ef8435…"},
  "candidate_evidence": "fbc46edb…",
  "verdict": "approved",
  "findings": [],
  "summary": "Approved r377 (target f5d4f41, tree 99665fb). No blocking findings.\n\nWhy it is safe: every DeviceClient call maps the device's answer to an explicit CoreError without panicking … in the isolated container `cargo test --offline` in apps/core passes, with tests/client.rs at 34/34 …"
}
```

### The review's life

| Stage | What happens | Code |
| --- | --- | --- |
| Reviewer | The leader may name one. Without one, an idle live `code-reviewer` that is not the author, has no review pending and no merge check waiting for it takes the review; the one that reviewed most recently first. With none free, the leader is told to spawn one. A reviewer stays up to 15 minutes idle (`REVIEWER_IDLE`) to take the next | `reviews::idle_reviewer`, `workflow::call` |
| Precheck | The step is `reported`; the reviewer is a live, read-only `code-reviewer` and not the author. Refused at once, before anything runs | `reviews::start`, `reviews::precheck` |
| Background run | `application_workflow review_request` answers at once and starts `devagentics workflow <task> review_request` in its own session. `task_status` shows it under `running_in_background` | `reviews::start`, `background::start` |
| Candidate check | The candidate is built and checked without the control lock (it takes minutes) | `reviews::check_candidate_first` |
| Attempts | Refused when the step used its attempts, unless the author is the pair agent | `orders::ensure_attempt_left` |
| Bind | Under the control lock the candidate is derived again; it must match the checked one ("the branch moved during the candidate check") | `reviews::bind`, `CandidateEvidence::matches` |
| Checkout | A detached worktree of the candidate commit in `review-candidates/`, copied read-only into the reviewer's runner snapshot, then removed. A ref, `refs/devagentics/candidates/<task>/<tree>`, keeps the candidate commit from `git gc` until its step is settled | `reviews::request`, `review_checkouts::with_checkout`, `review_checkouts::pin` |
| Hand over | The reviewer is told to read `review_diff`, try to break each acceptance line, and block only on the change | `reviews::request` |
| Result | The leader hears "Merge check for o343 passed; review r377 handed to code-reviewer-23. Wait for its verdict.", or "The review request for o343 did not go through: …" | `reviews::finish_background`, `background::finish` |
| Submit | The verdict is checked, then recorded; a non-approval records a failure | `reviews::submit_with_questions` |
| Quiet reviewer | No turn for 20 minutes: the reviewer is reminded once. For 40: the review is abandoned and moves to another idle reviewer, or the leader is told to spawn one. A lost or stopped reviewer's review moves at once | `reviews::quiet_reviews`, `Dispatcher::watch_pending_reviews` |

A background run whose process died (a restart, a kill) is dropped by the
dispatcher, and the leader is told to ask again (`background::forget_lost`).

### What a verdict must hold

`reviews::submit_with_questions` refuses a verdict that does not follow these
rules:

| Rule | Why |
| --- | --- |
| A summary, and each finding with a file, a line above 0 and a rationale | A finding nobody can act on helps nobody |
| A blocking finding has a `Category` | The benchmark counts corrections by cause |
| `changes_requested` needs a blocking finding about this change | A request for proof goes in `questions`, which never hold the step back |
| A finding on a line the change did not touch is `pre_existing` and never blocks, unless `caused_by_change` | The base's problems are not this step's |
| A `test_weakening` finding points at a changed line of a test file | It names the assertion the change removed |
| An approval resolves every blocking finding and every `automatic` one | Weakened tests can't slip through an approval |

The leader's message carries the verdict, the findings' count, up to 600
characters of the summary, the reviewer's questions and the next move
(`reviews::submitted_message`). When the step's rigor is critical, or its
candidate once failed integration, an approval also asks for a second
reviewer (`reviews::second_opinion`).

A real verdict that asks for changes: code-reviewer-9 submitted review r175
of step `build-manifest` with one blocking finding and two others (trimmed).

```json
{"action": "review_submit",
 "input": {
   "review": "r175",
   "verdict": "changes_requested",
   "summary": "One blocking defect, then approval. In two cases the manifest's `modules` list does not match the compiled image. Everything else holds …",
   "findings": [
     {"severity": "high", "blocking": true, "caused_by_change": true,
      "category": "implementation_defect",
      "file": "scripts/firmware_manifest.py", "line": 81,
      "rationale": "`modules` can list a module the image lacks, or leave out one it has. enabled_modules() lets every --define override the header's value. …",
      "resolution": "Remember which header defines sit inside a matching `#ifndef NAME` … `#endif`, apply a -D only to those …"},
     {"severity": "low", "blocking": false, "file": "scripts/firmware_manifest.py", "line": 129, "…": "…"},
     {"severity": "info", "blocking": false, "pre_existing": true, "file": "scripts/build.sh", "line": 11, "…": "…"}
   ]}}
```
```json
{"recorded": true}
```

Before that call went through, the same reviewer had two calls refused,
both by the input's types:

```text
unknown variant `request_changes`, expected one of `approved`, `changes_requested`, `blocked`
unknown field `title`, expected one of `file`, `line`, `severity`, `blocking`, `rationale`, `resolution`, `category`, `pre_existing`, `caused_by_change`
```

The leader then hears (`reviews::submitted_message`, summary trimmed):

```text
Reviewer code-reviewer-9 submitted review r175 of step build-manifest: changes requested (1 blocking, 2 other findings).
One blocking defect, then approval. In two cases the manifest's `modules` list does not match the compiled image. …
Next: order the correction or answer the reviewer, then request a fresh review.
```

### Validation of a review

`reviews::validate` runs at the merge, at acceptance and in recovery. It
refuses a review whose inputs moved:

| Check | Refusal |
| --- | --- |
| The reviewer is still read-only `code-reviewer` (or, for a light item, the leader and the item is still light) | "reviewer capability changed" |
| The order's contract, revision and base are unchanged | "review revision is stale" |
| The lane's head is the reviewed source, and clean | "review source changed", "review source is dirty" |
| The task branch moved only by history commits (`history::only_history_since`) | stale: "review target changed beyond the team's history" |
| The candidate tree is the one reviewed | "candidate tree changed" |
| The order's evidence hash is unchanged | stale: "review evidence changed" |
| Passing candidate evidence for this candidate and configuration | `integration::require_candidate_evidence` |

A stale refusal is a `failures::Stale` error. `failures::note_stale` records
it as `stale_evidence`, which costs no attempt and needs no diagnosis.

### Light items

A step whose routing rigor is `Light` may skip the independent review.
`accept_step` with `accept_reason` calls `reviews::accept_light`: it needs a
passing candidate check, no open independent review, and no weakened tests.
It records an approved `Review` signed by the leader, so the merge and every
staleness rule treat it like any other. Rigor is read again at acceptance:
two work failures, or a new sensitive path, make the item strict and take the
shortcut away (`Application::routing`).

---

## The merge candidate and its checks

`integration::candidate` builds the candidate in the repo's task worktree,
which must be on the task branch:

| Case | Tree | Commit |
| --- | --- | --- |
| The lane's head is the task branch's head (a re-check that changed nothing) | That commit's tree | The target itself |
| Otherwise | `git merge-tree --write-tree <target> <source>` | `git commit-tree` with the target as first parent and the source as second |

`integration::check_candidate` runs the repo's candidate profiles on it:

| Aspect | Behavior |
| --- | --- |
| Which profiles | The repo's `candidate` profiles. When the order's checks ran only on its `targets`, every `selected` profile too: the whole suite, once, before acceptance |
| Where | A detached checkout in `candidate-checks/<tree>-<time>/`, a runner snapshot under a synthetic identity `candidate-<tree>`, removed after |
| Reuse | Passing evidence for the same tree, source, target and configuration is reused |
| Evidence | `CandidateEvidence` in `State.candidate_evidence`, keyed by tree: the commit id changes on every computation, the tree doesn't |
| No profiles | A legacy task, or a repo with no candidate profiles, skips the gate; `application_workflow status` warns |

When the candidate fails, the step becomes `failed` and the leader gets a
message that starts with `INTEGRATION FAILED <step>`
(`reviews::integration_failure`): the failing profiles, why the whole suite
ran when it did, and the failing lines of each log. The leader reads more of
a log with `read_check_log` (`of: candidate`), and a reviewer with its
`worker` action `check_log`, which reads the merge check of exactly the
candidate under review (`check_logs::read_for_review`). The failure kind is `integration_failed`, or
`check_environment` when only the environment or the runner failed.

A real one, as it reached the leader's inbox (the log excerpts are
trimmed). Order o180 had checked only its two target files, so the whole
suite ran on the candidate:

```text
INTEGRATION FAILED proxy-action-store: its work merged with the task's branch fails the candidate check: host-container (TestFailure): Isolated test command failed; py-tests (TestFailure): Isolated test command failed. Its order's checks ran only on its targets, so the candidate ran every selected profile on the whole repo: a failure may come from other work in the lane or the branch.
host-container log: action failed (TimeoutError) | action failed (ValueError) | …
py-tests log: KeyError: 'allowlist' | FAIL: test_missing_or_wrong_token_is_401_on_every_route (…) (headers={}, method='GET', path='/actions') | … | AssertionError: 404 != 401 : {'error': 'not_found', 'detail': '/actions'} | …
Order a correction (an integration defect), or escalate when the failure is not this step's. Find the cause of proxy-action-store before ordering it again: read_check_log, git_diff at=<order>, read_file or search_code where it points, the review findings. Then send_order with a diagnosis {cause, evidence, change}; a re-check after stale evidence or the environment needs none and costs no attempt.
```

The log line for the same event:

```json
{"at":1796336838,"kind":"check","step":"proxy-action-store","text":"candidate check failed: host-container (TestFailure): Isolated test command failed; py-tests (TestFailure): Isolated test command failed"}
```

---

## review_diff: reading the candidate in pages

A reviewer reads the change with its worker tool's `review_diff` action
(`worker_tools::diff_view`). The range is `target...source`.

| Field | Content |
| --- | --- |
| `files` | Every file the change touches, with lines added and removed |
| `diff` | One page of the diff, at most 48 KB, ending at a line end when it can (`worker_tools::diff_page`) |
| `next_offset`, `note` | Where the next page starts; pass it as `input.offset` |
| `review`, `plan`, `checks` | First page only: the review record, the plan the order followed, and both check results (`reviews::check_results`) |

`input.path` narrows the diff to one file or folder of the change, as a
literal pathspec. A path outside the change is refused with the list of
files it does change.

---

## Accept, reject, close

| Leader tool | Allowed from | What it does | Code |
| --- | --- | --- | --- |
| `accept_step` | `reported`, with an approved, valid review | Finishes an interrupted merge if one is journaled, else merges the lane, marks the step `accepted`, commits the history, and saves what its diagnoses taught as knowledge | `orders::accept_step`, `lanes::merge_into_task`, `failures::lessons` |
| `reject_step` | `reported` | Marks the step `rejected` and records `leader_rejected` | `orders::reject_step` |
| `close_step` | `reported`, `failed`, `blocked`, `rejected`, `exhausted` | Marks the step `closed` without merging. Refused for a writer's step and for a step another item or milestone needs | `orders::close_step` |

After accepting, the leader also hears when a cause repeats in other items of
the same lane: "make it impossible instead of noting it again"
(`failures::repeated`).

### Quiet reviewers and abandoned reviews

A pending review whose reviewer never submits would hold its step back
forever. The dispatcher watches every pending review
(`Dispatcher::watch_pending_reviews`, using `reviews::quiet_reviews`):

| The reviewer | What happens |
| --- | --- |
| In a turn, or its merge check still runs | Nothing: it is working |
| No turn for `[reviews] nudge_minutes` (20) since the request or its last turn | Reminded once with the review's resumption text (`reviews_nudged`) |
| No turn for `reassign_minutes` (40) | The review is abandoned and moves to another idle code-reviewer, whose merge check runs again. The leader gets a notice |
| Lost, stopped or gone | Abandoned and moved at once |
| No other code-reviewer is free | Abandoned. The leader is told to spawn one, then `review_request` (code never spawns) |
| Its order was superseded or its step moved on | Abandoned without a word |

The clock is the review's `requested_at` and the reviewer's last turn in its
usage ledger (`usage_ledger::read`), so it survives a dispatcher restart.

An abandoned review keeps its record in `reviews`, with no verdict. Why it
ended is in `State.abandoned_reviews` (reason, time, who took it over):
`Review` refuses unknown fields, and an older build keeps a top-level field it
doesn't know. An abandoned review:
- isn't pending (`reviews::is_open`): its reviewer is free and may be closed
  when idle;
- can't be submitted;
- is skipped by the gate, which reads the newest review that was not
  abandoned (`reviews::deciding`);
- isn't counted as a review round in `bench`, which counts it under `reviews
  abandoned`.

### Approval carry-over on a moved base

An approval is bound to one exact candidate. Another step merging into the
task branch, or the lane catching up with it, used to make it stale and
cost a whole new review, though the step's own change was the same. With
`[reviews] carry_over = true` (off by default), `review_request` without a
reviewer (the leader's, or the router's) first asks `reviews::carry_over_from`.
The approval carries over only when:

| Rule | Why | Code |
| --- | --- | --- |
| The order's newest review not abandoned is an independent approval (not a light one) | Only what a reviewer read carries | `reviews::deciding` |
| The order's contract, revision and base are unchanged | The approval was of that contract | `reviews::carry_over_from` |
| The repo has candidate check profiles | Something must test the new combination | `integration::has_candidate_checks` |
| The lane took no commit of its own, only catch-up merges of the task branch | New work is unread work | `integration::same_change_on_a_moved_base` |
| The step's change has the same patch (`git patch-id --stable`) | A merge resolution that changed it is new work | same |
| Nothing the task branch changed since touches a file the step changes | Overlap is where combinations break | same |

When it may, a background run (`review_carry_over`) runs the candidate
checks on the new candidate. When they pass, it records a new review: the
old one's verdict and findings, bound to the new candidate, its summary
starting "Carried over from rN". The leader gets "the approval carried over
as review rM (carried over from rN)", routed as an accept, so the router
may accept it with `auto_accept`.

Each carried approval stays visible:
- `State.carried_reviews` (new id to old id);
- `carried_from` in the status's reviews;
- a log line on the step;
- a section "Approvals carried over" in the pull requests;
- `approvals carried over` in `bench`, which leaves them out of the review
  rounds.

A refusal is logged with why, and an idle reviewer takes the review as
before.

### Reminded reviews

A step that waits for the leader (reported, failed, blocked, rejected,
exhausted) for more than `board::STALE_REVIEW_SECS` (10 minutes) looks like
an open problem to you. The dispatcher sends the leader one message listing
those steps, once per wait, and records it in `State.reminded_reviews`
(`Dispatcher::remind_left_reviews`).

---

## Merge, recovery and revert

### Merge

`integration::merge` merges the exact reviewed candidate:

1. Refuses when the task worktree left the task branch, has uncommitted
   edits, or the source or target moved beyond history commits; then runs
   `reviews::validate`.
1. Writes a `Journal` in `State.integrations` (`merged: false`,
   `accepted: false`): the intent survives a crash.
1. Merges: nothing when the branch already holds it; `--ff-only` when the
   branch is still at the target; else `--no-ff` beside the history commits
   recorded since the review.
1. Sets `merged`, and pushes a `MergeRecord` (step, repo, commit, time) to
   `State.merges` when a merge was made.

`orders::accept_step` then sets the step `accepted` and the journal
`accepted`.

A real journal in `State.integrations`, after the step was accepted (hashes
shortened):

```json
"proxy-action-tests": {
  "step": "proxy-action-tests", "review": "r291", "repo": "app",
  "candidate": {"source": "9d99c84…", "target": "f5b182d…",
                "tree": "70db3a6…", "commit": "f5c9535…"},
  "merged": true, "accepted": true
}
```

`State.merges` is newer than the tasks on this machine, so this
`MergeRecord` is illustrative. Its `commit` is the candidate commit that
landed on the task branch, and `at` is when (seconds since 1970).

```json
"merges": [
  {"step": "proxy-action-tests", "repo": "app", "commit": "f5c9535…", "at": 1796340000}
]
```

### Recovery

`integration::recover` runs first in every `accept_step`. It finishes only an
exact approved candidate:

| Journal state | Result |
| --- | --- |
| None, or a legacy task | Nothing to recover: acceptance goes the usual way |
| Already accepted, step still accepted | Done |
| Already accepted, step reopened since | A new round: acceptance goes the usual way |
| Candidate not on the branch, only history since its target | Not merged yet: acceptance merges it |
| Candidate on the branch, only `.devagentics/history/` changed after it | The step is set `accepted` |
| Anything else | Refused: "unrelated branch advancement" or "unreviewed code after candidate" |

### Revert

`integration::revert_merges` is used by a slice's No (see
[`VALIDATION.md`](VALIDATION.md)). It is all or nothing across repos:

1. Each repo's task worktree is on the task branch, clean, and holds every
   commit.
1. `git revert --no-commit -m 1 <commits>`, newest first: each merge's own
   change, against the branch it was merged into.
1. On a conflict, every touched repo is put back (`revert --quit`,
   `reset --hard`) and the call fails: you answer Change instead and the
   team fixes forward.
1. Otherwise one commit per repo: "Revert slice … : the user said No".

---

## The team's history in the repo

| Function | When | What |
| --- | --- | --- |
| `history::save` | Each accepted step; `devagentics history save <task>` | Writes `.devagentics/history/<task>/` in the first repo: `history.json` (accepted steps, approved flag, and for reviewed tasks the plan, reviews, integrations and `next_id`), `plan.md` and `plans/`. Commits only those files: `chore(team): record …` |
| `history::load` | A new task on a branch that has a history | Takes back the accepted steps, the plan, reviews and integrations; a reviewed plan is validated first |
| `history::only_history_since` | Every staleness check | History commits never make a reviewed target stale |

A failed save leaves the step accepted and logs why. Milestone code
fingerprints skip the history folder too (`milestones::code`).

---

## Failures and diagnosis

Every step keeps why each attempt failed, oldest first, in
`State.step_failures` (`failures.rs`). An order fails once: a rejection after
a failed check keeps the first record (`failures::record`).

### Failure kinds

| `FailureKind` | Recorded when | Counts as an attempt |
| --- | --- | --- |
| `check_failed` | The order's tests or file rules failed (`orders::check_failure`) | Always |
| `changes_requested` | A reviewer asked for changes | Always |
| `check_timeout` | A check ran out of time | When the diagnosis names a work cause |
| `integration_failed` | The candidate check failed | When the diagnosis names a work cause |
| `review_blocked` | A reviewer could not review it | When the diagnosis names a work cause |
| `agent_blocked` | The agent reported blocked | When the diagnosis names a work cause |
| `leader_rejected` | `reject_step` | When the diagnosis names a work cause |
| `unrecorded` | It failed before failures were kept | When the diagnosis names a work cause |
| `check_environment` | Only the environment or the runner failed | Never |
| `stale_evidence` | The branch or the checks moved | Never |
| `revision_reset` | A revision changed its contract | Never |
| `agent_stopped` | Its agent was stopped with the order open (`Team::stop_agent`) | Never |
| `slice_rejected` | You said No to its slice | Never |

The weights are `Weight::Work`, `Weight::Ambiguous` and `Weight::NotWork`
(`FailureKind::weight`); `failures::counts` applies them.

A real step's failures, oldest first (summaries trimmed). The agent was
blocked by a check profile, a revision then changed the step's contract, and
the candidate check failed. Each record names the order that settled it.

```json
"proxy-action-store": [
  {"at": 1796336635, "order": "o170", "kind": "agent_blocked",
   "summary": "o170: the code is complete and committed (head b49ce3a), but the actions-unit check does not pass, twice: …",
   "diagnosis": {"cause": "plan_defect", "evidence": "…", "change": "…"},
   "resolved_by": "o180"},
  {"at": 1796336762, "order": null, "kind": "revision_reset",
   "summary": "revision 9 changed its contract", "diagnosis": null, "resolved_by": "o180"},
  {"at": 1796336838, "order": "o180", "kind": "integration_failed",
   "summary": "host-container (TestFailure): Isolated test command failed; py-tests (TestFailure): Isolated test command failed",
   "diagnosis": {"cause": "other_work", "evidence": "…", "change": "…"},
   "resolved_by": "o281"}
]
```

### Diagnosis

A new order after a failure that was, or might be, the work's needs a
`Diagnosis` (`failures::needs_diagnosis`, `failures::resolve`, called by
`orders::send_order`):

| Field | Content | Rule |
| --- | --- | --- |
| `cause` | `implementation_defect`, `test_defect`, `plan_defect`, `missing_context`, `integration_conflict`: the work's. `other_work`, `environment`, `devagentics`: not the work's | `Cause::is_work` decides whether an ambiguous failure counts |
| `evidence` | What shows the cause: log lines, `file:line`, a diff | 20 to 1000 characters |
| `change` | What the new order does differently | 10 to 1000 characters |
| `premise` | The one assumption every attempt shared, and what tested it | Required from the second failure at the same gate (same kind), 20 to 1000 characters |

The leader's real diagnosis of the `integration_failed` record above, given
with the next order. The cause is not the work's, so the failure costs no
attempt.

```json
"diagnosis": {
  "cause": "other_work",
  "evidence": "INTEGRATION FAILED on o180: the proxy lane candidate failed py-tests only because test_action_routes.py needed the /actions routes, which proxy-action-routes added and which are now merged on main (review r206).",
  "change": "Same code, re-checked on the updated base; no change."
}
```

An order with no diagnosis is refused, with what failed and where to look
(`failures::resolve`, summary trimmed):

```text
step proxy-action-store failed (IntegrationFailed, order o180): host-container (TestFailure): …. Find the cause before ordering it again, then give send_order a diagnosis {cause, evidence, change}. Find the cause of proxy-action-store before ordering it again: read_check_log o180, git_diff at=o180, …
```

**The same-cause refusal.** When the previous diagnosis named the same cause
and the failed order had the same `Approach` (agent, plan, contract hash,
allowed files, `read`, `targets`), the order is refused: change the approach,
close the step, or escalate. `devagentics task attempts` (or `+` on the
board) puts the step in `State.diagnosis_waivers`, which lets one order past
this rule.

The refusal reads like this (illustrative step and agent; the text is
`failures::resolve`'s). The part in brackets is the previous diagnosis's
`change`.

```text
step B3 failed again for ImplementationDefect after an order that already targeted it (Read src/parser.rs first: the order missed it). The approach is the same: agent hammer-28, the same contract, plan, files and targets. Change it (another agent, an amended contract or plan, other read or targets, or split the step), or close_step it, or escalate.
```

From the second failure of the same kind, a diagnosis without `premise` is
refused:

```text
step B3 failed at the same gate (CheckFailed) 2 times: before another fix, give diagnosis.premise, the one assumption every attempt shared and what you ran to test it (20 to 1000 characters)
```

The new order settles every pending failure (`resolved_by`). A
`not_work` failure alone needs no diagnosis: a re-check after stale evidence
or the environment is free.

`task_status` shows each open step's `failures::status_json`:
`work_failures`, `floor_failures`, `expert_failures`, `next` (floor, expert
or `pair with the user`), `needs_diagnosis` and the 3 newest failures.

---

## Attempts and retry

| Rule | Value | Code |
| --- | --- | --- |
| Attempts per step | `max_attempts` in `task.toml`, default 5 (`DEFAULT_MAX_ATTEMPTS`) | `task.rs` |
| What uses one | A counted failure (`failures::work_failures`), not an order | `failures::counts` |
| Per-step limit | `State.attempt_limits`, else `max_attempts` | `orders::attempt_limit` |
| Refusal | `send_order` and `review_request` refuse a step that used its limit | `orders::ensure_attempt_left` |
| Automatic retry | A failed, blocked or rejected step with every attempt used waits 15 minutes (`RETRY_AFTER_SECS`), then gets one more attempt | `Dispatcher::retry_spent_steps`, `State.step_retries` |
| Exhausted | When that retry ends badly too, the step is `exhausted` | `Dispatcher::retry_spent_steps` |
| The leader allows more | `allow_attempts` with a reason, while the floor has failed fewer than 3 times | `orders::leader_allows_attempts` |
| You allow more | `devagentics task attempts <task> <step> <limit>`, or `+` on the board for one more; also a diagnosis waiver | `orders::allow_attempts`, `orders::allow_one_more` |

A new limit must exceed the attempts already used, and clears the step's
retry record.

### The expert

After `FLOOR_TRIES` (3) counted failures of floor agents on a step,
`failures::ensure_may_take` refuses the floor an order of it, and
`failures::next_worker` says `expert`. The leader starts an `expert` role (a
senior that writes, `Agent::is_expert`) in the step's lane. Its order carries
what was tried: each relevant failure, by which order and agent, why, and
what changed after it (`failures::tried`). The expert has the rest of the
step's attempts. Only you can allow it more.

No real task has reached the expert yet, so these texts are illustrative;
the wording is the code's. An order of B3 for a floor agent after 3 floor
failures is refused (`failures::ensure_may_take`):

```text
B3 failed 3 times on the factory floor: start an expert in its lane (spawn_agent with role expert) and order it there; devAgentics gives it what was tried
```

The expert's order then ends with what was tried (`failures::tried`):

```text
You take over B3 from the factory floor. What was tried before (find the root cause first; do not repeat these):
- o672 by hammer-28 (CheckFailed): test_parse_empty fails: expected [] got None Then changed: Read src/parser.rs first: the order missed it.
- o680 by hammer-31 (CheckFailed): test_parse_empty still fails … Then changed: …
- o688 by hammer-31 (ChangesRequested): …
```

When every attempt is used, `send_order` and `review_request` refuse the step
(`orders::ensure_attempt_left`), and the dispatcher's retry starts (see
[`DISPATCHER.md`](DISPATCHER.md#spent-steps-and-left-reviews)):

```text
step B3 has had 5 attempts, the most it is allowed: when the next one can succeed, give it more with allow_attempts and say why; when it keeps failing the same way, change the approach or close it
```

Once the retry is used too, the step is `exhausted`; in `state.json`:

```json
{"id": "B3", "title": "…", "status": "exhausted"}
```

### Pairing

When every attempt is used, `next_worker` says `pair with the user`. The
leader's `pair` tool (`pairing::call`) runs the step with you:

| Action | What it does | Code |
| --- | --- | --- |
| `story` | What the step is for, each try and why it failed, what the reviewers asked, where its latest change is | `pairing::story` |
| `start` | Opens the pairing (only once every attempt is used) on the seat of the step's last writer, which is stopped first; then sends the agreed fix as an order to the pair agent, delivered at once. Called again after changes requested: the next round | `pairing::start`, `pairing::open_pair` |
| `execute` | Runs a command in the pair agent's sealed snapshot | `runner::execute_compact` |
| `checkpoint` | Commits the change to the lane | `runner::checkpoint` |
| `check` | Runs the order's checks | `check_profiles::run` |
| `report` | Reports done, verified like any report | `orders::report_as` |
| `stop` | Ends the pairing; an open round is closed | `pairing::stop` |

The pair agent (`pair-<n>`, `paired: true`) is a writer with no pane, in the
step's lane. Its work goes through the step's checks, the merge check and an
independent review like any other. No attempt limit applies to it: both
`send_order` and `reviews::request` skip the check for a paired author.

---

## Contract resets on revision

When a revision is approved (`execution::confirm`), `execution::reset_steps`
handles the items it changed or removed:

| What | Effect |
| --- | --- |
| Changed items | Status `rejected`; their orders closed; queued messages dropped; check evidence dropped; an accepted merge journal removed; a `revision_reset` failure recorded (no attempt, no diagnosis) |
| Removed items | Status `closed` |
| Work depending on them | Keeps its status; the leader is told to check each one still fits |

A slice's No uses the same function with `slice_rejected`.

---

## Worked example: how the leader handles a failure

hammer-28 reports B3 done, but the `test` profile of its order's checks fails.

1. **The failure is recorded.** `orders::report_as` closes order o672 with
   B3 `failed` and records `check_failed`. `task_status`
   shows it with `counts: true`, `needs_diagnosis: true` and `next: floor`.
   The leader's inbox names where to look (`failures::guidance`).
1. **The leader looks.**
   - `read_check_log o672` shows the failing test and its assertion.
   - `git_diff at=o672` shows what hammer-28 changed.
   - `read_file` and `search_code` show the test and the code it calls.
   - `git_log` shows whether something else moved underneath.
1. **It decides the cause and orders again.**
   - The work's fault (`implementation_defect`, `test_defect`, `plan_defect`,
     `missing_context`, `integration_conflict`): `send_order` with a
     diagnosis naming the cause, the evidence (20 to 1000 characters) and the
     change, for example a `read` file the worker missed.
   - Not the work's fault (`other_work`, `environment`, `devagentics`): the
     same diagnosis. For `check_failed` it still counts; for an ambiguous
     kind, such as `integration_failed`, it does not.
   - Needs someone else: an environment or image problem goes to an infra
     senior, a wrong contract or interface to a planner (an amendment), a
     devAgentics bug to you.
1. **It fails again at the same gate.** The next diagnosis must also give
   `premise`. If the cause is the same and the agent, plan, contract, files,
   `read` and `targets` are too, `send_order` refuses: the leader changes the
   approach (another agent, an amended contract or plan, other `read` or
   `targets`, a split) or closes the step.
1. **A third floor failure.** The floor may no longer take B3. The leader
   spawns an `expert` in B3's lane and orders it there; devAgentics appends
   what was tried.
1. **Every attempt used.** The dispatcher waits 15 minutes and grants one
   more. If that fails too, B3 is `exhausted`, and the leader uses
   `pair story`, then `pair start` once you agree on the fix.
1. **It shares what it learned.** When B3 is accepted, each work cause the
   leader diagnosed is saved as a `knowledge` note for B3's lane
   (`failures::lessons`), so the next orders there carry it. The leader also
   saves what it learned about the area with `memory_save`.

---

## Practical guides

### How to find why a review did not go through

1. `devagentics task status <task>`: the step's `failures` and
   `running_in_background`.
1. `~/.devagentics/tasks/<task>/background/review-<order>.log`: the
   background run's errors.
1. `~/.devagentics/tasks/<task>/candidate-checks/`: each candidate run's
   `evidence.json` and logs.

### How to give a step more attempts

```bash
devagentics task attempts <task> <step> <limit>   # also waives the same-cause rule once
```

The leader can do it itself with `allow_attempts` until the floor failed the
step 3 times.

### How to add a failure kind

1. Add the variant to `FailureKind` in `failures.rs` with its doc comment.
1. Give it a weight in `FailureKind::weight`.
1. Record it with `failures::record` where it happens.
1. Add a test in `failures.rs` for its weight and its effect on
   `failures::work_failures`.

### How to change what a review must hold

The rules live in `reviews::submit_with_questions` and
`reviews::holds_back_only_for_the_change`. What stays valid until the merge
lives in `reviews::validate`. Add a test beside the existing ones in
`reviews.rs`.

---

## References

| File | Responsibility |
| --- | --- |
| [`../src/reviews.rs`](../src/reviews.rs) | Review records, requests, verdict rules, validation, light acceptance |
| [`../src/integration.rs`](../src/integration.rs) | Candidates, candidate checks, merge journal, recovery, reverts |
| [`../src/background.rs`](../src/background.rs) | Leader work that runs in its own process |
| [`../src/orders.rs`](../src/orders.rs) | Orders, attempts, accept, reject, close |
| [`../src/failures.rs`](../src/failures.rs) | Failure kinds, diagnosis, the expert's turn |
| [`../src/pairing.rs`](../src/pairing.rs) | Pair programming with the user |
| [`../src/history.rs`](../src/history.rs) | The team's history in the repo |
| [`../src/execution.rs`](../src/execution.rs) | Revisions and `reset_steps` |
| [`../src/watch.rs`](../src/watch.rs) | The dispatcher's retry and reminders |
| [`../src/worker_tools.rs`](../src/worker_tools.rs) | `review_diff` and `review_submit` |
| [`../roles/leader.md`](../roles/leader.md) | The leader's rules for failures and reviews |
| [`VALIDATION.md`](VALIDATION.md) | Milestones, slices and the revert on No |
| [`TASK_FLOW.md`](TASK_FLOW.md) | Where review and merge sit in a task |
