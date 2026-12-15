#!/usr/bin/env bash
# The agent commands of `devws agent …`: how a program (devAgentics) reads and
# drives the agents of devws workspaces without touching tmux options itself.
# A pane is named by its tmux id (%12). Their output and exit codes are stable;
# docs/guide/commands.md lists them.
#
#   agent_cli.sh state <pane>...          working, waiting, done or idle; gone
#                                         when the pane no longer exists; a
#                                         line for each pane
#   agent_cli.sh send [--force] <pane> <text>
#                                         types the text (- reads it from
#                                         stdin) as one message, then Enter,
#                                         when the pane's own agent is done or
#                                         idle; a text with line breaks is
#                                         pasted, not typed line by line. Exit 3 "busy (<state>)" when it
#                                         works or waits on you, or while you
#                                         type in its input, 4 when the
#                                         pane is gone. --force sends anyway.
#   agent_cli.sh mark <pane> working|waiting|done
#                                         sets the agent's state as its hooks
#                                         would: the sidebar and the
#                                         notification react
#   agent_cli.sh resources                the resource limits agents run in on
#                                         this machine (agent_limits.sh): the
#                                         systemd slice and its use on Linux,
#                                         the priority on macOS
#   agent_cli.sh usage <pane>...          what the agent used: "<input> <output>
#                                         <cache> <US$> <unpriced>" (tokens, API
#                                         prices), - when not known yet; a line
#                                         for each pane
#   agent_cli.sh spawn <session> <agent> [--beside <pane>] [--position right|left|below|above] [--agent-args <file>] [--label <text>] [--place team] [--group <name>] [--folder <dir>]
#                                         adds an extra agent panel to the
#                                         workspace and prints its pane id;
#                                         the focus stays where it was.
#                                         --place team: in the team area of an
#                                         agent team (devws agentic), a grid
#                                         right of the leader
#                                         --agent-args: arguments for the
#                                         program, NUL-separated (agent_runner.sh).
#                                         --label: what the panel's header says
#                                         in place of "Agent"
#                                         --group: in an agent team's group, a
#                                         workspace of its own (dev-app-floor),
#                                         four to a group (team_groups.sh)
#                                         --folder: start it in that folder (a
#                                         lane's worktree), not the workspace's
#   agent_cli.sh go <pane>                shows a group's agent: its workspace,
#                                         focused on it
#   agent_cli.sh peek <pane>              brings a group's agent under the
#                                         board for a look; again sends it back
#   agent_cli.sh run <pane> <agent> [--agent-args <file>]
#                                         starts <agent> in an agent pane, in
#                                         place of the one running there; the
#                                         pane keeps its place and role
#   agent_cli.sh kind <agent>             the program the agent runs: its
#                                         module's kind (an account like
#                                         claude_work runs claude); 1 when
#                                         unregistered
#   agent_cli.sh limits <agent>           "<5h> <week>": the per cent of its
#                                         plan's limits that account has used,
#                                         a - for what is not known. A Claude
#                                         account's are asked of Anthropic
#                                         live (agents/10-claude/limits.sh), else its
#                                         status line's if under 15 minutes old
#   agent_cli.sh credit <agent>           "<balance> <used>": a prepaid
#                                         (opencode Zen) account's credit in
#                                         US$, the balance entered and what
#                                         was spent since (agents/30-opencode/credit.sh);
#                                         nothing when not known
#   agent_cli.sh models <agent>          the models an opencode account can
#                                         run, one `provider/model` a line, as
#                                         `opencode models` lists them on its
#                                         own data (the providers it logged in);
#                                         an Antigravity account's, one id a
#                                         line, as `agy models` lists them
#   agent_cli.sh stop <pane>             asks the agent to exit, closes the
#                                         pane if it did not, and updates the
#                                         workspace's state
#
# Exit 2 is a usage error, 1 another failure.

set -u

script_dir="$(cd "$(dirname "$0")" && pwd)"
# shellcheck source=/dev/null
[ -r "$script_dir/.env" ] && . "$script_dir/.env"
# shellcheck source=agents.sh
. "$script_dir/agents.sh"

fail() {
  printf 'devws agent: %s\n' "$*" >&2
  exit "${code:-1}"
}

usage_fail() {
  code=2 fail "$*"
}

# A pane id only: any other name would resolve to a window or a session.
require_pane() {
  case "${1:-}" in
    %[0-9]*) ;;
    *) usage_fail "not a pane id: ${1:-} (like %12)" ;;
  esac
}

# tmux answers a pane that is gone with an empty line and success, so the id it
# prints is what counts.
pane_exists() {
  [ "$(tmux display-message -p -t "$1" '#{pane_id}' 2>/dev/null)" = "$1" ]
}

