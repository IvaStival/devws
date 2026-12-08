#!/usr/bin/env bash

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
tmp_dir="${TMPDIR:-/tmp}"
TEST_ROOT="$(mktemp -d "${tmp_dir%/}/devws-header.XXXXXX")"
SCRIPTS="$ROOT/config/tmuxinator"
REAL_TMUX="$(command -v tmux)"
SOCKET="devws-header-test-$$"
CLIENT_SOCKET="devws-header-client-$$"

cleanup() {
  "$REAL_TMUX" -L "$CLIENT_SOCKET" kill-server 2>/dev/null || true
  "$REAL_TMUX" -L "$CLIENT_SOCKET-narrow" kill-server 2>/dev/null || true
  "$REAL_TMUX" -L "$SOCKET" kill-server 2>/dev/null || true
  rm -rf "$TEST_ROOT"
}
trap cleanup EXIT

fail() {
  printf 'Header test failed: %s\n' "$*" >&2
  exit 1
}

# Every tmux call, including the scripts' own, goes to an isolated server, and
# the agents' logs live under a throwaway HOME.
mkdir -p "$TEST_ROOT/bin" "$TEST_ROOT/home" "$TEST_ROOT/stubs"
# Every call that updates the header's rows or ghost is logged, so a test can
# count the redraws.
cat > "$TEST_ROOT/bin/tmux" <<EOF
#!/usr/bin/env bash
case "\$*" in
  *@devws_ghost_*) echo ghost >> "$TEST_ROOT/redraws.log" ;;
  *@devws_header_row_*) echo rows >> "$TEST_ROOT/redraws.log" ;;
esac
exec "$REAL_TMUX" -L "$SOCKET" -f /dev/null "\$@"
EOF
# The weather service: answers from a file (weather.json for the JSON
# format), or fails when there is none.
cat > "$TEST_ROOT/bin/curl" <<EOF
#!/usr/bin/env bash
answer="$TEST_ROOT/stubs/weather"
case "\$*" in
  *format=j1*) answer="$TEST_ROOT/stubs/weather.json"; printf '%s\n' "\$@" > "$TEST_ROOT/stubs/curl.json.args" ;;
  *) printf '%s\n' "\$@" > "$TEST_ROOT/stubs/curl.args" ;;
esac
[ -f "\$answer" ] || exit 6
cat "\$answer"
EOF
chmod +x "$TEST_ROOT/bin/"*
ln -s "$SCRIPTS" "$TEST_ROOT/home/.tmuxinator"
# TMPDIR keeps the ticker's CPU history apart from a real workspace's.
# The ticker's settings: fixed here, not the user's own .env.
printf 'DEVWS_AGENTS="claude codex"\n' > "$TEST_ROOT/devws.env"
export PATH="$TEST_ROOT/bin:$PATH" HOME="$TEST_ROOT/home" TMPDIR="$TEST_ROOT" LC_ALL=en_US.UTF-8 \
  DEVWS_ENV_FILE="$TEST_ROOT/devws.env" DEVWS_AI_MEMORY=devws-no-ai-memory \
  DEVWS_OFFERED_PROGRAMS=""
# Run from a devws agent pane, the account it runs in would leak in.
unset TMUX CLAUDE_CONFIG_DIR CODEX_HOME DEVWS_AGENT
SCRIPTS="$HOME/.tmuxinator"

wait_until() {
  local attempt
  for attempt in $(seq 1 40); do
    "$@" && return 0
    sleep 0.25
  done
  return 1
}

# Captured first: with pipefail, grep -q stopping early would fail the pipe.
shows() {
  local text="$1" pattern="$2"
  grep -q -- "$pattern" <<< "$text"
}

plain() {
  sed 's/#\[[^]]*\]//g'
}

# ---------------------------------------------------------------- the ghost

test_the_ghost_has_three_rows_of_one_width() {
  local mood tick output line count
  for mood in idle working waiting done; do
    for tick in 0 1 2 3 4 5 6 7 8 9 10 11 12 13 14; do
      output="$("$SCRIPTS/header_pet.sh" "$mood" "$tick" | plain)"
      count=0
      while IFS= read -r line; do
        count=$((count + 1))
        [ "${#line}" -eq 12 ] || fail "$mood/$tick row $count is ${#line} wide: '$line'"
      done <<< "$output"
      [ "$count" -eq 3 ] || fail "$mood/$tick has $count rows"
    done
  done
}

# Two seconds of a mood, with their styles.
frames_of() {
  local mood="$1" tick frames=""
  for tick in $(seq 0 39); do
    frames+="$("$SCRIPTS/header_pet.sh" "$mood" "$tick")"$'\n'
  done
  printf '%s' "$frames"
}

distinct_frames() {
  local mood="$1" tick
  for tick in $(seq 0 23); do
    "$SCRIPTS/header_pet.sh" "$mood" "$tick" | tr '\n' '|'
    printf '\n'
  # Bytewise: a UTF-8 collation sorts the block glyphs as equal.
  done | LC_ALL=C sort -u | wc -l | tr -d ' '
}

# Row <row> of a frame, without its styles.
ghost_row() {
  "$SCRIPTS/header_pet.sh" "$1" "$2" | plain | sed -n "${3}p"
}

test_the_ghost_shows_its_mood() {
  local idle working waiting done
  idle="$(frames_of idle)"
  working="$(frames_of working)"
  waiting="$(frames_of waiting)"
  done="$(frames_of done)"
  shows "$idle" 'z' || fail "the idle ghost does not snore"
  ! shows "$idle" 'colour255' || fail "the idle ghost opens its eyes"
  shows "$idle" 'fg=colour245' || fail "the idle ghost is not grey"
  shows "$working" 'fg=colour214' || fail "the working ghost is not amber"
  shows "$working" 'fg=colour172' || fail "the working ghost has no darker edge"
  # Ticks 3 and 21 find it at the same place, on its way out and back: the
  # same body and tail (its last row), the face turned the other way.
  [ "$(ghost_row working 3 3)" = "$(ghost_row working 21 3)" ] &&
    [ "$(ghost_row working 3 2)" != "$(ghost_row working 21 2)" ] ||
    fail "the working ghost does not look where it goes"
  shows "$waiting" '!' || fail "the waiting ghost does not call you"
  # At rest in the same place: the waiting ghost's mouth is open, the done
  # one smiles; the done one's eyes are open, the idle one's shut.
  [ "$(ghost_row waiting 0 3)" != "$(ghost_row done 100 3)" ] || fail "the waiting ghost does not gasp"
  shows "$done" '♥' || fail "the done ghost has no heart"
  [ "$(ghost_row done 100 2)" != "$(ghost_row idle 0 2)" ] || fail "the done ghost's eyes are shut"
  [ "$(distinct_frames working)" -ge 6 ] || fail "the working ghost barely moves"
  [ "$(distinct_frames idle)" -ge 2 ] || fail "the idle ghost does not move"
  ! "$SCRIPTS/header_pet.sh" sideways 0 2>/dev/null || fail "an unknown mood was accepted"
}

# Without a tick, the whole cycle: the same frames, one after the other, and
# the cycle loops back to its first frame.
test_the_ghost_cycle() {
  local mood cycle rows frames tick
  for mood in idle working waiting done; do
    cycle="$("$SCRIPTS/header_pet.sh" "$mood")"
    rows="$(wc -l <<< "$cycle" | tr -d ' ')"
    [ $((rows % 3)) -eq 0 ] || fail "the $mood cycle is not whole frames"
    frames=$((rows / 3))
    for tick in 0 1 $((frames - 1)); do
      [ "$(sed -n "$((tick * 3 + 1)),$((tick * 3 + 3))p" <<< "$cycle")" = "$("$SCRIPTS/header_pet.sh" "$mood" "$tick")" ] ||
        fail "the $mood cycle's frame $tick is not its tick's"
    done
    [ "$("$SCRIPTS/header_pet.sh" "$mood" "$frames")" = "$("$SCRIPTS/header_pet.sh" "$mood" 0)" ] ||
      fail "the $mood cycle does not loop"
  done
}

# ---------------------------------------------------------------- bars

test_the_bar() {
  local bar
  bar="$("$SCRIPTS/header_bar.sh" 30)"
  [ "$bar" = '#[fg=green]▓▓▓░░░░░░░#[fg=default]' ] || fail "unexpected 30% bar: $bar"
  bar="$("$SCRIPTS/header_bar.sh" 70)"
  [ "$bar" = '#[fg=yellow]▓▓▓▓▓▓▓░░░#[fg=default]' ] || fail "unexpected 70% bar: $bar"
  bar="$("$SCRIPTS/header_bar.sh" 90)"
  [ "$bar" = '#[fg=red]▓▓▓▓▓▓▓▓▓░#[fg=default]' ] || fail "unexpected 90% bar: $bar"
  # What is left of a limit 90% used: little bar, in the color of 90% used.
  bar="$("$SCRIPTS/header_bar.sh" 10 90)"
  [ "$bar" = '#[fg=red]▓░░░░░░░░░#[fg=default]' ] || fail "unexpected bar of what is left: $bar"
  [ "$("$SCRIPTS/header_bar.sh" 40 40 5 | plain)" = '▓▓░░░' ] || fail "a bar of 5 cells is not 5 wide"
}

