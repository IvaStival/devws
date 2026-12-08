#!/usr/bin/env bash

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
tmp_dir="${TMPDIR:-/tmp}"
TEST_ROOT="$(mktemp -d "${tmp_dir%/}/devws-register.XXXXXX")"
SCRIPTS="$ROOT/config/tmuxinator"
REAL_TMUX="$(command -v tmux)"
SOCKET="devws-register-test-$$"

cleanup() {
  "$REAL_TMUX" -L "$SOCKET" kill-server 2>/dev/null || true
  rm -rf "$TEST_ROOT"
}
trap cleanup EXIT

fail() {
  printf 'Register agent test failed: %s\n' "$*" >&2
  exit 1
}

# tmux goes to an isolated server, with no header running; the .env is reached
# through a symlink, as ~/.tmuxinator/.env is.
mkdir -p "$TEST_ROOT/bin" "$TEST_ROOT/home/.claude" "$TEST_ROOT/home/.claude-work" "$TEST_ROOT/repo"
cat > "$TEST_ROOT/bin/tmux" <<EOF
#!/usr/bin/env bash
exec "$REAL_TMUX" -L "$SOCKET" -f /dev/null "\$@"
EOF
chmod +x "$TEST_ROOT/bin/tmux"
# The programs and Anthropic are stubs, so a check reaches no real account:
# a program answers --version, and its test turn answers $TEST_ROOT/probe
# (1 unless a test writes another); curl answers $TEST_ROOT/usage.json.
printf '1' > "$TEST_ROOT/probe"
for program in claude opencode agy; do
  cat > "$TEST_ROOT/bin/$program" <<EOF
#!/usr/bin/env bash
[ "\$1" = --version ] && { echo "9.9.9 (stub)"; exit 0; }
printf '%s\n' "\$*" >> "$TEST_ROOT/$program.turns"
cat "$TEST_ROOT/probe"
EOF
done
cat > "$TEST_ROOT/bin/codex" <<EOF
#!/usr/bin/env bash
[ "\$1" = --version ] && { echo "codex-cli 9.9.9"; exit 0; }
printf '%s\n' "\$*" >> "$TEST_ROOT/codex.turns"
while [ "\$#" -gt 0 ]; do
  [ "\$1" = -o ] && cat "$TEST_ROOT/probe" > "\$2"
  shift
done
EOF
cat > "$TEST_ROOT/bin/curl" <<EOF
#!/usr/bin/env bash
cat > /dev/null
cat "$TEST_ROOT/usage.json" 2>/dev/null
EOF
printf '#!/usr/bin/env bash\nexit 1\n' > "$TEST_ROOT/bin/security"
chmod +x "$TEST_ROOT/bin/"*
export PATH="$TEST_ROOT/bin:$PATH" HOME="$TEST_ROOT/home"
# As if ai-memory were not installed, whatever this machine has.
export DEVWS_AI_MEMORY=devws-no-ai-memory
unset TMUX
ENV_FILE="$TEST_ROOT/repo/.env"
mkdir -p "$HOME/.tmuxinator"
ln -s "$ENV_FILE" "$HOME/.tmuxinator/.env"
export DEVWS_ENV_FILE="$HOME/.tmuxinator/.env"

reset_env() {
  cat > "$ENV_FILE" <<'EOF'
# Agents offered by devws.
DEVWS_AGENTS="claude codex"
DEVWS_DEFAULT_AGENT="claude"

# Editors offered by devws.
DEVWS_EDITORS="nvim vim"
EOF
}

register() {
  "$SCRIPTS/register_agent.sh" "$@"
}

# The registry as the scripts see it: the list, then each name's kind and folder.
registry() {
  (
    . "$DEVWS_ENV_FILE"
    . "$SCRIPTS/agents.sh"
    printf '%s|%s' "$DEVWS_AGENTS" "$DEVWS_DEFAULT_AGENT"
    for agent in $DEVWS_AGENTS; do
      printf '|%s=%s:%s' "$agent" "$(agent_kind "$agent")" "$(agent_home "$agent")"
    done
  )
}

