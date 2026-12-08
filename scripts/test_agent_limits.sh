#!/usr/bin/env bash
# Resource limits for agent programs (agent_limits.sh, agent_runner.sh): a
# systemd user slice on Linux, a lower priority on macOS, nothing when off;
# the runner wraps itself once. The system's commands are stubs.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
SCRIPTS="$ROOT/config/tmuxinator"
tmp_dir="${TMPDIR:-/tmp}"
TEST_ROOT="$(cd "$(mktemp -d "${tmp_dir%/}/devws-limits.XXXXXX")" && pwd -P)"
trap 'rm -rf "$TEST_ROOT"' EXIT

fail() {
  printf 'Agent limits test failed: %s\n' "$1" >&2
  exit 1
}

STUBS="$TEST_ROOT/bin"
CALLS="$TEST_ROOT/calls"
mkdir -p "$STUBS" "$TEST_ROOT/tmp"
# Each stub records how it was called; the wrappers then run what follows.
cat > "$STUBS/uname" <<'EOF'
#!/usr/bin/env bash
printf '%s\n' "${TEST_UNAME:-Linux}"
EOF
cat > "$STUBS/sysctl" <<'EOF'
#!/usr/bin/env bash
[ "$*" = "-n hw.memsize" ] && printf '8589934592\n'
EOF
cat > "$STUBS/systemd-run" <<'EOF'
#!/usr/bin/env bash
printf 'systemd-run %s\n' "$*" >> "$TEST_CALLS"
[ "${TEST_SYSTEMD:-ok}" = ok ] || exit 1
while [ "$#" -gt 0 ] && [ "$1" != -- ]; do
  [ "$1" = true ] && exit 0
  shift
done
shift
exec "$@"
EOF
cat > "$STUBS/systemctl" <<'EOF'
#!/usr/bin/env bash
printf 'systemctl %s\n' "$*" >> "$TEST_CALLS"
EOF
cat > "$STUBS/nice" <<'EOF'
#!/usr/bin/env bash
printf 'nice %s %s\n' "$1" "$2" >> "$TEST_CALLS"
shift 2
exec "$@"
EOF
cat > "$STUBS/taskpolicy" <<'EOF'
#!/usr/bin/env bash
printf 'taskpolicy %s %s\n' "$1" "$2" >> "$TEST_CALLS"
shift 2
exec "$@"
EOF
chmod +x "$STUBS/"*
printf 'MemTotal:       16000000 kB\nMemFree: 1 kB\n' > "$TEST_ROOT/meminfo"
export PATH="$STUBS:$PATH" TEST_CALLS="$CALLS" TMPDIR="$TEST_ROOT/tmp/" DEVWS_MEMINFO="$TEST_ROOT/meminfo"

# The wrapper for one agent, a line per argument.
wrapper() (
  unset DEVWS_IN_LIMITS
  # shellcheck source=../config/tmuxinator/agent_limits.sh
  . "$SCRIPTS/agent_limits.sh"
  agent_limit_wrapper "${1:-claude}" 2>"$TEST_ROOT/notes"
  printf '%s\n' "${agent_limit_wrapper[@]}"
)

reset() {
  rm -f "$CALLS" "$TEST_ROOT"/tmp/devws-systemd-run-*
  # A test run from inside an agent pane inherits that pane's limits marker.
  unset DEVWS_IN_LIMITS TEST_UNAME TEST_SYSTEMD DEVWS_AGENT_LIMITS DEVWS_AGENT_MEMORY DEVWS_AGENTS_MEMORY \
    DEVWS_AGENT_CPU DEVWS_AGENT_CPU_WEIGHT DEVWS_AGENT_NICE
}

test_linux_runs_each_agent_in_the_slice() {
  local got
  reset
  got="$(wrapper claude | tr '\n' ' ')"
  case "$got" in
    "systemd-run --user --scope --quiet --collect --slice=devws-agents.slice --unit=devws-agent-claude-"*) ;;
    *) fail "not a scope in the slice: $got" ;;
  esac
  # 16000000 kB of RAM: a quarter per agent, three quarters for all.
  case "$got" in *"-p MemoryHigh=3906M -p CPUWeight=50 -- "*) ;; *) fail "derived limits: $got" ;; esac
  case "$got" in *CPUQuota*) fail "no CPU cap unless asked: $got" ;; esac
  grep -q 'systemctl --user set-property --runtime devws-agents.slice MemoryMax=11718M' "$CALLS" ||
    fail "the slice's total was not set: $(cat "$CALLS")"
}

test_linux_settings_override_the_defaults() {
  local got
  reset
  export DEVWS_AGENT_MEMORY=2G DEVWS_AGENTS_MEMORY=6G DEVWS_AGENT_CPU=200% DEVWS_AGENT_CPU_WEIGHT=20
  got="$(wrapper codex | tr '\n' ' ')"
  case "$got" in *"-p MemoryHigh=2G -p CPUWeight=20 -p CPUQuota=200% -- "*) ;; *) fail "settings: $got" ;; esac
  grep -q 'MemoryMax=6G' "$CALLS" || fail "the total setting: $(cat "$CALLS")"
  export DEVWS_AGENT_MEMORY=lots
  got="$(wrapper codex | tr '\n' ' ')"
  case "$got" in *"MemoryHigh=3906M"*) ;; *) fail "a bad value keeps the default: $got" ;; esac
  grep -q 'DEVWS_AGENT_MEMORY' "$TEST_ROOT/notes" || fail "a bad value is not reported"
}