# ---------------------------------------------------------------- tokens

# A Wednesday noon: Monday and last week are both before it.
# BSD date (macOS) first, else GNU's (Linux).
NOW="$(date -j -f '%Y-%m-%d %H:%M:%S' '2026-10-14 12:00:00' +%s 2>/dev/null || date -d '2026-10-14 12:00:00' +%s)"
iso() {
  date -u -r "$1" +%Y-%m-%dT%H:%M:%S.000Z 2>/dev/null || date -u -d "@$1" +%Y-%m-%dT%H:%M:%S.000Z
}
TODAY="$(iso $((NOW - 3600)))"
MONDAY="$(iso $((NOW - 2 * 86400)))"
LAST_WEEK="$(iso $((NOW - 9 * 86400)))"

claude_message() {
  printf '{"type":"assistant","timestamp":"%s","message":{"id":"%s","model":"claude-opus-5-5","usage":{"input_tokens":%s,"output_tokens":%s,"cache_creation_input_tokens":%s,"cache_read_input_tokens":%s}}}\n' "$@"
}

# <time> <total> <last input> <5-hour % used> <5-hour reset> <week % used> <week reset>
codex_tokens() {
  printf '{"timestamp":"%s","type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"total_tokens":%s},"last_token_usage":{"input_tokens":%s,"total_tokens":1},"model_context_window":258400},"rate_limits":{"primary":{"used_percent":%s,"window_minutes":300,"resets_at":%s},"secondary":{"used_percent":%s,"window_minutes":10080,"resets_at":%s}}}}\n' "$@"
}

CLAUDE_LOG="$HOME/.claude/projects/-project/one.jsonl"
CODEX_LOG="$HOME/.codex/sessions/2026/10/12/rollout-one.jsonl"
mkdir -p "$(dirname "$CLAUDE_LOG")" "$(dirname "$CODEX_LOG")"
{
  claude_message "$LAST_WEEK" msg_old 5000000 0 0 0
  claude_message "$MONDAY" msg_monday 2000000 0 0 0
  printf '{"type":"user","timestamp":"%s","message":{"content":"hi"}}\n' "$TODAY"
  printf 'not json, "output_tokens"\n'
  # Claude Code writes one message's usage on several lines: counted once.
  claude_message "$TODAY" msg_today 100 50 1000 10000
  claude_message "$TODAY" msg_today 100 50 1000 10000
} > "$CLAUDE_LOG"
# The real clock decides whether a limit has reset: one window resets in an
# hour, the other reset an hour ago.
LATER=$(($(date +%s) + 3600))
EARLIER=$(($(date +%s) - 3600))
{
  printf '{"timestamp":"%s","type":"session_meta","payload":{"id":"x"}}\n' "$LAST_WEEK"
  codex_tokens "$LAST_WEEK" 1000 1000 90 "$LATER" 90 "$LATER"
  codex_tokens "$MONDAY" 301000 300000 50 "$LATER" 50 "$LATER"
  printf '{"timestamp":"%s","type":"event_msg","payload":{"type":"token_count","info":null}}\n' "$TODAY"
  codex_tokens "$TODAY" 351000 51680 37.6 "$LATER" 12.2 "$EARLIER"
  codex_tokens "$TODAY" 351000 51680 37.6 "$LATER" 12.2 "$EARLIER"
} > "$CODEX_LOG"

# Costs: Claude messages priced by model, writes split by cache lifetime, last
# month's left out, an unknown model flagged; Codex responses priced by their
# turn's model, cached input at the cache-read price.
LAST_MONTH="$(iso $((NOW - 24 * 86400)))"
{
  printf '{"type":"assistant","timestamp":"%s","message":{"id":"msg_september","model":"claude-opus-5-5","usage":{"input_tokens":1000000,"output_tokens":0}}}\n' "$LAST_MONTH"
  printf '{"type":"assistant","timestamp":"%s","message":{"id":"msg_split","model":"claude-sonnet-5","usage":{"input_tokens":0,"output_tokens":1000000,"cache_creation_input_tokens":2000000,"cache_read_input_tokens":1000000,"cache_creation":{"ephemeral_5m_input_tokens":1000000,"ephemeral_1h_input_tokens":1000000}}}}\n' "$TODAY"
  printf '{"type":"assistant","timestamp":"%s","message":{"id":"msg_mystery","model":"claude-mystery-9","usage":{"input_tokens":1000000,"output_tokens":0}}}\n' "$TODAY"
} > "$HOME/.claude/projects/-project/two.jsonl"
{
  printf '{"timestamp":"%s","type":"turn_context","payload":{"turn_id":"turn-sol","model":"gpt-5.6-sol"}}\n' "$TODAY"
  printf '{"timestamp":"%s","type":"token_usage_record","payload":{"turn_id":"turn-sol","usage":{"input_tokens":1000000,"cached_input_tokens":500000,"cache_write_input_tokens":0,"output_tokens":100000,"total_tokens":1100000}}}\n' "$TODAY"
} >> "$CODEX_LOG"

# Claude: $20 + $8 (Opus 5.5 input) + $0.0084 (cached message) + $16.70
# (Sonnet 5: 5 min and 1 h writes, a read, output); Codex: $4.20 (Sol: fresh
# and cached input, output).
test_month_costs_per_agent() {
  local output
  output="$(DEVWS_TOKENS_NOW="$NOW" DEVWS_AGENTS="claude codex" "$SCRIPTS/header_tokens.sh" costs)"
  [ "$output" = $'claude 44.71 1\ncodex 4.2 0' ] || fail "unexpected costs: $output"
  output="$(DEVWS_TOKENS_NOW="$NOW" DEVWS_AGENTS="codex" "$SCRIPTS/header_tokens.sh" costs)"
  [ "$output" = "codex 4.2 0" ] || fail "an unregistered agent is shown: $output"
  output="$(HOME="$TEST_ROOT/empty" DEVWS_TOKENS_NOW="$NOW" DEVWS_AGENTS="claude codex" "$SCRIPTS/header_tokens.sh" costs)"
  [ "$output" = $'claude 0 0\ncodex 0 0' ] || fail "no logs is not zero: $output"
}

# Two accounts of one kind: each is priced from its own folder's logs. Work:
# $4 (1M Opus 5.5 input tokens).
test_month_costs_per_account() {
  local output
  mkdir -p "$HOME/.claude-work/projects/-project"
  printf '{"type":"assistant","timestamp":"%s","message":{"id":"msg_work","model":"claude-opus-5-5","usage":{"input_tokens":1000000,"output_tokens":0}}}\n' \
    "$TODAY" > "$HOME/.claude-work/projects/-project/work.jsonl"
  output="$(DEVWS_TOKENS_NOW="$NOW" DEVWS_AGENTS="claude work" DEVWS_AGENT_work="claude ~/.claude-work" \
    "$SCRIPTS/header_tokens.sh" costs)"
  [ "$output" = $'claude 44.71 1\nwork 4 0' ] || fail "unexpected costs per account: $output"
  output="$(DEVWS_TOKENS_NOW="$NOW" DEVWS_AGENTS="work ghost" DEVWS_AGENT_work="claude ~/.claude-work" \
    "$SCRIPTS/header_tokens.sh" costs)"
  [ "$output" = "work 4 0" ] || fail "an unregistered agent was priced: $output"
}

test_codex_limits() {
  local output
  output="$("$SCRIPTS/header_tokens.sh" limits codex)"
  [ "$output" = "37 0" ] || fail "unexpected Codex limits (the week has reset): $output"
  output="$(HOME="$TEST_ROOT/empty" "$SCRIPTS/header_tokens.sh" limits codex)" || fail "no Codex logs failed"
  [ -z "$output" ] || fail "no Codex logs printed limits: $output"
}

# Codex compresses a finished session's log (rollout-*.jsonl.zst): its limits
# and costs still count.
test_codex_compressed_logs() {
  local output home="$TEST_ROOT/compressed"
  local log="$home/.codex/sessions/2026/10/12/rollout-done.jsonl"
  mkdir -p "$(dirname "$log")"
  {
    codex_tokens "$TODAY" 1000 1000 42 "$LATER" 7 "$LATER"
    printf '{"timestamp":"%s","type":"turn_context","payload":{"turn_id":"turn-sol","model":"gpt-5.6-sol"}}\n' "$TODAY"
    printf '{"timestamp":"%s","type":"token_usage_record","payload":{"turn_id":"turn-sol","usage":{"input_tokens":1000000,"cached_input_tokens":500000,"cache_write_input_tokens":0,"output_tokens":100000,"total_tokens":1100000}}}\n' "$TODAY"
  } > "$log"
  zstd -q --rm "$log" || fail "zstd could not compress the test log"
  output="$(HOME="$home" "$SCRIPTS/header_tokens.sh" limits codex)"
  [ "$output" = "42 7" ] || fail "unexpected limits from a compressed Codex log: $output"
  output="$(HOME="$home" DEVWS_TOKENS_NOW="$NOW" DEVWS_AGENTS="codex" "$SCRIPTS/header_tokens.sh" costs)"
  [ "$output" = "codex 4.2 0" ] || fail "unexpected costs from a compressed Codex log: $output"
}

