#!/usr/bin/env bash
# Registers devws agents in .env (the format agents.sh reads), for the devws
# menu's Register agent / Remove agent:
#
#   register_agent.sh add <name> <kind> <folder>      a kind is a program's
#                                                     module (agents/*/agent.sh)
#   register_agent.sh remove <name>
#   register_agent.sh folder <name> <folder>
#   register_agent.sh check <name>
#
# add lists the name in DEVWS_AGENTS and writes DEVWS_AGENT_<name>="<kind>
# <folder>", the folder under ~ when it is in the home folder. remove drops
# both, keeps at least one agent, and moves DEVWS_DEFAULT_AGENT off a removed
# default. folder writes a registered name's entry with another folder (a bare
# name too, so it runs with that folder set, agents.sh). The header is
# restarted so its rows follow at once.
#
# check makes sure an account works before the team uses it: its program is
# installed, its folder exists, it is logged in, its usage can be read, and
# one short headless turn sees a test tool server's tool (probe_mcp.sh), as
# the leader must see devAgentics'. add and folder run it. The result is
# kept in ~/.devws-state/agent-checks/<name> ("ok <epoch>" or "failed <epoch>
# <why>"): devAgentics starts no agent on an account that failed
# (devws agent check-status).
# DEVWS_ENV_FILE replaces ~/.tmuxinator/.env, for tests.

set -u

scripts_dir="$(cd "$(dirname "$0")" && pwd)"
env_file="${DEVWS_ENV_FILE:-$HOME/.tmuxinator/.env}"

die() {
  printf 'devws: %s\n' "$1" >&2
  exit 2
}

