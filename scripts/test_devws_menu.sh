#!/usr/bin/env bash

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
tmp_dir="${TMPDIR:-/tmp}"
TEST_ROOT="$(cd "$(mktemp -d "${tmp_dir%/}/devws-menu.XXXXXX")" && pwd -P)"
SCRIPTS="$ROOT/config/tmuxinator"
REAL_TMUX="$(command -v tmux)"
SOCKET="devws-menu-test-$$"

cleanup() {
  "$REAL_TMUX" -L "$SOCKET" kill-server 2>/dev/null || true
  rm -rf "$TEST_ROOT"
}
trap cleanup EXIT

fail() {
  printf 'devws menu test failed: %s\n' "$*" >&2
  exit 1
}

# Every tmux call goes to an isolated server. ~/.tmuxinator holds the real
# menu and actions, and logging stand-ins for the scripts the actions call.
mkdir -p "$TEST_ROOT/bin" "$TEST_ROOT/home/.tmuxinator" "$TEST_ROOT/calls"
# A popup needs a client, which the tests have none of: it is recorded.
cat > "$TEST_ROOT/bin/tmux" <<EOF
#!/usr/bin/env bash
[ "\$1" = display-popup ] && { printf '%s\n' "\$*" > "$TEST_ROOT/calls/popup-command"; exit 0; }
exec "$REAL_TMUX" -L "$SOCKET" -f /dev/null "\$@"
EOF
# fzf answers from a queue, one line per call (after the query line that
# --print-query adds); an empty answer is Esc (130, as fzf). The agent
# folders it offers are recorded.
cat > "$TEST_ROOT/bin/fzf" <<EOF
#!/usr/bin/env bash
# Whether the menu marked a popup open while it asks (devws_menu.sh).
[ -e "$TEST_ROOT/devws-popup-$(id -u)" ] && echo open > "$TEST_ROOT/calls/popup" || echo closed > "$TEST_ROOT/calls/popup"
cat > "$TEST_ROOT/calls/fzf.input"
answer="\$(head -n 1 "$TEST_ROOT/fzf.answers")"
# Portable: BSD sed needs -i '', GNU sed reads that '' as a file.
tail -n +2 "$TEST_ROOT/fzf.answers" > "$TEST_ROOT/fzf.answers.next"
mv "$TEST_ROOT/fzf.answers.next" "$TEST_ROOT/fzf.answers"
case " \$* " in *" --print-query "*) printf '\\n' ;; esac
[ -n "\$answer" ] || exit 130
printf '%s\\n' "\$answer"
EOF
# tmuxinator records the workspace it was asked to start.
cat > "$TEST_ROOT/bin/tmuxinator" <<EOF
#!/usr/bin/env bash
printf '%s\n' "\$*" > "$TEST_ROOT/calls/tmuxinator"
EOF
chmod +x "$TEST_ROOT/bin/tmux" "$TEST_ROOT/bin/fzf" "$TEST_ROOT/bin/tmuxinator"
mkdir -p "$TEST_ROOT/home/.claude" "$TEST_ROOT/home/.claude-work"
for script in devws_menu.sh workspace_actions.sh workspace_panes.sh session_picker.sh agents.sh worktree.sh recent.sh picker.sh \
  github_repo.sh shared_files.sh .env; do
  ln -s "$SCRIPTS/$script" "$TEST_ROOT/home/.tmuxinator/$script"
done
for script in toggle_layout.sh minimize_panes.sh header_toggle.sh open_database.sh follow_mode.sh register_agent.sh \
  new_panel.sh move_panel.sh save_state.sh refresh_devws_pickers.sh git_actions.sh jungleforge.sh job.sh agentic.sh \
  ghostty_theme.sh; do
  cat > "$TEST_ROOT/home/.tmuxinator/$script" <<EOF
#!/usr/bin/env bash
printf '%s\n' "\$*" > "$TEST_ROOT/calls/$script"
EOF
  chmod +x "$TEST_ROOT/home/.tmuxinator/$script"
done
# workspace_template.sh has one saved template, watch, and logs the rest.
cat > "$TEST_ROOT/home/.tmuxinator/workspace_template.sh" <<EOF
#!/usr/bin/env bash
case "\$1" in
  list) printf 'watch\n' ;;
  file) printf '%s\n' "$TEST_ROOT/watch.yml" ;;
  *) printf '%s\n' "\$*" >> "$TEST_ROOT/calls/workspace_template.sh" ;;
esac
EOF
chmod +x "$TEST_ROOT/home/.tmuxinator/workspace_template.sh"
# jungleforge.sh answers its questions from jf.<question> files and logs the
# rest (run, stop…), one call per line; it is set up unless jf.missing exists.
cat > "$TEST_ROOT/home/.tmuxinator/jungleforge.sh" <<EOF
#!/usr/bin/env bash
case "\$1" in
  available) [ ! -e "$TEST_ROOT/jf.missing" ] ;;
  apps) cat "$TEST_ROOT/jf.apps" 2>/dev/null ||
    { echo "devws jungleforge: Not configured to run: choose Configure to run" >&2; exit 2; } ;;
  configured) [ -e "$TEST_ROOT/jf.apps" ] ;;
  # As jungleforge's: deploy/ with its .docker-env, in the app's folder.
  scaffold) printf '%s\n' "\$*" >> "$TEST_ROOT/calls/jungleforge.sh"
    mkdir -p "\$2/deploy" && printf 'APP_CONTAINER=\$4\n' > "\$2/deploy/.docker-env" ;;
  targets | running | settings) cat "$TEST_ROOT/jf.\$1" 2>/dev/null ;;
  # A value "taken" is refused, as a port another app has.
  set) printf '%s\n' "\$*" >> "$TEST_ROOT/calls/jungleforge.sh"
    [ "\${@: -1}" != taken ] || { echo "devws jungleforge: 8092 is already phi-planner's APP_HTTP_PORT" >&2; exit 2; } ;;
  *) printf '%s\n' "\$*" >> "$TEST_ROOT/calls/jungleforge.sh" ;;
esac
EOF
chmod +x "$TEST_ROOT/home/.tmuxinator/jungleforge.sh"
# git_actions.sh answers the PR question "no".
cat > "$TEST_ROOT/home/.tmuxinator/git_actions.sh" <<EOF
#!/usr/bin/env bash
printf '%s\n' "\$*" > "$TEST_ROOT/calls/git_actions.sh"
[ "\$1" = ask-pr ] && printf 'no'
exit 0
EOF
chmod +x "$TEST_ROOT/home/.tmuxinator/git_actions.sh"
# TMPDIR keeps the popup flag apart from a real menu's.
export PATH="$TEST_ROOT/bin:$PATH" HOME="$TEST_ROOT/home" TMPDIR="$TEST_ROOT"
# As if ai-memory were not installed, whatever this machine has.
export DEVWS_AI_MEMORY=devws-no-ai-memory
unset TMUX

MENU="$HOME/.tmuxinator/devws_menu.sh"
tmux new-session -d -s dev-menu -x 120 -y 30 'sleep 600'
PANE="$(tmux display-message -p -t dev-menu: '#{pane_id}')"
# A normal workspace has an editor panel; the items that arrange around it show.
tmux set-option -p -t "$PANE" @devws_role editor

# Runs the menu the way the popup does: inside the workspace's tmux session.
menu() {
  TMUX_PANE="$PANE" TMUX="fake,1,0" "$MENU" "$@"
}

actions_of() {
  menu --items "$1" | cut -f1 | paste -sd ' ' -
}

test_tabs_list_their_actions() {
  [ "$(actions_of workspace)" = "github agentic system new worktree open-folder close detach" ] ||
    fail "Workspace tab: $(actions_of workspace)"
  [ "$(actions_of templates)" = "new-empty save-template open-template edit-template delete-template" ] ||
    fail "Templates tab: $(actions_of templates)"
  [ "$(actions_of layout)" = "toggle-layout minimize header new-panel move-panel switch-editor ghostty-theme" ] ||
    fail "Layout tab: $(actions_of layout)"
  [ "$(actions_of agent)" = "jump switch-agent restart-agent follow-mode initialize-agent team-roles agent-accounts agent-programs" ] ||
    fail "Agent tab: $(actions_of agent)"
  [ "$(actions_of agent/accounts)" = "register-agent check-agent agent-folder remove-agent" ] ||
    fail "Agent › Accounts: $(actions_of agent/accounts)"
  [ "$(actions_of agent/programs)" = "opencode antigravity" ] ||
    fail "Agent › Programs: $(actions_of agent/programs)"
  [ "$(actions_of git)" = "commit commit-manual push tidy github-login" ] || fail "Git tab: $(actions_of git)"
  [ "$(actions_of jungleForge)" = "run-here switch-run stop-run services migrate shell logs info settings register-jungleforge" ] ||
    fail "JungleForge tab: $(actions_of jungleForge)"
  [ "$(actions_of tools)" = "open-database database-folder job-log network-devices usage-history" ] ||
    fail "Tools tab: $(actions_of tools)"
  [ "$(actions_of help)" = "guide guide-shortcuts guide-workspaces guide-layout guide-agents guide-agentic guide-git guide-app guide-commands guide-configuration" ] ||
    fail "Help tab: $(actions_of help)"
}

# An agent team (devws agentic) has no editor: the items that arrange the
# screen around one, and the database that sits beside it, are not offered.
test_an_agent_team_has_no_editor_items() {
  tmux set-option -p -t "$PANE" @devws_role agent
  [ "$(actions_of layout)" = "header new-panel move-panel ghostty-theme" ] || fail "Layout tab of an agent team: $(actions_of layout)"
  ! grep -qE 'open-database|database-folder' <<<"$(actions_of tools)" || fail "an agent team is offered the database: $(actions_of tools)"
  grep -q 'job-log' <<<"$(actions_of tools)" || fail "an agent team lost the job log"
  tmux set-option -p -t "$PANE" @devws_role editor
  [ "$(actions_of layout)" = "toggle-layout minimize header new-panel move-panel switch-editor ghostty-theme" ] ||
    fail "Layout tab of a normal workspace: $(actions_of layout)"
}

