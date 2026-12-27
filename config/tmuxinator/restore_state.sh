#!/usr/bin/env bash
# Rebuild the workspaces recorded by save_state.sh.
#
# Never attaches: the caller decides whether to attach or switch-client. Safe to
# run repeatedly — workspaces that are already open are left untouched.

set -u

script_dir="$(dirname "$0")"
state_root="$HOME/.devws-state"
state_file="$state_root/sessions.tsv"
lock_dir="$state_root/restore.lock"
config="$HOME/.tmuxinator/.env"
tab="$(printf '\t')"

waiting_file="$state_root/teams-waiting.tsv"
agentic_command="${DEVWS_AGENTIC_COMMAND:-devagentics}"
# How long a background retry waits for Docker for the teams that wait on
# it, in seconds; 0 turns the retry off.
docker_wait="${DEVWS_RESTORE_DOCKER_WAIT:-300}"

[ -r "$config" ] && . "$config"
# shellcheck source=agents.sh
. "$HOME/.tmuxinator/agents.sh"
[ -s "$state_file" ] || exit 0

docker_answers() { docker info >/dev/null 2>&1; }

# The retry a restore leaves for the teams that waited on Docker: it waits for
# Docker (and for that restore to end), then restores again. The workspaces
# already open are left as they are.
if [ -n "${DEVWS_RESTORE_RETRY:-}" ]; then
  waited=0
  until docker_answers; do
    if [ "$waited" -ge "$docker_wait" ]; then
      printf 'devws restore: Docker did not answer in %ss; run devws restore once it does\n' "$docker_wait" >&2
      exit 0
    fi
    sleep 2
    waited=$((waited + 2))
  done
  waited=0
  while [ -d "$lock_dir" ] && [ "$waited" -lt 120 ]; do
    sleep 1
    waited=$((waited + 1))
  done
fi

mkdir -p "$state_root" || exit 1
# mkdir is the atomic lock primitive; its presence also suppresses save_state.sh.
if ! mkdir "$lock_dir" 2>/dev/null; then
  printf 'devws restore: another restore is already running\n' >&2
  exit 1
fi
# The server is started from $HOME, then kept up until the workspaces exist.
"$script_dir/start_server.sh" || exit 1
trap 'tmux set-option -g exit-empty on 2>/dev/null; rmdir "$lock_dir" 2>/dev/null' EXIT

restored=""
# The teams that could not come back, as their W lines: save_state.sh keeps
# them until a restore brings them back, the user closes them or their task
# ends.
waiting_rows=""
waits_for_docker=0
docker_desktop_started=0

valid_choice() {
  local value="$1"
  local list="$2"
  local fallback="$3"
  local candidate

  for candidate in $list; do
    if [ "$candidate" = "$value" ]; then
      printf '%s\n' "$value"
      return 0
    fi
  done
  printf '%s\n' "$fallback"
}

terminal_pane() {
  # @devws_role is authoritative; the title only survives in workspaces created
  # before the terminal pane started marking itself.
  tmux list-panes -t "$1:" \
    -F "#{pane_id}${tab}#{@devws_role}${tab}#{pane_title}" 2>/dev/null |
    awk -F '\t' '
      $2 == "terminal" { print $1; exit }
      $3 == "terminal" { fallback = $1 }
      END { if (fallback != "") print fallback }'
}

picker_pane() {
  tmux list-panes -t "$1:" -F "#{pane_id}${tab}#{pane_title}" 2>/dev/null |
    awk -F '\t' '$2 == "devws-picker" { print $1; exit }'
}

wait_for_workspace() {
  local session="$1"
  local attempt=0

  # tmuxinator creates the panes immediately but their commands run
  # asynchronously, so wait until both the terminal pane and the sidebar have
  # identified themselves. Until then neither can be found reliably.
  # tmuxinator can take upwards of ten seconds to finish building a session.
  while [ "$attempt" -lt 300 ]; do
    if [ -n "$(terminal_pane "$session")" ] && [ -n "$(picker_pane "$session")" ]; then
      return 0
    fi
    attempt=$((attempt + 1))
    sleep 0.1
  done
  [ -n "$(terminal_pane "$session")" ]
}

# A workspace from a template starts whole from it: the system workspace
# (system.yml, whose log pane reads the log it followed: system_panel.sh), an
# empty workspace or one of your own templates (workspace_template.sh). It
# has no agent to resume or terminal to find; it is ready once its sidebar
# names itself.
#   start_template_workspace <command…>
start_template_workspace() {
  local attempt=0

  tmux has-session -t "=$pending_session" 2>/dev/null && return 0
  "$@" </dev/null >/dev/null 2>&1
  while [ -z "$(picker_pane "$pending_session")" ]; do
    attempt=$((attempt + 1))
    if [ "$attempt" -ge 300 ]; then
      printf 'devws restore: %s did not finish starting\n' "$pending_session" >&2
      return 0
    fi
    sleep 0.1
  done
  restored="${restored}${pending_session}"$'\n'
}