# The file a symlink chain ends at: written in place, so ~/.tmuxinator/.env
# keeps pointing at the checkout's .env.
resolve() {
  local path="$1" link
  while [ -L "$path" ]; do
    link="$(readlink "$path")"
    case "$link" in
      /*) path="$link" ;;
      *) path="$(dirname "$path")/$link" ;;
    esac
  done
  printf '%s' "$path"
}

[ -r "$env_file" ] || die "no devws settings at $env_file"
target="$(resolve "$env_file")"

# The registry as it stands (agents.sh's view of it), exported for the
# programs the check runs (limits.sh reads it too).
set -a
# shellcheck source=/dev/null
. "$env_file"
set +a
# shellcheck source=agents.sh
. "$scripts_dir/agents.sh"
. "$scripts_dir/portable_timeout.sh"
agents=" ${DEVWS_AGENTS:-claude codex} "

listed() {
  case "$agents" in
    *" $1 "*) return 0 ;;
    *) return 1 ;;
  esac
}

# Rewrites .env through awk with the given program's variables, then swaps it in.
rewrite() {
  local temporary
  temporary="$(mktemp "$target.XXXXXX")" || die "cannot write $target"
  if awk "$@" "$target" > "$temporary"; then
    cat "$temporary" > "$target"
    rm -f "$temporary"
  else
    rm -f "$temporary"
    die "cannot update $target"
  fi
}

# The header reads the registry when its ticker starts.
restart_header() {
  [ -n "$(tmux show-option -gqv @devws_header_ticker 2>/dev/null)" ] || return 0
  "$scripts_dir/header_ticker.sh" --start >/dev/null 2>&1 || true
}

# <folder>: the existing folder, absolute; written under ~ when in the home folder.
written_folder() {
  local folder="$1" home
  case "$folder" in
    "~") home="$HOME" ;;
    "~/"*) home="$HOME/${folder#\~/}" ;;
    *) home="$folder" ;;
  esac
  [ -d "$home" ] || die "folder does not exist: $folder"
  home="$(cd "$home" && pwd)"
  case "$home" in
    "$HOME") printf '~' ;;
    "$HOME"/*) printf '~/%s' "${home#"$HOME"/}" ;;
    *) printf '%s' "$home" ;;
  esac
}

# <name> <list> <entry>: the list replaces DEVWS_AGENTS (added at the end if
# missing); the entry replaces the name's own and goes after the last agent
# setting.
write_entry() {
  rewrite -v name="$1" -v list="$2" -v entry="$3" '
    { lines[NR] = $0 }
    /^DEVWS_(AGENTS|DEFAULT_AGENT|AGENT_[A-Za-z0-9_]+)=/ { last = NR }
    /^DEVWS_AGENTS=/ { lines[NR] = "DEVWS_AGENTS=\"" list "\""; listed = 1 }
    index($0, "DEVWS_AGENT_" name "=") == 1 { lines[NR] = "" ; skip[NR] = 1 }
    END {
      for (n = 1; n <= NR; n++) {
        if (!skip[n]) print lines[n]
        if (n == last) print entry
      }
      if (!listed) print "DEVWS_AGENTS=\"" list "\""
      if (!last) print entry
    }'
}

# With ai-memory installed, the account in its folder gets memory too
# (memory.sh), when ai-memory has a client for its program.
wire_memory() {
  local name="$1" kind="$2" memory="$scripts_dir/memory.sh"
  [ -n "$(agent_hook "$kind" memory_client)" ] || return 0
  [ -x "$memory" ] && "$memory" available || return 0
  if "$memory" wire "$name" >/dev/null 2>&1; then
    printf 'Wired %s to ai-memory\n' "$name"
  else
    printf 'Could not wire %s to ai-memory; run devws memory wire\n' "$name"
  fi
}

checks_dir="$HOME/.devws-state/agent-checks"
# The longest a check's test turn may take.
probe_seconds="${DEVWS_PROBE_SECONDS:-180}"

# <mark> <part> <text>: one line of the check.
part() {
  printf '  %s %-9s %s\n' "$1" "$2" "$3"
}

# The account's check, every part in order; a failed part skips the ones that
# need it. Records the result and returns 1 when it failed.
check() {
  local name="$1" kind program home why="" said usage config answer status
  listed "$name" || agent_kind "$name" >/dev/null 2>&1 || die "$name is not registered"
  kind="$(agent_kind "$name")" || die "$name is not registered"
  program="$(agent_program "$kind")"
  home="$(agent_home "$name")"
  printf 'Checking %s…\n' "$name"

  if command -v "$program" >/dev/null 2>&1; then
    part ✓ program "$program ($(command -v "$program"))"
  else
    part ✗ program "$program is not installed"
    why="$program is not installed"
  fi
  if [ -d "$home" ]; then
    part ✓ folder "$home"
  else
    part ✗ folder "$home does not exist"
    why="${why:-its folder $home does not exist}"
  fi

  if [ -n "$why" ]; then
    part – login "skipped"
  else
    said="$(agent_hook "$kind" logged_in "$name")"
    status=$?
    case "$status" in
      0) part ✓ login "logged in" ;;
      2) part – login "not checked for $kind" ;;
      *) part ✗ login "$said"; why="$said" ;;
    esac
  fi

  if [ -n "$why" ]; then
    part – usage "skipped"
  else
    usage="$(agent_hook "$kind" live_limits "$name" 2>/dev/null)"
    if [[ "$usage" =~ [0-9] ]]; then
      part ✓ usage "$(printf '%s' "$usage" | awk '{printf "5h %s%% · week %s%%", $1, $2}')"
    elif agent_defines "$kind" live_limits; then
      part ✗ usage "its usage could not be read"
      why="its usage could not be read"
    else
      part – usage "none yet: $kind reads it from its logs, after its first turn"
    fi
  fi

  if [ -n "$why" ]; then
    part – "test turn" "skipped"
  else
    config="$(mktemp)"
    jq -n --arg command "$scripts_dir/agents/probe_mcp.sh" \
      '{mcpServers: {devws_probe: {command: $command, args: []}}}' > "$config"
    answer="$(portable_timeout "$probe_seconds" bash -c '
      . "$1/agents.sh"
      agent_hook "$2" probe "$3" "$4"' _ "$scripts_dir" "$kind" "$name" "$config" 2>/dev/null)"
    status=$?
    rm -f "$config"
    answer="$(printf '%s' "$answer" | tr -d '[:space:]')"
    if [ "$status" -eq 2 ]; then
      part – "test turn" "not checked for $kind"
    elif [ "$status" -eq 124 ]; then
      part ✗ "test turn" "no answer in ${probe_seconds}s"
      why="its test turn did not answer in ${probe_seconds}s"
    elif [ "$status" -ne 0 ]; then
      part ✗ "test turn" "$program failed (exit $status)"
      why="its test turn failed (exit $status)"
    elif [[ "$answer" =~ ^1[.]?$ ]]; then
      part ✓ "test turn" "answered and saw the test tool"
    else
      part ✗ "test turn" "it does not see a tool server's tools (answered: ${answer:-nothing})"
      why="it does not see a tool server's tools"
    fi
  fi

  mkdir -p "$checks_dir"
  if [ -z "$why" ]; then
    printf 'ok %s\n' "$(date +%s)" > "$checks_dir/$name"
    printf '%s works.\n' "$name"
    return 0
  fi
  printf 'failed %s %s\n' "$(date +%s)" "$why" > "$checks_dir/$name"
  printf '%s failed its check: the team will not start agents on it.\n' "$name"
  printf 'Fix it, then menu › Agent › Accounts › ✓ Check agent.\n'
  return 1
}

add() {
  local name="$1" kind="$2" folder="$3" written
  agent_valid_name "$name" || die "an agent name uses only letters, digits and _: $name"
  listed "$name" && die "$name is already registered"
  agent_default_home "$kind" >/dev/null || die "unknown agent kind: $kind ($(agent_kinds | paste -sd ',' - | sed 's/,/, /g'))"
  written="$(written_folder "$folder")" || exit
  write_entry "$name" "$(printf '%s' "$agents $name" | xargs)" "DEVWS_AGENT_$name=\"$kind $written\""
  restart_header
  printf 'Registered %s (%s, %s)\n' "$name" "$kind" "$written"
  wire_memory "$name" "$kind"
  # A new process: this one read the registry before the change.
  "$0" check "$name" || true
}

# The agents already running keep their folder until restarted.
folder() {
  local name="$1" kind written
  listed "$name" || die "$name is not registered"
  kind="$(agent_kind "$name")" || die "$name is not registered"
  written="$(written_folder "$2")" || exit
  write_entry "$name" "$(printf '%s' "$agents" | xargs)" "DEVWS_AGENT_$name=\"$kind $written\""
  restart_header
  printf '%s now runs in %s (restart its agents to use it)\n' "$name" "$written"
  wire_memory "$name" "$kind"
  # A new process: this one read the registry before the change.
  "$0" check "$name" || true
}

remove() {
  local name="$1" list default
  listed "$name" || die "$name is not registered"
  list="$(printf '%s' "$agents" | tr ' ' '\n' | awk -v name="$name" 'NF && $0 != name' | xargs)"
  [ -n "$list" ] || die "$name is the last agent; register another one first"
  default="${DEVWS_DEFAULT_AGENT:-}"
  [ "$default" != "$name" ] || default="${list%% *}"

  # Not `default`: gawk reserves it (switch), and refused the whole program.
  rewrite -v name="$name" -v list="$list" -v chosen="$default" '
    index($0, "DEVWS_AGENT_" name "=") == 1 { next }
    /^DEVWS_AGENTS=/ { print "DEVWS_AGENTS=\"" list "\""; next }
    /^DEVWS_DEFAULT_AGENT=/ && chosen != "" { print "DEVWS_DEFAULT_AGENT=\"" chosen "\""; next }
    { print }'
  rm -f "$checks_dir/$name"
  restart_header
  printf 'Removed %s\n' "$name"
}

case "${1:-}" in
  add)
    [ "$#" -eq 4 ] || die "usage: register_agent.sh add <name> <kind> <folder>"
    add "$2" "$3" "$4"
    ;;
  remove)
    [ "$#" -eq 2 ] || die "usage: register_agent.sh remove <name>"
    remove "$2"
    ;;
  folder)
    [ "$#" -eq 3 ] || die "usage: register_agent.sh folder <name> <folder>"
    folder "$2" "$3"
    ;;
  check)
    [ "$#" -eq 2 ] || die "usage: register_agent.sh check <name>"
    check "$2"
    ;;
  *) die "usage: register_agent.sh add <name> <kind> <folder> | remove <name> | folder <name> <folder> | check <name>" ;;
esac