test_add_registers_a_name_with_its_folder() {
  reset_env
  register add work claude "$HOME/.claude-work" >/dev/null || fail "add failed"
  [ "$(registry)" = "claude codex work|claude|claude=claude:$HOME/.claude|codex=codex:$HOME/.codex|work=claude:$HOME/.claude-work" ] ||
    fail "unexpected registry after add: $(registry)"
  grep -qx 'DEVWS_AGENT_work="claude ~/.claude-work"' "$ENV_FILE" || fail "the folder is not written under ~: $(cat "$ENV_FILE")"
  grep -qx 'DEVWS_EDITORS="nvim vim"' "$ENV_FILE" || fail "add changed other settings"
  [ -L "$DEVWS_ENV_FILE" ] || fail "add replaced the .env symlink"
}

# With ai-memory installed, a new account is wired in its own folder.
test_add_wires_the_account_to_ai_memory() {
  local stub="$TEST_ROOT/bin/ai-memory-stub"
  printf '#!/usr/bin/env bash\nprintf "%%s|%%s\\n" "$*" "${CLAUDE_CONFIG_DIR:-}" >> "%s/ai-memory.log"\n' "$TEST_ROOT" > "$stub"
  chmod +x "$stub"
  reset_env
  DEVWS_AI_MEMORY="$stub" register add work claude "$HOME/.claude-work" >/dev/null || fail "add failed"
  grep -qx "install-hooks --agent claude-code --apply|$HOME/.claude-work" "$TEST_ROOT/ai-memory.log" ||
    fail "the new account was not wired: $(cat "$TEST_ROOT/ai-memory.log" 2>/dev/null)"
}

# An opencode account's folder is its XDG data folder, and ai-memory, which
# has no opencode client, is left alone.
test_add_registers_an_opencode_account() {
  local stub="$TEST_ROOT/bin/ai-memory-stub"
  printf '#!/usr/bin/env bash\nprintf "%%s\\n" "$*" >> "%s/ai-memory-opencode.log"\n' "$TEST_ROOT" > "$stub"
  chmod +x "$stub"
  mkdir -p "$HOME/.local/share"
  reset_env
  DEVWS_AI_MEMORY="$stub" register add zen opencode "$HOME/.local/share" >/dev/null || fail "add opencode failed"
  [ "$(registry)" = "claude codex zen|claude|claude=claude:$HOME/.claude|codex=codex:$HOME/.codex|zen=opencode:$HOME/.local/share" ] ||
    fail "unexpected registry after adding opencode: $(registry)"
  [ ! -e "$TEST_ROOT/ai-memory-opencode.log" ] || fail "an opencode account was wired to ai-memory"
}

# Antigravity's one account is in its own folder; ai-memory has no client for it.
test_add_registers_an_antigravity_account() {
  local stub="$TEST_ROOT/bin/ai-memory-stub"
  printf '#!/usr/bin/env bash\nprintf "%%s\\n" "$*" >> "%s/ai-memory-antigravity.log"\n' "$TEST_ROOT" > "$stub"
  chmod +x "$stub"
  mkdir -p "$HOME/.gemini/antigravity-cli"
  reset_env
  DEVWS_AI_MEMORY="$stub" register add gemini antigravity "$HOME/.gemini/antigravity-cli" >/dev/null ||
    fail "add antigravity failed"
  [ "$(registry)" = "claude codex gemini|claude|claude=claude:$HOME/.claude|codex=codex:$HOME/.codex|gemini=antigravity:$HOME/.gemini/antigravity-cli" ] ||
    fail "unexpected registry after adding antigravity: $(registry)"
  [ ! -e "$TEST_ROOT/ai-memory-antigravity.log" ] || fail "an Antigravity account was wired to ai-memory"
}

test_add_rejects_bad_input() {
  reset_env
  register add work claude "$HOME/.claude-work" >/dev/null
  ! register add work claude "$HOME/.claude" 2>/dev/null || fail "a taken name was registered"
  ! register add codex claude "$HOME/.claude" 2>/dev/null || fail "a listed name was registered"
  ! register add my-work claude "$HOME/.claude-work" 2>/dev/null || fail "a name with a dash was registered"
  ! register add other vim "$HOME/.claude" 2>/dev/null || fail "an unknown kind was registered"
  ! register add other claude "$HOME/.missing" 2>/dev/null || fail "a missing folder was registered"
  [ "$(registry)" = "claude codex work|claude|claude=claude:$HOME/.claude|codex=codex:$HOME/.codex|work=claude:$HOME/.claude-work" ] ||
    fail "a rejected add changed the registry: $(registry)"
}

