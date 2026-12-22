#!/usr/bin/env bash
# The devws menu: every workspace action, grouped in tabs, in a tmux popup
# (C-b Space, or "☰ Menu" in the sidebar). The actions themselves live in
# workspace_actions.sh, shared with the sidebar.
#
#   devws_menu.sh                   the menu (run inside the popup)
#   devws_menu.sh --popup [client]  opens the popup on a tmux client
#   devws_menu.sh --popup-run <action> [client]
#                                   one action alone in the menu's popup (its
#                                   key: C-b e, C-b g…)
#
# fzf calls these back while the menu is open; the tests use them too:
#   --items <tab>   the tab's actions: "<action><TAB><label and shortcut>"
#   --items-for <query>   the current tab's while nothing is typed; else
#                   every tab's, each tagged "<Tab> · ", for fzf to search
#   --header        the tab bar, the current tab marked
#   --tab           the current tab
#   --group <tab/group>   a group's own dialog (Agent › Accounts…); Esc goes
#                   back to the menu
#   --switch <next|prev|tab title>   changes tab; prints fzf actions to show it
#   --switch-at <column>             changes to the tab clicked at that column
#   --run <action>  runs an action; --function <action> names its function
#
# The sidebar's Space menu, for one workspace (session_picker.sh):
#   --row-popup <workspace> [client]   opens it in a popup
#   --row-menu <workspace>             the menu (run inside the popup)
#   --row-items <workspace>            its actions: "<action><TAB><label>"
#   --row-run <workspace> <action>     runs one on that workspace
#   --row-functions                    every action's function (the tests)

set -u

