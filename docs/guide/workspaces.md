# Workspaces

A workspace is one project folder in its own tmux session: the sidebar, the
editor, the agent and a terminal. The menu's **Workspace** tab (`C-b Space`)
opens, starts and closes them; the sidebar lists the open ones; click one,
or move to it and press `Enter`, to go there.

## The start screen

**⎇ Open or start a workspace** in the menu, or `devws` with no folder:
outside tmux, when a workspace is already running, `devws` joins the first
one instead (an agent team's Floor and Seniors sessions are part of their
workspace and are skipped); use the menu there to open another.

```
devws >
  ⎇ Branch from GitHub…
  ⌂ Open a local folder…
  ↓ Clone another repo (URL / owner/repo)…
  PhiPlanner   feat/login-page   ● changes · PR open   2h ago
  PhiPlanner   fix/crash         ✓ clean               yesterday
```

- **A recent folder** (newest first, then branch folders never opened)
  starts at once with the agent and editor it had, or switches to it when it
  is already open.
- **⎇ Branch from GitHub…**
  1. **Repo:** the owner first (**★ My repos**, then each organization),
     then the repo. Cloned ones come first, marked `●`. The lists are kept
     an hour; **↻ Refresh the list** asks GitHub again. `Esc` goes back.
  2. **Branch:** one already on GitHub, newest first, freshly fetched: it
     gets a folder of its own, tracking GitHub's branch, or its folder
     reopens when it has one (marked `● folder`). Or **+ New branch…**: its
     kind (feat, fix, chore, refactor, docs) and a few words: `feat` +
     "Login page" makes `feat/login-page`. **Custom name…** takes any name.
     A name that already exists is refused (pick that branch from the list
     to open it).
     Then **Base**: the branch the new one starts from. The repo's last
     used base comes first, then GitHub's default branch, so Enter keeps
     it; a repo whose work starts from another branch (such as
     `production/panel-api`) is asked once and offers it first after that.
     `Esc` on the kind goes back to the branches.
  3. **Agent and editor.**
- **⌂ Open a local folder…** lists the folders in `~/Projects`
  (`DEVWS_PROJECTS`), each git repo with its branch, or **✎ Type a path…**
  for any other (Tab completes). The folder opens as it is, no branch made;
  devws asks for the agent and editor. Same as `devws <folder>`.
- **↓ Clone another repo…** takes any repo by URL or `owner/repo`.

It needs [gh](https://cli.github.com) logged in (`gh auth login`); the
installer offers it. Without it, the repo list fails with "gh could not
list your repos (is it logged in? gh auth login)"; recent folders still
open.

### Where branch folders live

```
~/.devws/                          DEVWS_HOME
  acme/my-app/
    .bare/                         the clone (hidden, fetched each time)
    .shared/                       untracked files every branch gets
    my-app-feat-login-page/        a folder per branch (a git worktree)
    my-app-fix-crash/
```

There is no main checkout to keep up to date: every task gets its own
folder.

### Untracked files (`.shared`)

A branch folder only has what git tracks, so each repo keeps the files git
ignores but the app needs (`.env`, `deploy/.docker-env`, a SQLite database)
once in `.shared/`, laid out like the repo. Every branch folder gets a link
to each, so editing `.shared/backend/.env` reaches every branch. Databases
(`*.sqlite`, `*.sqlite3`, `*.db`) are copied instead, so each branch has its
own data. A file already in the folder is never replaced.

A repo's first workspace asks where to import them from: your checkout of
the same repo in `~/Projects` (`DEVWS_PROJECTS`), another folder, or Skip.
It then lists that folder's ignored files, all ticked (packages, caches and
builds left out).

## Other workspaces

- **+ New folder workspace**: a workspace on any folder you type (Tab
  completes). Same as `devws <folder>`.
- **⑂ New worktree workspace**: a second checkout of the current repo, so
  two agents never edit each other's files. Pick a branch (local, or a
  remote one, then tracked) or **+ New branch…**, asking its **Base** as
  above (off the current HEAD when the repo has no GitHub branches). The
  folder goes beside the repo (`~/Projects/my-app-feat-login`); a branch
  that already has one opens it again. Same as `devws worktree <branch>`.
- **⌂ Open folder in…**: the workspace's folder in Finder, Zed or VS Code.

## Workspaces of several apps

One piece of work often needs several apps at once: an Orbit change touches
orbit-back, orbitflow-front, ekko, pusherService and WhatsUp. A **workspace of
several apps** puts them together under one name, such as
`Orbit · ticket calls`. Each app keeps its own app session (its own branch,
agent and editor), and one app session can be in several workspaces: for a
change to orbit-back only, make a new workspace with a new orbit-back branch
and add the ekko, pusherService and WhatsUp sessions already running.

- **◫ New workspace of several apps…** (menu, Workspace tab) asks its name,
  then its apps one at a time: the app (a repo devws manages, or a folder it
  opened), then one of its open sessions, one of its branch folders, or
  **＋ New branch…** (made from a base you choose, as ⑂ New worktree
  workspace does). **✓ Done** ends it. Nothing is started: an app opens when
  you go to it.