test_tokens_of_the_current_conversation() {
  local output
  output="$("$SCRIPTS/header_tokens.sh" session "$CLAUDE_LOG")"
  [ "$output" = "conv 7.0M · ctx 11k" ] || fail "unexpected Claude conversation: $output"
  output="$("$SCRIPTS/header_tokens.sh" session "$CODEX_LOG")"
  [ "$output" = "conv 351k · ctx 20%" ] || fail "unexpected Codex conversation: $output"
  output="$("$SCRIPTS/header_tokens.sh" session "$TEST_ROOT/missing.jsonl")" ||
    fail "a missing transcript failed"
  [ -z "$output" ] || fail "a missing transcript printed: $output"
}

# ---------------------------------------------------------------- agents

test_claude_limits_come_from_its_status_line() {
  local output
  tmux new-session -d -s dev-work -x 200 -y 50 'sleep 600'
  local payload='{"model":{"display_name":"Opus"},"rate_limits":{"five_hour":{"used_percentage":37.6},"seven_day":{"used_percentage":12.2}}}'
  # Without a status line of the user's own, it shows devws's usage bar.
  output="$(printf '%s' "$payload" | TMUX=test "$SCRIPTS/agent_statusline.sh" | sed $'s/\033\\[[0-9;]*m//g')"
  case "$output" in
    "[Opus]"*"5h "*" 37%"*"7d "*" 12%"*) ;;
    *) fail "the usage bar is not shown without the user's own status line: $output" ;;
  esac
  [ "$(tmux show-option -gqv @devws_limits_claude | cut -d" " -f1-2)" = "37 12" ] || fail "Claude's limits are not recorded"
  [[ "$(tmux show-option -gqv @devws_limits_claude | cut -d" " -f3)" =~ ^[0-9]+$ ]] || fail "Claude's limits are recorded without when they were read"

  mkdir -p "$HOME/.claude"
  printf '{"statusLine":{"type":"command","command":"jq -r .model.display_name; printf mine"}}\n' > "$HOME/.claude/settings.json"
  output="$(printf '%s' '{"model":{"display_name":"Sonnet"}}' | TMUX=test "$SCRIPTS/agent_statusline.sh")"
  [ "$output" = $'Sonnet\nmine' ] || fail "the user's own status line is not shown: $output"
  [ "$(tmux show-option -gqv @devws_limits_claude | cut -d" " -f1-2)" = "37 12" ] ||
    fail "a status line without limits forgot them"
  rm "$HOME/.claude/settings.json"

  # Another account: its limits apart, and its own status line from its folder.
  mkdir -p "$HOME/.claude-work"
  printf '{"statusLine":{"type":"command","command":"printf work-line"}}\n' > "$HOME/.claude-work/settings.json"
  output="$(printf '%s' '{"rate_limits":{"five_hour":{"used_percentage":80},"seven_day":{"used_percentage":50}}}' |
    TMUX=test DEVWS_AGENT=work CLAUDE_CONFIG_DIR="$HOME/.claude-work" "$SCRIPTS/agent_statusline.sh")"
  [ "$output" = "work-line" ] || fail "the account's own status line is not shown: $output"
  [ "$(tmux show-option -gqv @devws_limits_work | cut -d" " -f1-2)" = "80 50" ] || fail "the work account's limits are not recorded"
  [ "$(tmux show-option -gqv @devws_limits_claude | cut -d" " -f1-2)" = "37 12" ] || fail "another account overwrote Claude's limits"
  rm "$HOME/.claude-work/settings.json"
  jq -e '.statusLine.command | contains("agent_statusline.sh")' "$SCRIPTS/agents/10-claude/settings.json" >/dev/null ||
    fail "devws does not start Claude Code with its status line"
}

test_usage_bar_shows_what_was_used() {
  local output plain
  output="$(printf '%s' '{"model":{"display_name":"Opus 5.5"},"workspace":{"current_dir":"/nowhere"},
    "rate_limits":{"five_hour":{"used_percentage":47.9},"seven_day":{"used_percentage":72}},
    "context_window":{"used_percentage":130}}' | "$SCRIPTS/agent_usage_bar.sh")"
  plain="$(sed $'s/\033\\[[0-9;]*m//g' <<< "$output")"
  [ "$plain" = "[Opus 5.5]  5h ▓▓▓▓░░░░░░ 47%  7d ▓▓▓▓▓▓▓░░░ 72%  ctx ▓▓▓▓▓▓▓▓▓▓ 130%" ] ||
    fail "unexpected usage bar: $plain"
  # Green under 60%, yellow under 85%, red from there.
  grep -q $'\033\\[32m▓▓▓▓░' <<< "$output" || fail "a low use is not green: $output"
  grep -q $'\033\\[33m▓▓▓▓▓▓▓░' <<< "$output" || fail "a high use is not yellow: $output"
  grep -q $'\033\\[31m▓▓▓▓▓▓▓▓▓▓ ' <<< "$output" || fail "a use over the limit is not red: $output"

  # A plan without limits: only the model and the context.
  plain="$(printf '%s' '{"model":{"display_name":"Sonnet"},"workspace":{"current_dir":"/nowhere"},"context_window":{"used_percentage":5}}' |
    "$SCRIPTS/agent_usage_bar.sh" | sed $'s/\033\\[[0-9;]*m//g')"
  [ "$plain" = "[Sonnet]  ctx ░░░░░░░░░░ 5%" ] || fail "a missing limit is shown: $plain"

  # The branch of the folder the agent works in.
  git init -q -b topic "$TEST_ROOT/repo"
  plain="$(printf '{"model":{"display_name":"Opus"},"workspace":{"current_dir":"%s"}}' "$TEST_ROOT/repo" |
    "$SCRIPTS/agent_usage_bar.sh" | sed $'s/\033\\[[0-9;]*m//g')"
  [ "$plain" = "[Opus] topic" ] || fail "the agent's branch is not shown: $plain"
}

# An installed program no listed name runs gets its row too, as on the board.
test_an_installed_program_gets_a_row() {
  local output
  tmux new-session -d -s dev-agents -x 200 -y 50 'sleep 600'
  mkdir -p "$HOME/.gemini/antigravity-cli"
  printf '#!/usr/bin/env bash\nexit 0\n' > "$TEST_ROOT/bin/agy"
  chmod +x "$TEST_ROOT/bin/agy"
  tmux set-option -g @devws_limits_antigravity "3 40 1800000000"
  output="$(DEVWS_OFFERED_PROGRAMS="antigravity" DEVWS_AGENTS="codex" "$SCRIPTS/header_agents.sh" | plain)"
  [ "$output" = "$(printf '%s\n' \
    '            5h               wk' \
    'codex       ▓▓▓▓░░░░░░  37%  ░░░░░░░░░░   0%' \
    'antigravity ░░░░░░░░░░   3%  ▓▓▓▓░░░░░░  40%')" ] || fail "no row for an installed program: $output"
  rm "$TEST_ROOT/bin/agy"
  tmux kill-server
}

# The header has three rows: a title, then two agents at a time; the wheel
# over them (the devws-agents range) scrolls the others into view, and the
# title says which show.
test_more_than_two_agents_scroll() {
  local output agents="claude codex work_a work_b"
  tmux new-session -d -s dev-agents -x 200 -y 50 'sleep 600'
  tmux set-option -g @devws_limits_claude "37 12 1800000000"
  tmux set-option -g @devws_limits_work_a "5 6"
  tmux set-option -g @devws_limits_work_b "70 90"
  export DEVWS_AGENT_work_a="claude ~/.claude" DEVWS_AGENT_work_b="claude ~/.claude"
  output="$(DEVWS_AGENTS="$agents" "$SCRIPTS/header_agents.sh" | plain)"
  [ "$output" = "$(printf '%s\n' \
    '       5h               wk               ↕ 1–2/4' \
    'claude ▓▓▓▓░░░░░░  37%  ▓░░░░░░░░░  12%' \
    'codex  ▓▓▓▓░░░░░░  37%  ░░░░░░░░░░   0%')" ] || fail "unexpected first page: $output"
  shows "$("$SCRIPTS/header_agents.sh" | head -n 1)" '^#\[range=user|devws-agents\]' ||
    fail "the rows are not the wheel's range"

  # The wheel moves one agent at a time, kept within the list; the column is
  # drawn again at once in the ticker's state folder.
  # Run by tmux, it reads the registry from .env, as the ticker does.
  local env_file="$TEST_ROOT/scroll.env"
  printf 'DEVWS_AGENTS="%s"\nDEVWS_AGENT_work_a="claude ~/.claude"\nDEVWS_AGENT_work_b="claude ~/.claude"\n' "$agents" > "$env_file"
  for _ in 1 2 3 4; do DEVWS_ENV_FILE="$env_file" "$SCRIPTS/header_agents.sh" --scroll down; done
  [ "$(tmux show-option -gqv @devws_agents_offset)" = 2 ] || fail "scrolling went past the last agents"
  output="$(plain < "$TEST_ROOT/devws-header-$(id -u)/agents")"
  [ "$output" = "$(printf '%s\n' \
    '       5h               wk               ↕ 3–4/4' \
    'work_a ▓░░░░░░░░░   5%  ▓░░░░░░░░░   6%' \
    'work_b ▓▓▓▓▓▓▓░░░  70%  ▓▓▓▓▓▓▓▓▓░  90%')" ] || fail "the scrolled column was not drawn: $output"
  DEVWS_ENV_FILE="$env_file" "$SCRIPTS/header_agents.sh" --scroll up
  [ "$(tmux show-option -gqv @devws_agents_offset)" = 1 ] || fail "scrolling up did not go back one"
  ! "$SCRIPTS/header_agents.sh" --scroll sideways 2>/dev/null || fail "an unknown direction was accepted"
  unset DEVWS_AGENT_work_a DEVWS_AGENT_work_b
  tmux kill-server
}