script="$HOME/.tmuxinator/devws_menu.sh"
# tab|action|label|shortcut|function in workspace_actions.sh, with its
# arguments[|when: see shown]. A "tab/group" row belongs to that group's
# dialog, opened by its tab's menu_group row; a search finds it too.
actions='workspace|github|⎇ Open or start a workspace||new_github_workspace
workspace|agentic|◈ Open an agent team||open_agentic_team
workspace|system|▤ System monitor||open_system_workspace
workspace|new|+ New folder workspace||new_workspace
workspace|new-context|◫ New workspace of several apps…||new_context
workspace|worktree|⑂ New worktree workspace||new_worktree_workspace
workspace|open-folder|⌂ Open folder in…||open_folder
workspace|close|× Close workspace||close_workspace
workspace|detach|⏏ Detach (workspaces keep running)|C-b d|detach_client
templates|new-empty|□ New empty workspace||new_empty_workspace
templates|save-template|⤓ Save as template||save_workspace_template
templates|open-template|▶ Open a template||open_workspace_template
templates|edit-template|✎ Edit a template||edit_workspace_template
templates|delete-template|× Delete a template||delete_workspace_template
layout|toggle-layout|▥ Toggle layout|C-b \|toggle_layout|editor
layout|minimize|▁ Minimize agent and terminal|C-b _|minimize_agents|editor
layout|header|▔ Hide or show the header|C-b C-s|toggle_header
layout|new-panel|▣ New panel|C-b N|new_panel
layout|move-panel|⇆ Move panel|C-b S-←→↑↓|move_panel
layout|switch-editor|⇄ Switch editor||switch_editor|editor
layout|ghostty-theme|◐ Apply Ghostty theme||apply_ghostty_theme
agent|jump|! Go to waiting agent|C-b a|jump_agent
agent|switch-agent|⇄ Switch agent||switch_agent
agent|restart-agent|↻ Restart agent||restart_agent
agent|follow-mode|◎ Agent follow|C-b F|choose_follow_mode
agent|initialize-agent|◇ Initialize agent||initialize_agent
agent|team-roles|⚙ Team roles||team_roles
agent|agent-accounts|☰ Accounts…||menu_group agent/accounts
agent|agent-programs|◆ Programs…||menu_group agent/programs
agent|agent-memory|⁘ Memory…||menu_group agent/memory|memory
agent/accounts|register-agent|＋ Register agent||register_agent
agent/accounts|check-agent|✓ Check agent||check_agent
agent/accounts|agent-folder|⌂ Change agent folder||change_agent_folder
agent/accounts|remove-agent|− Remove agent||remove_agent
agent/memory|memory-search|⁘ Search memory||search_memory|memory
agent/memory|memory-recent|◷ Recent memory||recent_memory|memory
agent/memory|memory-web|↗ Open memory web UI||open_memory_web|memory
agent/memory|memory-doctor|✚ Memory doctor||memory_doctor|memory
team|team-overview|◈ Team overview||open_team_view overview|agentic
team|team-agents|◇ Team agents||open_team_view agents|agentic
team|team-steps|✓ Team steps||open_team_view steps|agentic
team|team-activity|≡ Team activity||open_team_view activity|agentic
team|team-usage|◷ Team usage||open_team_view usage|agentic
team|team-leader|↩ Return to leader||open_team_leader|agentic
team|change-leader|⇄ Change leader…||change_leader|agentic
git|commit|✓ Commit (agent)|C-b g|commit_with_agent
git|commit-manual|✎ Commit manually||commit_by_hand
git|push|↑ Push / PR|C-b G|push_branch
git|tidy|⌫ Tidy up merged branches||tidy_up
git|github-login|⎇ GitHub login||login_github
jungleForge|setup-jungleforge|⚒ Set up JungleForge||setup_jungleforge|no-jungleforge
jungleForge|run-here|▶ Run this branch|C-b e|run_this_branch|jungleforge
jungleForge|switch-run|⇄ Switch running branch|C-b E|switch_running_branch|jungleforge
jungleForge|stop-run|■ Stop||stop_running_apps|jungleforge
jungleForge|services|⛃ Services||start_services|jungleforge
jungleForge|migrate|⇡ Migrate||migrate_running_app|jungleforge
jungleForge|shell|⌘ Shell||open_app_shell|jungleforge
jungleForge|logs|≡ Logs||open_app_logs|jungleforge
jungleForge|info|ⓘ Info||show_app_info|jungleforge
jungleForge|settings|⚙ Settings||change_app_setting|jungleforge
jungleForge|register-jungleforge|＋ Register in JungleForge||register_in_jungleforge|jungleforge
tools|open-database|⛁ Database|C-b B|open_database|editor
tools|database-folder|⛁ Database folder||choose_database_folder|editor
tools|job-log|◷ Job log|C-b j|show_job_log
tools|network-devices|◎ List network devices||list_network_devices
tools|usage-history|◷ Usage history||show_usage_history
help|guide|? Start here||open_guide README
help|guide-shortcuts|⌨ Shortcuts||open_guide shortcuts
help|guide-workspaces|⎇ Workspaces||open_guide workspaces
help|guide-layout|▥ Layout||open_guide layout
help|guide-agents|◇ Agents||open_guide agents
help|guide-agentic|◈ Agent teams||open_guide agentic
help|guide-git|✓ Git||open_guide git
help|guide-app|▶ JungleForge, jobs and database||open_guide app
help|guide-commands|$ Commands||open_guide commands
help|guide-configuration|⚙ Configuration||open_guide configuration'
# Each program's own screen (its module's menu_entry: ◆ OpenCode…), in the
# Agent tab's Programs dialog.
# shellcheck source=agents.sh
. "$HOME/.tmuxinator/agents.sh"
program_actions="$(while IFS= read -r kind; do agent_hook "$kind" menu_entry; done < <(agent_kinds) |
  sed 's#^agent|#agent/programs|#')"
[ -z "$program_actions" ] || actions+=$'\n'"$program_actions"
unset program_actions

session() {
  if [ -n "${TMUX_PANE:-}" ]; then
    tmux display-message -p -t "$TMUX_PANE" '#{session_name}'
  else
    tmux display-message -p '#{session_name}'
  fi
}

# Group workspaces belong to their team's task, even without a task option
# of their own. Cache the context for this menu invocation.
team_workspace="$(tmux show-options -qv -t "=$(session):" @devws_team_of 2>/dev/null)"
team_workspace="${team_workspace:-$(session)}"
team_task="$(tmux show-options -qv -t "=$team_workspace:" @devws_task 2>/dev/null)"
tabs=(workspace templates layout agent)
if [ -n "$team_task" ]; then
  tabs+=(team)
fi
# Both renderers capitalize the first letter of the tab ID.
tabs+=(git jungleForge tools help)

title() {
  printf '%s%s' "$(printf '%s' "${1:0:1}" | tr '[:lower:]' '[:upper:]')" "${1:1}"
}

current_tab() {
  local tab
  tab="$(tmux show-option -qv -t "$(session)" @devws_menu_tab)"
  [ "$tab" != app ] || tab=jungleForge
  case " ${tabs[*]} " in
    *" $tab "*) printf '%s' "$tab" ;;
    *) printf '%s' "${tabs[0]}" ;;
  esac
}

