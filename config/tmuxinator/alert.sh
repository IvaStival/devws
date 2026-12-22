#!/usr/bin/env bash
# devws's macOS alerts (agent_status.sh, team_alert.sh, job.sh), sourced.
#
#   notify_setting                 DEVWS_NOTIFY from .env (DEVWS_ENV_FILE for
#                                  tests): 1 (default), waiting or 0
#   alert_project <folder>         the project's name: its repo, also for a
#                                  branch's worktree; else the folder's
#   alert_place <session>          sets alert_title (the workspace's project)
#                                  and alert_subtitle (its branch)
#   post_alert <session> <pane> <message>
#                                  an agent's alert; a click goes to <session>
#                                  (and <pane>) through focus_agent.sh
#   post_notification <title> <subtitle> <message> <group> <click> [hook args]
#                                  posts it in the background, with Ghostty's
#                                  icon; one per <group>; a click brings
#                                  Ghostty forward and runs <click>
#
# Every alert reads: the project, its branch, then what happened and what
# Show (a click) does. The icon and the click need terminal-notifier
# (DEVWS_TERMINAL_NOTIFIER replaces it, DEVWS_ALERT_ICON the icon, for
# tests), else osascript shows the text alone. DEVWS_NOTIFY_COMMAND replaces
# both, for tests: called with the title, the subtitle, the message and the
# hook args.
#
# With DEVWS_NTFY_TOPIC in .env, each alert also goes to that ntfy topic
# (DEVWS_NTFY_SERVER, default https://ntfy.sh), for a phone: on Linux too,
# where there is no macOS alert.

alert_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
alert_icon="${DEVWS_ALERT_ICON:-/Applications/Ghostty.app/Contents/Resources/Ghostty.icns}"

alert_project() {
  local common
  common="$(git -C "$1" rev-parse --path-format=absolute --git-common-dir 2>/dev/null)" || {
    basename "$1"
    return 0
  }
  # A worktree's common folder is its repo's: <repo>/.git, or <repo>/.bare.
  case "$common" in
    */.git | */.bare) common="${common%/*}" ;;
  esac
  basename "$common"
}

notify_setting() (
  env_file="${DEVWS_ENV_FILE:-$alert_dir/.env}"
  # shellcheck source=/dev/null
  [ -r "$env_file" ] && . "$env_file"
  printf '%s' "${DEVWS_NOTIFY:-1}"
)

# A setting from .env, or the environment; empty when unset.
alert_env() (
  env_file="${DEVWS_ENV_FILE:-$alert_dir/.env}"
  # shellcheck source=/dev/null
  [ -r "$env_file" ] && . "$env_file"
  printf '%s' "${!1:-}"
)

# The alert to the phone, in the background: a slow or unreachable server
# never holds up the caller, and gives up after 10 s.
post_phone() {
  local title="$1" body="$2" topic server
  topic="$(alert_env DEVWS_NTFY_TOPIC)"
  [ -n "$topic" ] || return 0
  server="$(alert_env DEVWS_NTFY_SERVER)"
  curl -fsS --max-time 10 -H "Title: $title" --data-binary "$body" \
    "${server:-https://ntfy.sh}/$topic" >/dev/null 2>&1 &
}

# What a click on the alert runs: Notification Center runs it with /bin/sh,
# outside tmux and with a bare PATH, so it names the server by its socket in
# TMUX (as tmux does for its own panes) and puts tmux's folder on PATH.
alert_click_command() {
  local socket tmux_dir
  socket="$(tmux display-message -p '#{socket_path}' 2>/dev/null)"
  tmux_dir="$(dirname "$(command -v tmux)")"
  printf 'TMUX=%q PATH=%q %q %q %q' "$socket,0,0" "$tmux_dir:/usr/bin:/bin" \
    "$alert_dir/focus_agent.sh" "$1" "$2"
}

alert_place() {
  local root
  root="$(tmux show-option -qv -t "=$1:" @devws_root 2>/dev/null)"
  alert_title="${1#dev-}"
  alert_subtitle=""
  [ -n "$root" ] || return 0
  alert_title="$(alert_project "$root")"
  alert_subtitle="$(git -C "$root" branch --show-current 2>/dev/null)"
}

post_alert() {
  local session="$1" pane="$2" message="$3"
  alert_place "$session"
  post_notification "$alert_title" "$alert_subtitle" "$message" "devws-$session" \
    "$(alert_click_command "$session" "$pane")" "$session" "$pane"
}

post_notification() {
  local title="$1" subtitle="$2" message="$3" group="$4" click="$5"
  local notifier="${DEVWS_TERMINAL_NOTIFIER:-terminal-notifier}" icon=()
  shift 5
  [ ! -r "$alert_icon" ] || icon=(-contentImage "$alert_icon")
  post_phone "$title${subtitle:+ · $subtitle}" "$message"
  # In the background: whatever called this must not wait on it.
  if [ -n "${DEVWS_NOTIFY_COMMAND:-}" ]; then
    "$DEVWS_NOTIFY_COMMAND" "$title" "$subtitle" "$message" "$@" >/dev/null 2>&1 &
  elif command -v "$notifier" >/dev/null 2>&1; then
    # A newer alert in the group replaces the older one.
    "$notifier" -title "$title" -subtitle "$subtitle" -message "$message" ${icon[@]+"${icon[@]}"} \
      -group "$group" -activate com.mitchellh.ghostty -execute "$click" >/dev/null 2>&1 &
  else
    # Passed as arguments, so quotes in a name can't break the script.
    osascript -e 'on run argv' \
      -e 'display notification (item 3 of argv) with title (item 1 of argv) subtitle (item 2 of argv)' \
      -e 'end run' "$title" "$subtitle" "$message" >/dev/null 2>&1 &
  fi
}