test_open_an_agent_team_runs_devws_agentic() {
  rm -f "$TEST_ROOT/calls/agentic.sh"
  menu --run agentic </dev/null >/dev/null 2>&1 || true
  [ -e "$TEST_ROOT/calls/agentic.sh" ] || fail "Open an agent team did not run agentic.sh"
}

# An agent team's workspace (@devws_task) offers moving its leader to the
# leader's other program; devAgentics makes the move once its turn is over.
test_an_agent_team_changes_its_leader() {
  ! grep -q change-leader <<<"$(actions_of team)" || fail "a workspace without a task offers Change leader"
  cat > "$TEST_ROOT/bin/devagentics-stub" <<EOF
#!/usr/bin/env bash
printf '%s\n' "\$*" >> "$TEST_ROOT/calls/devagentics"
case "\$1 \$2" in
  'leader choices') printf 'claude\tclaude\tleads now\nclaude_work\tclaude\t\n' ;;
  'leader use') echo "The leader moves to \$4 once its turn is over." ;;
esac
EOF
  chmod +x "$TEST_ROOT/bin/devagentics-stub"
  tmux set-option -t dev-menu @devws_task feat-x
  [ "$(actions_of team)" = "team-overview team-agents team-steps team-activity team-usage team-leader change-leader" ] ||
    fail "Team tab: $(actions_of team)"
  grep -q 'Team' <<<"$(menu --header)" || fail "team header missing"
  menu --switch Team >/dev/null
  [ "$(menu --tab)" = team ] || fail "Team tab cannot be selected"
  menu --switch next >/dev/null
  [ "$(menu --tab)" = git ] || fail "Team tab does not cycle to Git"
  menu --switch prev >/dev/null
  [ "$(menu --tab)" = team ] || fail "Git tab does not cycle back to Team"
  local output
  rm -f "$TEST_ROOT/calls/devagentics"
  printf 'claude_work      claude       \tclaude_work\n' > "$TEST_ROOT/fzf.answers"
  output="$(DEVWS_AGENTIC_COMMAND=devagentics-stub menu --run change-leader <<<'' 2>&1)"
  tmux set-option -u -t dev-menu @devws_task
  grep -q 'leads now' "$TEST_ROOT/calls/fzf.input" || fail "Change leader did not show how each stands: $(cat "$TEST_ROOT/calls/fzf.input")"
  [ "$(cat "$TEST_ROOT/calls/devagentics" 2>/dev/null)" = "$(printf 'leader choices feat-x\nleader use feat-x claude_work')" ] ||
    fail "Change leader ran '$(cat "$TEST_ROOT/calls/devagentics" 2>/dev/null)'"
  grep -q "moves to claude_work" <<<"$output" || fail "Change leader did not say where: $output"
  ! grep -q 'Team' <<<"$(menu --header)" || fail "normal workspace has a Team tab"
  [ "$(menu --tab)" = workspace ] || fail "stale Team selection was not reset"
}

# An agent team's agent pane is its leader, started with the task's
# arguments: Switch agent opens the other agent in a panel of its own and
# Restart agent leaves the leader alone, so the team never loses its leader.
test_an_agent_team_keeps_its_leader_pane() {
  local leader started output
  leader="$(tmux split-window -t "$PANE" -P -F '#{pane_id}' 'sleep 600')"
  tmux set-option -p -t "$leader" @devws_role agent
  tmux set-option -t dev-menu @devws_task feat-x
  tmux set-option -t dev-menu @devws_agent claude
  started="$(tmux display-message -p -t "$leader" '#{pane_pid}')"

  printf 'claude_work\n' > "$TEST_ROOT/fzf.answers"
  rm -f "$TEST_ROOT/calls/new_panel.sh"
  menu --run switch-agent <<<'' >/dev/null 2>&1
  [ "$(cat "$TEST_ROOT/calls/new_panel.sh" 2>/dev/null)" = "dev-menu right agent claude_work" ] ||
    fail "Switch agent in a team ran new_panel.sh with '$(cat "$TEST_ROOT/calls/new_panel.sh" 2>/dev/null)'"
  [ "$(tmux show-options -qv -t dev-menu @devws_agent)" = claude ] || fail "Switch agent in a team changed the leader's agent"

  output="$(menu --run restart-agent <<<'' 2>&1)"
  grep -q 'Change leader' <<<"$output" || fail "Restart agent in a team did not point to Change leader: $output"

  [ "$(tmux display-message -p -t "$leader" '#{pane_pid}')" = "$started" ] || fail "the leader pane was respawned"
  tmux set-option -u -t dev-menu @devws_task
  tmux set-option -u -t dev-menu @devws_agent
  tmux kill-pane -t "$leader"
}

test_team_navigation_reuses_the_board_from_group_workspaces() {
  local original_pane="$PANE" board leader view count output
  tmux new-session -d -s dev-team -x 120 -y 30 'sleep 600'
  leader="$(tmux display-message -p -t dev-team: '#{pane_id}')"
  tmux set-option -p -t "$leader" @devws_role agent
  tmux set-option -t dev-team @devws_task feat-team
  board="$(tmux split-window -t "$leader" -P -F '#{pane_id}' 'sleep 600')"
  tmux set-option -p -t "$board" @devws_role team-log
  tmux set-option -t dev-menu @devws_team_of dev-team
  count="$(tmux list-panes -a | wc -l | tr -d ' ')"
  [ "$(actions_of team)" = "team-overview team-agents team-steps team-activity team-usage team-leader change-leader" ] ||
    fail "group workspace has no team navigation"
  grep -q $'^team-steps\tTeam · ' <<<"$(menu --items-for steps)" || fail "global search lost Team actions"
  for view in overview agents steps activity usage; do
    menu --run "team-$view" || fail "could not open $view"
    [ "$(tmux show-options -pqv -t "$board" @devagentics_board_view)" = "$view" ] || fail "$view did not target the existing board"
    [ "$(tmux display-message -p -t "$board" '#{pane_active}')" = 1 ] || fail "board not focused"
  done
  menu --run team-leader || fail "could not return to leader"
  [ "$(tmux display-message -p -t "$leader" '#{pane_active}')" = 1 ] || fail "leader not focused"
  [ "$(tmux list-panes -a | wc -l | tr -d ' ')" = "$count" ] || fail "navigation created another pane"
  rm -f "$TEST_ROOT/calls/devagentics"
  printf 'claude_work\tclaude_work\n' > "$TEST_ROOT/fzf.answers"
  output="$(DEVWS_AGENTIC_COMMAND=devagentics-stub menu --run change-leader <<<'' 2>&1)"
  grep -qx "leader use feat-team claude_work" "$TEST_ROOT/calls/devagentics" || fail "group leader change used the wrong task"
  tmux kill-pane -t "$board"
  if output="$(menu --run team-overview 2>&1)"; then
    fail "missing board was accepted"
  fi
  grep -q 'not open' <<<"$output" || fail "missing board was not explained"
  tmux set-option -u -t dev-menu @devws_team_of
  tmux kill-session -t dev-team
  PANE="$original_pane"
}

# Team roles: a role, then a setting, then a value of its program's (from
# devAgentics), Default or a typed model; devAgentics changes the role's file.
test_team_roles_change_a_roles_setting() {
  local output role='hammer-claude  floor   claude  claude-haiku-5-5  low  auto  writes  ~/.devagentics/roles'
  cat > "$TEST_ROOT/bin/devagentics-stub" <<EOF
#!/usr/bin/env bash
case "\$1 \$2" in
  'role list') printf '%s\n' '$role' 'leader         cto     claude  -                 high -     reads   built in' ;;
  'role choices') printf '%s\n' claude-opus-5-5 claude-sonnet-5-5 ;;
  'role set') printf '%s\n' "\$*" >> "$TEST_ROOT/calls/role-set"; echo 'hammer-claude changed.' ;;
esac
EOF
  chmod +x "$TEST_ROOT/bin/devagentics-stub"
  tmux set-option -t dev-menu @devws_root "$TEST_ROOT/projects/app"
  grep -qw team-roles <<<"$(actions_of agent)" || fail "the Agent tab has no Team roles"
  change_role() {
    rm -f "$TEST_ROOT/calls/role-set"
    printf '%s\n' "$@" > "$TEST_ROOT/fzf.answers"
    # Esc ends an action unsuccessfully, as the menu's others.
    output="$(DEVWS_AGENTIC_COMMAND=devagentics-stub menu --run team-roles <<<"${typed:-}" 2>&1)" || true
  }
  role_set() { cat "$TEST_ROOT/calls/role-set" 2>/dev/null; }

  change_role "$role" model claude-sonnet-5-5
  [ "$(role_set)" = "role set hammer-claude --model claude-sonnet-5-5 --repo $TEST_ROOT/projects/app" ] ||
    fail "Team roles ran '$(role_set)'"
  grep -q 'hammer-claude changed' <<<"$output" || fail "Team roles did not show what changed: $output"
  change_role "$role" effort Default
  [ "$(role_set)" = "role set hammer-claude --effort  --repo $TEST_ROOT/projects/app" ] ||
    fail "Default did not clear the setting: '$(role_set)'"
  typed=a-model-from-next-week change_role "$role" model 'Other…'
  [ "$(role_set)" = "role set hammer-claude --model a-model-from-next-week --repo $TEST_ROOT/projects/app" ] ||
    fail "Other… did not take the typed model: '$(role_set)'"
  change_role "$role" ''
  [ -z "$(role_set)" ] || fail "Esc still changed a role: $(role_set)"
  # The leader's program changes with Switch leader model: it is not listed.
  change_role ''
  ! grep -q '^leader ' "$TEST_ROOT/calls/fzf.input" || fail "Team roles offers the leader"
  unset -f change_role role_set
  tmux set-option -u -t dev-menu @devws_root
}