#   items <tab> [tag]   the tab's actions, their labels led by [tag]
items() {
  local tab action label shortcut function when
  while IFS='|' read -r tab action label shortcut function when; do
    [ "$tab" = "$1" ] || continue
    shown "$when" || continue
    printf '%s\t%-40s \033[2m%s\033[0m\n' "$action" "${2:-}$label" "$shortcut"
  done <<<"$actions"
}

# An action's "when": empty is always; memory is with ai-memory installed;
# jungleforge / no-jungleforge with or without jungleforge set up (asked once
# per listing); editor is in a workspace with an editor panel (an agent team,
# `devws agentic`, has none); agentic is in an agent team's workspace (it has
# a task), including its group workspaces.
shown() {
  case "$1" in
    '') return 0 ;;
    memory) command -v "${DEVWS_AI_MEMORY:-ai-memory}" >/dev/null 2>&1 ;;
    jungleforge) jungleforge_available ;;
    no-jungleforge) ! jungleforge_available ;;
    editor) workspace_has_editor ;;
    agentic) [ -n "$team_task" ] ;;
    *) return 1 ;;
  esac
}

editor_state=""
workspace_has_editor() {
  if [ -z "$editor_state" ]; then
    if tmux list-panes -s -t "=$(session)" -F '#{@devws_role}' 2>/dev/null | grep -qx editor; then
      editor_state=yes
    else
      editor_state=no
    fi
  fi
  [ "$editor_state" = yes ]
}

jungleforge_state=""
jungleforge_available() {
  if [ -z "$jungleforge_state" ]; then
    if "$HOME/.tmuxinator/jungleforge.sh" available 2>/dev/null; then
      jungleforge_state=yes
    else
      jungleforge_state=no
    fi
  fi
  [ "$jungleforge_state" = yes ]
}

# The groups of a tab ("agent/accounts"…), in the order they first appear.
groups_of() {
  awk -F '|' -v tab="$1" 'index($1, tab "/") == 1 && !seen[$1]++ { print $1 }' <<<"$actions"
}

# While nothing is typed, the tab; once something is, every tab's actions,
# its groups' too, tagged with theirs, which fzf then filters by what was
# typed.
items_for() {
  local tab group
  if [ -z "$1" ]; then
    items "$(current_tab)"
    return
  fi
  for tab in "${tabs[@]}"; do
    items "$tab" "$(title "$tab") · "
    while IFS= read -r group; do
      [ -n "$group" ] || continue
      items "$group" "$(title "$tab") › $(title "${group#*/}") · "
    done < <(groups_of "$tab")
  done
}

header() {
  local current tab
  current="$(current_tab)"
  for tab in "${tabs[@]}"; do
    if [ "$tab" = "$current" ]; then
      printf '\033[1;30;46m %s \033[0m ' "$(title "$tab")"
    else
      printf '\033[2m %s \033[0m ' "$(title "$tab")"
    fi
  done
  printf '\n'
}

# Moves to the next or previous tab (wrapping around) or to the tab clicked
# in the header; a click beside the tabs changes nothing.
switch_tab() {
  local current index count=${#tabs[@]} target="" tab
  current="$(current_tab)"
  for index in "${!tabs[@]}"; do
    [ "${tabs[$index]}" = "$current" ] && break
  done
  case "$1" in
    next) target="${tabs[$(((index + 1) % count))]}" ;;
    prev) target="${tabs[$(((index + count - 1) % count))]}" ;;
    *)
      for tab in "${tabs[@]}"; do
        [ "$(title "$tab")" = "$1" ] && target="$tab"
      done
      ;;
  esac
  [ -n "$target" ] || return 0
  tmux set-option -t "$(session)" @devws_menu_tab "$target"
  # With something typed, the search across every tab stays.
  printf "reload('%s' --items-for {q})+transform-header('%s' --header)+first\n" "$script" "$script"
}