# Docker, which every team needs. macOS starts Docker Desktop, once, without
# waiting for it here: the teams that wait get a background retry. On Linux
# the user's rootless daemon is the system's to start.
docker_is_ready() {
  docker_answers && return 0
  if [ "$docker_desktop_started" = 0 ] && [ "$(uname)" = Darwin ]; then
    open -a Docker >/dev/null 2>&1
    docker_desktop_started=1
  fi
  return 1
}

team_waits() {
  printf 'devws restore: %s waits: %s; devws restore brings it back once it can\n' \
    "$pending_session" "$1" >&2
  waiting_rows="${waiting_rows}$(printf 'W\t%s\t%s\t%s\t%s\t%s\t%s\t%s\tagentic' \
    "$pending_session" "$pending_root" "$pending_agent" "$pending_editor" \
    "$pending_picker" "$pending_layout" "${pending_task:--}")"$'\n'
}

# <task>: its status (planning, approved, paused) from devAgentics; nothing
# when devAgentics does not list it (archived), and a failure when
# devAgentics does not answer.
task_status() {
  local list
  list="$("$agentic_command" task list </dev/null 2>/dev/null)" || return 1
  printf '%s\n' "$list" | awk -v task="$1" '$1 == task { print $3; exit }'
}

# An agent team comes back as devws agentic opens it, with TMUX unset and no
# terminal so it does not move the user's screen, then devAgentics starts
# again the agents whose panels went. Its floor workspace is devAgentics's
# to open, when those agents start.
restore_team() {
  local status error_file="$state_root/restore-team.err"

  case "$pending_session" in *-floor) return 0 ;; esac
  case "$pending_editor" in *Floor*) return 0 ;; esac
  tmux has-session -t "=$pending_session" 2>/dev/null && return 0
  if [ -z "$pending_task" ]; then
    printf 'devws restore: skipped %s: an agent team without a task\n' "$pending_session" >&2
    return 0
  fi
  if ! status="$(task_status "$pending_task")"; then
    team_waits "$agentic_command did not answer"
    return 0
  fi
  if [ -z "$status" ]; then
    printf 'devws restore: skipped %s: its task %s is gone\n' "$pending_session" "$pending_task" >&2
    return 0
  fi
  if [ ! -d "$pending_root" ]; then
    printf 'devws restore: skipped %s: folder is gone: %s\n' "$pending_session" "$pending_root" >&2
    return 0
  fi
  if ! docker_is_ready; then
    waits_for_docker=1
    team_waits "Docker is not running"
    return 0
  fi
  if ! env -u TMUX "$script_dir/agentic.sh" "$pending_root" </dev/null >/dev/null 2>"$error_file"; then
    team_waits "its workspace did not open: $(head -n 1 "$error_file" 2>/dev/null)"
    return 0
  fi
  restored="${restored}${pending_session}"$'\n'
  if [ "$status" = paused ]; then
    printf 'devws restore: %s: task %s is paused, and stays paused\n' "$pending_session" "$pending_task" >&2
    return 0
  fi
  "$agentic_command" task resume "$pending_task" </dev/null >/dev/null 2>"$error_file" ||
    printf 'devws restore: %s: its agents did not start again: %s\n' \
      "$pending_session" "$(head -n 1 "$error_file" 2>/dev/null)" >&2
}

pending_session=""
pending_root=""
pending_picker=1
pending_layout=""
pending_panes=0
pending_terminal_cwd=""
pending_extras="" pending_order=""
pending_saved_editor=0
pending_task=""
pending_template=""
pending_skip=1