test_items_show_labels_and_shortcuts() {
  # Captured first: with pipefail, grep -q stopping early would fail the pipe.
  local layout agent tools
  layout="$(menu --items layout)"
  agent="$(menu --items agent)"
  tools="$(menu --items tools)"
  grep -q $'^toggle-layout\t.*Toggle layout.*C-b \\\\' <<<"$layout" || fail "Toggle layout has no shortcut"
  grep -q $'^minimize\t.*Minimize agent and terminal.*C-b _' <<<"$layout" || fail "Minimize has no shortcut"
  grep -q $'^header\t.*Hide or show the header.*C-b C-s' <<<"$layout" || fail "Hide header has no shortcut"
  grep -q $'^new-panel\t.*New panel.*C-b N' <<<"$layout" || fail "New panel has no shortcut"
  grep -q $'^move-panel\t.*Move panel.*C-b S-' <<<"$layout" || fail "Move panel has no shortcut"
  grep -q $'^open-database\t.*Database.*C-b B' <<<"$tools" || fail "Database has no shortcut"
  grep -q $'^follow-mode\t.*Agent follow.*C-b F' <<<"$agent" || fail "Agent follow has no shortcut"
  grep -q $'^switch-agent\t.*Switch agent' <<<"$agent" || fail "Switch agent has no label"
}

# The memory items show only with ai-memory installed (DEVWS_AI_MEMORY: none
# for these tests, whatever the machine has, unless pointed at a stub).
test_memory_items_need_ai_memory() {
  ! grep -q memory <<<"$(actions_of agent)" || fail "memory items without ai-memory"
  printf '#!/usr/bin/env bash\nexit 0\n' > "$TEST_ROOT/bin/ai-memory-stub"
  chmod +x "$TEST_ROOT/bin/ai-memory-stub"
  grep -qw agent-memory <<<"$(DEVWS_AI_MEMORY="$TEST_ROOT/bin/ai-memory-stub" actions_of agent)" ||
    fail "no Memory group with ai-memory: $(DEVWS_AI_MEMORY="$TEST_ROOT/bin/ai-memory-stub" actions_of agent)"
  [ "$(DEVWS_AI_MEMORY="$TEST_ROOT/bin/ai-memory-stub" actions_of agent/memory)" = \
    "memory-search memory-recent memory-web memory-doctor" ] ||
    fail "memory items with ai-memory: $(DEVWS_AI_MEMORY="$TEST_ROOT/bin/ai-memory-stub" actions_of agent/memory)"
}

# The Agent tab's groups open in their own dialog: picking a row there runs
# it, Esc goes back to the menu; a search from the menu finds their rows.
test_agent_groups_open_their_own_dialog() {
  local found
  found="$(menu --items-for register)"
  grep -q $'^register-agent\tAgent › Accounts · ' <<<"$found" || fail "search lost a grouped row: $found"
  [ "$(menu --function agent-accounts)" = "menu_group agent/accounts" ] || fail "Accounts… opens no group"

  printf 'remove-agent\tRemove\n' > "$TEST_ROOT/fzf.answers"
  printf '%s\n' claude >> "$TEST_ROOT/fzf.answers"
  rm -f "$TEST_ROOT/calls/register_agent.sh"
  menu --run agent-accounts <<<'' >/dev/null 2>&1
  [ "$(cat "$TEST_ROOT/calls/register_agent.sh" 2>/dev/null)" = "remove claude" ] ||
    fail "the Accounts dialog did not run Remove agent: $(cat "$TEST_ROOT/calls/register_agent.sh" 2>/dev/null)"

  # Esc in the dialog: the menu again, on its tab.
  printf '\n\n' > "$TEST_ROOT/fzf.answers"
  tmux set-option -t dev-menu @devws_menu_tab agent
  menu --group agent/accounts >/dev/null 2>&1
  grep -q 'Switch agent' "$TEST_ROOT/calls/fzf.input" || fail "Esc did not go back to the menu: $(cat "$TEST_ROOT/calls/fzf.input")"
  ! menu --group agent/nothing 2>/dev/null || fail "an unknown group was accepted"
}

# Register in jungleforge: the folder the app is in, its name (the repo's by
# default) and, with no deploy/ there, a template to scaffold one from.
test_register_scaffolds_and_registers_an_app() {
  local root="$TEST_ROOT/projects/app"
  tmux set-option -t dev-menu @devws_root "$root"
  mkdir -p "$root/web"
  printf 'web\tweb\nphp (deploy)\tdeploy\n' > "$TEST_ROOT/fzf.answers"
  rm -f "$TEST_ROOT/calls/jungleforge.sh"
  printf '\nn\n\n' | menu --run register-jungleforge >/dev/null 2>&1
  grep -qx "scaffold $root/web deploy app" "$TEST_ROOT/calls/jungleforge.sh" ||
    fail "no deploy/ was scaffolded: $(cat "$TEST_ROOT/calls/jungleforge.sh" 2>/dev/null)"
  # The registry gets git's own (symlink-free) path of the checkout.
  grep -qx "register app $(cd "$root" && pwd -P)/web" "$TEST_ROOT/calls/jungleforge.sh" ||
    fail "the app was not registered: $(cat "$TEST_ROOT/calls/jungleforge.sh" 2>/dev/null)"
  tmux set-option -u -t dev-menu @devws_root
}

# In a devws GitHub repo, Configure to run is once per repo: the new deploy/
# goes to .shared (linked into this branch and main's folder), and the app to
# the repo's run configuration, which every branch reads.
test_configure_keeps_the_run_configuration_in_the_repo() {
  local source="$TEST_ROOT/sources/shop" repo_dir="$TEST_ROOT/devws/acme/shop" branch
  export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1 \
    GIT_AUTHOR_NAME=devws GIT_AUTHOR_EMAIL=devws@example.com \
    GIT_COMMITTER_NAME=devws GIT_COMMITTER_EMAIL=devws@example.com
  git init -q -b main "$source"
  git -C "$source" commit -q --allow-empty -m first
  mkdir -p "$repo_dir"
  git clone -q --bare "$source" "$repo_dir/.bare"
  git -C "$repo_dir/.bare" update-ref refs/remotes/origin/main refs/heads/main
  branch="$repo_dir/shop-feat-y"
  git -C "$repo_dir/.bare" worktree add -q -b feat/y "$branch" main
  branch="$(cd "$branch" && pwd -P)"
  repo_dir="$(cd "$repo_dir" && pwd -P)"
  tmux set-option -t dev-menu @devws_root "$branch"
  printf '(repo root)\t.\nphp (deploy)\tdeploy\n' > "$TEST_ROOT/fzf.answers"
  rm -f "$TEST_ROOT/calls/jungleforge.sh"
  printf '\nn\n' | menu --run register-jungleforge >/dev/null 2>&1
  [ "$(cat "$repo_dir/.devws-apps.tsv" 2>/dev/null)" = "shop"$'\t' ] ||
    fail "the repo's run configuration: $(cat "$repo_dir/.devws-apps.tsv" 2>&1)"
  [ -f "$repo_dir/.shared/deploy/.docker-env" ] || fail "deploy/ was not kept in .shared"
  [ -L "$branch/deploy/.docker-env" ] || fail "deploy/ is not linked into the branch"
  [ -L "$repo_dir/shop-main/deploy/.docker-env" ] || fail "deploy/ is not linked into main's folder"
  grep -qx "register shop $repo_dir/shop-main" "$TEST_ROOT/calls/jungleforge.sh" ||
    fail "the registry does not point at main: $(cat "$TEST_ROOT/calls/jungleforge.sh")"
  tmux set-option -u -t dev-menu @devws_root
}

# Running a repo jungleforge does not know offers to register it; a no runs
# nothing.
test_running_an_unregistered_repo_offers_registering() {
  local output
  tmux set-option -t dev-menu @devws_root "$TEST_ROOT/projects/app"
  rm -f "$TEST_ROOT/jf.apps" "$TEST_ROOT/calls/job.sh"
  output="$(printf 'n\n' | menu --run run-here 2>&1)" || true
  grep -q 'Configure it to run now' <<<"$output" || fail "registering was not offered: $output"
  [ -z "$(job_call)" ] || fail "a no still ran: $(job_call)"
  tmux set-option -u -t dev-menu @devws_root
}

# Before setup, JungleForge shows its setup action and Tools stays available.
test_the_jungleforge_tab_follows_setup() {
  : > "$TEST_ROOT/jf.missing"
  [ "$(actions_of jungleForge)" = "setup-jungleforge" ] ||
    fail "JungleForge tab before setup: $(actions_of jungleForge)"
  [ "$(actions_of tools)" = "open-database database-folder job-log network-devices usage-history" ] ||
    fail "Tools tab before setup: $(actions_of tools)"
  rm "$TEST_ROOT/jf.missing"
}

# With an empty query the menu shows its tab; typing searches every tab, each
# match tagged with its tab.
test_typing_searches_every_tab() {
  local all
  tmux set-option -t dev-menu @devws_menu_tab workspace
  [ "$(menu --items-for '')" = "$(menu --items workspace)" ] || fail "an empty query does not show the tab"
  all="$(menu --items-for data)"
  grep -q $'^open-database\tTools · ⛁ Database' <<<"$all" || fail "typing does not reach the Tools tab: $all"
  grep -q $'^jump\tAgent · ! Go to waiting agent' <<<"$all" || fail "not every tab is searched: $all"
  grep -q $'^run-here\tJungleForge · ▶ Run this branch' <<<"$all" || fail "search lost JungleForge"
  grep -q $'^network-devices\tTools · ' <<<"$all" || fail "search lost network discovery"
  # Every action shown in a tab or one of its groups, once.
  [ "$(grep -c . <<<"$all")" -eq "$(for tab in workspace templates layout agent agent/accounts agent/programs team git jungleForge tools help; do menu --items "$tab"; done | grep -c .)" ] ||
    fail "a search does not list every action once"
}