# One column for every agent: a row each with its limits used and its month's
# cost, then the month's total.
test_one_column_for_the_agents() {
  local output costs="$TEST_ROOT/costs"
  DEVWS_TOKENS_NOW="$NOW" DEVWS_AGENTS="claude codex" "$SCRIPTS/header_tokens.sh" costs > "$costs"
  output="$(DEVWS_AGENTS="claude codex" "$SCRIPTS/header_agents.sh" "$costs" | plain)"
  [ "$output" = "$(printf '%s\n' \
    '       5h               wk               month $49+' \
    'claude ▓▓▓▓░░░░░░  37%  ▓░░░░░░░░░  12%  $45+' \
    'codex  ▓▓▓▓░░░░░░  37%  ░░░░░░░░░░   0%  $4.20')" ] || fail "unexpected agent column: $output"

  # Without costs worked out yet, only the limits.
  output="$(DEVWS_AGENTS="codex" "$SCRIPTS/header_agents.sh" | plain)"
  [ "$output" = "$(printf '%s\n' '      5h               wk' 'codex ▓▓▓▓░░░░░░  37%  ░░░░░░░░░░   0%')" ] ||
    fail "unexpected column without costs: $output"

  tmux set-option -gu @devws_limits_claude
  output="$(DEVWS_AGENTS="claude" "$SCRIPTS/header_agents.sh" | plain)"
  [ "$output" = "$(printf '%s\n' '       5h               wk' 'claude ░░░░░░░░░░    —  ░░░░░░░░░░    —')" ] ||
    fail "an unknown limit is not empty: $output"

  # A row for each listed account with its own limits, names aligned to the
  # longest; a name that is not registered has no row.
  tmux set-option -g @devws_limits_claude "37 12 1800000000"
  tmux set-option -g @devws_limits_company_work "80 50"
  output="$(DEVWS_AGENTS="claude company_work ghost" DEVWS_AGENT_company_work="claude ~/.claude-work" \
    "$SCRIPTS/header_agents.sh" | plain)"
  [ "$output" = "$(printf '%s\n' \
    '             5h               wk' \
    'claude       ▓▓▓▓░░░░░░  37%  ▓░░░░░░░░░  12%' \
    'company_work ▓▓▓▓▓▓▓▓░░  80%  ▓▓▓▓▓░░░░░  50%')" ] || fail "unexpected rows per account: $output"

  # No agent to show (none listed, or their folders gone): no made-up rows, a
  # pointer to where agents are registered.
  local hint
  hint="$(printf '%s\n' 'no agents registered' '☰ Menu › Agent › Register')"
  output="$(DEVWS_AGENTS="" "$SCRIPTS/header_agents.sh" "$costs" | plain)"
  [ "$output" = "$hint" ] || fail "no agents shows: $output"
  output="$(HOME="$TEST_ROOT/empty" DEVWS_AGENTS="claude codex" "$SCRIPTS/header_agents.sh" "$costs" | plain)"
  [ "$output" = "$hint" ] || fail "agents without their folders show: $output"

  # With ai-memory installed, the last row ends with its service's state:
  # green while /healthz answers (the stub curl answers while a weather file
  # is there), red when not.
  local memory_stub="$TEST_ROOT/bin/ai-memory-stub" weather="$TEST_ROOT/stubs/weather"
  printf '#!/usr/bin/env bash\nexit 0\n' > "$memory_stub"
  chmod +x "$memory_stub"
  printf 'ok\n' > "$weather.memory" && [ -f "$weather" ] && cp "$weather" "$weather.saved"
  cp "$weather.memory" "$weather"
  output="$(DEVWS_AI_MEMORY="$memory_stub" DEVWS_AGENTS="codex" "$SCRIPTS/header_agents.sh")"
  shows "$output" ' #\[fg=green\]●' || fail "no green memory dot: $output"
  # Unlabelled: the label pushed the header's clock out at common widths.
  case "$output" in *mem*) fail "the memory dot still has its label: $output" ;; esac
  rm -f "$weather"
  output="$(DEVWS_AI_MEMORY="$memory_stub" DEVWS_AGENTS="codex" "$SCRIPTS/header_agents.sh")"
  shows "$output" ' #\[fg=red\]●' || fail "no red memory dot: $output"
  [ ! -f "$weather.saved" ] || mv "$weather.saved" "$weather"
  rm -f "$weather.memory"
  tmux kill-server
}

# ---------------------------------------------------------------- system

# The macOS sources, with fixed numbers: 4 CPUs at 80% in total, 8 GiB of
# memory, a disk 75% full and a battery at 71%.
stub_system() {
  local stubs="$TEST_ROOT/system-bin"
  mkdir -p "$stubs"
  printf '#!/usr/bin/env bash\nprintf "50.0\\n30.0\\n"\n' > "$stubs/ps"
  cat > "$stubs/sysctl" <<'STUB'
#!/usr/bin/env bash
case "$2" in
  hw.ncpu) echo 4 ;;
  hw.memsize) echo 8589934592 ;;
  vm.loadavg) echo '{ 4.42 4.22 7.38 }' ;;
esac
STUB
  cat > "$stubs/vm_stat" <<'STUB'
#!/usr/bin/env bash
cat <<'OUT'
Mach Virtual Memory Statistics: (page size of 16384 bytes)
Pages free:                                     4200.
Pages active:                                  67230.
Pages wired down:                             185502.
Pages occupied by compressor:                 164919.
OUT
STUB
  cat > "$stubs/df" <<'STUB'
#!/usr/bin/env bash
printf 'Filesystem 1024-blocks Used Available Capacity Mounted\n/dev/disk3s1 1000 700 250 74%% /\n'
STUB
  cat > "$stubs/pmset" <<STUB
#!/usr/bin/env bash
[ -f "$TEST_ROOT/stubs/no-battery" ] && { echo "Now drawing from 'AC Power'"; exit 0; }
printf "Now drawing from 'Battery Power'\n -InternalBattery-0 (id=1)\t71%%; discharging; 4:34 remaining present: true\n"
STUB
  chmod +x "$stubs/"*
  printf '%s' "$stubs"
}

test_system_usage() {
  local stubs output history="$TEST_ROOT/cpu.history"
  stubs="$(stub_system)"
  # macOS has no /proc: its own tools are the sources.
  export DEVWS_PROC="$TEST_ROOT/no-proc"
  PATH="$stubs:$PATH" "$SCRIPTS/header_system.sh" "$history" >/dev/null
  PATH="$stubs:$PATH" "$SCRIPTS/header_system.sh" "$history" >/dev/null
  output="$(PATH="$stubs:$PATH" "$SCRIPTS/header_system.sh" "$history" | plain)"
  [ "$output" = $'CPU ▓▓░░░░░░░░  20%  ▂▂▂\nMEM ▓▓▓▓▓▓▓▓░░  79%  6.4/8.0G\nDSK ▓▓▓▓▓▓▓▓░░  75%  BAT 71%  LOAD 4.42' ] ||
    fail "unexpected system rows: $output"

  touch "$TEST_ROOT/stubs/no-battery"
  output="$(PATH="$stubs:$PATH" "$SCRIPTS/header_system.sh" "$history")"
  ! shows "$output" BAT || fail "a machine without a battery shows one: $output"
  rm "$TEST_ROOT/stubs/no-battery"

  for sample in 1 2 3 4 5 6 7 8 9 10 11 12; do
    PATH="$stubs:$PATH" "$SCRIPTS/header_system.sh" "$history" >/dev/null
  done
  [ "$(wc -w < "$history" | tr -d ' ')" -eq 12 ] || fail "the CPU history keeps more than 12 samples"
  unset DEVWS_PROC
}