start_workspace() {
  local agent editor

  pending_skip=1
  [ -n "$pending_session" ] || return 0

  if [ "$pending_template" = system ]; then
    start_template_workspace tmuxinator start --no-attach system
    return 0
  fi
  if [ -n "$pending_template" ] && "$script_dir/workspace_template.sh" is-template "$pending_template"; then
    if [ ! -d "$pending_root" ]; then
      printf 'devws restore: skipped %s: folder is gone: %s\n' "$pending_session" "$pending_root" >&2
      return 0
    fi
    start_template_workspace "$script_dir/workspace_template.sh" start "$pending_template" \
      "$pending_root" "$pending_session" --no-attach
    return 0
  fi

  if [ "$pending_template" = agentic ]; then
    restore_team
    return 0
  fi
  if [ -n "$pending_template" ]; then
    printf 'devws restore: skipped %s: its template %s is gone\n' "$pending_session" "$pending_template" >&2
    return 0
  fi

  if tmux has-session -t "=$pending_session" 2>/dev/null; then
    return 0
  fi
  if [ ! -d "$pending_root" ]; then
    printf 'devws restore: skipped %s: folder is gone: %s\n' \
      "$pending_session" "$pending_root" >&2
    return 0
  fi

  agent="$(valid_choice "$pending_agent" "$(agent_names | tr '\n' ' ')" \
    "${DEVWS_DEFAULT_AGENT:-claude}")"
  editor="$(valid_choice "$pending_editor" "${DEVWS_EDITORS:-nvim vim code zed}" \
    "${DEVWS_DEFAULT_EDITOR:-nvim}")"
  [ "$agent" = "$pending_agent" ] ||
    printf 'devws restore: %s: unknown agent "%s"; using %s\n' \
      "$pending_session" "$pending_agent" "$agent" >&2
  [ "$editor" = "$pending_editor" ] ||
    printf 'devws restore: %s: unknown editor "%s"; using %s\n' \
      "$pending_session" "$pending_editor" "$editor" >&2

  # stdin is detached from the record loop's descriptor so the generated
  # tmuxinator script cannot swallow the rest of the state file. resume=1:
  # the agent picks up its last conversation in the folder.
  tmuxinator start --no-attach dev \
    project_root="$pending_root" agent="$agent" editor="$editor" resume=1 \
    </dev/null >/dev/null 2>&1

  if ! wait_for_workspace "$pending_session"; then
    printf 'devws restore: %s did not finish starting\n' "$pending_session" >&2
    return 0
  fi
  [ -z "$pending_task" ] || tmux set-option -t "=$pending_session:" @devws_task "$pending_task" 2>/dev/null
  restored="${restored}${pending_session}"$'\n'
  pending_skip=0
}

# The template builds picker, editor, agent and terminal, and the extra panes
# come after the terminal; select-layout gives the saved layout's cells by
# pane order. So each pane is first moved to the index its role was saved at
# (extras of one role in their saved order). Nothing moves when the panes do
# not match the saved roles one for one.
order_panes() {
  local id role index found position
  local -a ids=() roles=() saved=() used=() desired=() current=()

  # awk, not read: a tab is whitespace to read, and a pane without a role
  # would take its title for one.
  while read -r id role; do
    ids+=("$id")
    roles+=("$role")
  done < <(
    tmux list-panes -t "$pending_session:" -F "#{pane_id}${tab}#{@devws_role}${tab}#{pane_title}" 2>/dev/null |
      awk -F '\t' '{
        role = $2
        sub(/^minimized-/, "", role)
        if (role == "") role = ($3 == "devws-picker" ? "picker" : ($3 == "terminal" ? "terminal" : "extra"))
        print $1, role
      }'
  )
  read -r -a saved <<< "$pending_order"
  [ "${#saved[@]}" -gt 0 ] && [ "${#saved[@]}" = "${#ids[@]}" ] || return 0

  for role in "${saved[@]}"; do
    found=""
    for index in "${!ids[@]}"; do
      if [ "${roles[$index]}" = "$role" ] && [ -z "${used[$index]:-}" ]; then
        found="$index"
        break
      fi
    done
    [ -n "$found" ] || return 0
    used[$found]=1
    desired+=("${ids[$found]}")
  done

  current=("${ids[@]}")
  for position in "${!desired[@]}"; do
    [ "${current[$position]}" = "${desired[$position]}" ] && continue
    for index in "${!current[@]}"; do
      [ "${current[$index]}" = "${desired[$position]}" ] && break
    done
    tmux swap-pane -d -s "${desired[$position]}" -t "${current[$position]}" 2>/dev/null || return 0
    current[$index]="${current[$position]}"
    current[$position]="${desired[$position]}"
  done
}

