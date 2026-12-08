# Glossary

| Term | Meaning |
|---|---|
| **Task** | One piece of work for a team: a branch, its repos, and its folder `~/.devagentics/tasks/<id>/`. Its id is the task branch name, made unique (`main-2`) |
| **Task branch** | The branch accepted work merges into. Pull requests are opened from it |
| **Leader** | The team's CTO: plans with you, reads code, gives orders, reviews and accepts. Writes no code. A Claude leader has no shell; a Codex leader only a read-only sandbox |
| **Worker** | Any agent the leader starts: a senior or a floor role, in its own pane |
| **Group** | Where a role sits: `cto` (the leader), `senior` (planner, code-reviewer, infra, designer, expert) or `floor` (the roles that write). Accounts are turned on or off per group |
| **Role** | A Markdown file with front matter (program, model, effort, group, `writes`) and the agent's instructions |
| **Floor** | The roles that write code, one step at a time |
| **Expert** | A senior that writes. It takes a step the floor failed 3 times |
| **Baseline** | The approved plan (`Application`): goal, non-goals, decisions, scopes, items, milestones |
| **Revision** | A change to the baseline: proposed, then approved by you or the leader depending on what it changes |
| **Item** | One unit of work in the baseline, with its **contract**: files, behavior, acceptance, tests |
| **Step** | An item being worked: ordered, reported, accepted, failed… |
| **Order** | One instruction to one agent for one step: what to do, allowed files, `read`, `targets`. Has an id (`o672`) |
| **Amendment** | Widening an open order's allowed files, keeping its id |
| **Lane** | An area of the code with its own worktree and branch (`lanes/<name>`). Lanes never share files |
| **Seat** | A writer's place in a lane. A lane holds up to `max_seats` writers at once |
| **Snapshot** | The copy of the project a container sees: only `source_paths`, minus secrets, data and protected paths |
| **Runner** | What runs commands and checks in Docker containers on a snapshot, with no network |
| **Preflight** | The isolation check an image passes in a real container before the runner uses it |
| **Check profile** | A named check (`lint`, `test`…) with a command and an environment, per repo, optionally per lane |
| **Targets** | The files an order's checks focus on (`DEVAGENTICS_TARGETS`). The merge candidate always runs the whole suite |
| **Evidence** | A check result bound to one order, one commit and one configuration. Stale when any changes |
| **Merge candidate** | A lane merged onto the task branch, built for review and checked before anything merges |
| **Review** | A code-reviewer's verdict (approved, or changes needed) on one exact candidate revision |
| **Accept** | The leader keeps a step's work: the approved candidate merges into the task branch |
| **Merge record** | What a merge changed, kept so a slice's merges can be reverted |
| **Failure** | Why a step's attempt failed, with a kind that says whether it counts as an attempt |
| **Diagnosis** | The leader's cause, evidence and change, needed to order a step again after a failure |
| **Attempt** | One order of a step whose work could fail. A step has `max_attempts` |
| **Exhausted** | A step that failed after every attempt and the automatic retry |
| **Pairing** | You and the leader fixing an exhausted step together. The leader works through a pair agent |
| **Milestone** | A group of items validated together on the integrated code |
| **Not verified** | What a milestone's checks did not cover, written by the leader and shown in the pull requests |
| **Slice** | A small milestone (at most 3 items) that ends in a check card you do in about five minutes |
| **Internal slice** | A slice with no visible result. Checks and reviewers validate it without you |
| **Check card** | What a slice asks you to do: what to open, at most 5 steps, and what you should see |
| **Verdict** | Your answer to a check card: Yes, Change (a follow-up slice) or No (its merges are reverted) |
| **Grill** | The leader's questions before a slice, at most 7, each with its recommendation |
| **Design references** | Images or mockups a designer proposes, which you approve before it plans |
| **Preview** | A running copy of front-end work you can open, or a set of screenshots |
| **Dispatcher** | The once-a-second loop inside the board: delivery, nudges, lost agents, retries, handovers |
| **Inbox** | The messages waiting for the leader, read with `leader_inbox` |
| **Handover** | Moving the leader to another account or program, with a saved handoff |
| **Knowledge** | Notes about an area of the code in ai-memory, given to every order in that area |
| **History** | The plan, execution plans and decisions committed to `.devagentics/history/<task>/` |
| **Legacy task** | A task from before the reviewed workflow. It runs interactive panes and merges on accept |