# Linux: /proc and /sys, with fixed numbers. Between two samples of
# /proc/stat 25 of 100 ticks were busy (iowait counts as idle); 16 GiB of
# memory with 4 available; a battery at 64%; a pt_BR locale, which must not
# turn the decimal point into a comma.
test_system_usage_on_linux() {
  local root="$TEST_ROOT/linux" output history="$TEST_ROOT/linux-cpu.history"
  mkdir -p "$root/proc" "$root/sys/class/power_supply/BAT0" "$root/bin"
  printf 'cpu  100 0 100 700 100 0 0 0 0 0\ncpu0 1 1 1 1 1 0 0 0 0 0\n' > "$root/proc/stat"
  printf 'MemTotal:       16777216 kB\nMemFree:         1000000 kB\nMemAvailable:    4194304 kB\n' > "$root/proc/meminfo"
  printf '0.52 0.61 0.70 1/300 4242\n' > "$root/proc/loadavg"
  printf '64\n' > "$root/sys/class/power_supply/BAT0/capacity"
  printf '#!/usr/bin/env bash\nprintf "Filesystem 1K-blocks Used Available Use%%%% Mounted\\n/dev/nvme0n1p2 1000 700 250 74%%%% /\\n"\n' > "$root/bin/df"
  chmod +x "$root/bin/df"
  local run=(env DEVWS_PROC="$root/proc" DEVWS_SYS="$root/sys" LC_ALL=pt_BR.UTF-8 PATH="$root/bin:$PATH" "$SCRIPTS/header_system.sh" "$history")
  "${run[@]}" >/dev/null 2>&1
  printf 'cpu  120 0 105 770 105 0 0 0 0 0\ncpu0 1 1 1 1 1 0 0 0 0 0\n' > "$root/proc/stat"
  output="$("${run[@]}" 2>&1 | plain)"
  [ "$output" = $'CPU ▓▓▓░░░░░░░  25%  ▂▂\nMEM ▓▓▓▓▓▓▓▓░░  75%  12.0/16.0G\nDSK ▓▓▓▓▓▓▓▓░░  75%  BAT 64%  LOAD 0.52' ] ||
    fail "unexpected Linux system rows: $output"
}

# ---------------------------------------------------------------- network

# The macOS sources: en0 on Wi-Fi at -60 dBm on 5 GHz, its byte counters in a
# file, a 7 ms ping; offline when the stub route has no default.
stub_network() {
  local stubs="$TEST_ROOT/network-bin"
  mkdir -p "$stubs"
  cat > "$stubs/route" <<STUB
#!/usr/bin/env bash
[ -f "$TEST_ROOT/stubs/offline" ] || printf '   route to: default\n  interface: en0\n'
STUB
  cat > "$stubs/netstat" <<STUB
#!/usr/bin/env bash
printf 'Name Mtu Network Address Ipkts Ierrs Ibytes Opkts Oerrs Obytes Coll\n'
printf 'en0 1500 <Link#11> ea:96 100 0 %s 50 0 %s 0\n' \$(cat "$TEST_ROOT/stubs/counters")
STUB
  # CoreWLAN, asked through osascript: the signal and the band (2 is 5 GHz),
  # from stubs/corewlan; with none, it fails, as without Wi-Fi.
  cat > "$stubs/osascript" <<STUB
#!/usr/bin/env bash
[ -f "$TEST_ROOT/stubs/corewlan" ] || exit 1
cat "$TEST_ROOT/stubs/corewlan"
STUB
  cat > "$stubs/system_profiler" <<STUB
#!/usr/bin/env bash
touch "$TEST_ROOT/stubs/system_profiler.called"
cat <<'OUT'
      Interfaces:
        en0:
          Current Network Information:
            <redacted>:
              PHY Mode: 802.11ac
              Channel: 153 (5GHz, 80MHz)
              Signal / Noise: -60 dBm / -93 dBm
          Other Local Wi-Fi Networks:
              Signal / Noise: -80 dBm / -93 dBm
OUT
STUB
  printf '#!/usr/bin/env bash\necho 192.168.1.17\n' > "$stubs/ipconfig"
  printf '#!/usr/bin/env bash\necho "64 bytes from 1.1.1.1: icmp_seq=0 ttl=57 time=6.838 ms"\n' > "$stubs/ping"
  chmod +x "$stubs/"*
  printf '%s' "$stubs"
}

test_network() {
  local stubs state="$TEST_ROOT/network-state" output start
  stubs="$(stub_network)"
  mkdir -p "$state"
  start="$(date +%s)"
  printf '1000000 500000\n' > "$TEST_ROOT/stubs/counters"
  output="$(PATH="$stubs:$PATH" DEVWS_NETWORK_NOW="$start" "$SCRIPTS/header_network.sh" "$state")"
  [ "$output" = $'↓ —  ↑ —\nWi-Fi ▂▄▆_ -60 dBm · 5 GHz\n192.168.1.17 · ping 7 ms' ] ||
    fail "unexpected first network rows: $output"

  # 25 MB in and 1.2 MB out over 10 s.
  printf '26000000 1700000\n' > "$TEST_ROOT/stubs/counters"
  output="$(PATH="$stubs:$PATH" DEVWS_NETWORK_NOW=$((start + 10)) "$SCRIPTS/header_network.sh" "$state")"
  [ "$(sed -n 1p <<< "$output")" = '↓ 2.5 MB/s  ↑ 120 kB/s' ] || fail "unexpected speeds: $output"

  touch "$TEST_ROOT/stubs/offline"
  output="$(PATH="$stubs:$PATH" "$SCRIPTS/header_network.sh" "$state" | plain)"
  [ "$(sed -n 1p <<< "$output")" = offline ] || fail "being offline is not shown: $output"
  rm "$TEST_ROOT/stubs/offline"
}

# The Wi-Fi row comes from CoreWLAN, a fifth of a second; system_profiler,
# which takes seconds, only answers when CoreWLAN can't.
test_the_wifi_row_asks_corewlan_first() {
  local stubs state="$TEST_ROOT/wifi-state" output
  stubs="$(stub_network)"
  printf '1000000 500000\n' > "$TEST_ROOT/stubs/counters"
  printf -- '-60 2\n' > "$TEST_ROOT/stubs/corewlan"
  rm -rf "$state" "$TEST_ROOT/stubs/system_profiler.called"
  mkdir -p "$state"
  output="$(PATH="$stubs:$PATH" "$SCRIPTS/header_network.sh" "$state" | sed -n 2p)"
  [ "$output" = 'Wi-Fi ▂▄▆_ -60 dBm · 5 GHz' ] || fail "unexpected Wi-Fi row from CoreWLAN: $output"
  [ ! -e "$TEST_ROOT/stubs/system_profiler.called" ] || fail "system_profiler ran though CoreWLAN answered"

  rm -rf "$state" "$TEST_ROOT/stubs/corewlan"
  mkdir -p "$state"
  output="$(PATH="$stubs:$PATH" "$SCRIPTS/header_network.sh" "$state" | sed -n 2p)"
  [ "$output" = 'Wi-Fi ▂▄▆_ -60 dBm · 5 GHz' ] || fail "unexpected Wi-Fi row from system_profiler: $output"
  [ -e "$TEST_ROOT/stubs/system_profiler.called" ] || fail "system_profiler was not asked when CoreWLAN could not answer"
}

# ---------------------------------------------------------------- weather

test_weather() {
  local output
  printf '+21°C|Partly cloudy|São Paulo, Brazil|70%%|↙12km/h\n' > "$TEST_ROOT/stubs/weather"
  output="$(DEVWS_WEATHER_LOCATION="" "$SCRIPTS/header_weather.sh")"
  [ "$output" = $'+21°C  Partly cloudy\nSão Paulo\nhumidity 70% · wind ↙12km/h' ] ||
    fail "unexpected weather: $output"
  grep -q '^https://wttr.in/?format=' "$TEST_ROOT/stubs/curl.args" || fail "the weather is not located by IP"

  DEVWS_WEATHER_LOCATION="Lisbon" "$SCRIPTS/header_weather.sh" >/dev/null
  grep -q '^https://wttr.in/Lisbon?format=' "$TEST_ROOT/stubs/curl.args" || fail "the location setting is ignored"

  printf 'Unknown location; please try ~-23.5,-46.6\n' > "$TEST_ROOT/stubs/weather"
  output="$("$SCRIPTS/header_weather.sh")" || fail "an unknown location failed"
  [ -z "$output" ] || fail "an unknown location printed: $output"

  # Located by IP, wttr.in may name the place by its coordinates: the name of
  # the area there comes from its JSON format instead, or no name at all.
  printf '+28°C|Light rain shower|-22.830500,-43.219200|68%%|↖4km/h\n' > "$TEST_ROOT/stubs/weather"
  printf '{"nearest_area":[{"areaName":[{"value":"Bom Successo"}],"region":[{"value":"Rio de Janeiro"}]}]}\n' \
    > "$TEST_ROOT/stubs/weather.json"
  output="$("$SCRIPTS/header_weather.sh")"
  [ "$output" = $'+28°C  Light rain shower\nBom Successo\nhumidity 68% · wind ↖4km/h' ] ||
    fail "a place given by coordinates is not named: $output"
  grep -q '^https://wttr.in/-22.830500,-43.219200?format=j1' "$TEST_ROOT/stubs/curl.json.args" ||
    fail "the area is not looked up at the coordinates"
  rm "$TEST_ROOT/stubs/weather.json"
  output="$("$SCRIPTS/header_weather.sh")"
  [ "$output" = $'+28°C  Light rain shower\n\nhumidity 68% · wind ↖4km/h' ] ||
    fail "coordinates are shown when the area has no name: $output"

  rm "$TEST_ROOT/stubs/weather"
  output="$("$SCRIPTS/header_weather.sh")" || fail "being offline failed"
  [ -z "$output" ] || fail "being offline printed: $output"
}