# The frequent actions have keys of their own, which open them in the menu's
# popup.
test_the_frequent_actions_have_keys() {
  local key action
  for key in e:run-here E:switch-run g:commit G:push j:job-log; do
    action="${key#*:}"
    key="${key%%:*}"
    grep -q "^bind $key run-shell -b \"~/.tmuxinator/devws_menu.sh --popup-run $action '#{client_name}'\"" \
      "$ROOT/config/tmux/tmux.conf" || fail "C-b $key does not open $action"
    grep -q $'^'"$action"$'\t.*C-b '"$key"'$' <<<"$(menu --items-for "$action" | sed $'s/\033\\[[0-9;]*m//g; s/ *$//')" ||
      fail "the menu does not show C-b $key beside $action"
  done
}

test_switching_tabs() {
  tmux set-option -t dev-menu -u @devws_menu_tab
  [ "$(menu --tab)" = "workspace" ] || fail "the menu does not start on Workspace"
  [[ "$(menu --switch next)" == *"reload("*"--items-for {q})"* ]] || fail "next did not reload the items"
  [ "$(menu --tab)" = "templates" ] || fail "next did not move to Templates"
  menu --switch prev >/dev/null
  menu --switch prev >/dev/null
  [ "$(menu --tab)" = "help" ] || fail "prev did not wrap around to Help"
  menu --switch next >/dev/null
  [ "$(menu --tab)" = "workspace" ] || fail "next did not wrap around to Workspace"
  # Tab clicks use the displayed column, including the full JungleForge title.
  [[ "$(menu --switch-at 35)" == *transform-header* ]] || fail "a tab click did not change the header"
  [ "$(menu --tab)" = "agent" ] || fail "clicking Agent (column 35) did not open it"
  menu --switch-at 1 >/dev/null
  [ "$(menu --tab)" = "workspace" ] || fail "clicking Workspace (column 1) did not open it"
  menu --switch-at 51 >/dev/null
  [ "$(menu --tab)" = "jungleForge" ] || fail "clicking JungleForge (column 51) did not open it"
  menu --switch-at 12 >/dev/null
  [ "$(menu --tab)" = "jungleForge" ] || fail "a click between tabs changed the tab"
  menu --switch-at 87 >/dev/null
  [ "$(menu --tab)" = "jungleForge" ] || fail "a click beside the tabs changed the tab"
  menu --switch-at 62 >/dev/null
  [ "$(menu --tab)" = "tools" ] || fail "clicking Tools (column 62) did not open it"
  menu --switch-at 70 >/dev/null
  [ "$(menu --tab)" = "help" ] || fail "clicking Help (column 70) did not open it"
  menu --switch Layout >/dev/null
}

test_header_marks_the_current_tab() {
  tmux set-option -t dev-menu @devws_menu_tab app
  [ "$(menu --tab)" = jungleForge ] || fail "saved App selection did not open JungleForge"
  local header
  header="$(menu --header)"
  grep -q $'\033\\[1;30;46m JungleForge ' <<<"$header" || fail "the header does not mark JungleForge"
  grep -q $'\033\\[2m Workspace ' <<<"$header" || fail "the header does not list every tab"
}

test_network_devices_uses_the_cli() {
  local output status=0
  cat > "$TEST_ROOT/bin/devws-network-stub" <<'EOF'
#!/usr/bin/env bash
[ "$*" = "network devices" ] || exit 2
if [ "${NETWORK_TEST_FAILURE:-0}" = 1 ]; then
  printf 'Discovery failed\n' >&2
  exit 1
fi
printf 'Nmap scan report for router.lan\n'
EOF
  chmod +x "$TEST_ROOT/bin/devws-network-stub"
  output="$(DEVWS_BIN="$TEST_ROOT/bin/devws-network-stub" menu --run network-devices <<< '')" ||
    fail "network discovery action failed"
  grep -q 'Nmap scan report for router.lan' <<<"$output" || fail "network discovery output was hidden"
  output="$(NETWORK_TEST_FAILURE=1 DEVWS_BIN="$TEST_ROOT/bin/devws-network-stub" menu --run network-devices <<< '' 2>&1)" ||
    status=$?
  [ "$status" -eq 1 ] && grep -q 'Discovery failed' <<<"$output" || fail "network discovery error was hidden"
}

# New panel asks what to open (for an agent, which one) and where — right,
# left, below or above the focused pane — then opens it there (new_panel.sh).
test_new_panel_asks_what_to_open() {
  local answers kind agent place expected
  for answers in "Agent|codex|Right|dev-menu right agent codex" "Terminal||Below|dev-menu below terminal" \
    "Neovim||Left|dev-menu left nvim" "Terminal||Above|dev-menu above terminal"; do
    IFS='|' read -r kind agent place expected <<<"$answers"
    printf '%s\n' "$kind" ${agent:+"$agent"} "$place" > "$TEST_ROOT/fzf.answers"
    rm -f "$TEST_ROOT/calls/new_panel.sh"
    menu --run new-panel
    [ "$(cat "$TEST_ROOT/calls/new_panel.sh" 2>/dev/null)" = "$expected" ] ||
      fail "New panel → $kind ran new_panel.sh with '$(cat "$TEST_ROOT/calls/new_panel.sh" 2>/dev/null)'"
  done
  : > "$TEST_ROOT/fzf.answers"
  rm -f "$TEST_ROOT/calls/new_panel.sh"
  menu --run new-panel
  [ ! -e "$TEST_ROOT/calls/new_panel.sh" ] || fail "a cancelled New panel opened one"
}

# Move panel asks which way, then moves the focused panel (move_panel.sh).
test_move_panel_asks_which_way() {
  local answers place expected
  for answers in "Right|dev-menu right" "Left|dev-menu left" "Below|dev-menu below" "Above|dev-menu above"; do
    IFS='|' read -r place expected <<<"$answers"
    printf '%s\n' "$place" > "$TEST_ROOT/fzf.answers"
    rm -f "$TEST_ROOT/calls/move_panel.sh"
    menu --run move-panel
    [ "$(cat "$TEST_ROOT/calls/move_panel.sh" 2>/dev/null)" = "$expected" ] ||
      fail "Move panel → $place ran move_panel.sh with '$(cat "$TEST_ROOT/calls/move_panel.sh" 2>/dev/null)'"
  done
  : > "$TEST_ROOT/fzf.answers"
  rm -f "$TEST_ROOT/calls/move_panel.sh"
  menu --run move-panel
  [ ! -e "$TEST_ROOT/calls/move_panel.sh" ] || fail "a cancelled Move panel moved one"
}

# While the menu is open the header and spinners hold still (they would show
# the panes behind it): the menu marks itself open, and always unmarks.
test_the_menu_marks_itself_open() {
  : > "$TEST_ROOT/fzf.answers"
  TMUX_PANE="$PANE" TMUX="fake,1,0" "$MENU" || fail "the menu failed"
  [ "$(cat "$TEST_ROOT/calls/popup" 2>/dev/null)" = open ] || fail "the menu did not mark itself open"
  [ ! -e "$TEST_ROOT/devws-popup-$(id -u)" ] || fail "the closed menu left the popup flag"
  printf 'Terminal\nBelow\n' > "$TEST_ROOT/fzf.answers"
  menu --run new-panel
  [ "$(cat "$TEST_ROOT/calls/popup")" = open ] || fail "New panel's popup was not marked open"
  [ ! -e "$TEST_ROOT/devws-popup-$(id -u)" ] || fail "New panel left the popup flag"
}

# With devws-ui installed (rust_tools.sh), it draws the menu: every shown
# action of every tab goes in at once, the tab it returns is remembered and
# its action runs; Esc runs nothing but keeps the tab.
test_devws_ui_draws_the_menu() {
  local expected
  mkdir -p "$HOME/.cargo/bin"
  cat > "$HOME/.cargo/bin/devws-ui" <<EOF
#!/usr/bin/env bash
printf '%s\n' "\$@" > "$TEST_ROOT/calls/ui.args"
cat > "$TEST_ROOT/calls/ui.input"
[ -e "$TEST_ROOT/devws-popup-$(id -u)" ] && echo open > "$TEST_ROOT/calls/popup"
answer="\$(cat "$TEST_ROOT/ui.answer")"
case "\$answer" in esc:*) printf '%s\n' "\${answer#esc:}"; exit 130 ;; esac
printf '%s\n' "\$answer"
EOF
  chmod +x "$HOME/.cargo/bin/devws-ui"
  tmux set-option -t dev-menu @devws_menu_tab app
  printf 'git\tcommit-manual\n' > "$TEST_ROOT/ui.answer"
  rm -f "$TEST_ROOT/calls/git_actions.sh" "$TEST_ROOT/calls/popup"
  TMUX_PANE="$PANE" TMUX="fake,1,0" "$MENU" || fail "the menu failed with devws-ui"

  [ "$(cat "$TEST_ROOT/calls/ui.args")" = "$(printf '%s\n' menu --tab jungleForge)" ] ||
    fail "devws-ui was given: $(cat "$TEST_ROOT/calls/ui.args")"
  # A tab's groups follow it, each row with its group (shown only in a search).
  expected="$(for tab in workspace templates layout agent git jungleForge tools help; do
    menu --items "$tab" | cut -f1 | sed "s/^/$tab\t/"
    [ "$tab" != agent ] || for group in accounts programs; do
      menu --items "agent/$group" | cut -f1 | sed "s/^/$tab\t/"
    done
  done)"
  [ "$(cut -f1,2 "$TEST_ROOT/calls/ui.input")" = "$expected" ] ||
    fail "the rows are not every shown action, tab by tab: $(cut -f1,2 "$TEST_ROOT/calls/ui.input")"
  grep -qx $'agent\tregister-agent\t＋ Register agent\t\tAccounts' "$TEST_ROOT/calls/ui.input" ||
    fail "a grouped row does not carry its group: $(grep register-agent "$TEST_ROOT/calls/ui.input")"
  grep -qx $'git\tpush\t↑ Push / PR\tC-b G' "$TEST_ROOT/calls/ui.input" ||
    fail "a row does not carry its label and shortcut: $(grep push "$TEST_ROOT/calls/ui.input")"
  [ "$(cat "$TEST_ROOT/calls/popup" 2>/dev/null)" = open ] || fail "the menu did not mark itself open"
  [ "$(cat "$TEST_ROOT/calls/git_actions.sh" 2>/dev/null)" = "commit --manual" ] || fail "the chosen action did not run"
  [ "$(menu --tab)" = git ] || fail "the tab devws-ui ended on was not kept: $(menu --tab)"

  printf 'esc:help\n' > "$TEST_ROOT/ui.answer"
  rm -f "$TEST_ROOT/calls/git_actions.sh"
  TMUX_PANE="$PANE" TMUX="fake,1,0" "$MENU" || fail "Esc in devws-ui failed the menu"
  [ "$(menu --tab)" = help ] || fail "Esc did not keep the tab"
  [ ! -e "$TEST_ROOT/calls/git_actions.sh" ] || fail "Esc ran an action"
  rm -rf "$HOME/.cargo"
}