pane_session() {
  tmux display-message -p -t "$1" '#{session_name}'
}

pane_state() {
  local state
  pane_exists "$1" || { printf 'gone\n'; return; }
  state="$(tmux show-options -pqv -t "$1" @devws_pane_state 2>/dev/null)"
  printf '%s\n' "${state:-idle}"
}

# Several panes give a line each: the board asks for every agent in one call,
# as each `devws` start costs more than the answer.
state() {
  local pane
  [ "$#" -ge 1 ] || usage_fail "usage: devws agent state <pane>..."
  for pane in "$@"; do
    require_pane "$pane"
  done
  for pane in "$@"; do
    pane_state "$pane"
  done
}

# The text in the input box, without its spaces: the last prompt line (❯ for
# Claude Code, › for Codex), and the lines a long text wraps onto when a
# border (─) closes the box. The agent's dimmed suggestion is not typed.
# Without spaces, a wrapped text compares equal to the text that was sent.
input_text() {
  tmux capture-pane -e -p -t "$1" 2>/dev/null | perl -ne '
    if (/^(?:\e\[[0-9;]*m|\s)*(?:❯|›)/) { $input = $_; @wrapped = (); $open = 1; next }
    next unless $open;
    if (/^(?:\e\[[0-9;]*m|\s)*─/) { $input .= join "", @wrapped; $open = 0; next }
    push @wrapped, $_;
    END {
      exit 0 unless defined $input;
      $input =~ s/^.*?(?:❯|›)//;
      $input =~ s/\e\[2m.*?(?:\e\[(?:0|22)?m|$)//mg;
      $input =~ s/\e\[[0-9;?]*[A-Za-z]//g;
      $input =~ s/\xc2\xa0//g;
      $input =~ s/\s+//g;
      print $input;
    }'
}

# Whether the input box holds text the user typed: a send would add its own
# and its Enter would send both as one message.
user_is_typing() {
  [ -n "$(input_text "$1")" ]
}

# The first line of a message without its spaces, as input_text shows it.
squeezed() {
  printf '%s' "${1%%$'\n'*}" | tr -d '[:space:]'
}

# Runs a tmux call that types into a pane, for at most DEVWS_SEND_SECONDS
# (10): a tmux client that never returned froze a dispatcher for minutes, and
# typed nothing. Past the limit it is stopped and the send fails, so its
# caller tries again on its next pass. `timeout` is not on macOS.
typing() {
  local limit="${DEVWS_SEND_SECONDS:-10}" tenths=0 call
  "$@" &
  call=$!
  while kill -0 "$call" 2>/dev/null; do
    if [ "$tenths" -ge $((limit * 10)) ]; then
      kill "$call" 2>/dev/null
      wait "$call" 2>/dev/null
      fail "tmux did not answer in ${limit}s: nothing was sent"
    fi
    sleep 0.1
    tenths=$((tenths + 1))
  done
  wait "$call"
}

# One line is typed, as the menu's actions always did. A message with line
# breaks goes in as a bracketed paste, so it stays one message instead of
# being sent line by line; its buffer is named, and removed by the paste, so
# concurrent sends do not meet.
send() {
  local force="" pane text current buffer
  if [ "${1:-}" = --force ]; then
    force=1
    shift
  fi
  [ "$#" -eq 2 ] || usage_fail "usage: devws agent send [--force] <pane> <text|->"
  pane="$1"
  require_pane "$pane"
  text="$2"
  [ "$text" != - ] || text="$(cat)"

  current="$(pane_state "$pane")"
  case "$current" in
    gone) code=4 fail "$pane is gone" ;;
    working | waiting)
      [ -n "$force" ] || code=3 fail "busy ($current)"
      ;;
  esac
  # The same text already in the input is an earlier send whose Enter was
  # lost (a session busy compacting drops it): it is submitted, not refused
  # as the user's typing, or every later send would wait on it for ever.
  if [ -n "$(squeezed "$text")" ] && [ "$(input_text "$pane")" = "$(squeezed "$text")" ]; then
    submit "$pane" "$text"
    return
  fi
  if [ -z "$force" ] && user_is_typing "$pane"; then
    code=3 fail "busy (typing)"
  fi

  case "$text" in
    *$'\n'*)
      buffer="devws-send-$$"
      printf '%s' "$text" | tmux load-buffer -b "$buffer" - || fail "could not load the text"
      typing tmux paste-buffer -p -r -d -b "$buffer" -t "$pane" || fail "could not paste into $pane"
      ;;
    *) typing tmux send-keys -t "$pane" -l "$text" || fail "could not type into $pane" ;;
  esac
  # Codex takes a fast burst of input as a paste and keeps an Enter that comes
  # with it as a new line: the message would wait in its input unsent.
  sleep 0.5
  submit "$pane" "$text"
}

# Presses Enter until `text` leaves the input box: an agent can drop an Enter
# (Claude Code compacting while idle did), and a message left there unsent
# is not delivered. A message whose first line the box does not show (an
# agent drawing its input differently) is taken as sent after one Enter.
submit() {
  local pane="$1" text="$2" tries=0
  typing tmux send-keys -t "$pane" Enter || fail "could not press Enter in $pane"
  while [ -n "$(squeezed "$text")" ]; do
    sleep 0.5
    [ "$(input_text "$pane")" = "$(squeezed "$text")" ] || return 0
    tries=$((tries + 1))
    [ "$tries" -le 3 ] || fail "the text stayed in $pane's input after 4 Enters"
    typing tmux send-keys -t "$pane" Enter || fail "could not press Enter in $pane"
  done
}

mark() {
  local pane state session
  [ "$#" -eq 2 ] || usage_fail "usage: devws agent mark <pane> working|waiting|done"
  pane="$1"
  state="$2"
  require_pane "$pane"
  # working too: a managed devAgentics worker runs its provider with hooks
  # off, so its supervisor reports for it.
  case "$state" in
    working | waiting | done) ;;
    *) usage_fail "mark sets working, waiting or done, not: $state" ;;
  esac
  pane_exists "$pane" || code=4 fail "$pane is gone"
  session="$(pane_session "$pane")"
  "$script_dir/agent_status.sh" "$session" "$state" "$pane"
}

