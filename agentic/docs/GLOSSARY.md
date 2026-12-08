# Glossary

| Term | Meaning | Example |
|---|---|---|
| **Task** | One piece of work for a team: a branch, its repos, and its folder `~/.devagentics/tasks/<id>/`. Its id is the task branch name, made unique (`main-2`) | `main-2`: branch `main`, folder `~/.devagentics/tasks/main-2/` |
| **Task branch** | The branch accepted work merges into. Pull requests are opened from it | `main` |
| **Leader** | The team's CTO: plans with you, reads code, gives orders, reviews and accepts. Writes no code. A Claude leader has no shell; a Codex leader only a read-only sandbox | Claude, `claude-opus-5-5`, in the workspace's main pane |
| **Worker** | Any agent the leader starts: a senior or a floor role, in its own pane | `executor-32`, `code-reviewer-30` |
| **Group** | Where a role sits: `cto` (the leader), `senior` (planner, code-reviewer, infra, designer, expert) or `floor` (the roles that write). Accounts are turned on or off per group | `executor-32` is `floor`; `code-reviewer-30` is `senior` |
| **Role** | A Markdown file with front matter (program, model, effort, group, `writes`) and the agent's instructions | `executor`: Claude, `writes = true`, group `floor` |
| **Floor** | The roles that write code, one step at a time | `executor`, `frontend-ui`, `backend-data` |
| **Expert** | A senior that writes. It takes a step the floor failed 3 times | `expert`, after `executor` failed a step 3 times |
| **Baseline** | The approved plan (`Application`): goal, non-goals, decisions, scopes, items, milestones | Revision 19: goal "Two companion apps in Rust…", 79 items, milestones `m1-desktop`, `m1-1-actions`… |
| **Revision** | A change to the baseline: proposed, then approved by you or the leader depending on what it changes | Revision 19 adds `core-firmware-info`; the leader approves it |
| **Item** | One unit of work in the baseline, with its **contract**: files, behavior, acceptance, tests | `core-firmware-info`: allowed `apps/core/src/firmware.rs`, tests `apps/core/tests/firmware_info.rs` |
| **Step** | An item being worked: ordered, reported, accepted, failed… | `core-firmware-info`, `accepted`, 2 attempts |
| **Order** | One instruction to one agent for one step: what to do, allowed files, `read`, `targets`. Has an id (`o672`) | `o532` "Fix r527's blocker…" to `executor-32` |
| **Amendment** | Widening an open order's allowed files, keeping its id | `o28` revision 1 adds `test/test_wakeagent.cpp` |
| **Lane** | An area of the code with its own worktree and branch (`lanes/<name>`). Lanes never share files | `apps-core` → `lanes/apps-core`, branch `main--apps-core`, globs `apps/core/src/**`, `apps/core/tests/**` |
| **Seat** | A writer's place in a lane. A lane holds up to `max_seats` writers at once | Seat 1 is `lanes/apps-core`; seat 2 is `lanes/apps-core.2`, branch `main--apps-core.2` |
| **Snapshot** | The copy of the project a container sees: only `source_paths`, minus secrets, data and protected paths | `source_paths` `apps/**`, `scripts/**`…; `.env` left out by `protected_paths` |
| **Runner** | What runs commands and checks in Docker containers on a snapshot, with no network | Image `devws-runner/app:host`, 4 CPUs, 900 s timeout, no network |
| **Preflight** | The isolation check an image passes in a real container before the runner uses it | A run in `preflight-checks/preflight-<hash>/` |
| **Check profile** | A named check (`lint`, `test`…) with a command and an environment, per repo, optionally per lane | `rust-test`: `cd apps && cargo test --workspace … --locked --offline` |
| **Targets** | The files an order's checks focus on (`DEVAGENTICS_TARGETS`). The merge candidate always runs the whole suite | `apps/core/tests/firmware_info.rs` |
| **Evidence** | A check result bound to one order, one commit and one configuration. Stale when any changes | `o532` at head `08ce3fde`: `rust-fmt`, `rust-clippy`, `rust-test` passed |
| **Merge candidate** | A lane merged onto the task branch, built for review and checked before anything merges | `d23a2bfd`: source `08ce3fde` merged onto target `4b44cdc4` |
| **Review** | A code-reviewer's verdict (approved, or changes needed) on one exact candidate revision | `r527` changes requested; `r540` approved |
| **Accept** | The leader keeps a step's work: the approved candidate merges into the task branch | `accept_step core-firmware-info` → "Accepted." |
| **Merge record** | What a merge changed, kept so a slice's merges can be reverted | step `core-firmware-info`, repo `app`, its merge commit, a time |
| **Failure** | Why a step's attempt failed, with a kind that says whether it counts as an attempt | `o524`, kind `changes_requested` (review r527) |
| **Diagnosis** | The leader's cause, evidence and change, needed to order a step again after a failure | cause `implementation_defect`, evidence "Review r527…", change "Go back to the bounded read…" |
| **Attempt** | One order of a step whose work could fail. A step has `max_attempts` | `o524` and `o532` are attempts 1 and 2 of `core-firmware-info` |
| **Exhausted** | A step that failed after every attempt and the automatic retry | A step at `max_attempts = 5` failures, plus its retry |
| **Pairing** | You and the leader fixing an exhausted step together. The leader works through a pair agent | `pair` action `start` on an exhausted step |
| **Milestone** | A group of items validated together on the integrated code | `m1-desktop` "Mac desktop companion app", version 1.0.0 |
| **Not verified** | What a milestone's checks did not cover, written by the leader and shown in the pull requests | "The real board was not used; checks ran against the mock" |
| **Slice** | A small milestone (at most 3 items) that ends in a check card you do in about five minutes | A milestone of up to 3 items, such as one settings screen |
| **Internal slice** | A slice with no visible result. Checks and reviewers validate it without you | A slice that only sets up test fixtures |
| **Check card** | What a slice asks you to do: what to open, at most 5 steps, and what you should see | open `apps/desktop/dev.sh`; steps "Open Settings"; expect "the new row shows" |
| **Verdict** | Your answer to a check card: Yes, Change (a follow-up slice) or No (its merges are reverted) | `Change`: "the button label is wrong" |
| **Grill** | The leader's questions before a slice, at most 7, each with its recommendation | "Should a failed update roll back on its own? I recommend yes." |
| **Design references** | Images or mockups a designer proposes, which you approve before it plans | Mockups in `design/desktop/screens/` |
| **Preview** | A running copy of front-end work you can open, or a set of screenshots | `P1`: 30 screenshots of the round-2 mockups |
| **Dispatcher** | The once-a-second loop of `devagentics watch`, which the board keeps running: delivery, nudges, lost agents, retries, handovers | It types "Check your inbox and continue." into the idle leader pane |
| **Inbox** | The messages waiting for the leader, read with `leader_inbox` | Message `531`: "Reviewer code-reviewer-30 submitted review r527…" |
| **Router** | Code in front of the leader (`router.rs`): it decides which inbox messages wake the leader and when, and makes the two moves the leader's rules fix (a passing report to review, a clean approval accepted when `auto_accept` is on) | "devAgentics sent o12 to review by code-reviewer-3" |
| **Notice** | An inbox message that needs no reply: it never wakes the leader, who reads it with its next wake | "Merge check for o12 passed; review r40 handed to code-reviewer-3." |
| **Abandoned review** | A pending review ended without a verdict, because its reviewer went quiet too long, was lost or was stopped. It moves to another idle reviewer, and the gate looks past it | "review r40 abandoned: no verdict from code-reviewer-3 in 40 minutes" |
| **Carried-over approval** | With `[reviews] carry_over`, an approval that stands for a new merge candidate because only the base moved and the candidate checks passed on it; no reviewer reads it again, and the pull requests list it | "review r52 carried over from r40" |
| **Handover** | Moving the leader to another account or program, with a saved handoff | Claude to Codex when Claude's week reaches 95% |
| **Knowledge** | Notes about an area of the code in ai-memory, given to every order in that area | `tasks/main-2/knowledge/apps/knowledge-<stamp>-firmwareimage-getters-after-r527-hash-is-optiona.md` |
| **History** | The plan, execution plans and decisions committed to `.devagentics/history/<task>/` | `.devagentics/history/main-2/history.json` |
| **Legacy task** | A task from before the reviewed workflow. It runs interactive panes and merges on accept | A task started with `task start --legacy` |