# ---------------------------------------------------------------- layout

# Rows as the ticker passes them: the system, the agents, the network, the
# weather.
layout_rows() {
  printf '%s\n' \
    'CPU #[fg=green]▓▓▓#[fg=default]░░░░░░░  27%' 'MEM ▓▓▓▓▓▓▓▓░░  80%' 'DSK ▓▓▓▓▓▓▓▓▓▓  98%' \
    '#[bold]claude #[nobold] 5h ▓▓▓▓░░░░░░  42%  wk ▓▓▓▓▓▓░░░░  63%  $552' \
    'codex   5h ░░░░░░░░░░   2%  wk ░░░░░░░░░░   1%  $36' '#[dim]month $588 at API prices#[nodim]' \
    '↓ 2.4 MB/s  ↑ 120 kB/s' 'Wi-Fi ▂▄▆_ -60 dBm · 5 GHz' '192.168.1.17 · ping 7 ms' \
    '+18°C  Light rain' 'Curitiba' 'humidity 94%'
}

test_the_layout_spreads_the_groups() {
  local width output line
  for width in 238 160 120 100 60; do
    output="$(layout_rows | "$SCRIPTS/header_layout.sh" "$width" 4 | plain)"
    [ "$(wc -l <<< "$output" | tr -d ' ')" -eq 3 ] || fail "the layout at $width is not three rows"
    while IFS= read -r line; do
      [ "${#line}" -eq "$width" ] || fail "a row at $width is ${#line} wide: '$line'"
      [ "$(grep -o '│' <<< "$line" | wc -l | tr -d ' ')" -eq 3 ] ||
        fail "a row at $width does not separate four groups: '$line'"
    done <<< "$output"
  done

  output="$(layout_rows | "$SCRIPTS/header_layout.sh" 238 4 | plain)"
  line="$(sed -n 1p <<< "$output")"
  case "$line" in
    " CPU ▓▓▓░░░░░░░  27%"*"│"*"claude  5h ▓▓▓▓░░░░░░  42%  wk ▓▓▓▓▓▓░░░░  63%  \$552"*"│"*"↓ 2.4 MB/s  ↑ 120 kB/s"*"│"*"+18°C  Light rain"*) ;;
    *) fail "unexpected first row: $line" ;;
  esac
  ! shows "$output" 'SYSTEM\|AGENTS\|WEATHER' || fail "the groups still have labels"
  # Spread across the width: the room left over shared between the gaps, so a
  # wide screen gets wide gaps and the last group ends at the edge.
  shows "$line" '27%  \{10,\}│  \{10,\}claude' || fail "the groups are not spread: $line"
  shows "$line" 'Light rain $' || fail "the last group does not end at the edge: $line"
  # Narrow, the gaps keep their two spaces and the widest groups give way first.
  output="$(layout_rows | "$SCRIPTS/header_layout.sh" 100 4 | plain)"
  shows "$(sed -n 1p <<< "$output")" '[^ ]  │  [^ ]' || fail "a narrow header lost its two-space gaps: $output"
  shows "$output" 'Curitiba' || fail "a narrow header cut a short group"
}

# "##" is how a row shows a "#" (the job group's build logs are full of
# them): one column, and never the start of a style, even before "[".
test_the_layout_counts_a_doubled_hash_as_one_column() {
  local output line rendered
  output="$(printf '%s\n' 'CPU' 'MEM' 'DSK' '##7 [dev 4/9] RUN composer' '##[fg=red] literal' 'x' |
    "$SCRIPTS/header_layout.sh" 60 2)"
  while IFS= read -r line; do
    # As tmux draws it: "##" a "#", other #[…] styles nothing.
    rendered="$(sed 's/##/\x01/g; s/#\[[^]]*\]//g' <<< "$line" | tr '\001' '#')"
    [ "${#rendered}" -eq 60 ] || fail "a row with ## is ${#rendered} wide: '$rendered'"
  done <<< "$output"
  shows "$output" '##\[fg=red\] literal' || fail "##[ was read as a style: $output"
}

# The job group spans the last two groups' room — theirs and the │ between —
# so the groups before it stay exactly where they were.
test_the_job_group_spans_the_last_two_groups() {
  local width plain_rows spanned_rows row before after line
  for width in 238 160 120; do
    plain_rows="$(layout_rows | "$SCRIPTS/header_layout.sh" "$width" 4 | plain)"
    spanned_rows="$({ layout_rows; printf '%s\n' '⏵ phi-planner → feat/x 0:42' '  #7 RUN composer install' '  Installing laravel'; } |
      "$SCRIPTS/header_layout.sh" "$width" 4 --span-last-two | plain)"
    for row in 1 2 3; do
      line="$(sed -n "${row}p" <<< "$spanned_rows")"
      [ "${#line}" -eq "$width" ] || fail "a spanned row at $width is ${#line} wide: '$line'"
      # Up to the second │, the same as without the job group.
      before="$(sed -n "${row}p" <<< "$plain_rows" | awk -F '│' '{ print $1 "│" $2 "│" }')"
      after="$(awk -F '│' '{ print $1 "│" $2 "│" }' <<< "$line")"
      [ "$before" = "$after" ] || fail "the groups before the job group moved at $width: '$after' was '$before'"
      [ "$(grep -o '│' <<< "$line" | wc -l | tr -d ' ')" -eq 2 ] ||
        fail "the job group is not one span at $width: '$line'"
    done
    shows "$(sed -n 1p <<< "$spanned_rows")" '│  *⏵ phi-planner → feat/x 0:42' ||
      fail "the job group does not start where the third group did: $spanned_rows"
  done
}

# The clock: HH:MM three rows tall, a digit three columns wide.
test_the_clock() {
  local output
  output="$(DEVWS_CLOCK_TIME=12:34 "$SCRIPTS/header_clock.sh")"
  [ "$output" = "$(printf '%s\n' \
    '▀█  ▀▀█ ▄ ▀▀█ █ █' \
    ' █  █▀▀ ▄ ▀▀█ ▀▀█' \
    '▀▀▀ ▀▀▀   ▀▀▀   ▀')" ] || fail "unexpected clock: $output"
  output="$(DEVWS_CLOCK_TIME=05:67 "$SCRIPTS/header_clock.sh")"
  [ "$(wc -l <<< "$output" | tr -d ' ')" -eq 3 ] || fail "the clock is not three rows"
  [ -z "$("$SCRIPTS/header_clock.sh" | tr -d ' ▀▄█\n')" ] || fail "the clock draws more than blocks"
}

# The clock goes first, and is left out when the groups would be cut for it.
test_the_layout_leaves_out_the_clock_when_narrow() {
  local output clock
  clock="$(DEVWS_CLOCK_TIME=12:34 "$SCRIPTS/header_clock.sh")"
  output="$({ printf '%s\n' "$clock"; layout_rows; } | "$SCRIPTS/header_layout.sh" 238 5 --optional-first | plain)"
  shows "$(sed -n 1p <<< "$output")" '^ ▀█  ▀▀█ ▄ ▀▀█ █ █ *│ *CPU' || fail "the clock is not first: $output"
  [ "$(sed -n 1p <<< "$output" | grep -o '│' | wc -l | tr -d ' ')" -eq 4 ] || fail "the clock is not a group of its own"
  output="$({ printf '%s\n' "$clock"; layout_rows; } | "$SCRIPTS/header_layout.sh" 100 5 --optional-first | plain)"
  ! shows "$output" '▀▀█' || fail "a narrow header kept the clock: $output"
  [ "$(sed -n 1p <<< "$output")" = "$(layout_rows | "$SCRIPTS/header_layout.sh" 100 4 | plain | sed -n 1p)" ] ||
    fail "without the clock the groups are not laid out as before: $output"
}

# ---------------------------------------------------------------- tmux

option() {
  tmux show-option -gqv "$1"
}

session_option() {
  tmux show-option -qv -t "=$1:" "$2"
}

ticker_pid() {
  option @devws_header_ticker
}

ticker_replaced() {
  [ -n "$(ticker_pid)" ] && [ "$(ticker_pid)" != "$1" ]
}

process_gone() {
  ! kill -0 "$1" 2>/dev/null
}

# The header as a real client draws it: the client runs in a pane of a second
# server, whose capture shows the client's screen.
client_header() {
  local screen
  screen="$("$REAL_TMUX" -L "$CLIENT_SOCKET" capture-pane -p -t client)"
  sed -n 1,5p <<< "$screen"
}

header_shows() {
  shows "$(client_header)" "$1"
}

# A row of the clock as it reads now.
header_clock_row() {
  "$SCRIPTS/header_clock.sh" | sed -n "$1p"
}

header_row_shows() {
  shows "$(client_header | sed -n "$1p")" "$2"
}