# The tab bar is " Title " per tab, one space apart; fzf reports a header
# click's column (its "word" would be the whole bar, split on tabs).
switch_at() {
  local column="$1" start=1 width tab
  case "$column" in ''|*[!0-9]*) return 0 ;; esac
  for tab in "${tabs[@]}"; do
    width=$((${#tab} + 2))
    if [ "$column" -ge "$start" ] && [ "$column" -lt $((start + width)) ]; then
      switch_tab "$(title "$tab")"
      return 0
    fi
    start=$((start + width + 1))
  done
}

function_for() {
  local tab action label shortcut function when
  while IFS='|' read -r tab action label shortcut function when; do
    if [ "$action" = "$1" ]; then
      printf '%s' "$function"
      return 0
    fi
  done <<<"$actions"
  return 1
}

run_action() {
  local function
  local -a command
  if ! function="$(function_for "$1")"; then
    printf 'devws menu: unknown action: %s\n' "$1" >&2
    return 2
  fi
  read -r -a command <<<"$function"
  . "$HOME/.tmuxinator/workspace_actions.sh"
  "${command[@]}"
}

open_popup() {
  local client="${1:-}"
  # Room for the full tab bar, including Team, and the actions' questions.
  tmux display-popup ${client:+-c "$client"} -E -w 90 -h 18 -T ' devws ' "$script"
}

# One action alone in the menu's popup: what its key (C-b e, C-b g…) opens.
popup_run() {
  local action="$1" client="${2:-}"
  function_for "$action" >/dev/null || { printf 'devws menu: unknown action: %s\n' "$action" >&2; return 2; }
  tmux display-popup ${client:+-c "$client"} -E -w 70 -h 18 -T ' devws ' "$script --run $action"
}

# The menu in the shared picker look (picker.sh). Typing searches every tab.
# "tab<TAB>action<TAB>label<TAB>shortcut" for every action shown, tab by tab,
# then its groups' with "<TAB>Group" (devws-ui shows those only in a search):
# all devws-ui's menu needs, at once (it calls nothing back while open).
menu_rows() {
  local tab group row_tab action label shortcut function when
  for tab in "${tabs[@]}"; do
    while IFS='|' read -r row_tab action label shortcut function when; do
      [ "$row_tab" = "$tab" ] || continue
      shown "$when" || continue
      printf '%s\t%s\t%s\t%s\n' "$tab" "$action" "$label" "$shortcut"
    done <<<"$actions"
    while IFS= read -r group; do
      [ -n "$group" ] || continue
      while IFS='|' read -r row_tab action label shortcut function when; do
        [ "$row_tab" = "$group" ] || continue
        shown "$when" || continue
        printf '%s\t%s\t%s\t%s\t%s\n' "$tab" "$action" "$label" "$shortcut" "$(title "${group#*/}")"
      done <<<"$actions"
    done < <(groups_of "$tab")
  done
}

# devws-ui's rows for a group's dialog: its shown actions, in one tab named
# after the group.
group_rows() {
  local row_tab action label shortcut function when
  while IFS='|' read -r row_tab action label shortcut function when; do
    [ "$row_tab" = "$1" ] || continue
    shown "$when" || continue
    printf '%s\t%s\t%s\t%s\n' "$2" "$action" "$label" "$shortcut"
  done <<<"$actions"
}

# A group's own dialog: its actions alone, the group's name as its title.
# Esc goes back to the menu, on the tab the group is in.
show_group() {
  local group="$1" name selected ui="${DEVWS_UI:-$HOME/.cargo/bin/devws-ui}" status=0
  name="$(title "${group#*/}")"
  [ -n "$(items "$group")" ] || { printf 'devws menu: unknown group: %s\n' "$group" >&2; return 2; }
  if [ -x "$ui" ]; then
    selected="$(group_rows "$group" "$name" | "$ui" menu --tab "$name")" || status=$?
    selected="${selected#*$'\t'}"
    [ "$status" -eq 0 ] && [ -n "$selected" ] || { show_menu; return; }
  else
    selected="$(
      items "$group" |
        "$HOME/.tmuxinator/picker.sh" "$name" "$(title "${group%%/*}") › $name" \
          --height=100% --no-sort --delimiter=$'\t' --with-nth=2 \
          --footer=$'\033[2mEnter run · Esc back to the menu\033[0m' \
          --gutter=' ' --info=hidden --border=none --margin=0 --padding=0 \
          --bind='left-click:accept'
    )" || { show_menu; return; }
    [ -n "$selected" ] || { show_menu; return; }
    selected="${selected%%$'\t'*}"
  fi
  run_action "$selected"
}

# devws-ui draws the menu when rust_tools.sh installed it (DEVWS_UI names
# another): its hidden cursor keeps the popup from flickering as tmux redraws
# it. It answers "tab<TAB>action", or the tab alone on Esc (130); the tab is
# where the next menu opens.
show_ui_menu() {
  local ui="$1" answer status=0
  answer="$(menu_rows | "$ui" menu --tab "$(current_tab)")" || status=$?
  [ -n "$answer" ] && tmux set-option -t "$(session)" @devws_menu_tab "${answer%%$'\t'*}"
  [ "$status" -eq 0 ] && [[ "$answer" == *$'\t'* ]] || return 0
  run_action "${answer#*$'\t'}"
}

show_menu() {
  local selected ui="${DEVWS_UI:-$HOME/.cargo/bin/devws-ui}"
  if [ -x "$ui" ]; then
    show_ui_menu "$ui"
    return
  fi
  selected="$(
    items "$(current_tab)" |
      "$HOME/.tmuxinator/picker.sh" Search "$(header)" \
        --height=100% --no-sort --delimiter=$'\t' --with-nth=2 \
        --footer=$'\033[2m←/→ tab · type to search every tab · Enter run · Esc close\033[0m' \
        --gutter=' ' --info=hidden --border=none --margin=0 --padding=0 \
        --bind="change:reload-sync('$script' --items-for {q})" \
        --bind="right:transform:'$script' --switch next" \
        --bind="tab:transform:'$script' --switch next" \
        --bind="left:transform:'$script' --switch prev" \
        --bind="btab:transform:'$script' --switch prev" \
        --bind="click-header:transform:'$script' --switch-at \"\$FZF_CLICK_HEADER_COLUMN\"" \
        --bind='left-click:accept'
  )" || return 0
  [ -n "$selected" ] || return 0
  run_action "${selected%%$'\t'*}"
}

# The sidebar's Space menu (session_picker.sh): what to do with the workspace
# of the row it opened on, without going there. Its app actions follow
# JungleForge: set up, the repo configured to run, the folder running (the
# sidebar's ▶ running marks, so no Docker call). "go" goes to the workspace
# first: the action opens a panel there, or is one to watch.
# action|label|function in workspace_actions.sh|when|go
row_actions='setup-jungleforge|⚒ Set up JungleForge|setup_jungleforge|missing
configure|＋ Configure to run|register_in_jungleforge|unconfigured
run|▶ Run this branch|run_this_branch|stopped
stop|■ Stop|stop_running_apps|running
logs|≡ Logs|open_app_logs|running|go
shell|⌘ Shell|open_app_shell|running|go
migrate|⇡ Migrate|migrate_running_app|running
switch-run|⇄ Switch running branch|switch_running_branch|configured
app-settings|⚙ App settings|change_app_setting|configured
commit|✓ Commit (agent)|commit_with_agent||go
push|↑ Push / PR|push_branch|
restart-agent|↻ Restart agent|restart_agent|
jump|! Go to waiting agent|jump_agent|
open-folder|⌂ Open folder in…|open_folder|
add-to-context|◫ Add to a workspace…|add_to_context|
remove-from-context|− Remove from this workspace|remove_from_context|context
github|⎇ Open or start a branch|new_github_workspace|
worktree|⑂ New worktree workspace|new_worktree_workspace|
new|+ New folder workspace|new_workspace|
close|× Close this workspace|close_workspace_named|'

# The sidebar's record of the folders apps run from (session_picker.sh).
running_cache() {
  local folder="${TMPDIR:-/tmp}"
  printf '%s/devws-running-%s' "${folder%/}" "$(id -u)"
}

# <workspace>'s app: missing (no JungleForge), unconfigured, stopped or
# running.
row_app_state() {
  local root
  root="$(tmux show-options -qv -t "=$1:" @devws_root 2>/dev/null)"
  if ! jungleforge_available; then
    printf 'missing'
  elif ! "$HOME/.tmuxinator/jungleforge.sh" configured "$root" >/dev/null 2>&1; then
    printf 'unconfigured'
  elif grep -qxF "$root" "$(running_cache)" 2>/dev/null; then
    printf 'running'
  else
    printf 'stopped'
  fi
}

# "<action><TAB><label>" for each action shown for <workspace>.
row_items() {
  local state action label function when go
  state="$(row_app_state "$1")"
  while IFS='|' read -r action label function when go; do
    case "$when" in
      '') ;;
      configured) [ "$state" = stopped ] || [ "$state" = running ] || continue ;;
      context) [ -n "${DEVWS_ACTION_CONTEXT:-}" ] || continue ;;
      *) [ "$when" = "$state" ] || continue ;;
    esac
    printf '%s\t%s\n' "$action" "$label"
  done <<<"$row_actions"
}

# Runs a row action on <workspace>: the actions read it as their workspace
# (current_workspace), git_actions.sh through TMUX_PANE.
row_run() {
  local workspace="$1" action="$2" row function go pane
  row="$(awk -F '|' -v action="$action" '$1 == action { print $3 "|" $5; exit }' <<<"$row_actions")"
  [ -n "$row" ] || { printf 'devws menu: unknown action: %s\n' "$action" >&2; return 2; }
  tmux has-session -t "=$workspace" 2>/dev/null || { printf 'devws menu: no workspace %s\n' "$workspace" >&2; return 2; }
  IFS='|' read -r function go <<<"$row"
  pane="$(tmux list-panes -t "=$workspace:" -F '#{pane_id}' 2>/dev/null | head -n 1)"
  export DEVWS_ACTION_WORKSPACE="$workspace" TMUX_PANE="$pane"
  [ "$go" != go ] || tmux switch-client -t "=$workspace" 2>/dev/null
  . "$HOME/.tmuxinator/workspace_actions.sh"
  "$function"
}

# The menu for <workspace>, drawn as the main menu is (devws-ui, else
# picker.sh), one tab.
show_row_menu() {
  local workspace="$1" selected answer status=0 ui="${DEVWS_UI:-$HOME/.cargo/bin/devws-ui}"
  if [ -x "$ui" ]; then
    answer="$(row_items "$workspace" | awk -F '\t' -v OFS='\t' '{ print "actions", $1, $2, "" }' |
      "$ui" menu --tab actions)" || status=$?
    [ "$status" -eq 0 ] && [[ "$answer" == *$'\t'* ]] || return 0
    row_run "$workspace" "${answer#*$'\t'}"
    return
  fi
  selected="$(
    row_items "$workspace" |
      "$HOME/.tmuxinator/picker.sh" Action "$workspace" \
        --height=100% --no-sort --delimiter=$'\t' --with-nth=2 \
        --info=hidden --border=none --margin=0 --padding=0 --bind='left-click:accept'
  )" || return 0
  [ -n "$selected" ] || return 0
  row_run "$workspace" "${selected%%$'\t'*}"
}

row_popup() {
  local workspace="$1" client="${2:-}" command
  [ -n "$workspace" ] || { printf 'devws menu: no workspace given\n' >&2; return 2; }
  printf -v command '%q --row-menu %q' "$script" "$workspace"
  # Opened on its row in a workspace of several apps (the sidebar's in:…):
  # the popup's actions know which, to take it out of it.
  [ -z "${DEVWS_ACTION_CONTEXT:-}" ] || printf -v command 'DEVWS_ACTION_CONTEXT=%q %s' "$DEVWS_ACTION_CONTEXT" "$command"
  tmux display-popup ${client:+-c "$client"} -E -w 60 -h 24 -T " $workspace " "$command"
}

# While the menu (or an action it runs, as C-b N's popup does) is open, the
# header's ghost and the agents' spinners hold still: each of their redraws
# would show the panes behind the popup for an instant. They watch this file
# (header_ticker.sh, agent_status.sh).
mark_popup_open() {
  local flag="${TMPDIR:-/tmp}"
  flag="${flag%/}/devws-popup-$(id -u)"
  : > "$flag"
  trap 'rm -f "'"$flag"'"' EXIT
}

case "${1:-}" in
  --run | --row-run | --row-menu | '') mark_popup_open ;;
esac

case "${1:-}" in
  --items) items "${2:-}" ;;
  --items-for) items_for "${2:-}" ;;
  --popup-run) popup_run "${2:-}" "${3:-}" ;;
  --header) header ;;
  --tab) current_tab ;;
  --switch) switch_tab "${2:-}" ;;
  --switch-at) switch_at "${2:-}" ;;
  --run) run_action "${2:-}" ;;
  --group) show_group "${2:-}" ;;
  --function) function_for "${2:-}" ;;
  --popup) open_popup "${2:-}" ;;
  --row-items) row_items "${2:-}" ;;
  --row-functions) cut -d '|' -f3 <<<"$row_actions" ;;
  --row-run) row_run "${2:-}" "${3:-}" ;;
  --row-menu) show_row_menu "${2:-}" ;;
  --row-popup) row_popup "${2:-}" "${3:-}" ;;
  '') show_menu ;;
  *)
    printf 'Usage: devws_menu.sh [--popup [client]]\n' >&2
    exit 2
    ;;
esac