# folder moves a registered agent to another config folder: a bare name gets
# its entry, even for its kind's default folder, so it runs with that folder set.
test_folder_changes_an_agents_folder() {
  reset_env
  register folder claude "~/.claude" >/dev/null || fail "folder failed"
  grep -qx 'DEVWS_AGENT_claude="claude ~/.claude"' "$ENV_FILE" || fail "no entry for claude: $(cat "$ENV_FILE")"
  register add work claude "$HOME/.claude-work" >/dev/null
  register folder work "$HOME/.claude" >/dev/null || fail "moving work failed"
  [ "$(grep -c '^DEVWS_AGENT_work=' "$ENV_FILE")" = 1 ] || fail "work has more than one entry: $(cat "$ENV_FILE")"
  [ "$(registry)" = "claude codex work|claude|claude=claude:$HOME/.claude|codex=codex:$HOME/.codex|work=claude:$HOME/.claude" ] ||
    fail "unexpected registry after folder: $(registry)"
  ! register folder ghost "$HOME/.claude" 2>/dev/null || fail "an unregistered agent got a folder"
  ! register folder work "$HOME/.missing" 2>/dev/null || fail "a missing folder was set"
  grep -qx 'DEVWS_EDITORS="nvim vim"' "$ENV_FILE" || fail "folder changed other settings"
  [ -L "$DEVWS_ENV_FILE" ] || fail "folder replaced the .env symlink"
}

test_remove_drops_a_name() {
  reset_env
  register add work claude "~/.claude-work" >/dev/null
  local said
  said="$(register remove codex 2>&1)" || fail "remove failed: $said"
  register remove claude >/dev/null || fail "removing the default failed"
  [ "$(registry)" = "work|work|work=claude:$HOME/.claude-work" ] || fail "unexpected registry after remove: $(registry)"
  ! register remove work 2>/dev/null || fail "the last agent was removed"
  ! register remove ghost 2>/dev/null || fail "an unknown agent was removed"
  local output
  output="$(register remove work 2>&1)" || true
  grep -q "last agent" <<< "$output" || fail "removing the last agent does not say why: $output"
  register add claude claude "$HOME/.claude" >/dev/null
  register remove work >/dev/null
  ! grep -q "DEVWS_AGENT_work" "$ENV_FILE" || fail "a removed agent's entry stayed"
  [ -L "$DEVWS_ENV_FILE" ] || fail "remove replaced the .env symlink"
}

# A working account passes every part, and the team may use it.
test_check_passes_a_working_account() {
  reset_env
  printf '{"claudeAiOauth":{"accessToken":"t"}}' > "$HOME/.claude-work/.credentials.json"
  printf '{"five_hour":{"utilization":12},"seven_day":{"utilization":36}}' > "$TEST_ROOT/usage.json"
  printf '1' > "$TEST_ROOT/probe"
  rm -f "$TEST_ROOT/claude.turns"
  local output line
  output="$(register add work claude "$HOME/.claude-work")" || fail "add failed"
  for line in "✓ program" "✓ folder" "✓ login" "✓ usage     5h 12% · week 36%" "✓ test turn" "work works."; do
    grep -qF -- "$line" <<< "$output" || fail "the check did not say $line: $output"
  done
  grep -q -- "--strict-mcp-config --mcp-config" "$TEST_ROOT/claude.turns" ||
    fail "the test turn ran without the test server: $(cat "$TEST_ROOT/claude.turns")"
  grep -q '^ok ' "$HOME/.devws-state/agent-checks/work" || fail "the result was not kept"
  [ -z "$("$SCRIPTS/agent_cli.sh" check-status work)" ] || fail "a passed account has a problem"
  register remove work >/dev/null
  [ ! -e "$HOME/.devws-state/agent-checks/work" ] || fail "remove kept the check"
  rm -f "$HOME/.claude-work/.credentials.json" "$TEST_ROOT/usage.json"
}

