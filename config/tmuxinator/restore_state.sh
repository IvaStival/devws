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

[ -r "$config" ] && . "$config"
# shellcheck source=agents.sh
. "$HOME/.tmuxinator/agents.sh"
[ -s "$state_file" ] || exit 0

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

pending_session=""
pending_root=""
pending_picker=1
pending_layout=""
pending_panes=0
pending_terminal_cwd=""
pending_extras=""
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

  # An agent team's leader and agents are devAgentics's to restart.
  if [ "$pending_template" = agentic ]; then
    printf 'devws restore: skipped %s: an agent team (task %s); devagentics brings it back\n' \
      "$pending_session" "${pending_task:-none}" >&2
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
      tmux select-layout -t "$pending_session:" "$pending_layout" 2>/dev/null
    fi
  fi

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

printf '%s' "$restored"