flush_workspace() {
  local pane cwd picker count added role agent command stand_in

  [ "$pending_skip" = 0 ] || return 0

  if [ "$pending_picker" = 0 ]; then
    picker="$(picker_pane "$pending_session")"
    [ -n "$picker" ] && tmux kill-pane -t "$picker" 2>/dev/null
  fi

  # A workspace saved without its main editor, where New panel's Neovim had
  # taken its place: the template opened its editor again, and that one
  # stands in for the first saved Neovim. A second one beside it would also
  # leave more panes than were saved, and the saved layout unapplied.
  stand_in=0
  if [ "$pending_saved_editor" = 0 ] &&
      tmux list-panes -t "$pending_session:" -F '#{@devws_role}' 2>/dev/null | grep -qx editor; then
    stand_in=1
  fi

  # The extra panels go back beside the terminal: shells, and New panel's
  # agents (a new conversation, with the same agent) and Neovims.
  pane="$(terminal_pane "$pending_session")"
  if [ -n "$pane" ]; then
    printf '%s' "$pending_extras" | while IFS='|' read -r role cwd agent; do
      [ -n "$role" ] || continue
      if [ "$role" = extra-editor ] && [ "$stand_in" = 1 ]; then
        stand_in=0
        continue
      fi
      [ -d "$cwd" ] || cwd="$pending_root"
      command=""
      case "$role" in
        extra-agent)
          agent="$(valid_choice "$agent" "$(agent_names | tr '\n' ' ')" "${DEVWS_DEFAULT_AGENT:-claude}")"
          command="$(printf '%q %q --extra' "$HOME/.tmuxinator/agent_runner.sh" "$agent")"
          ;;
        extra-editor) command="nvim ." ;;
      esac
      added="$(
        tmux split-window -d -h -t "$pane" -c "$cwd" -P -F '#{pane_id}' ${command:+"$command"} 2>/dev/null
      )" || continue
      tmux set-option -p -t "$added" @devws_role "$role" 2>/dev/null
      [ "$role" = extra-agent ] && tmux set-option -p -t "$added" @devws_agent "$agent" 2>/dev/null
    done
  fi

  # The database pane is reopened before the layout is applied, which only
  # happens when the pane count matches the saved one.
  if [ "$pending_database" = 1 ]; then
    "$script_dir/open_database.sh" "$pending_session" --no-focus >/dev/null 2>&1 ||
      printf 'devws restore: %s: could not reopen the database pane\n' "$pending_session" >&2
  fi

  if [ -n "$pending_layout" ]; then
    count="$(tmux list-panes -t "$pending_session:" -F 1 2>/dev/null | grep -c .)"
    if [ "$count" = "$pending_panes" ]; then
      order_panes
      tmux select-layout -t "$pending_session:" "$pending_layout" 2>/dev/null
    fi
  fi
  # The next save then records it as the terminal, not as an extra shell.
  [ -z "$pane" ] || tmux set-option -p -t "$pane" @devws_role terminal 2>/dev/null

  # send-keys is the only way to move a live interactive shell, so it is used
  # only when the terminal pane was not sitting in the workspace root.
  if [ -n "$pane" ] && [ -n "$pending_terminal_cwd" ] &&
      [ "$pending_terminal_cwd" != "$pending_root" ] &&
      [ -d "$pending_terminal_cwd" ]; then
    tmux send-keys -t "$pane" "cd $(printf '%q' "$pending_terminal_cwd")" Enter 2>/dev/null
  fi
}

exec 3< "$state_file"
while IFS="$tab" read -r -u 3 record field2 field3 field4 field5 field6 field7 field8 field9; do
  case "$record" in
    W)
      flush_workspace
      pending_session="$field2"
      pending_root="$field3"
      pending_agent="$field4"
      pending_editor="$field5"
      pending_picker="$field6"
      pending_layout="$field7"
      pending_task="$field8"
      [ "$pending_task" != - ] || pending_task=""
      pending_template="$field9"
      pending_panes=0
      pending_order=""
      pending_terminal_cwd=""
      pending_extras=""
      pending_database=0
      pending_saved_editor=0
      start_workspace
      ;;
    P)
      [ "$field2" = "$pending_session" ] || continue
      # A panel a program started (devAgentics) is left to it: it comes back
      # when the program says so, with what the program knows of it.
      [ "$field7" = team ] && continue
      pending_panes=$((pending_panes + 1))
      pending_order="$pending_order $field4"
      case "$field4" in
        extra | extra-agent | extra-editor)
          pending_extras="${pending_extras}${field4}|${field5}|${field6}"$'\n'
          ;;
        terminal) pending_terminal_cwd="$field5" ;;
        editor) pending_saved_editor=1 ;;
        database) pending_database=1 ;;
      esac
      ;;
    *) continue ;;
  esac
done
exec 3<&-
flush_workspace

if [ -n "$waiting_rows" ]; then
  temporary="$(mktemp "$state_root/teams-waiting.XXXXXX")" &&
    printf '%s' "$waiting_rows" > "$temporary" && mv "$temporary" "$waiting_file"
else
  rm -f "$waiting_file"
fi
# A retry of its own outlives this restore: devws start does not wait the
# minute Docker Desktop takes to boot.
if [ "$waits_for_docker" = 1 ] && [ "$docker_wait" -gt 0 ] && [ -z "${DEVWS_RESTORE_RETRY:-}" ]; then
  DEVWS_RESTORE_RETRY=1 nohup "$0" </dev/null >/dev/null 2>>"$state_root/restore.log" &
fi

printf '%s' "$restored"