test_script_actions_run_for_the_session() {
  local action script expected
  for action in toggle-layout:toggle_layout.sh:dev-menu minimize:minimize_panes.sh:"dev-menu toggle agents" \
    header:header_toggle.sh:toggle \
    open-database:open_database.sh:dev-menu follow-mode:follow_mode.sh:dev-menu \
    commit:git_actions.sh:commit commit-manual:git_actions.sh:"commit --manual" \
    ghostty-theme:ghostty_theme.sh:apply; do
    IFS=: read -r action script expected <<<"$action"
    rm -f "$TEST_ROOT/calls/$script"
    menu --run "$action"
    [ "$(cat "$TEST_ROOT/calls/$script" 2>/dev/null)" = "$expected" ] ||
      fail "$action ran $script with '$(cat "$TEST_ROOT/calls/$script" 2>/dev/null)'"
  done
}

# Register asks for the kind, then a folder of that kind not registered yet,
# then a name, which defaults to the folder's suffix.
test_register_and_remove_agents() {
  printf 'claude\n~/.claude-work\n' > "$TEST_ROOT/fzf.answers"
  rm -f "$TEST_ROOT/calls/register_agent.sh"
  printf '\n\n' | DEVWS_AGENTS="claude codex" menu --run register-agent >/dev/null
  [ "$(cat "$TEST_ROOT/calls/register_agent.sh" 2>/dev/null)" = "add work claude ~/.claude-work" ] ||
    fail "register ran '$(cat "$TEST_ROOT/calls/register_agent.sh" 2>/dev/null)'"
  ! grep -qx '~/.claude' "$TEST_ROOT/calls/fzf.input" || fail "register offered a registered folder"

  # A name that can't be registered is asked again, saying why.
  local output
  printf 'claude\n~/.claude-work\n' > "$TEST_ROOT/fzf.answers"
  rm -f "$TEST_ROOT/calls/register_agent.sh"
  output="$(printf 'My Claude\ncodex\nmy_claude\n\n' | DEVWS_AGENTS="claude codex" menu --run register-agent 2>&1)"
  [ "$(cat "$TEST_ROOT/calls/register_agent.sh" 2>/dev/null)" = "add my_claude claude ~/.claude-work" ] ||
    fail "register ran '$(cat "$TEST_ROOT/calls/register_agent.sh" 2>/dev/null)' after bad names"
  grep -q "letters, digits and _" <<< "$output" || fail "a bad name was not explained: $output"
  grep -q "codex is already registered" <<< "$output" || fail "a taken name was not explained: $output"

  # Change folder asks for the agent, then one of its kind's folders.
  printf 'claude\n~/.claude\n' > "$TEST_ROOT/fzf.answers"
  rm -f "$TEST_ROOT/calls/register_agent.sh"
  printf '\n' | DEVWS_AGENTS="claude codex" menu --run agent-folder >/dev/null
  [ "$(cat "$TEST_ROOT/calls/register_agent.sh" 2>/dev/null)" = "folder claude ~/.claude" ] ||
    fail "change folder ran '$(cat "$TEST_ROOT/calls/register_agent.sh" 2>/dev/null)'"
  grep -qx '~/.claude-work' "$TEST_ROOT/calls/fzf.input" || fail "change folder did not offer the kind's folders"

  printf 'codex\n' > "$TEST_ROOT/fzf.answers"
  rm -f "$TEST_ROOT/calls/register_agent.sh"
  printf '\n' | DEVWS_AGENTS="claude codex" menu --run remove-agent >/dev/null
  [ "$(cat "$TEST_ROOT/calls/register_agent.sh" 2>/dev/null)" = "remove codex" ] ||
    fail "remove ran '$(cat "$TEST_ROOT/calls/register_agent.sh" 2>/dev/null)'"
}

# A repo in projects/app, with a worktree for <branch> in projects/app-<branch>.
make_repo_with_worktree() {
  export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1 \
    GIT_AUTHOR_NAME=devws GIT_AUTHOR_EMAIL=devws@example.com \
    GIT_COMMITTER_NAME=devws GIT_COMMITTER_EMAIL=devws@example.com
  REPO="$TEST_ROOT/projects/app"
  if [ ! -d "$REPO" ]; then
    git init -q -b main "$REPO"
    printf 'one\n' > "$REPO/file.txt"
    git -C "$REPO" add file.txt
    git -C "$REPO" commit -q -m first
  fi
  git -C "$REPO" worktree add -q -b "$1" "$TEST_ROOT/projects/app-$1" HEAD
}

# <session> <root>: a workspace to close, so dev-menu stays for the others.
workspace_on() {
  tmux new-session -d -s "$1" -x 120 -y 30 'sleep 600'
  tmux set-option -t "$1" @devws_root "$2"
}

closed() {
  ! tmux has-session -t "=$1" 2>/dev/null
}

wait_until() {
  local attempt
  for attempt in $(seq 1 30); do
    "$@" && return 0
    sleep 0.2
  done
  return 1
}

test_closing_a_team_closes_its_group_workspaces_too() {
  local group
  mkdir -p "$TEST_ROOT/projects/team"
  workspace_on dev-team "$TEST_ROOT/projects/team"
  for group in Seniors Floor; do
    workspace_on "dev-team-$(printf '%s' "$group" | tr '[:upper:]' '[:lower:]')" "$TEST_ROOT/projects/team"
    tmux set-option -t "dev-team-$(printf '%s' "$group" | tr '[:upper:]' '[:lower:]')" @devws_team_of dev-team
    tmux set-option -t "dev-team-$(printf '%s' "$group" | tr '[:upper:]' '[:lower:]')" @devws_group "$group"
  done
  printf '  dev-team  (team: Seniors, Floor)\n' > "$TEST_ROOT/fzf.answers"
  menu --run close </dev/null >/dev/null 2>&1
  grep -qxF '  dev-team  (team: Seniors, Floor)' "$TEST_ROOT/calls/fzf.input" ||
    fail "the team was not offered as one: $(cat "$TEST_ROOT/calls/fzf.input")"
  ! grep -q 'dev-team-' "$TEST_ROOT/calls/fzf.input" ||
    fail "a team's group was offered on its own: $(cat "$TEST_ROOT/calls/fzf.input")"
  wait_until closed dev-team || fail "the team's workspace was not closed"
  wait_until closed dev-team-seniors || fail "the Seniors workspace was left open"
  wait_until closed dev-team-floor || fail "the Floor workspace was left open"
}

test_closing_a_worktree_workspace_asks_before_removing_it() {
  local output folder
  make_repo_with_worktree keep
  folder="$TEST_ROOT/projects/app-keep"
  workspace_on dev-keep "$folder"
  printf '  dev-keep\n' > "$TEST_ROOT/fzf.answers"
  output="$(printf '\n' | menu --run close 2>&1)"
  grep -q "Remove that folder too? The branch keep is kept. \[y/N\]" <<< "$output" ||
    fail "closing a worktree workspace did not ask: $output"
  wait_until closed dev-keep || fail "the workspace was not closed"
  sleep 0.3
  [ -d "$folder" ] || fail "Enter removed the worktree"

  make_repo_with_worktree gone
  folder="$TEST_ROOT/projects/app-gone"
  workspace_on dev-gone "$folder"
  printf '  dev-gone\n' > "$TEST_ROOT/fzf.answers"
  printf 'y\n' | menu --run close >/dev/null 2>&1
  wait_until closed dev-gone || fail "the workspace was not closed"
  removed() { [ ! -e "$folder" ]; }
  wait_until removed || fail "y did not remove the worktree"
  git -C "$REPO" show-ref --verify --quiet refs/heads/gone || fail "removing the worktree deleted its branch"
}

# A changed tracked file may be work: the worktree is kept, not even asked.
test_a_worktree_with_changes_is_kept_without_asking() {
  local output folder
  make_repo_with_worktree dirty
  folder="$TEST_ROOT/projects/app-dirty"
  printf 'changed\n' >> "$folder/file.txt"
  printf 'draft\n' > "$folder/notes.txt"
  workspace_on dev-dirty "$folder"
  printf '  dev-dirty\n' > "$TEST_ROOT/fzf.answers"
  # A "y" typed anyway must not remove it.
  output="$(printf 'y\n' | menu --run close 2>&1)"
  grep -q "Keeping the worktree .*uncommitted changes" <<< "$output" || fail "the kept worktree was not explained: $output"
  grep -q ' M file.txt' <<< "$output" || fail "the changes were not listed: $output"
  ! grep -q "Remove that folder\|Delete the worktree" <<< "$output" || fail "a worktree with changes was offered for removal"
  wait_until closed dev-dirty || fail "the workspace was not closed"
  sleep 0.3
  grep -q changed "$folder/file.txt" || fail "the worktree with changes was removed"
}