spawn() {
  local session agent position=right beside="" args_file="" label="" place="" group="" folder="" options=()
  [ "$#" -ge 2 ] || usage_fail "usage: devws agent spawn <session> <agent> [--beside <pane>] [--position p] [--agent-args <file>] [--label <text>] [--place team] [--group <name>] [--folder <dir>]"
  session="$1"
  agent="$2"
  shift 2
  while [ "$#" -gt 0 ]; do
    [ "$#" -ge 2 ] || usage_fail "$1 needs a value"
    case "$1" in
      --beside) beside="$2" ;;
      --position) position="$2" ;;
      --agent-args) args_file="$2" ;;
      --label) label="$2" ;;
      --place) place="$2" ;;
      --group) group="$2" ;;
      --folder) folder="$2" ;;
      *) usage_fail "unknown option: $1" ;;
    esac
    shift 2
  done
  case "$place" in
    "" | team) ;;
    *) usage_fail "unknown place: $place (team)" ;;
  esac
  [ -z "$place" ] || [ -z "$beside" ] || usage_fail "--place and --beside both say where it goes"
  [ -z "$group" ] || [ -z "$place$beside" ] || usage_fail "--group and --place or --beside both say where it goes"
  [ -z "$place" ] || options+=(--place "$place")
  [ -z "$group" ] || options+=(--group "$group")
  [ -z "$folder" ] || options+=(--folder "$folder")
  [ -z "$label" ] || options+=(--label "$label")
  [ -z "$beside" ] || options+=(--beside "$beside")
  [ -z "$args_file" ] || options+=(--args-file "$args_file")
  "$script_dir/new_panel.sh" "$session" "$position" agent "$agent" --no-focus ${options[@]+"${options[@]}"}
}

# respawn-pane starts the runner in the pane's own folder in place of whatever
# ran there; the runner marks the role, and the pane's old state goes.
run() {
  local pane agent args_file="" role session root command
  [ "$#" -ge 2 ] || usage_fail "usage: devws agent run <pane> <agent> [--agent-args <file>]"
  pane="$1"
  agent="$2"
  shift 2
  if [ "$#" -gt 0 ]; then
    [ "$#" -eq 2 ] && [ "$1" = --agent-args ] || usage_fail "usage: devws agent run <pane> <agent> [--agent-args <file>]"
    args_file="$2"
  fi
  require_pane "$pane"
  pane_exists "$pane" || code=4 fail "$pane is gone"
  role="$(tmux show-options -pqv -t "$pane" @devws_role)"
  case "$role" in
    agent | extra-agent) ;;
    *) usage_fail "$pane is not an agent pane" ;;
  esac
  agent_kind "$agent" >/dev/null 2>&1 || fail "unknown agent: $agent (register it in the devws menu)"
  session="$(pane_session "$pane")"
  root="$(tmux show-options -qv -t "=$session:" @devws_root)"

  command="$(printf '%q %q' "$script_dir/agent_runner.sh" "$agent")"
  [ "$role" = agent ] || command="$command --extra"
  [ -z "$args_file" ] || command="$command $(printf -- '--args-file %q' "$args_file")"
  # The sidebar and the saved workspace name the main agent.
  [ "$role" != agent ] || tmux set-option -t "=$session:" @devws_agent "$agent"
  tmux respawn-pane -k -t "$pane" ${root:+-c "$root"} "$command" || fail "could not start $agent in $pane"
  "$script_dir/agent_status.sh" "$session" idle "$pane"
}