# Without a login the check fails there, runs no turn, and says what to do.
test_check_fails_an_account_without_login() {
  reset_env
  rm -f "$TEST_ROOT/claude.turns"
  local output
  output="$(register add work claude "$HOME/.claude-work")" || fail "add failed: the account stays registered"
  grep -qF "✗ login     not logged in: run CLAUDE_CONFIG_DIR=$HOME/.claude-work claude, then /login" <<< "$output" ||
    fail "the login was not checked: $output"
  grep -qF "– test turn skipped" <<< "$output" || fail "the turn was not skipped: $output"
  grep -qF "work failed its check" <<< "$output" || fail "the failure was not said: $output"
  [ ! -e "$TEST_ROOT/claude.turns" ] || fail "a turn ran without a login"
  [ "$("$SCRIPTS/agent_cli.sh" check-status work)" = "not logged in: run CLAUDE_CONFIG_DIR=$HOME/.claude-work claude, then /login" ] ||
    fail "check-status: $("$SCRIPTS/agent_cli.sh" check-status work)"
  [ -z "$("$SCRIPTS/agent_cli.sh" check-status codex)" ] || fail "an unchecked account has a problem"
  register remove work >/dev/null
}

# An account whose program does not see a tool server's tools fails: a
# leader on it would start without devAgentics' tools.
test_check_fails_an_account_that_sees_no_tools() {
  reset_env
  printf '{"claudeAiOauth":{"accessToken":"t"}}' > "$HOME/.claude-work/.credentials.json"
  printf '{"five_hour":{"utilization":1},"seven_day":{"utilization":2}}' > "$TEST_ROOT/usage.json"
  printf '0' > "$TEST_ROOT/probe"
  local output
  output="$(register add work claude "$HOME/.claude-work")"
  grep -qF "✗ test turn it does not see a tool server's tools (answered: 0)" <<< "$output" ||
    fail "a turn without tools passed: $output"
  [ "$("$SCRIPTS/agent_cli.sh" check-status work)" = "it does not see a tool server's tools" ] ||
    fail "check-status: $("$SCRIPTS/agent_cli.sh" check-status work)"
  # Fixed, it passes on the next check.
  printf '1' > "$TEST_ROOT/probe"
  register check work >/dev/null || fail "the second check failed"
  [ -z "$("$SCRIPTS/agent_cli.sh" check-status work)" ] || fail "a passing check kept the old problem"
  register remove work >/dev/null
  rm -f "$HOME/.claude-work/.credentials.json" "$TEST_ROOT/usage.json"
}

# Codex: its login file, and its answer from its last message; a new account
# has no usage yet, which is no failure.
test_check_passes_a_codex_account() {
  reset_env
  mkdir -p "$HOME/.codex-work"
  printf '{"tokens":{}}' > "$HOME/.codex-work/auth.json"
  printf '1' > "$TEST_ROOT/probe"
  local output
  output="$(register add cwork codex "$HOME/.codex-work")" || fail "add codex failed"
  grep -qF "– usage     none yet" <<< "$output" || fail "a new Codex account's usage: $output"
  grep -qF "cwork works." <<< "$output" || fail "a working Codex account failed: $output"
  grep -q "mcp_servers.devws_probe.command=" "$TEST_ROOT/codex.turns" || fail "codex ran without the test server"
  register remove cwork >/dev/null
}

# macOS has no `timeout`: the test turn must still be bounded there.
test_the_test_turn_is_bounded_without_a_timeout_command() {
  (
    # shellcheck source=../config/tmuxinator/portable_timeout.sh
    . "$ROOT/config/tmuxinator/portable_timeout.sh"
    local status=0
    portable_timeout_perl 1 sleep 5 || status=$?
    [ "$status" -eq 124 ] || fail "a command past its time ended with $status, not 124"
    status=0
    portable_timeout_perl 5 sh -c 'exit 3' || status=$?
    [ "$status" -eq 3 ] || fail "a command's own status was not kept: $status"
    [ "$(portable_timeout_perl 5 printf ok)" = ok ] || fail "its output was lost"
  )
}

test_the_test_turn_is_bounded_without_a_timeout_command
test_add_registers_a_name_with_its_folder
test_add_wires_the_account_to_ai_memory
test_add_registers_an_opencode_account
test_add_registers_an_antigravity_account
test_add_rejects_bad_input
test_remove_drops_a_name
test_folder_changes_an_agents_folder
test_check_passes_a_working_account
test_check_fails_an_account_without_login
test_check_fails_an_account_that_sees_no_tools
test_check_passes_a_codex_account

printf 'Register agent tests passed.\n'