# Only untracked files: listed, and deleted with the worktree on "y"; kept on
# Enter.
test_a_worktree_with_only_untracked_files_is_deleted_when_asked() {
  local output folder
  make_repo_with_worktree scratch
  folder="$TEST_ROOT/projects/app-scratch"
  printf 'draft\n' > "$folder/notes.txt"
  workspace_on dev-scratch "$folder"
  printf '  dev-scratch\n' > "$TEST_ROOT/fzf.answers"
  output="$(printf '\n' | menu --run close 2>&1)"
  grep -q '?? notes.txt' <<< "$output" || fail "the untracked files were not listed: $output"
  grep -q "Delete the worktree .* with these untracked files? The branch scratch is kept. \[y/N\]" <<< "$output" ||
    fail "deleting with untracked files was not offered: $output"
  wait_until closed dev-scratch || fail "the workspace was not closed"
  sleep 0.3
  [ -f "$folder/notes.txt" ] || fail "Enter deleted the untracked files"

  workspace_on dev-scratch "$folder"
  printf '  dev-scratch\n' > "$TEST_ROOT/fzf.answers"
  printf 'y\n' | menu --run close >/dev/null 2>&1
  wait_until closed dev-scratch || fail "the workspace was not closed"
  removed() { [ ! -e "$folder" ]; }
  wait_until removed || fail "y did not delete the worktree with its untracked files"
  git -C "$REPO" show-ref --verify --quiet refs/heads/scratch || fail "deleting the worktree deleted its branch"
}

test_closing_the_main_folder_never_asks() {
  local output
  workspace_on dev-main "$REPO"
  printf '  dev-main\n' > "$TEST_ROOT/fzf.answers"
  output="$(printf 'y\n' | menu --run close 2>&1)"
  ! grep -q "Remove that folder" <<< "$output" || fail "the repo's main folder was offered for removal"
  wait_until closed dev-main || fail "the workspace was not closed"
  [ -f "$REPO/file.txt" ] || fail "the repo lost its files"
}

test_a_worktree_workspace_on_a_new_branch() {
  tmux set-option -t dev-menu @devws_root "$REPO"
  printf '+ New branch…\nclaude\nnvim\n' > "$TEST_ROOT/fzf.answers"
  rm -f "$TEST_ROOT/calls/tmuxinator"
  printf 'bad..name\nfeat/login\n' | menu --run worktree >/dev/null 2>&1
  [ "$(cat "$TEST_ROOT/calls/tmuxinator" 2>/dev/null)" = \
    "start dev project_root=$(cd "$TEST_ROOT" && pwd -P)/projects/app-feat-login agent=claude editor=nvim" ] ||
    fail "the worktree workspace started with '$(cat "$TEST_ROOT/calls/tmuxinator" 2>/dev/null)'"
  [ "$(git -C "$TEST_ROOT/projects/app-feat-login" symbolic-ref --short HEAD)" = feat/login ] ||
    fail "the worktree is not on the new branch"
  tmux set-option -u -t dev-menu @devws_root
}

# With a GitHub remote, a new branch starts from the base picked for it.
test_a_worktree_workspace_starts_from_the_chosen_base() {
  local remote="$TEST_ROOT/remotes/app.git" folder="$TEST_ROOT/projects/app-feat-on-panel"
  git init -q --bare -b main "$remote"
  git -C "$REPO" remote add origin "$remote"
  git -C "$REPO" push -q origin HEAD:refs/heads/main
  git -C "$REPO" commit -q --allow-empty -m panel
  git -C "$REPO" push -q origin HEAD:refs/heads/production/panel-api
  git -C "$REPO" reset -q --hard HEAD~1
  git -C "$REPO" fetch -q origin
  tmux set-option -t dev-menu @devws_root "$REPO"
  printf '+ New branch…\nproduction/panel-api\nclaude\nnvim\n' > "$TEST_ROOT/fzf.answers"
  printf 'main\nfeat/on-panel\n' | menu --run worktree >"$TEST_ROOT/worktree.out" 2>&1
  grep -q 'main already exists' "$TEST_ROOT/worktree.out" || fail "an existing name was not refused: $(cat "$TEST_ROOT/worktree.out")"
  [ "$(git -C "$folder" rev-parse HEAD 2>/dev/null)" = "$(git -C "$REPO" rev-parse origin/production/panel-api)" ] ||
    fail "the worktree did not start from production/panel-api"
  [ "$(git -C "$REPO" config devws.baseBranch)" = production/panel-api ] || fail "the base was not remembered"
  tmux set-option -u -t dev-menu @devws_root
  git -C "$REPO" remote remove origin
}

# github_workspace.sh asks its own questions and prints the folder; a
# cancelled one (exit 1) starts nothing.
test_a_github_workspace_opens_the_chosen_folder() {
  printf '#!/usr/bin/env bash\nprintf "%%s\\n" "%s"\n' "$TEST_ROOT/devws/acme/app/app-feat-x" \
    > "$HOME/.tmuxinator/github_workspace.sh"
  chmod +x "$HOME/.tmuxinator/github_workspace.sh"
  printf 'claude\nnvim\n' > "$TEST_ROOT/fzf.answers"
  rm -f "$TEST_ROOT/calls/tmuxinator"
  menu --run github >/dev/null 2>&1
  [ "$(cat "$TEST_ROOT/calls/tmuxinator" 2>/dev/null)" = \
    "start dev project_root=$TEST_ROOT/devws/acme/app/app-feat-x agent=claude editor=nvim" ] ||
    fail "the GitHub workspace started with '$(cat "$TEST_ROOT/calls/tmuxinator" 2>/dev/null)'"

  # Reopened, it has the agent and editor it had, and asks nothing.
  : > "$TEST_ROOT/fzf.answers"
  rm -f "$TEST_ROOT/calls/tmuxinator"
  menu --run github </dev/null >/dev/null 2>&1
  [ "$(cat "$TEST_ROOT/calls/tmuxinator" 2>/dev/null)" = \
    "start dev project_root=$TEST_ROOT/devws/acme/app/app-feat-x agent=claude editor=nvim" ] ||
    fail "a reopened folder did not start with its agent and editor: '$(cat "$TEST_ROOT/calls/tmuxinator" 2>/dev/null)'"

  printf '#!/usr/bin/env bash\nexit 1\n' > "$HOME/.tmuxinator/github_workspace.sh"
  rm -f "$TEST_ROOT/calls/tmuxinator"
  menu --run github </dev/null >/dev/null 2>&1
  [ ! -e "$TEST_ROOT/calls/tmuxinator" ] || fail "a cancelled GitHub workspace started one"
}

# Closing the workspace you are in moves you to another one, not out of
# devws: a real client (on its own tmux server) is attached to it.
test_closing_your_workspace_moves_you_to_another() {
  local client_socket="devws-menu-client-$$"
  workspace_on dev-yours "$TEST_ROOT"
  "$REAL_TMUX" -L "$client_socket" -f /dev/null new-session -d -x 120 -y 30 \
    "TMUX= $REAL_TMUX -L $SOCKET -f /dev/null attach -t dev-yours"
  attached() { [ -n "$(tmux list-clients -t dev-yours -F '#{client_name}' 2>/dev/null)" ]; }
  wait_until attached || fail "the test client did not attach"
  printf '  dev-yours\n' > "$TEST_ROOT/fzf.answers"
  menu --run close </dev/null >/dev/null 2>&1
  wait_until closed dev-yours || fail "the workspace was not closed"
  moved() { tmux list-clients -F '#{session_name}' 2>/dev/null | grep -q '^dev-'; }
  wait_until moved || fail "the client left devws instead of moving to another workspace"
  "$REAL_TMUX" -L "$client_socket" kill-server
}

job_call() {
  cat "$TEST_ROOT/calls/job.sh" 2>/dev/null
}

# Push asks about the PR first, then pushes as a background job, with nothing
# left to wait for in the menu.
test_push_asks_then_runs_as_a_job() {
  tmux set-option -t dev-menu @devws_root "$TEST_ROOT/projects/app"
  rm -f "$TEST_ROOT/calls/job.sh"
  menu --run push </dev/null >/dev/null 2>&1
  [ "$(job_call)" = "start Push main -- env DEVWS_ROOT=$TEST_ROOT/projects/app $HOME/.tmuxinator/git_actions.sh push --pr no" ] ||
    fail "push started '$(job_call)'"
  tmux set-option -u -t dev-menu @devws_root
}

# Run this branch moves the ticked apps to the workspace's folder, as a job
# holding each app's lock.
test_run_this_branch_moves_the_ticked_apps() {
  tmux set-option -t dev-menu @devws_root "$TEST_ROOT/devws/app-feat-x"
  printf 'phi-planner\tbackend\nphi-planner-web\tweb\n' > "$TEST_ROOT/jf.apps"
  printf 'phi-planner\n' > "$TEST_ROOT/fzf.answers"
  rm -f "$TEST_ROOT/calls/job.sh"
  menu --run run-here </dev/null >/dev/null 2>&1
  [ "$(job_call)" = "start phi-planner → app-feat-x --lock phi-planner -- $HOME/.tmuxinator/jungleforge.sh run $TEST_ROOT/devws/app-feat-x phi-planner" ] ||
    fail "run-here started '$(job_call)'"
}

