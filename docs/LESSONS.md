# Lessons

What devws learned from each fix and update: what went wrong, what it cost,
and what changed so it does not happen again. The rules in `CLAUDE.md` say
*what* to do. This page says *why*, so that a rule is not deleted by someone
who never saw the bug behind it.

Every fix adds a row here, in the same change as the fix. A feature adds one
when it taught something: a wrong assumption, a dead end, a surprise in a tool.

---

## The lessons

Newest first. **Source** is the commit or pull request that holds the fix.

| Date | Lesson | What happened | What changed | Source |
| --- | --- | --- | --- | --- |
| 2026-12-13 | A pane that can close without an event leaves stale state | A restored workspace came up with 7 squeezed panes. The saved state, five days old, still held panels the user had closed with kill-pane, which fires no `pane-exited`, so nothing re-saved it. It also had New panel's Neovim in place of the main editor, so the template's editor and the saved Neovim both came back: one pane more than saved, and the saved layout was skipped | `after-kill-pane` saves the workspace too. On restore, the template's editor stands in for the first saved Neovim when no main editor was saved. Both have tests in `test_workspace_state.sh` | `config/tmux/tmux.conf`, `config/tmuxinator/restore_state.sh` |
| 2026-12-10 | Take the art from reference mockups, not their type scale | The user's three reference images of the devws page were drawn with large type; they wanted the look, at today's sizes. Headless Chrome also never lays a page out narrower than 500px, so a 390px screenshot only crops a wider page and hides real overflow | The new look (`web_design::STYLE`) pins every font size to the old one, and a test checks them. Narrow layouts are checked inside a 375px iframe, whose `scrollWidth` is measured | `agentic/src/web_design.rs`, `web_team.rs`, `web_needs.rs`, `web_slices.rs` |
| 2026-12-08 | A lesson that bites twice in a day belongs in the gate, not in a row | #87 merged without its Linux run: an awk `-v default=` in `github_repo.sh` (the gawk trap fixed in `register_agent.sh` that morning), and a test helper whose awk exited at its match, so `tr` died of SIGPIPE and `pipefail` failed it on Linux. CI on main went red on Ubuntu | `scripts/check.sh` refuses `awk -v` with a name gawk reserves; the variable is renamed; the helper reads to the end | `3e0a329` |
| 2026-12-08 | A file lock just released can still be held for a moment | `task archive` asked the dispatcher to stop and then took `watch.lock` once. A process another thread forked in that instant held a copy of the lock until its exec, so archive refused with "a dispatcher is already running" though none ran. The other session's full test run caught it | `watch::lock_within` retries for the stop's wait, and archive uses it; a regression test holds the lock briefly from another thread | `b1e9dc5` |
| 2026-12-08 | A clean machine is the only proof of portability | The first CI runs found what this machine hid: `read -i` and `mapfile` need bash 4 while macOS ships 3.2 and the Brewfile had no bash; gawk refuses an awk variable named `default`, so removing an account failed on Linux; GNU `tr` counts bytes, so a test misread `│`; tmux attaches no client without a `TERM` | Brewfile installs bash; the awk variable is renamed; the test counts with `grep -o`; CI sets `TERM` and runs `scripts/check.sh` on macOS and Ubuntu on every pull request | `4333c74` |
| 2026-12-08 | A command on this Mac is not a command on every Mac | Registering an account ran its test turn under `timeout`, which this machine has but GitHub's macOS runner (and a Mac without Homebrew's coreutils) does not: the test turn exited 127 and the account was refused. The first CI run found it | `portable_timeout.sh`: `timeout`, else `gtimeout`, else a perl wrapper that exits 124 the same way; a regression test runs the perl path | `8794a7f` |
| 2026-12-08 | What keeps the team moving must not live in a window someone closes | The dispatcher ran as a thread of the board: quitting the board with `q` or closing its pane stopped delivery, nudges and retries for the whole team, and only the board, not `devagentics watch`, moved the leader to another account | The dispatcher is its own process (`devagentics watch`); the board starts it when none runs and shows its status (`dispatcher.status`); it hands the leader over, follows reinstalls and stops on request (`watch::stop`) | `e423116` |
| 2026-12-08 | Check what the prompt tells the agent to do before blaming the agent | `main-2` started 54 reviewers for 88 reviews. The leader's own rules said to stop a reviewer once its review was in, reviewers closed after 5 idle minutes, and `review_request` needed a named reviewer, so each review paid for a new reviewer reading the project from scratch | `review_request` without a reviewer reuses an idle one (`reviews::idle_reviewer`), reviewers stay 15 minutes, and the leader's rules say to keep them | `4f49d0a` |
| 2026-12-08 | A record that exists before its resource must be readable in that window | `spawn_agent` reserves an agent in the state before its pane opens, with an empty pane id. A board that refreshed in that moment asked devws for the state of pane "", got an error and exited, which took the task's dispatcher with it. The cross test caught it as "a second dispatcher was allowed", depending on timing | The board shows an agent with no pane yet as waiting and does not ask about it (`Board::build`); regression test `an_agent_reserved_before_its_pane_opens_does_not_stop_the_board` | `5f80cc4` |
| 2026-12-08 | A test must not read the environment it happens to run in | Run from inside a devws agent pane, `test_agent_limits` inherited `DEVWS_IN_LIMITS`, so the runner skipped its wrapper and the test failed; the gate's summary was also misread once as passing because only `tail`'s exit status was checked | The test clears `DEVWS_IN_LIMITS` in `reset`. The gate is judged by `scripts/check.sh`'s own exit status | `5f80cc4` |
| 2026-12-08 | A measurement that depends on a side channel measures nothing when the channel is off | Usage was kept only from a tmux option that managed workers never set, and only when an agent stopped cleanly. 0 of 128 agents in `main-2` had any. Bench said "128 missing, $0.32"; devws's own logs held 746.7M tokens and $301.57. The step report also dropped every agent that worked on more than one step | Each turn writes its usage to `workers/<agent>/usage.jsonl` with the order or review it served (`usage_ledger.rs`). `task report` splits it by step, and bench reads every agent's cost from `devws usage team` | `b418b62` |
| 2026-12-08 | Whatever makes a folder on disk must also say when it goes; and a ref, not a worktree, keeps a commit alive | Each review made a git worktree of its candidate in `review-candidates/` and nothing removed it: 69 of them, 6.9 GB in one task, and 69 stale worktrees in the project's git. The worktree was also the only thing keeping the dangling candidate commit from `git gc` | The reviewer reads a copied snapshot, so the checkout is removed as soon as the copy is made. A ref `refs/devagentics/candidates/<task>/<tree>` keeps the commit until its step is settled, and `task prune` and each dispatcher start sweep old checkouts and settled refs (`review_checkouts.rs`). `task archive` puts finished tasks away | `665dace` |
| 2026-12-08 | Text an agent reads must match the tools it has | Worker roles and every order told reviewed workers to run `devagentics report`, `plan show` and `ask`, shell commands only legacy panes have, because the workflow filter on role text ran for the leader only. Installed role copies never updated, so a fixed sample never reached the user | Worker prompts and orders are written per workflow (`roles::for_workflow`, `orders::order_message`); samples have `legacy` and `reviewed` parts; installed samples carry a hash stamp so an unedited copy is refreshed, and a reviewed task's start logs the roles that still name legacy commands | `665dace` |
| 2026-12-08 | Git reports a worktree by its real path | The new archive tests failed on macOS: `git worktree list` printed `/private/var/…` while the task folder was `/var/…` | `task archive` compares and moves the task folder by its canonical path | `665dace` |
| 2026-12-07 | macOS `awk -v` refuses a value with a newline | The teams' leader folders went to `awk -v`. With two teams the value held a newline, macOS's awk refused it, and the menu's Usage history printed nothing | Values with newlines go to awk through the environment. A regression test runs with two teams | #71, `b3a0ce1` |
| 2026-12-07 | `/proc` does not exist on macOS | devAgentics looked for its background processes in `/proc/<pid>/stat`, so on macOS none was ever found alive | On macOS, `kill(pid, 0)` says whether the process exists and `ps` whether it is a zombie (`background.rs`, `process_alive`) | #69 |
| 2026-12-06 | A reinstall on macOS keeps the binary's path | A running devagentics could not tell it had been replaced: Linux marks the old file deleted, macOS just puts a new file at the same path | devagentics remembers its binary's identity at start; a different file at that path is a reinstall, and the page and the leader's tools switch to it | `a7e157f` |
| 2026-12-06 | On macOS, Docker's limits are the VM's, not the host's | Check containers were sized from `/proc/meminfo`, which macOS lacks, so 4 GB containers overcommitted Docker Desktop's VM | Containers are counted against `docker info` (the daemon's CPUs and memory), once per process | `a7e157f` |
| 2026-12-06 | A test suite that only passes on one OS is a red baseline | Four suites built paths from macOS's slash-ended `$TMPDIR` and its `/var` link; one used GNU `sed -i`; test repos read the user's global excludes file | Paths are trimmed and compared by their real form, `perl -pi` replaces `sed -i`, tests ignore the user's git config. `CLAUDE.md` gained the portability rules and made `scripts/check.sh` the merge gate | `099c0a3` |
| 2026-12-06 | An error that says *no* without saying *why* costs a round trip | "lacks reviewed integration" named neither the step nor the reason, so the leader could not fix it alone | The error names the step and every reason. The rule itself did not change | #54, `1ccadd6` |
| 2026-12-04 | Idle is not the same as finished | A reviewer was closed after 5 idle minutes while its merge check (about 14 minutes) still ran, so its review failed 7 times | A background run names the agent it waits for (`waits_for`), and that agent is not idle while it runs | `bf0f752` |
| 2026-12-04 | A state nobody wakes from stalls the team in silence | The leader's asking turn ended marked "waiting for the user", an asked leader is never woken, and the team's messages piled up for 35 minutes | That case counts as the turn being over | `bf0f752` |
| 2026-12-04 | What the user asks for must not wait on the agent | A leader out of tokens never ends its turn, so a move to another account, waiting for that end, never came | A move the user asks for (`leader use`, `switch`, `restart`, turning an account off) is made at once; the leader's own requests still wait | `bf0f752` |
| 2026-12-04 | A blanket flag removes more than it meant to | The leader started with `--disable-slash-commands`, so `/compact`, `/mcp` and `/context` answered "Unknown command" | The leader keeps its slash commands and its other limits; workers keep the flag | #52, `463f8ac` |
| 2026-12-03 | Tools change their file formats under you | Codex compresses finished sessions to `.jsonl.zst`; the header only read `.jsonl`, so Codex limits showed "—" and costs $0.00 | `token_cache.pl` reads `.zst` through `zstd`, which joined the Brewfile | #48, `cccb7c1` |
| 2026-12-03 | Linux-only identity checks lock macOS users out | The devws page checked a connection's owner in `/proc/net/tcp`, so on macOS every connection was refused as another user's | It asks `lsof` for the user's own end of the connection; another user's process is not listed, so it stays refused | #49, `41508c1` |
| 2026-12-01 | A record that outlives its state lies | A step accepted once kept its "accepted" record after a plan revision reopened it, so every later accept returned "Accepted." and recorded nothing (four tries) | A revision that reopens a step drops its accepted record, and recovery ignores a record whose step is open again | `a574499` |
| 2026-12-01 | A plain line read is not a key read | The image dialog read a line, so mouse-wheel events arrived as typed text | The dialog reads raw keys with mouse capture and closes only on Enter, Esc or q | `7606e10` |
| 2026-11-30 | The user's attention is the scarcest resource | A worker's question to the leader showed under NEEDS YOU as internal shorthand, though only the leader answers it | NEEDS YOU holds only what is the user's. The leader's escalation states the decision, the options and its recommendation in plain words | `5dd43b5` |
| 2026-11-30 | A long-lived server must follow reinstalls | The page server outlived a reinstall, could not read a newer state, and left the user's team out without a word | The page restarts as the new build after a reinstall, and a team whose state cannot be read is shown with why | `c82b650` |
| 2026-12-08 | The most expensive agent should be woken only for judgment | The leader used about half a run's tokens, and every queued message woke it, though many needed nothing and two had a fixed answer in its own rules | Messages carry a route. Notices never wake the leader, the rest settle for 30 s, and code sends passing reports to review (and accepts clean approvals when the task allows) through the leader's own functions. `bench` counts the wakes | phase 6a |
| 2026-12-08 | Every wait needs an owner and a clock | A pending review whose reviewer never submitted stayed pending forever, kept the reviewer open and held its step, and nobody was told | The dispatcher reminds a reviewer quiet for 20 minutes and moves its review at 40, or at once when it is gone. The abandoned record sits beside the reviews, not in them, because `Review` refuses unknown fields and an older build must still load the state | phase 6b |
| 2026-12-08 | Relax a guarantee only where it is visible and measured | Approvals went stale whenever another step merged, and each cost a whole new review, though the step's change was the same | `[reviews] carry_over` (off by default) keeps an approval for a base that moved beside it: same patch, no shared file, candidate checks required and passing. Each carry is in the pull requests and in `bench` beside escaped defects | phase 6c |
| 2026-12-14 | Two kinds of workspace must never share a name | An agent team opened on a folder whose own workspace was open never appeared: both were `dev-<folder>`, tmuxinator silently attached to the open one, and devws marked it with the team's task, so the folder's workspace looked like a team with no leader or board | The team's workspace is `dev-<folder>-team`; `devws open --task` refuses a session of another template instead of marking it; a task that named the folder's workspace moves to the team's when reopened (its leader was looked for among that workspace's panes) and the stray mark is cleared | fix/agentic-team-own-workspace |
| 2026-12-15 | A worker that waits for the user must be recorded as waiting | A planner sent its first grilling round with `ask_user` and ended its turn; `ask_user` only put a line in the leader's inbox, so the watcher saw an idle agent with an open order and logged it as stopped without reporting. The user's answers had no way back into it: the leader stopped it, and the next planner had to start the interview over and waited for the host load | `ask_user` records an open question for the user (`questions::ask_user`), one round at a time; the leader answers it with `answer_question`, which types the user's words into the same planner. A waiting planner is no longer taken for a stalled one | fix/planner-waits-for-user |
| 2026-12-15 | Work the user accepted waited for the end of the task to reach main | The user had to ask each time for a push; `open_prs` worked only once every step was accepted and needed an approval per call, so a validated slice sat on the local branch and the pull request opened against whatever base `gh` picked | A new task has a `publish` setting (on): each slice's Yes pushes in the background and updates one draft pull request per repo against the remote's default branch, with a Progress section rewritten each time; `open_prs` publishes what is accepted so far without approval and marks the pull requests ready when everything is done. Pushes are never forced | feat/agentic-publish-to-main |