kind() {
  [ "$#" -eq 1 ] || usage_fail "usage: devws agent kind <agent>"
  agent_kind "$1" 2>/dev/null || fail "unknown agent: $1 (register it in the devws menu)"
}

# "<name> <kind>" for each registered agent, in the registry's order; a name
# with no program is left out.
# Every account devAgentics may start agents on. A program the team reaches
# through its own switches (the module's team_account fails) only when
# registered.
accounts() {
  [ "$#" -eq 0 ] || usage_fail "usage: devws agent accounts"
  local name kind
  while IFS= read -r name; do
    kind="$(agent_kind "$name")"
    agent_hook "$kind" team_account || [[ " ${DEVWS_AGENTS-claude codex} " == *" $name "* ]] || continue
    printf '%s %s\n' "$name" "$kind"
  done < <(agent_names)
}

# Why an account failed its check when it was registered or checked again
# (register_agent.sh check), or nothing: it passed, or was registered before
# the check existed and is taken as working.
check_status() {
  [ "$#" -eq 1 ] || usage_fail "usage: devws agent check-status <agent>"
  local record verdict at why
  record="$(cat "$HOME/.devws-state/agent-checks/$1" 2>/dev/null)" || return 0
  read -r verdict at why <<< "$record"
  [ "$verdict" = failed ] && printf '%s\n' "${why:-its check failed}"
  return 0
}

# "<name> <model>": the model each account's program starts with when none
# is named (agents.sh's agent_default_model), for a module that knows it.
default_models() {
  [ "$#" -eq 0 ] || usage_fail "usage: devws agent default-models"
  local name model
  while IFS= read -r name; do
    model="$(agent_default_model "$name")"
    [ -z "$model" ] || printf '%s %s\n' "$name" "$model"
  done < <(agent_names)
}

# A program read from its logs (Codex) takes a second or two: its reading is
# kept a minute in @devws_limits_cache_<agent>, "<5-hour> <week> <when>". One
# asked live (live_limits) keeps its own, and nothing unknown is kept.
limits_cache_seconds=60

limits() {
  local value kind cached five week at now
  [ "$#" -eq 1 ] || usage_fail "usage: devws agent limits <agent>"
  kind="$(agent_kind "$1" 2>/dev/null)" || fail "unknown agent: $1 (register it in the devws menu)"
  now="$(date +%s)"
  if ! agent_defines "$kind" live_limits; then
    cached="$(tmux show-option -gqv "@devws_limits_cache_$1" 2>/dev/null)"
    read -r five week at <<<"$cached"
    if [ -n "${at:-}" ] && [ $((now - at)) -lt "$limits_cache_seconds" ]; then
      printf '%s %s\n' "$five" "$week"
      return
    fi
  fi
  # Asked live when the program's module can (live_limits).
  value="$(agent_hook "$kind" live_limits "$1")"
  if [ -n "$value" ] && [ "$value" != "- -" ] && ! agent_defines "$kind" live_limits; then
    tmux set-option -g "@devws_limits_cache_$1" "$value $now" 2>/dev/null || true
  fi
  printf '%s\n' "${value:-- -}"
}

credit() {
  local kind
  [ "$#" -eq 1 ] || usage_fail "usage: devws agent credit <agent>"
  kind="$(agent_kind "$1" 2>/dev/null)" || fail "unknown agent: $1 (register it in the devws menu)"
  agent_hook "$kind" credit "$1"
}

models() {
  local kind
  [ "$#" -eq 1 ] || usage_fail "usage: devws agent models <agent>"
  kind="$(agent_kind "$1" 2>/dev/null)" || fail "unknown agent: $1 (register it in the devws menu)"
  agent_defines "$kind" models || fail "$1 runs $kind, whose module lists no models"
  agent_hook "$kind" models "$1" || fail "could not list the models of $1"
}