# Settings: whose (an app of the repo, or the shared services), which one,
# the new value, asked again while refused; an app running from this folder
# is restarted on yes.
test_settings_change_a_value_and_offer_a_restart() {
  local root="$TEST_ROOT/devws/app-feat-x"
  tmux set-option -t dev-menu @devws_root "$root"
  printf 'phi-planner\tbackend\nphi-planner-web\tweb\n' > "$TEST_ROOT/jf.apps"
  printf 'APP_HTTP_PORT\t8092\tnginx\nPHP_CONTAINER\tphi-php\t\n' > "$TEST_ROOT/jf.settings"
  printf 'phi-planner\t%s\n' "$root" > "$TEST_ROOT/jf.running"
  printf 'phi-planner · backend/deploy/.docker-env\tphi-planner\nAPP_HTTP_PORT = 8092   # nginx\tAPP_HTTP_PORT\n' > "$TEST_ROOT/fzf.answers"
  rm -f "$TEST_ROOT/calls/job.sh" "$TEST_ROOT/calls/jungleforge.sh"
  printf 'taken\n8093\n\n' | menu --run settings >/dev/null 2>&1
  grep -qF 'PHP_CONTAINER = phi-php' "$TEST_ROOT/calls/fzf.input" || fail "the settings list: $(cat "$TEST_ROOT/calls/fzf.input")"
  [ "$(cat "$TEST_ROOT/calls/jungleforge.sh")" = "set $root phi-planner APP_HTTP_PORT taken"$'\n'"set $root phi-planner APP_HTTP_PORT 8093" ] ||
    fail "settings set: $(cat "$TEST_ROOT/calls/jungleforge.sh")"
  [ "$(job_call)" = "start phi-planner → restart --lock phi-planner -- $HOME/.tmuxinator/jungleforge.sh run $root phi-planner" ] ||
    fail "the app was not restarted: '$(job_call)'"

  # The shared services: their own restart.
  printf 'shared services · jungleforge .env\tshared\nAPP_HTTP_PORT = 8092   # nginx\tAPP_HTTP_PORT\n' > "$TEST_ROOT/fzf.answers"
  rm -f "$TEST_ROOT/calls/job.sh" "$TEST_ROOT/calls/jungleforge.sh"
  printf '5433\n\n' | menu --run settings >/dev/null 2>&1
  grep -qx "set shared APP_HTTP_PORT 5433" "$TEST_ROOT/calls/jungleforge.sh" || fail "shared set: $(cat "$TEST_ROOT/calls/jungleforge.sh")"
  [ "$(job_call)" = "start Services --lock services -- $HOME/.tmuxinator/jungleforge.sh services" ] ||
    fail "the services were not restarted: '$(job_call)'"
  rm -f "$TEST_ROOT/jf.running" "$TEST_ROOT/jf.settings" "$TEST_ROOT/jf.apps"
}

# Esc on the apps goes back to the branch list (the stub's empty answer is
# Esc: nothing chosen).
test_esc_on_the_apps_goes_back_to_the_branches() {
  local main="$TEST_ROOT/projects/PhiPlanner"
  tmux set-option -t dev-menu @devws_root "$TEST_ROOT/devws/app-feat-x"
  printf 'phi-planner\tbackend\nphi-planner-web\tweb\n' > "$TEST_ROOT/jf.apps"
  printf 'main\t%s\n' "$main" > "$TEST_ROOT/jf.targets"
  printf '  main (%s)\t%s\n\n  main (%s)\t%s\nphi-planner\n' "$main" "$main" "$main" "$main" > "$TEST_ROOT/fzf.answers"
  rm -f "$TEST_ROOT/calls/job.sh"
  menu --run switch-run </dev/null >/dev/null 2>&1
  [ "$(job_call)" = "start phi-planner → PhiPlanner --lock phi-planner -- $HOME/.tmuxinator/jungleforge.sh run $main phi-planner" ] ||
    fail "after Esc on the apps, switch started '$(job_call)'"
}

# Switch lists main and the worktrees, the running one marked, and runs the
# chosen one; a repo with a single app is not asked which.
test_switch_marks_the_running_branch_and_runs_the_chosen_one() {
  local main="$TEST_ROOT/projects/PhiPlanner" branch="$TEST_ROOT/devws/app-feat-x"
  tmux set-option -t dev-menu @devws_root "$branch"
  printf 'phi-planner\tbackend\n' > "$TEST_ROOT/jf.apps"
  printf 'main\t%s\nfeat/x\t%s\n' "$main" "$branch" > "$TEST_ROOT/jf.targets"
  printf 'phi-planner\t%s\n' "$branch" > "$TEST_ROOT/jf.running"
  printf '  main (%s)\t%s\n' "$main" "$main" > "$TEST_ROOT/fzf.answers"
  rm -f "$TEST_ROOT/calls/job.sh"
  menu --run switch-run </dev/null >/dev/null 2>&1
  grep -qF "▶ feat/x" "$TEST_ROOT/calls/fzf.input" || fail "the running branch is not marked: $(cat "$TEST_ROOT/calls/fzf.input")"
  [ "$(job_call)" = "start phi-planner → PhiPlanner --lock phi-planner -- $HOME/.tmuxinator/jungleforge.sh run $main phi-planner" ] ||
    fail "switch started '$(job_call)'"
  rm -f "$TEST_ROOT/jf.running"
}

# Closing the running branch's workspace switches its apps back to main by
# default.
test_closing_the_running_branch_switches_back_to_main() {
  local folder main="$TEST_ROOT/projects/app"
  make_repo_with_worktree running
  folder="$TEST_ROOT/projects/app-running"
  workspace_on dev-running "$folder"
  printf 'phi-planner\tbackend\n' > "$TEST_ROOT/jf.apps"
  printf 'main\t%s\nrunning\t%s\n' "$main" "$folder" > "$TEST_ROOT/jf.targets"
  printf 'phi-planner\t%s\n' "$folder" > "$TEST_ROOT/jf.running"
  printf '  dev-running\n' > "$TEST_ROOT/fzf.answers"
  rm -f "$TEST_ROOT/calls/job.sh"
  # Keep the folder (Enter), then the default: back to main (Enter).
  printf '\n\n' | menu --run close >/dev/null 2>&1
  wait_until closed dev-running || fail "the workspace was not closed"
  switched() {
    [ "$(job_call)" = "start phi-planner → main --lock phi-planner -- $HOME/.tmuxinator/jungleforge.sh run $main phi-planner" ]
  }
  wait_until switched || fail "the apps were not switched back to main: $(job_call)"
  rm -f "$TEST_ROOT/jf.running"
}

# System monitor opens the system workspace at once, its log pane asking
# for the log there (choose=1); it asks nothing in the menu.
test_system_monitor_opens_at_once() {
  rm -f "$TEST_ROOT/calls/tmuxinator"
  : > "$TEST_ROOT/fzf.answers"
  menu --run system </dev/null >/dev/null 2>&1 || true
  grep -qx 'start system choose=1' "$TEST_ROOT/calls/tmuxinator" 2>/dev/null ||
    fail "System monitor did not start the system workspace: $(cat "$TEST_ROOT/calls/tmuxinator" 2>/dev/null)"
}

# Templates: an empty workspace on a folder, under the name asked for; the
# current workspace saved; a saved template opened on a folder, or deleted.
test_templates_tab_actions() {
  local folder="$TEST_ROOT/scratch" calls="$TEST_ROOT/calls/workspace_template.sh"
  mkdir -p "$folder"
  rm -f "$calls"
  # New empty workspace asks nothing: the home folder, a name of its own.
  menu --run new-empty </dev/null >/dev/null 2>&1 || true
  grep -qx "start blank $HOME dev-empty" "$calls" 2>/dev/null ||
    fail "New empty workspace did not start blank: $(cat "$calls" 2>/dev/null)"
  rm -f "$calls"
  tmux new-session -d -s dev-empty
  menu --run new-empty </dev/null >/dev/null 2>&1 || true
  tmux kill-session -t =dev-empty
  grep -qx "start blank $HOME dev-empty-2" "$calls" 2>/dev/null ||
    fail "a second empty workspace took the first one's name: $(cat "$calls" 2>/dev/null)"

  rm -f "$calls"
  printf 'mine\n\n' | menu --run save-template >/dev/null 2>&1 || true
  grep -qx "save dev-menu mine" "$calls" 2>/dev/null || fail "Save as template did not save: $(cat "$calls" 2>/dev/null)"

  rm -f "$calls"
  printf 'watch\n' > "$TEST_ROOT/fzf.answers"
  printf '%s\nagain\n' "$folder" | menu --run open-template >/dev/null 2>&1 || true
  grep -qx "start watch $folder dev-again" "$calls" 2>/dev/null ||
    fail "Open a template did not open it: $(cat "$calls" 2>/dev/null)"

  rm -f "$calls"
  printf 'watch\nKeep it\n' > "$TEST_ROOT/fzf.answers"
  menu --run delete-template </dev/null >/dev/null 2>&1 || true
  [ ! -e "$calls" ] || fail "Keep it still deleted the template"
  printf 'watch\nDelete it\n' > "$TEST_ROOT/fzf.answers"
  menu --run delete-template </dev/null >/dev/null 2>&1 || true
  grep -qx "delete watch" "$calls" 2>/dev/null || fail "Delete a template did not delete it: $(cat "$calls" 2>/dev/null)"
}

test_every_action_has_a_function() {
  local tab action function
  for tab in workspace templates layout agent agent/accounts agent/programs agent/memory team git jungleForge tools help; do
    for action in $(actions_of "$tab"); do
      function="$(menu --function "$action")" || fail "no function for $action"
      function="${function%% *}"
      bash -c ". '$SCRIPTS/workspace_actions.sh'; declare -F '$function' >/dev/null" ||
        fail "$action's function $function is not defined in workspace_actions.sh"
    done
  done
  ! menu --run no-such-action 2>/dev/null || fail "an unknown action was accepted"
}

# A Help item opens its guide page in a large popup on the same client, once
# the menu's popup has closed (from the tmux server: run-shell -b).
test_help_opens_the_guide_page() {
  local opened
  menu --run guide-shortcuts
  for _ in 1 2 3 4 5 6 7 8 9 10; do
    [ -s "$TEST_ROOT/calls/popup-command" ] && break
    sleep 0.1
  done
  opened="$(cat "$TEST_ROOT/calls/popup-command" 2>/dev/null)"
  [[ "$opened" == *"-w 90% -h 90%"* ]] || fail "the guide popup is not large: $opened"
  [[ "$opened" == *"guide.sh shortcuts"* ]] || fail "the guide popup does not show the page: $opened"
}

test_sidebar_opens_the_menu() {
  grep -q '☰ Menu' "$SCRIPTS/session_picker.sh" || fail "the sidebar has no Menu entry"
  ! grep -q 'Switch agent' "$SCRIPTS/session_picker.sh" || fail "the sidebar still lists the commands"
  grep -q 'devws_menu.sh' "$SCRIPTS/session_picker.sh" || fail "the sidebar entry does not open the menu"
  bash -n "$SCRIPTS/session_picker.sh" || fail "the sidebar script has a syntax error"
}