---

## What keeps coming back

Patterns that more than one row above shares. When a new lesson fits one, the
fix is probably a rule or a tool, not one more patch.

- **macOS is not Linux.** `/proc`, `awk -v`, `sed -i`, `$TMPDIR`, `/var`
  (twice: test paths, then git's worktree paths), Docker's VM: seven rows. The rules are in `CLAUDE.md`; `scripts/check.sh` on
  both systems is what holds them.
- **Long-lived processes and reinstalls.** A server that started before
  `./install.sh` runs the old code against new state. Anything that outlives a
  reinstall must notice it and hand over.
- **The team stands still in silence.** Idle that is not finished, a wait no
  event ends, a request queued behind a turn that never ends. Each new state
  needs an answer to "what wakes it?".
- **Say why.** An error, a refusal or a question to the user names what, why
  and what to do next.

---

## How to add a lesson

In Claude Code, run `/lessons` after a plan execution or a fix: the skill in
`.claude/skills/lessons/` finds what changed and writes the rows. By hand:

1. Fix the bug with its regression test, as `CLAUDE.md` asks.
1. Add a row at the top of the table: the date, the lesson in one line, what
   happened (with the cost: minutes lost, retries, who saw it), what changed,
   and the pull request or commit.
1. Decide whether the lesson should become a tool or a test (preferred) or a
   rule in `CLAUDE.md`. A rule that only lives in text tends to be broken
   again; one that a check enforces holds.
1. If the row fits a pattern above, say so there; if three rows share a new
   one, add it.

Write the lesson so that someone who never saw the bug understands why the
code is the way it is.