# What the pane's agent has used: "<input> <output> <cache> <US$> <unpriced>"
# (tokens; dollars at API prices), "-" while it has not said which conversation
# it is in.
# Several panes give a line each, "-" for one that is gone.
usage() {
  local pane
  [ "$#" -ge 1 ] || usage_fail "usage: devws agent usage <pane>..."
  for pane in "$@"; do
    require_pane "$pane"
  done
  if [ "$#" -eq 1 ]; then
    pane_exists "$1" || code=4 fail "$1 is gone"
  fi
  for pane in "$@"; do
    pane_usage "$pane"
  done
}

pane_usage() {
  local transcript value=""
  if pane_exists "$1"; then
    transcript="$(tmux show-options -pqv -t "$1" @devws_transcript 2>/dev/null)"
    [ -z "$transcript" ] || value="$("$script_dir/header_tokens.sh" usage "$transcript")"
  fi
  printf '%s\n' "${value:--}"
}

# Interrupt one turn without invoking the quit/kill behavior of stop.
interrupt() {
  local pane agent kind keys key current attempt mark first
  [ "$#" -eq 1 ] || usage_fail "usage: devws agent interrupt <pane>"
  pane="$1"
  require_pane "$pane"
  pane_exists "$pane" || code=4 fail "$pane is gone"
  agent="$(tmux show-options -pqv -t "$pane" @devws_agent 2>/dev/null)"
  [ -n "$agent" ] || agent="$(tmux show-options -qv -t "$(pane_session "$pane")" @devws_agent 2>/dev/null)"
  kind="$(agent_kind "$agent" 2>/dev/null)" || fail "unsupported agent in $pane"
  # The keys that stop its turn (the module's interrupt_keys), a moment apart.
  keys="$(agent_hook "$kind" interrupt_keys)" || fail "unsupported interrupt program: $kind"
  current="$(pane_state "$pane")"
  case "$current" in done|idle) return 0 ;; working|waiting) ;; *) fail "cannot interrupt $current" ;; esac
  mark="$(agent_hook "$kind" interrupt_mark "$pane")"
  first=1
  for key in $keys; do
    [ -n "$first" ] || sleep 0.3
    first=""
    tmux send-keys -t "$pane" "$key" || fail "could not interrupt $pane"
  done
  for attempt in $(seq 1 40); do
    current="$(pane_state "$pane")"
    case "$current" in done|idle) return 0 ;; gone) code=4 fail "$pane went away during interrupt" ;; esac
    # A program that runs no hook for a cancelled turn says so itself.
    if agent_hook "$kind" interrupt_seen "$pane" "$mark"; then
      "$script_dir/agent_status.sh" "$(pane_session "$pane")" done "$pane"
      return 0
    fi
    sleep 0.1
  done
  fail "interrupt was not acknowledged by $pane; pane preserved"
}

# Ctrl-C twice is how Claude Code and Codex quit; what is still there after a
# few seconds is closed.
stop() {
  local pane session attempt
  [ "$#" -eq 1 ] || usage_fail "usage: devws agent stop <pane>"
  pane="$1"
  require_pane "$pane"
  pane_exists "$pane" || code=4 fail "$pane is gone"
  session="$(pane_session "$pane")"
  tmux send-keys -t "$pane" C-c
  sleep 0.2
  pane_exists "$pane" && tmux send-keys -t "$pane" C-c
  for attempt in 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15; do
    pane_exists "$pane" || break
    sleep 0.2
  done
  pane_exists "$pane" && tmux kill-pane -t "$pane"
  "$script_dir/agent_status.sh" "$session" idle "$pane"
  # A group's workspace retiles, or closes with its last agent.
  "$script_dir/team_groups.sh" tidy "$session"
}

command="${1:-}"
[ "$#" -eq 0 ] || shift
case "$command" in
  state) state "$@" ;;
  send) send "$@" ;;
  mark) mark "$@" ;;
  stop) stop "$@" ;;
  interrupt) interrupt "$@" ;;
  spawn) spawn "$@" ;;
  run) run "$@" ;;
  limits) limits "$@" ;;
  resources)
    # shellcheck source=agent_limits.sh
    . "$script_dir/agent_limits.sh"
    agent_limits_describe
    ;;
  credit) credit "$@" ;;
  models) models "$@" ;;
  usage) usage "$@" ;;
  kind) kind "$@" ;;
  accounts) accounts "$@" ;;
  check-status) check_status "$@" ;;
  default-models) default_models "$@" ;;
  go | peek)
    [ "$#" -eq 1 ] || usage_fail "usage: devws agent $command <pane>"
    exec "$script_dir/team_groups.sh" "$command" "$1"
    ;;
  *) usage_fail "usage: devws agent state|send|mark|stop|interrupt|spawn|run|limits|credit|usage|kind|accounts|check-status|default-models|go|peek …" ;;
esac