# With scroll margins (which tmux turns on for iTerm2), a pane scrolling
# under the menu drags the popup's cells: the pane showed through the menu.
test_scroll_margins_are_off() {
  grep -q "^set -as terminal-overrides ',\*:Cmg@:Clmg@:Dsmg@:Enmg@'" "$ROOT/config/tmux/tmux.conf" ||
    fail "tmux.conf leaves the scroll margins on"
}

test_space_opens_the_menu() {
  grep -q "^bind Space run-shell -b \"~/.tmuxinator/devws_menu.sh --popup '#{client_name}'\"" \
    "$ROOT/config/tmux/tmux.conf" || fail "C-b Space does not open the menu"
}

# Restart and Switch must recreate a closed main agent without replacing
# the editor or terminal that survived it.
test_agent_actions_reopen_a_closed_panel() {
  local action pane terminal
  cat > "$HOME/.tmuxinator/agent_runner.sh" <<'EOF'
#!/usr/bin/env bash
tmux set-option -p -t "$TMUX_PANE" @devws_role agent
tmux set-option -p -t "$TMUX_PANE" @devws_agent "$1"
exec sleep 600
EOF
  printf '#!/usr/bin/env bash\nexit 0\n' > "$HOME/.tmuxinator/agent_status.sh"
  chmod +x "$HOME/.tmuxinator/agent_runner.sh" "$HOME/.tmuxinator/agent_status.sh"
  tmux set-option -t dev-menu @devws_root "$TEST_ROOT"
  tmux set-option -t dev-menu @devws_agent claude
  terminal="$(tmux split-window -t "$PANE" -P -F '#{pane_id}' 'sleep 600')"
  tmux set-option -p -t "$terminal" @devws_role terminal
  pane="$(tmux split-window -t "$terminal" -P -F '#{pane_id}' 'sleep 600')"
  tmux set-option -p -t "$pane" @devws_role agent

  for action in restart-agent switch-agent; do
    tmux kill-pane -t "$pane"
    printf 'codex\n' > "$TEST_ROOT/fzf.answers"
    menu --run "$action" || fail "$action could not reopen the closed agent panel"
    reopened_agent() {
      pane="$(tmux list-panes -t dev-menu: -F '#{pane_id} #{@devws_role}' | awk '$2 == "agent" { print $1; exit }')"
      [ -n "$pane" ]
    }
    wait_until reopened_agent || fail "$action did not create a main agent panel"
    [ "$(tmux show-options -pqv -t "$PANE" @devws_role)" = editor ] || fail "$action replaced the editor"
    [ "$(tmux show-options -pqv -t "$terminal" @devws_role)" = terminal ] || fail "$action replaced the terminal"
    [ "$(tmux display-message -p -t "$pane" '#{pane_current_path}')" = "$(cd "$TEST_ROOT" && pwd -P)" ] || fail "$action opened outside the project"
  done
  [ "$(tmux show-options -pqv -t "$pane" @devws_agent)" = codex ] || fail "Switch did not start the chosen agent"
  tmux kill-pane -t "$pane"
  tmux kill-pane -t "$terminal"
  tmux set-option -u -t dev-menu @devws_root
}

# The sidebar's Space menu: the actions for the row's workspace, its app ones
# following JungleForge (set up, the repo configured, the folder running).
row_actions_of() {
  menu --row-items "$1" | cut -f1 | paste -sd ' ' -
}

test_the_row_menu_follows_the_apps_state() {
  local root="$TEST_ROOT/devws/row-app" running="$TEST_ROOT/devws-running-$(id -u)" always
  always="commit push restart-agent jump open-folder github worktree new close"
  workspace_on dev-row "$root"
  : > "$TEST_ROOT/jf.missing"
  [ "$(row_actions_of dev-row)" = "setup-jungleforge $always" ] ||
    fail "without JungleForge: $(row_actions_of dev-row)"
  rm "$TEST_ROOT/jf.missing"
  rm -f "$TEST_ROOT/jf.apps"
  [ "$(row_actions_of dev-row)" = "configure $always" ] ||
    fail "not configured: $(row_actions_of dev-row)"
  printf 'row-app\t\n' > "$TEST_ROOT/jf.apps"
  : > "$running"
  [ "$(row_actions_of dev-row)" = "run switch-run app-settings $always" ] ||
    fail "configured and stopped: $(row_actions_of dev-row)"
  printf '%s\n' "$root" > "$running"
  [ "$(row_actions_of dev-row)" = "stop logs shell migrate switch-run app-settings $always" ] ||
    fail "running: $(row_actions_of dev-row)"
  rm -f "$running" "$TEST_ROOT/jf.apps"
  tmux kill-session -t dev-row
}

# Its actions work on the row's workspace, not the one you are in.
test_row_actions_work_on_the_rows_workspace() {
  local root="$TEST_ROOT/devws/row-run"
  workspace_on dev-row "$root"
  printf 'row-run\t\n' > "$TEST_ROOT/jf.apps"
  rm -f "$TEST_ROOT/calls/job.sh"
  menu --row-run dev-row run </dev/null >/dev/null 2>&1
  [ "$(job_call)" = "start row-run → row-run --lock row-run -- $HOME/.tmuxinator/jungleforge.sh run $root row-run" ] ||
    fail "Run started '$(job_call)'"
  rm -f "$TEST_ROOT/jf.apps"
  ! menu --row-run dev-row nonsense 2>/dev/null || fail "an unknown action ran"
  menu --row-run dev-row close </dev/null >/dev/null 2>&1
  wait_until closed dev-row || fail "Close did not close the row's workspace"
  tmux has-session -t dev-menu || fail "Close closed the workspace you are in"
}

test_every_row_action_has_a_function() {
  local function
  for function in $(menu --row-functions); do
    bash -c ". '$SCRIPTS/workspace_actions.sh'; declare -F '$function' >/dev/null" ||
      fail "the row action's function $function is not defined in workspace_actions.sh"
  done
}

# Space on a row opens its workspace's menu; while you type a search, Space
# is a space.
test_space_on_a_row_opens_its_menu() {
  [ "$("$SCRIPTS/session_picker.sh" --space-action '')" = \
    "execute-silent('$SCRIPTS/session_picker.sh' --row-menu {1} >/dev/null 2>&1 &)" ] ||
    fail "Space with no search: $("$SCRIPTS/session_picker.sh" --space-action '')"
  [ "$("$SCRIPTS/session_picker.sh" --space-action 'orb')" = "put( )" ] ||
    fail "Space while searching: $("$SCRIPTS/session_picker.sh" --space-action 'orb')"
  workspace_on dev-row "$TEST_ROOT"
  rm -f "$TEST_ROOT/calls/popup-command"
  TMUX="fake,1,0" "$HOME/.tmuxinator/session_picker.sh" --row-menu workspace:dev-row
  grep -q -- "--row-menu dev-row" "$TEST_ROOT/calls/popup-command" 2>/dev/null ||
    fail "Space did not open dev-row's menu: $(cat "$TEST_ROOT/calls/popup-command" 2>/dev/null)"
  tmux kill-session -t dev-row
}

test_agent_actions_reopen_a_closed_panel
test_github_login_runs_interactively_and_preserves_failures() {
  cat > "$TEST_ROOT/bin/gh" <<'EOF'
#!/usr/bin/env bash
printf '%s\n' "$*" >> "$HOME/gh.log"
exit "${GH_LOGIN_STATUS:-0}"
EOF
  chmod +x "$TEST_ROOT/bin/gh"
  menu --run github-login </dev/null >/dev/null 2>&1 || fail "GitHub login action failed"
  grep -qx 'auth login' "$HOME/gh.log" || fail "menu did not run GitHub authentication"
  if GH_LOGIN_STATUS=1 menu --run github-login </dev/null >/dev/null 2>&1; then
    fail "failed GitHub login was reported as success"
  fi
  rm "$TEST_ROOT/bin/gh"
}

test_tabs_list_their_actions
test_github_login_runs_interactively_and_preserves_failures
test_an_agent_team_has_no_editor_items
test_open_an_agent_team_runs_devws_agentic
test_an_agent_team_changes_its_leader
test_an_agent_team_keeps_its_leader_pane
test_team_navigation_reuses_the_board_from_group_workspaces
test_team_roles_change_a_roles_setting
test_items_show_labels_and_shortcuts
test_typing_searches_every_tab
test_memory_items_need_ai_memory
test_agent_groups_open_their_own_dialog
test_the_jungleforge_tab_follows_setup
test_the_frequent_actions_have_keys
test_switching_tabs
test_header_marks_the_current_tab
test_devws_ui_draws_the_menu
test_network_devices_uses_the_cli
test_script_actions_run_for_the_session
test_new_panel_asks_what_to_open
test_move_panel_asks_which_way
test_the_menu_marks_itself_open
test_register_and_remove_agents
test_closing_a_worktree_workspace_asks_before_removing_it
test_closing_a_team_closes_its_group_workspaces_too
test_a_worktree_with_changes_is_kept_without_asking
test_a_worktree_with_only_untracked_files_is_deleted_when_asked
test_closing_the_main_folder_never_asks
test_closing_your_workspace_moves_you_to_another
test_a_worktree_workspace_on_a_new_branch
test_a_worktree_workspace_starts_from_the_chosen_base
test_a_github_workspace_opens_the_chosen_folder
test_push_asks_then_runs_as_a_job
test_run_this_branch_moves_the_ticked_apps
test_settings_change_a_value_and_offer_a_restart
test_register_scaffolds_and_registers_an_app
test_configure_keeps_the_run_configuration_in_the_repo
test_running_an_unregistered_repo_offers_registering
test_esc_on_the_apps_goes_back_to_the_branches
test_switch_marks_the_running_branch_and_runs_the_chosen_one
test_closing_the_running_branch_switches_back_to_main
test_system_monitor_opens_at_once
test_templates_tab_actions
test_every_action_has_a_function
test_help_opens_the_guide_page
test_sidebar_opens_the_menu
test_space_opens_the_menu
test_scroll_margins_are_off
test_the_row_menu_follows_the_apps_state
test_row_actions_work_on_the_rows_workspace
test_every_row_action_has_a_function
test_space_on_a_row_opens_its_menu

printf 'devws menu tests passed.\n'