test_a_client_shows_the_header() {
  printf '+25°C|Sunny|Porto, Portugal|60%%|↑8km/h\n' > "$TEST_ROOT/stubs/weather"
  tmux new-session -d -s dev-work -x 200 -y 50 'sleep 600'
  # tmux.conf's status settings and the colors and widgets they use.
  grep -E '^(color_[a-z_]+=|wg_[a-z0-9_]+=|set -g (status|status-[a-z]+|status-format\[[0-9]\]|@devws_[a-z_]+) )' \
    "$ROOT/config/tmux/tmux.conf" > "$TEST_ROOT/status.conf"
  tmux source-file "$TEST_ROOT/status.conf"
  [ "$(option status)" = 5 ] || fail "the header is not five lines"
  tmux set-option -g @devws_limits_claude "40 10"
  tmux set-option -t dev-work @devws_agent_state working
  # A copy: the conversation stays readable while Codex's folder is away.
  cp "$CODEX_LOG" "$TEST_ROOT/transcript.jsonl"
  tmux set-option -t dev-work @devws_agent_transcript "$TEST_ROOT/transcript.jsonl"
  "$REAL_TMUX" -L "$CLIENT_SOCKET" -f /dev/null new-session -d -s client -x 200 -y 50 \
    "TMUX= $REAL_TMUX -L $SOCKET attach -t dev-work"
  # Without Codex's folder its row goes, so the agent group is short a row:
  # the groups after it must stay in their columns.
  mv "$HOME/.codex" "$HOME/.codex.away"
  "$SCRIPTS/header_ticker.sh" --start

  wait_until header_row_shows 3 'CPU ▓' || fail "the client shows no system: $(client_header)"
  wait_until header_row_shows 3 "^ *$(header_clock_row 1)  *│ *CPU" ||
    fail "the client shows no clock before the system: $(client_header)"
  wait_until header_row_shows 3 '│ *5h  *wk  *month .*│ *\(↓\|offline\).*│ *+25°C  Sunny' ||
    fail "the client shows no agent columns or weather: $(client_header)"
  wait_until header_row_shows 4 'claude ▓▓▓▓░░░░░░  40%  ▓░░░░░░░░░  10%' ||
    fail "the client shows no Claude limits: $(client_header)"
  # A job (job.sh) takes the network's and weather's place while it shows, and
  # tmux's own line sums the jobs up.
  local job_id
  job_id="$("$SCRIPTS/job.sh" note 'Deploy failed' --error)"
  wait_until header_row_shows 3 '│ *✗ Deploy failed' || fail "the job group is not shown: $(client_header)"
  ! header_row_shows 3 '+25°C' || fail "the weather stayed beside the job group: $(client_header)"
  wait_until header_row_shows 1 '✗ 1 failed' || fail "tmux's line has no job summary: $(client_header)"
  # Seen, it goes, and the network and weather are back.
  : > "$HOME/.devws-state/jobs/$job_id/seen"
  wait_until header_row_shows 3 '│ *+25°C  Sunny' || fail "the weather did not come back: $(client_header)"
  ! header_row_shows 1 'failed' || fail "the summary stayed: $(client_header)"
  # tmux's own line, then a blank line before the groups.
  header_row_shows 1 'dev-work' || fail "tmux's own line moved: $(client_header)"
  [ -z "$(client_header | sed -n 2p | tr -d ' ')" ] || fail "no blank line under tmux's own line: $(client_header)"
  wait_until header_row_shows 4 '│ *claude ▓.*│' || fail "the agent group's rows moved: $(client_header)"
  wait_until header_row_shows 1 'conv 351k · ctx 20%' ||
    fail "the client shows no conversation: $(client_header)"
  header_shows '█' || fail "the client shows no ghost: $(client_header)"
  shows "$(option @devws_header_row_1)" 'CPU' || fail "no global rows stand in for new sessions"
  # The ghost moves 10 times a second: frames a few tenths apart differ.
  local before
  before="$(session_option dev-work @devws_ghost_2)$(session_option dev-work @devws_ghost_3)"
  ghost_moved() {
    [ "$(session_option dev-work @devws_ghost_2)$(session_option dev-work @devws_ghost_3)" != "$before" ]
  }
  wait_until ghost_moved || fail "the ghost does not move"
  shows "$(session_option dev-work @devws_ghost_2)" 'colour214' || fail "the working ghost is not amber"

  # One ghost for all the agents: another workspace's agent needs you, so every
  # ghost waits; once it is done the working one wins; with every agent idle it sleeps.
  ghost_colored() {
    shows "$(session_option dev-work @devws_ghost_2)$(session_option dev-work @devws_ghost_3)" "$1"
  }
  tmux new-session -d -s dev-other -x 200 -y 50 'sleep 600'
  tmux set-option -t dev-other @devws_agent_state waiting
  wait_until ghost_colored "$(option @devws_color_warn)" ||
    fail "another agent waiting does not make the ghost wait: $(session_option dev-work @devws_ghost_2)"
  tmux set-option -t dev-other @devws_agent_state done
  wait_until ghost_colored 'colour214' || fail "a working agent does not outrank a done one"
  tmux set-option -t dev-work -u @devws_agent_state
  wait_until ghost_colored "$(option @devws_color_ok)" || fail "a done agent does not show when none works"
  tmux set-option -t dev-other -u @devws_agent_state
  wait_until ghost_colored "$(option @devws_color_dim)" || fail "the ghost does not sleep with every agent idle"
  tmux kill-session -t dev-other

  local first
  first="$(ticker_pid)"
  "$SCRIPTS/header_ticker.sh" --start
  wait_until ticker_replaced "$first" || fail "a restart kept the old ticker"
  wait_until process_gone "$first" || fail "the old ticker still runs"

  local second
  second="$(ticker_pid)"
  mv "$HOME/.codex.away" "$HOME/.codex"
  "$REAL_TMUX" -L "$CLIENT_SOCKET" kill-server
  tmux kill-server
  wait_until process_gone "$second" || fail "the ticker outlived the tmux server"
}

own_row() {
  session_option "$1" @devws_header_row_1
}

has_global_rows() {
  [ -n "$(option @devws_header_row_1)" ]
}

has_own_rows() {
  [ -n "$(own_row "$1")" ]
}

has_no_own_rows() {
  [ -z "$(own_row "$1")" ]
}

# One header for every workspace: the rows are laid out once, into the
# global ones, and a workspace has rows of its own only while its client is
# another width. A copy per workspace went stale in every one not looked at.
test_every_workspace_shows_the_one_header() {
  tmux new-session -d -s dev-one -x 200 -y 50 'sleep 600'
  tmux new-session -d -s dev-two -x 200 -y 50 'sleep 600'
  grep -E '^(color_[a-z_]+=|wg_[a-z0-9_]+=|set -g (status|status-[a-z]+|status-format\[[0-9]\]|@devws_[a-z_]+) )' \
    "$ROOT/config/tmux/tmux.conf" > "$TEST_ROOT/status.conf"
  tmux source-file "$TEST_ROOT/status.conf"
  # Rows an older ticker left in a workspace nobody looks at.
  tmux set-option -t dev-two @devws_header_row_1 'stale 09:41'
  "$REAL_TMUX" -L "$CLIENT_SOCKET" -f /dev/null new-session -d -s client -x 200 -y 50 \
    "TMUX= $REAL_TMUX -L $SOCKET attach -t dev-one"
  "$SCRIPTS/header_ticker.sh" --start

  wait_until has_global_rows || fail "no global rows"
  wait_until has_no_own_rows dev-two || fail "a stale copy stayed in a workspace: $(own_row dev-two)"
  [ -z "$(own_row dev-one)" ] || fail "the attached workspace got a copy of its own: $(own_row dev-one)"
  wait_until header_row_shows 3 "$(header_clock_row 1)" || fail "the client does not show the global rows: $(client_header)"

  # A narrower client: its workspace gets rows laid out at its width, which
  # go once it leaves.
  "$REAL_TMUX" -L "$CLIENT_SOCKET-narrow" -f /dev/null new-session -d -s client -x 120 -y 40 \
    "TMUX= $REAL_TMUX -L $SOCKET attach -t dev-two"
  wait_until has_own_rows dev-two || fail "a client of another width has no rows of its own"
  [ -z "$(own_row dev-one)" ] || fail "the first width's workspace got a copy: $(own_row dev-one)"
  "$REAL_TMUX" -L "$CLIENT_SOCKET-narrow" kill-server
  wait_until has_no_own_rows dev-two || fail "its own rows stayed after its client left: $(own_row dev-two)"

  "$REAL_TMUX" -L "$CLIENT_SOCKET" kill-server
  tmux kill-server
}

# SGR mouse report to the client: button;column;row, pressed then released.
click_client() {
  "$REAL_TMUX" -L "$CLIENT_SOCKET" send-keys -t client -l $'\e[<0;'"$1"';'"$2"'M'
  "$REAL_TMUX" -L "$CLIENT_SOCKET" send-keys -t client -l $'\e[<0;'"$1"';'"$2"'m'
}

header_status_is() {
  [ "$(option status)" = "$1" ]
}

ghost_frozen() {
  local before
  before="$(session_option dev-work @devws_ghost_2)"
  sleep 0.5
  [ "$(session_option dev-work @devws_ghost_2)" = "$before" ]
}

