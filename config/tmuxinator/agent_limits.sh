#!/usr/bin/env bash
# Resource limits for agent programs, sourced by agent_runner.sh: every agent
# pane (the leader, a workspace's agent, the reviewed workers' panels and the
# programs their turns start) runs inside them, so a busy team never takes the
# machine from its user.
#
# Linux, with a systemd user session: each agent in its own scope under
# devws-agents.slice, its memory held at DEVWS_AGENT_MEMORY (MemoryHigh: past
# it the kernel reclaims and slows it, never kills it mid-turn), its CPU weighed
# below the user's own programs (DEVWS_AGENT_CPU_WEIGHT, optionally capped by
# DEVWS_AGENT_CPU), and all agents together under DEVWS_AGENTS_MEMORY
# (MemoryMax of the slice). macOS has no cgroups, and Linux without a user
# session falls back to the same: a lower priority (DEVWS_AGENT_NICE; on macOS
# also the utility QoS clamp). DEVWS_AGENT_LIMITS=off runs agents as before.
#
#   agent_limit_wrapper <agent>   sets agent_limit_wrapper=(…): the command
#                                 that runs the agent inside its limits, empty
#                                 for none; notes go to stderr
#   agent_limits_describe         what applies here, for `devws agent resources`
#
# DEVWS_MEMINFO replaces /proc/meminfo, for tests.

AGENT_SLICE="devws-agents.slice"

# The machine's memory in MB.
agent_limit_ram_mb() {
  if [ "$(uname -s)" = Darwin ]; then
    local bytes
    bytes="$(sysctl -n hw.memsize 2>/dev/null)"
    [[ "$bytes" =~ ^[0-9]+$ ]] && printf '%s\n' $((bytes / 1048576))
  else
    awk '$1 == "MemTotal:" { printf "%d\n", $2 / 1024 }' "${DEVWS_MEMINFO:-/proc/meminfo}" 2>/dev/null
  fi
}

# Whether systemd-run can make a scope in the user's session: asked once per
# boot and user, the answer kept in $TMPDIR.
agent_limit_systemd_ready() {
  command -v systemd-run >/dev/null 2>&1 || return 1
  local cache="${TMPDIR:-/tmp}"
  cache="${cache%/}/devws-systemd-run-$(id -u)"
  if [ ! -f "$cache" ]; then
    if systemd-run --user --scope --quiet --collect true >/dev/null 2>&1; then
      printf 'yes\n' > "$cache"
    else
      printf 'no\n' > "$cache"
    fi
  fi
  [ "$(cat "$cache" 2>/dev/null)" = yes ]
}

# <variable> <pattern> <default>: the setting when it reads, else the default
# and a note.
agent_limit_setting() {
  local name="$1" pattern="$2" fallback="$3" value
  value="${!name:-}"
  if [ -z "$value" ]; then
    printf '%s\n' "$fallback"
  elif [[ "$value" =~ $pattern ]]; then
    printf '%s\n' "$value"
  else
    printf 'devws: %s=%s does not read; using %s\n' "$name" "$value" "${fallback:-none}" >&2
    printf '%s\n' "$fallback"
  fi
}

agent_limit_wrapper() {
  local agent="$1" ram nice
  agent_limit_wrapper=()
  [ "${DEVWS_AGENT_LIMITS:-on}" != off ] || return 0
  nice="$(agent_limit_setting DEVWS_AGENT_NICE '^([0-9]|1[0-9])$' 10)"
  # Only commands this machine has: a missing one limits less, it never
  # keeps the agent from starting. taskpolicy is in /usr/sbin, often not on
  # a pane's PATH.
  local priority=()
  command -v nice >/dev/null 2>&1 && priority=(nice -n "$nice")
  if [ "$(uname -s)" = Darwin ]; then
    local taskpolicy
    taskpolicy="$(command -v taskpolicy 2>/dev/null || true)"
    [ -n "$taskpolicy" ] || [ ! -x /usr/sbin/taskpolicy ] || taskpolicy=/usr/sbin/taskpolicy
    [ -z "$taskpolicy" ] || priority+=("$taskpolicy" -c utility)
    agent_limit_wrapper=("${priority[@]}")
    return 0
  fi
  if ! agent_limit_systemd_ready; then
    printf 'devws: no systemd user session, so %s runs at a lower priority only (nice %s)\n' "$agent" "$nice" >&2
    agent_limit_wrapper=("${priority[@]}")
    return 0
  fi
  ram="$(agent_limit_ram_mb)"
  local memory total weight cpu
  memory="$(agent_limit_setting DEVWS_AGENT_MEMORY '^[0-9]+[KMGT]?$' "${ram:+$((ram / 4))M}")"
  total="$(agent_limit_setting DEVWS_AGENTS_MEMORY '^[0-9]+[KMGT]?$' "${ram:+$((ram * 3 / 4))M}")"
  weight="$(agent_limit_setting DEVWS_AGENT_CPU_WEIGHT '^[0-9]+$' 50)"
  cpu="$(agent_limit_setting DEVWS_AGENT_CPU '^[0-9]+%$' '')"
  # The slice's total holds every agent at once: set on each start, the
  # setting may have changed.
  [ -z "$total" ] ||
    systemctl --user set-property --runtime "$AGENT_SLICE" "MemoryMax=$total" >/dev/null 2>&1 || true
  agent_limit_wrapper=(systemd-run --user --scope --quiet --collect "--slice=$AGENT_SLICE"
    "--unit=devws-agent-$agent-$$")
  [ -z "$memory" ] || agent_limit_wrapper+=(-p "MemoryHigh=$memory")
  agent_limit_wrapper+=(-p "CPUWeight=$weight")
  [ -z "$cpu" ] || agent_limit_wrapper+=(-p "CPUQuota=$cpu")
  agent_limit_wrapper+=(--)
}

agent_limits_describe() {
  if [ "${DEVWS_AGENT_LIMITS:-on}" = off ]; then
    printf 'Agent limits: off (DEVWS_AGENT_LIMITS=off): agents run as any program\n'
    return 0
  fi
  agent_limit_wrapper describe 2>/dev/null
  case "${agent_limit_wrapper[0]:-}" in
    systemd-run)
      printf 'Agent limits: Linux, systemd slice %s\n' "$AGENT_SLICE"
      printf '  each agent:  %s\n' "${agent_limit_wrapper[*]:6}" | sed 's/ --$//; s/-p //g'
      printf '  all agents:  MemoryMax=%s\n' \
        "$(systemctl --user show "$AGENT_SLICE" -p MemoryMax --value 2>/dev/null || printf '?')"
      printf '  now:         memory %s, CPU time %s ns\n' \
        "$(systemctl --user show "$AGENT_SLICE" -p MemoryCurrent --value 2>/dev/null || printf '?')" \
        "$(systemctl --user show "$AGENT_SLICE" -p CPUUsageNSec --value 2>/dev/null || printf '?')"
      ;;
    nice | *taskpolicy)
      if [ "$(uname -s)" = Darwin ]; then
        printf 'Agent limits: macOS, lower priority (nice %s, utility QoS); macOS has no memory cap: new agents wait while memory is short\n' "${agent_limit_wrapper[2]}"
      else
        printf 'Agent limits: Linux without a systemd user session, lower priority only (nice %s)\n' "${agent_limit_wrapper[2]}"
      fi
      ;;
  esac
}