test_without_a_user_systemd_linux_lowers_the_priority() {
  local got
  reset
  export TEST_SYSTEMD=broken
  got="$(wrapper claude | tr '\n' ' ')"
  [ "$got" = "nice -n 10 " ] || fail "the fallback: $got"
  grep -q 'no systemd user session' "$TEST_ROOT/notes" || fail "the fallback is not said: $(cat "$TEST_ROOT/notes")"
}

test_macos_lowers_the_priority() {
  local got
  reset
  export TEST_UNAME=Darwin DEVWS_AGENT_NICE=5
  got="$(wrapper claude | tr '\n' ' ')"
  [ "$got" = "nice -n 5 $STUBS/taskpolicy -c utility " ] || fail "macOS: $got"
  # A PATH without taskpolicy (it is in /usr/sbin) never keeps the agent from
  # starting: it runs with what there is.
  mv "$STUBS/taskpolicy" "$STUBS/taskpolicy.off"
  got="$(PATH="$STUBS:/usr/bin:/bin" wrapper claude | tr '\n' ' ')"
  mv "$STUBS/taskpolicy.off" "$STUBS/taskpolicy"
  case "$got" in "nice -n 5 "|"nice -n 5 /usr/sbin/taskpolicy -c utility ") ;; *) fail "without taskpolicy on PATH: $got" ;; esac
  [ ! -e "$CALLS" ] || ! grep -q systemd "$CALLS" || fail "systemd on macOS"
}

test_off_runs_agents_as_before() {
  reset
  export DEVWS_AGENT_LIMITS=off
  [ -z "$(wrapper claude)" ] || fail "off still wraps"
}

# `devws agent resources`: what applies on this machine.
test_devws_agent_resources_says_what_applies() {
  local output
  reset
  export TEST_UNAME=Darwin
  output="$(HOME="$TEST_ROOT" "$SCRIPTS/agent_cli.sh" resources)"
  case "$output" in *"macOS, lower priority (nice 10, utility QoS)"*) ;; *) fail "macOS: $output" ;; esac
  export TEST_UNAME=Linux
  output="$(HOME="$TEST_ROOT" "$SCRIPTS/agent_cli.sh" resources)"
  case "$output" in *"Linux, systemd slice devws-agents.slice"*"MemoryHigh=3906M"*) ;; *) fail "Linux: $output" ;; esac
  export DEVWS_AGENT_LIMITS=off
  output="$(HOME="$TEST_ROOT" "$SCRIPTS/agent_cli.sh" resources)"
  case "$output" in *"off"*) ;; *) fail "off: $output" ;; esac
}

# The runner wraps itself once, before anything starts, and the agent runs
# inside: its arguments unchanged.
test_the_runner_wraps_itself_once() {
  local link="$TEST_ROOT/link" launched="$TEST_ROOT/launched"
  reset
  mkdir -p "$link"
  for script in "$SCRIPTS"/*; do ln -sf "$script" "$link/"; done
  printf 'DEVWS_AGENTS="claude"\n' > "$link/.env"
  cat > "$STUBS/claude" <<EOF
#!/usr/bin/env bash
printf '%s\n' "\${DEVWS_IN_LIMITS:-unset}" "\$*" > "$launched"
EOF
  cat > "$STUBS/tmux" <<'EOF'
#!/usr/bin/env bash
exit 0
EOF
  chmod +x "$STUBS/claude" "$STUBS/tmux"
  export TEST_UNAME=Darwin TMUX_PANE=%9
  (cd "$TEST_ROOT" && HOME="$TEST_ROOT" "$link/agent_runner.sh" claude) >/dev/null 2>&1 || true
  [ -f "$launched" ] || fail "the agent did not start"
  [ "$(sed -n 1p "$launched")" = 1 ] || fail "the agent ran outside the limits"
  [ "$(grep -c '^taskpolicy' "$CALLS")" = 1 ] || fail "not wrapped exactly once: $(cat "$CALLS")"
  rm -f "$launched" "$CALLS"
  (cd "$TEST_ROOT" && HOME="$TEST_ROOT" DEVWS_IN_LIMITS=1 "$link/agent_runner.sh" claude) >/dev/null 2>&1 || true
  [ ! -e "$CALLS" ] || fail "wrapped again inside the limits: $(cat "$CALLS")"
}

test_devws_agent_resources_says_what_applies
test_linux_runs_each_agent_in_the_slice
test_linux_settings_override_the_defaults
test_without_a_user_systemd_linux_lowers_the_priority
test_macos_lowers_the_priority
test_off_runs_agents_as_before
test_the_runner_wraps_itself_once

printf 'Agent limits tests passed.\n'