- **◫ Add to a workspace…** (Space on a sidebar row) adds that app session to
  a workspace, or to a new one.

Each workspace is a folder, `~/.devws/workspaces/<name>/`, holding a link to
each app's folder (`orbit-back-feat-cart → ~/.devws/UniglovesBR/orbit-back/orbit-back-feat-cart`).
It is only for organization: removing a link or the whole folder never
touches the apps.

## The system monitor

**▤ System monitor** (Workspace tab of the menu) opens one workspace for the
machine, `dev-system`, at once: the sidebar,
[btop](https://github.com/aristocratos/btop) (processes, CPU, memory, disks,
network) across the top, and under it a log pane beside
[lazydocker](https://github.com/jesseduffield/lazydocker) (containers,
images, their logs).

Once it is open, the log pane asks which log to follow, in a box inside the
pane, and has the focus: only the log pane waits for the answer, while btop,
lazydocker and the sidebar work as usual (click or move to them, then back).

The list:

- the logs you followed before, then the `*.log` files under `/var/log` and
  the open workspaces' folders;
- **⌕ Search files…**: every file under `~` and `/var/log`, to find by name;
- **✎ Type a path…**: any file (Tab completes).

Esc in the list follows the log it followed last time. The pane runs
`tail -n 200 -F <file>`; **Ctrl-C** stops it and asks again, with
**✎ Edit the command** first: another file, more lines, a filter
(`tail -F /var/log/syslog | grep -i error`). Enter runs the edit and keeps
it. Choosing **System monitor** while it is open takes you to it. The command
is remembered, so after a restart the system workspace comes back following
the same log, without asking.

btop and lazydocker come with `./install.sh --deps`; a pane whose tool is
missing says so, and one you quit (`q`) waits for Enter to start it again.

## Templates

A workspace of your own making, kept to open again on any folder (the
Templates tab of the menu):

- **□ New empty workspace** asks nothing: it opens at once in your home
  folder, as `empty` (`empty-2`, … when that one is open), with the sidebar
  and one shell. Split it
  (**▣ New panel**, or tmux's own keys), run in each pane what it is for, and
  arrange them.
- **⤓ Save as template** keeps the workspace you are in as a template, under
  the name you give: its layout and, for each pane, what runs in it: a shell
  stays a shell, a program you started in one (`npm run dev`, `htop`…) is
  started again, in the same folder under the workspace's. devws's own panes
  (the sidebar, an editor, an agent) start as devws starts them. A workspace
  opened from a template follows the one you save it as.
- **▶ Open a template** lists devws's own templates first (the folder
  workspace, the system monitor, an agent team, the empty workspace), each
  opening as its own menu action does, then the ones you saved, which open
  on a folder you choose, under a name you choose.
- **✎ Edit a template** opens its file in your editor (`$EDITOR`, Neovim
  otherwise). A pane is one line under `panes:`; change its command freely.
  A pane more or fewer needs the `layout:` to match: arrange the workspace
  and save it again instead.
- **× Delete a template** removes it; workspaces opened from it stay open.

Templates are tmuxinator files in `~/.tmuxinator/templates/<name>.yml`. A
workspace opened from one, or an empty one, comes back from its template
after a restart (no agent conversation to resume). `blank`, `dev`, `system`
and `agentic` are devws's own templates' names.

## Closing and leaving

- **× Close workspace** closes the workspace you choose. Closing the one you
  are in moves you to the one you used last; only the last one leaves
  devws.
  - **A branch or worktree folder** asks whether to remove the folder too
    and keeps it unless you type `y`. One with only untracked files lists
    them and offers to delete the folder with them (`y`); one with a changed
    tracked file is always kept, and devws lists the changes. The repo's
    shared files (`.shared`) linked into the folder do not count. The branch
    and its commits are never deleted.
  - **A branch running in jungleforge** asks whether to switch its apps
    back to main (the default), stop them, or leave them running.
- **⏏ Detach (workspaces keep running)** (`C-b d`, `devws detach`) leaves
  devws with everything still running; `devws` brings you back.
- **⌫ Tidy up merged branches** (`devws tidy`) lists the branch folders
  under `~/.devws` whose PR is merged or closed, with no changes and no
  workspace open on them, all ticked (`Tab` unticks one), and removes them
  as a background job. The branches stay.

## The sidebar

The open workspaces are listed in sections, each shown only when it has one:

- **SYSTEM**: the [system monitor](#the-system-monitor), with the log command
  it follows in place of an agent and editor;
- **WORKSPACES**: your [workspaces of several apps](#workspaces-of-several-apps),
  each with its app sessions;
- **APPS**: the dev workspaces in no workspace of several apps, and the tasks a
  program groups;
- **TEAMS**: the [agent teams](agentic.md), each with its task, groups and
  agents.

Each dev workspace shows its folder, branch, agent and editor:

- dark grey: the workspace you are in; lighter grey: the selected row,
  which starts on the workspace you are in each time you go to one (so
  until you move it, there is one bar);
- yellow `●`: uncommitted or untracked changes; green `✓`: clean;
- `· PR draft`, `· PR open`, `· PR merged`, `· PR closed`: its pull request
  (checked every few minutes);
- `· ▶ running`: jungleforge runs its branch;
- the agent's state: `⠋` working, `● needs you`, `✓ done` ([Agents](agents.md));
- `· paused`: frozen while unused (below).

In **WORKSPACES** each workspace of several apps is a heading, in bold cyan:
`▸ Orbit · ticket calls (5)` with how many of its agents work, wait for you
or are done. It opens and closes as a repo's heading does, and the ones
holding the app session you are in start open. Inside, its open app
sessions show as everywhere (branch, state, agent and editor), and its apps
with no session open show dim: `○ ekko · main`, `not open` and what is left
in the folder; `Enter` starts one with the agent and editor it had. One
app session can be under several workspaces. `Space` on a workspace's
heading adds an app, renames it or deletes it (only its folder of links);
`Space` on one of its app sessions also offers **− Remove from this
workspace** (the session keeps running).

In **APPS** each dev workspace sits under its repo's heading, in bold
green: `▸ orbitflow-front (3)` with how many of its agents work (`⠋2`), wait
for you (`●1`) or are done (`✓3`). Every branch of a repo (its worktrees, or
its main folder and a worktree) shares one heading; a folder outside git has
one of its own. Under an open heading each workspace shows its branch (`├`,
`└` for the last) and, below, its agent and editor. Headings start closed,
except the one of the workspace you are in; `→`, `←`, `Enter` or a click
opens or closes one, and it stays so in every workspace's sidebar. Typing a
search finds workspaces inside closed headings.

After them, **▸ CLOSED APPS (N)** lists every branch folder under
`~/.devws` that no workspace is open on, so you can close a workspace and
still find its folder. Inside it they are in two groups:

- **Unfinished**: a yellow `●` and what is left in it: `4 changes`,
  `1 not pushed`, `PR open` or `PR draft`, `not merged` (pushed, with no PR,
  and not on the default branch). Open at first.
- **Clean**: a green `✓`, nothing left. Closed at first.

Each row shows its repo and branch (`● orbit-back · feat/cart`), and below
what is left. Closing a workspace adds its folder at once and reopening one
takes it off; the whole list is checked again in the background every 10
minutes, for PRs merged or branches pushed elsewhere. The headings open and
close like a repo's. `Enter` or a click on a row reopens its workspace with
the agent and editor it had; `Space` offers **▶ Reopen**, **≡ Show changes**
(status, unpushed commits and diff) and **✕ Remove folder…** (asks first;
the branch is kept, and a folder with uncommitted changes to tracked files
is kept). **⌫ Tidy up** removes the clean ones whose PR is merged or closed,
all at once.

Workspaces a program groups under a task (`devws open --task`, [Commands](commands.md#for-programs-agent-commands))
come after the others in **APPS**, under a `▸ <task>` heading; `Enter` on
the heading goes to the task's first workspace.

**☰ Menu** at its top opens the devws menu. `devws menu toggle` (or
`open`/`close`) shows or hides it.

`Space` on a row opens that workspace's actions, without going to it:

- its app: **⚒ Set up JungleForge** or **＋ Configure to run** until it can
  run ([JungleForge](app.md#configure-a-repo-to-run)); then **▶ Run this
  branch**, or, while it runs, **■ Stop**, **≡ Logs**, **⌘ Shell** and
  **⇡ Migrate**; **⇄ Switch running branch** and **⚙ App settings**;
- **✓ Commit (agent)**, **↑ Push / PR**, **↻ Restart agent**, **! Go to
  waiting agent**, **⌂ Open folder in…**;
- **⎇ Open or start a branch**, **⑂ New worktree workspace**, **+ New folder
  workspace**, and **× Close this workspace**.

Logs, Shell and Commit go to the workspace first: they show there.

## After a restart

Open workspaces are saved as they change (`~/.devws-state/sessions.tsv`):
their folder, agent and editor, the layout, extra panels, the database pane
and the sidebar. The first `devws` that finds no tmux server reopens them,
each agent continuing its last conversation, then opens what you asked for.

```sh
devws restore              # reopen them by hand, and go to the first
devws restore --no-attach  # reopen them in the background
devws save                 # save now
devws fresh                # forget them
```

`DEVWS_AUTO_RESTORE=0` turns the automatic restore off. A folder that no
longer exists is skipped with a message; an agent or editor no longer
listed falls back to the default; programs you started in a terminal are
not restarted (the terminal comes back at a prompt in its folder).

## Paused workspaces

A workspace you have not looked at for 15 minutes (`DEVWS_SUSPEND_AFTER`),
whose agent is idle or done, is frozen: its agents, editor and sidebar stop
using the CPU, and its sidebar row says `· paused`. Switching to it wakes it
at once. A workspace whose agent works or needs you is never frozen, and
terminals keep running (they may serve or watch something). Memory stays in
use.