# The header hides like a pane: by script, by a click on its rows or on its
# ▾ / ▸, by C-b C-s; hidden, it is tmux's own line and the ticker rests.
redraws() {
  grep -cx "$1" "$TEST_ROOT/redraws.log" 2>/dev/null || true
}

# The ticker looks 20 times a second, but tmux only hears of a change: the
# sleeping ghost moves about twice a second, the rows when their data changes
# (the system's every 5 s, the clock's every minute).
test_the_header_redraws_only_changes() {
  tmux new-session -d -s dev-work -x 200 -y 50 'sleep 600'
  tmux source-file "$TEST_ROOT/status.conf"
  "$REAL_TMUX" -L "$CLIENT_SOCKET" -f /dev/null new-session -d -s client -x 200 -y 50 \
    "TMUX= $REAL_TMUX -L $SOCKET attach -t dev-work"
  "$SCRIPTS/header_ticker.sh" --start
  wait_until header_row_shows 3 'CPU' || fail "the header did not show: $(client_header)"
  sleep 1
  : > "$TEST_ROOT/redraws.log"
  sleep 4
  [ "$(redraws ghost)" -le 12 ] || fail "the sleeping ghost was redrawn $(redraws ghost) times in 4 s"
  [ "$(redraws ghost)" -ge 2 ] || fail "the sleeping ghost stopped moving"
  [ "$(redraws rows)" -le 2 ] || fail "the rows were redrawn $(redraws rows) times in 4 s"
  "$REAL_TMUX" -L "$CLIENT_SOCKET" kill-server
  tmux kill-server
}

# While a devws popup (the menu) is open, every redraw shows the panes behind
# it for an instant: the header holds still, then carries on.
test_the_header_holds_still_under_a_popup() {
  local popup_flag="$TEST_ROOT/devws-popup-$(id -u)"
  tmux new-session -d -s dev-work -x 200 -y 50 'sleep 600'
  tmux source-file "$TEST_ROOT/status.conf"
  tmux set-option -t dev-work @devws_agent_state working
  "$REAL_TMUX" -L "$CLIENT_SOCKET" -f /dev/null new-session -d -s client -x 200 -y 50 \
    "TMUX= $REAL_TMUX -L $SOCKET attach -t dev-work"
  "$SCRIPTS/header_ticker.sh" --start
  wait_until header_row_shows 3 'CPU' || fail "the header did not show: $(client_header)"
  touch "$popup_flag"
  sleep 0.5
  : > "$TEST_ROOT/redraws.log"
  sleep 2
  [ "$(redraws ghost)" -eq 0 ] && [ "$(redraws rows)" -eq 0 ] ||
    fail "the header redrew under a popup: $(redraws ghost) ghost, $(redraws rows) rows"
  rm "$popup_flag"
  sleep 1
  [ "$(redraws ghost)" -gt 0 ] || fail "the ghost did not move again after the popup"
  "$REAL_TMUX" -L "$CLIENT_SOCKET" kill-server
  tmux kill-server
}

# While no client's terminal is focused (iTerm2 behind another app), nothing
# animates: no ghost frames, no spinner turns, so tmux and the terminal rest.
# Focused, the ghost moves with the spinner, at most twice a second: iTerm2
# repaints its window for each change, however small.
test_animations_rest_while_unfocused() {
  local frame
  tmux new-session -d -s dev-work -x 200 -y 50 'sleep 600'
  tmux source-file "$TEST_ROOT/status.conf"
  tmux set-option -g focus-events on
  tmux set-option -t dev-work @devws_agent_state working
  "$REAL_TMUX" -L "$CLIENT_SOCKET" -f /dev/null new-session -d -s client -x 200 -y 50 \
    "TMUX= $REAL_TMUX -L $SOCKET attach -t dev-work"
  "$SCRIPTS/header_ticker.sh" --start
  wait_until header_row_shows 3 'CPU' || fail "the header did not show: $(client_header)"
  sleep 1
  : > "$TEST_ROOT/redraws.log"
  sleep 2
  [ "$(redraws ghost)" -gt 0 ] || fail "the working ghost does not move while focused"
  [ "$(redraws ghost)" -le 5 ] || fail "the ghost was redrawn $(redraws ghost) times in 2 s, over twice a second"

  # The terminal reports it lost the focus.
  "$REAL_TMUX" -L "$CLIENT_SOCKET" send-keys -t client $'\e[O'
  unfocused() { ! tmux list-clients -F '#{client_flags}' | grep -q focused; }
  wait_until unfocused || fail "the client did not lose the focus: $(tmux list-clients -F '#{client_flags}')"
  sleep 1.5
  : > "$TEST_ROOT/redraws.log"
  frame="$(option @devws_agent_frame)"
  sleep 2
  [ "$(redraws ghost)" -eq 0 ] || fail "the ghost moved $(redraws ghost) times with no client focused"
  [ "$(option @devws_agent_frame)" = "$frame" ] || fail "the spinner turned with no client focused"

  "$REAL_TMUX" -L "$CLIENT_SOCKET" send-keys -t client $'\e[I'
  ghost_resumed() { [ "$(redraws ghost)" -gt 0 ]; }
  wait_until ghost_resumed || fail "the ghost did not move again once focused"
  # A sampled glyph can match the old one after a complete spinner cycle.
  spinner_changed() { [ "$(option @devws_agent_frame)" != "$frame" ]; }
  wait_until spinner_changed || fail "the spinner did not turn again once focused"
  "$REAL_TMUX" -L "$CLIENT_SOCKET" kill-server
  tmux kill-server
}

test_the_header_hides() {
  local line marker_column
  tmux new-session -d -s dev-work -x 200 -y 50 'sleep 600'
  tmux source-file "$TEST_ROOT/status.conf"
  sed -n '/^# devws bindings go after the reset/,$p' "$ROOT/config/tmux/tmux.conf" > "$TEST_ROOT/devws.conf"
  tmux source-file "$TEST_ROOT/devws.conf"
  tmux set-option -g mouse on
  tmux set-option -t dev-work @devws_agent_state working
  "$REAL_TMUX" -L "$CLIENT_SOCKET" -f /dev/null new-session -d -s client -x 200 -y 50 \
    "TMUX= $REAL_TMUX -L $SOCKET attach -t dev-work"
  "$SCRIPTS/header_ticker.sh" --start
  wait_until header_row_shows 3 'CPU' || fail "the header did not show: $(client_header)"

  "$SCRIPTS/header_toggle.sh" hide
  header_status_is on && [ "$(option @devws_header_hidden)" = 1 ] || fail "hiding did not leave one line"
  header_row_shows 1 '▸' || fail "a hidden header shows no ▸: $(client_header)"
  wait_until ghost_frozen || fail "the ticker still draws the hidden header"
  "$SCRIPTS/header_toggle.sh" show
  header_status_is 5 && [ -z "$(option @devws_header_hidden)" ] || fail "showing did not bring back five lines"
  ! "$SCRIPTS/header_toggle.sh" sideways 2>/dev/null || fail "an unknown action was accepted"

  # A click on the rows hides them; a click on ▸ brings them back.
  click_client 20 3
  wait_until header_status_is on || fail "clicking the rows did not hide the header"
  line="$(client_header | sed -n 1p)"
  marker_column="${line%%▸*}"
  marker_column=$((${#marker_column} + 1))
  # Apart from the first click, which tmux would otherwise take as a double click.
  sleep 0.6
  click_client "$marker_column" 1
  wait_until header_status_is 5 || fail "clicking ▸ did not bring the header back: $line"
  wait_until header_row_shows 3 'CPU' || fail "the header came back empty: $(client_header)"

  "$REAL_TMUX" -L "$CLIENT_SOCKET" send-keys -t client C-b C-s
  wait_until header_status_is on || fail "C-b C-s did not hide the header"
  "$REAL_TMUX" -L "$CLIENT_SOCKET" send-keys -t client C-b C-s
  wait_until header_status_is 5 || fail "C-b C-s did not bring the header back"

  "$REAL_TMUX" -L "$CLIENT_SOCKET" kill-server
  tmux kill-server
}

test_the_ghost_has_three_rows_of_one_width
test_the_ghost_shows_its_mood
test_the_ghost_cycle
test_the_bar
test_month_costs_per_agent
test_month_costs_per_account
test_codex_limits
test_codex_compressed_logs
test_tokens_of_the_current_conversation
test_claude_limits_come_from_its_status_line
test_usage_bar_shows_what_was_used
test_one_column_for_the_agents
test_an_installed_program_gets_a_row
test_more_than_two_agents_scroll
test_system_usage
test_system_usage_on_linux
test_network
test_the_wifi_row_asks_corewlan_first
test_weather
test_the_layout_spreads_the_groups
test_the_layout_counts_a_doubled_hash_as_one_column
test_the_job_group_spans_the_last_two_groups
test_the_clock
test_the_layout_leaves_out_the_clock_when_narrow
test_a_client_shows_the_header
test_every_workspace_shows_the_one_header
test_the_header_redraws_only_changes
test_the_header_holds_still_under_a_popup
test_animations_rest_while_unfocused
test_the_header_hides

printf 'Header tests passed.\n'
