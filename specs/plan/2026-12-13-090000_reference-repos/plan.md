# Other projects and other teams: a team reads (never writes) another project, and leaders talk to each other

**Status:** Built (branch `feat/linked-teams`). Differences from the plan:
- A folder that holds devws's `.bare` beside its worktrees (as `~/.devws/<owner>/<project>`) is read through that `.bare`.
- A clone is `--single-branch`, fetched again by URL into its branch when over 5 minutes old; a failed fetch keeps the last one, so the reference stays readable offline.
- **No linking (changed after the first build, at the user's request: "I need that each one know the others and can talk automatically").** Every task of the same devAgentics home is another team: `task_status` lists them as `other_teams` (id, branch, workspace, repos), any leader messages any of them with `message_team`, and reads their repos as `<team>/<repo>`. `link_team`, `devagentics task link|unlink` and `linked_teams` were removed. Points 6, 8 and 9's "only linked teams", and the link items under Approach and Tests below, are superseded by this.
- Messages log a new kind, `team`; old builds skip lines they cannot parse.
- Another team's repos are read under the built-in rules, like references, not with that team's runner rules.
- The worker's full `status` lists the reference repos it can read.

## Context

The publisherProvider leader was asked to plan a Rust desktop rewrite as a new project, and said: "What I can't do from here… My tools only reach this project." The new project's team has the same gap the other way: it must read publisherProvider (its contract, its sample answers, its pages) to port them, and copy what it can reuse, but it has no way to.

Today a team reads code only in its task's own repos:
- the leader through `read_file`, `search_code`, `git_log` and `git_diff` (`code_access.rs`: committed objects only, never secrets, data or protected paths);
- workers through their snapshot of the task's repos.

`add_repo` exists, but it adds a repo to *write* in: a worktree on the task's branch.

## In plain words

1. **You give a task a reference repo**, read-only. It can be a folder with a git repo, `owner/repo`, or a URL, at a branch you name:
   ```
   devagentics task reference system-observer-desktop add ~/.devws/IvaStival/publisherProvider --branch feat/system-observer
   ```
   It is listed by name (`publisherProvider`) in `task_status` and on the board. `devagentics task reference <task> list|remove <name>` manages them.
2. **The leader can ask for one too.** It has a new tool `add_reference_repo`, which needs your approval like `add_repo` does. The leader of the desktop project could say "I need publisherProvider to read the contract" and you approve it once.
3. **The leader reads it with the tools it already has.** `read_file`, `search_code`, `git_log` and `git_diff` take `repo: "publisherProvider"`, and that reads its branch's latest commit.
4. **Workers read it too.** The worker tool gets two actions:
   - `reference_read` (a file or a folder listing);
   - `reference_search`.

   A worker that ports a page reads the original there and writes its own version in its own project. Copying is reading then writing: the reference itself is never changed.
5. **Read-only by construction.**
   - Only committed files are read, through git, never a working folder. Nothing is ever written to the reference.
   - The same rules as for the task's own code apply: never `.env`, keys, data or dependency folders.
   - A reference from `owner/repo` or a URL is a bare clone inside the task's folder, refreshed when it's read, at most every 5 minutes.

## Leaders talk to each other (linked teams)

6. **You link two tasks.** For example, `devagentics task link system-observer-desktop feat-system-observer`, or the leader asks with a new `link_team` tool that needs your approval. A link works both ways and stays until `devagentics task unlink`.
7. **Linked leaders message each other** with a new leader tool, `message_team` (`team`, `text`):
   - the other leader gets it in its inbox, as "From the leader of feat-system-observer: …", and is nudged like for any other message;
   - it answers with `message_team` back;
   - you see the exchange in both teams' logs and on the board's activity.

   Example: the desktop leader asks "Which of your sample answers covers a dead-lettered delivery?" and the observer's leader answers with the file names.
8. **A link also gives read access:** each team gets the other's repos as reference repos at its task branch, so a question can point at a file and the other leader can read it.
9. **What stays apart.** A leader can't order, stop or approve anything in the other team. Messages are words, never commands, and each leader decides what to do with them in its own team. Only linked teams can message each other.

## Approach

- `task.rs`: `Config.reference_repos: Vec<ReferenceRepo { name, source, branch }>`, where `source` is the folder or the bare clone. Old tasks get an empty list (`serde(default)`).
- New `reference_repos.rs`: `add(task, spec, branch)`, `remove`, `list`, and `resolve(task, name) -> (git dir, commit)`.
  - A folder must be a git repo and is read in place, by its git objects.
  - `owner/repo` or a URL is cloned bare to `<task>/reference-repos/<name>.git`, with `git fetch` on read when older than 5 minutes.
  - The branch must exist. The name must differ from the task's repos.
- `code_access::resolve`: a `repo` naming a reference resolves to its branch's commit, with `config: None` (the built-in secret and data rules) and the label "reference publisherProvider at feat/system-observer". `at` (a lane, an order) doesn't apply to it and is refused with a reason.
- `mcp.rs`:
  - the `repo` description of the four read tools names the reference repos;
  - the new `add_reference_repo` tool (`spec`, `branch`, `approval_id`) has the External effect, so it needs your approval like `add_repo`.
- `worker_tools.rs`: `reference_read` and `reference_search` call `code_access::read_file` and `search_code` with the reference, and are listed in the tool's description.
- `main.rs`: `devagentics task reference <task> add|list|remove`.
- `workflow::status` / `task_status`: `reference_repos: [{name, branch, commit}]`.
- Links: `Config.linked_teams: Vec<String>` (task ids), written on both tasks by `devagentics task link|unlink`, and by `link_team` (External effect, so it needs your approval). A linked team's repos resolve as reference repos named `<team>/<repo>`, at that task's branch.
- `message_team`: checks the link, then appends to the other task's `leader_inbox` through `say_routed`, labelled with the sender, and logs `Kind::Leader` in both logs ("to feat-system-observer: …" / "from system-observer-desktop: …"). The other task's dispatcher nudges its leader as for any inbox message.
- The leader's role guide (`roles/leader.md`): when to ask for a reference and how to give workers what to read.
- Docs: `CLI.md`, `STATE.md`, and the leader tools in the MCP docs.

## Tests first

- add a folder reference at a branch: it is listed; the leader's `read_file` with `repo` reads its file at that branch; `.env` there is refused; `search_code` finds a word in it.
- a name equal to a task repo, a missing branch, or a folder that isn't a git repo is refused with the reason.
- a worker's `reference_read` reads it; there is no way to write to it (no checkpoint, nothing in the worker's snapshot).
- a bare clone from a URL (a local `file://` repo in the test) is read, and a new commit on its branch is seen after a refresh.
- `add_reference_repo` without approval is held for the user, like `add_repo`.
- remove: the tools refuse the name afterwards.
- link two tasks: both list the link; `message_team` puts the text in the other leader's inbox with the sender, and logs it in both; an unlinked team is refused; after unlink, messaging is refused.
- a linked team's repo is readable as `<team>/<repo>` at its task branch, and never writable.

## Verification

`cargo test`, `scripts/check.sh`, install; on the live machine add publisherProvider (`feat/system-observer`) as a reference to a scratch task and read `docs/11-install.md` through the leader's `read_file` with `repo`.
