#!/usr/bin/env bash

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TEST_ROOT="$(mktemp -d "${TMPDIR:-/tmp}/devws-state.XXXXXX")"
TAB="$(printf '\t')"
trap 'rm -rf "$TEST_ROOT"' EXIT

fail() {
  printf 'Workspace state test failed: %s\n' "$*" >&2
  exit 1
}

# The fake tmux answers the read-only queries save_state.sh and restore_state.sh
# make from fixture files, and logs every command it is asked to run. Pane
# fixtures hold one "id|index|role|title|path" row per pane; the shim renders
# whichever of those fields the caller's -F format asks for.
make_fake_bin() {
  local fake_bin="$1"

  mkdir -p "$fake_bin"
  cat > "$fake_bin/tmux" <<'EOF'
#!/usr/bin/env bash
set -u
printf '%s\n' "$*" >> "$TMUX_LOG"

format=""
target=""
previous=""
for argument in "$@"; do
  case "$previous" in
    -F) format="$argument" ;;
    -t) target="$argument" ;;
  esac
  previous="$argument"
done
session="${target%%:*}"

case "${1:-}" in
  list-sessions)
    [[ -s "${FIXTURE_SESSIONS:-/nonexistent}" ]] || exit 1
    [[ -n "$format" ]] && cat "$FIXTURE_SESSIONS"
    exit 0
    ;;
  display-message)
    [[ "$*" == *'#{window_layout}'* ]] && printf '%s\n' "${FIXTURE_LAYOUT:-}"
    exit 0
    ;;
  list-panes)
    file="${FIXTURE_PANES_DIR:-/nonexistent}/${session:-unknown}"
    [[ -r "$file" ]] || exit 0
    # Render exactly the fields the caller's format asks for, in order.
    program=""
    while IFS= read -r token || [[ -n "$token" ]]; do
      case "$token" in
        '#{pane_id}') column='$1' ;;
        '#{pane_index}') column='$2' ;;
        '#{@devws_role}') column='$3' ;;
        '#{pane_title}') column='$4' ;;
        '#{pane_current_path}') column='$5' ;;
        '#{@devws_agent}') column='$6' ;;
        '#{@devws_team}') column='$7' ;;
        *) column="\"$token\"" ;;
      esac
      if [[ -z "$program" ]]; then program="$column"; else program="$program, $column"; fi
    done < <(printf '%s' "$format" | tr '\t' '\n')
    awk -F '|' -v OFS='\t' "{ print $program }" "$file"
    exit 0
    ;;
  split-window)
    printf '%%split-%s\n' "$(cat "$TMUX_LOG" | grep -c '^split-window')"
    exit 0
    ;;
  list-windows)
    [[ -n "${FIXTURE_WINDOWS:-}" ]] && printf '@0||%s\n' $FIXTURE_WINDOWS
    exit 0
    ;;
  has-session)
    [[ " ${FIXTURE_OPEN_SESSIONS:-} " == *" ${target#=} "* ]] && exit 0
    exit 1
    ;;
esac
exit 0
EOF
  cat > "$fake_bin/tmuxinator" <<'EOF'
#!/usr/bin/env bash
set -u
printf '%s\n' "$*" >> "$TMUXINATOR_LOG"
EOF
  chmod +x "$fake_bin/tmux" "$fake_bin/tmuxinator"
}

write_panes() {
  local session="$1"
  shift
  mkdir -p "$TEST_ROOT/panes"
  printf '%s\n' "$@" > "$TEST_ROOT/panes/$session"
}

setup() {
  rm -rf "$TEST_ROOT/home" "$TEST_ROOT/panes"
  mkdir -p "$TEST_ROOT/home/.devws-state" "$TEST_ROOT/home/.tmuxinator"
  cp "$ROOT/config/tmuxinator/save_state.sh" "$ROOT/config/tmuxinator/workspace_panes.sh" \
    "$ROOT/config/tmuxinator/restore_state.sh" "$ROOT/config/tmuxinator/start_server.sh" \
    "$ROOT/config/tmuxinator/agents.sh" \
    "$TEST_ROOT/home/.tmuxinator/"
  cp -R "$ROOT/config/tmuxinator/agents" "$TEST_ROOT/home/.tmuxinator/agents"
  cp "$ROOT/config/tmuxinator/.env" "$TEST_ROOT/home/.tmuxinator/.env"
  : > "$TEST_ROOT/tmux.log"
  : > "$TEST_ROOT/tmuxinator.log"
  FIXTURE_SESSIONS=""
  FIXTURE_LAYOUT=""
  FIXTURE_OPEN_SESSIONS=""
}

run_devws_script() {
  local script="$1"
  shift
  HOME="$TEST_ROOT/home" \
    TMUX_LOG="$TEST_ROOT/tmux.log" TMUXINATOR_LOG="$TEST_ROOT/tmuxinator.log" \
    FIXTURE_SESSIONS="$FIXTURE_SESSIONS" FIXTURE_LAYOUT="$FIXTURE_LAYOUT" \
    FIXTURE_PANES_DIR="$TEST_ROOT/panes" \
    FIXTURE_OPEN_SESSIONS="$FIXTURE_OPEN_SESSIONS" FIXTURE_WINDOWS="${FIXTURE_WINDOWS:-}" \
    PATH="$FAKE_BIN:/usr/bin:/bin" \
    "$TEST_ROOT/home/.tmuxinator/$script" "$@"
}

run_save() { run_devws_script save_state.sh; }
run_restore() {
  run_devws_script restore_state.sh \
    > "$TEST_ROOT/restore.out" 2> "$TEST_ROOT/restore.err"
}

state_file() { printf '%s' "$TEST_ROOT/home/.devws-state/sessions.tsv"; }

# dev-one: picker open, base terminal moved out of the root, one extra terminal.
# dev-two: picker closed, no extras.
two_workspace_fixture() {
  local one="$TEST_ROOT/project-one"
  local two="$TEST_ROOT/project-two"
  mkdir -p "$one/sub" "$two"

  printf 'dev-one\t%s\tclaude\tlvim\ndev-two\t%s\tcodex\tnvim\n' "$one" "$two" \
    > "$TEST_ROOT/sessions"
  write_panes dev-one \
    "%picker-one|1||devws-picker|$one" \
    "%editor-one|2|editor||$one" \
    "%agent-one|3|agent||$one" \
    "%terminal-one|4|terminal||$one/sub" \
    "%extra-one|5|extra||$one"
  write_panes dev-two \
    "%editor-two|1|editor||$two" \
    "%agent-two|2|agent||$two" \
    "%terminal-two|3|terminal||$two"
  FIXTURE_SESSIONS="$TEST_ROOT/sessions"
  FIXTURE_LAYOUT="LAYOUT-ONE"
}

test_save_writes_records() {
  setup
  two_workspace_fixture
  run_save

  [[ "$(sed -n '1p' "$(state_file)")" == "#devws-state${TAB}1" ]] ||
    fail "state file is missing its version header"
  grep -q "^W${TAB}dev-one${TAB}$TEST_ROOT/project-one${TAB}claude${TAB}lvim${TAB}1${TAB}LAYOUT-ONE$" \
    "$(state_file)" || fail "dev-one record is wrong: $(grep '^W' "$(state_file)")"
  grep -q "^W${TAB}dev-two${TAB}$TEST_ROOT/project-two${TAB}codex${TAB}nvim${TAB}0${TAB}" \
    "$(state_file)" || fail "dev-two should be recorded with the picker closed"
  grep -q "^P${TAB}dev-one${TAB}1${TAB}picker${TAB}" "$(state_file)" ||
    fail "the picker pane was not recognised by title"
  grep -q "^P${TAB}dev-one${TAB}4${TAB}terminal${TAB}$TEST_ROOT/project-one/sub$" \
    "$(state_file)" || fail "the base terminal's directory was not recorded"
  grep -q "^P${TAB}dev-one${TAB}5${TAB}extra${TAB}$TEST_ROOT/project-one$" "$(state_file)" ||
    fail "an untitled pane should be recorded as an extra terminal"
  [[ -z "$(find "$TEST_ROOT/home/.devws-state" -name 'sessions.??????')" ]] ||
    fail "a temporary state file was left behind"
}

test_save_adopts_terminal_in_legacy_workspace() {
  setup
  local one="$TEST_ROOT/project-one"
  mkdir -p "$one"
  printf 'dev-one\t%s\tclaude\tlvim\n' "$one" > "$TEST_ROOT/sessions"
  FIXTURE_SESSIONS="$TEST_ROOT/sessions"
  # A workspace from before the terminal pane marked itself: its title has been
  # replaced by the shell, so nothing claims the terminal role.
  write_panes dev-one \
    "%picker-one|1||devws-picker|$one" \
    "%editor-one|2|editor||$one" \
    "%agent-one|3|agent||$one" \
    "%terminal-one|4||user@host:~|$one" \
    "%extra-one|5||user@host:~|$one"
  run_save

  grep -q "^P${TAB}dev-one${TAB}4${TAB}terminal${TAB}" "$(state_file)" ||
    fail "the first unclaimed pane should take the terminal role"
  grep -q "^P${TAB}dev-one${TAB}5${TAB}extra${TAB}" "$(state_file)" ||
    fail "later unclaimed panes should stay extra terminals"
}

test_save_is_idempotent() {
  setup
  two_workspace_fixture
  run_save
  local before
  before="$(cat "$(state_file)")"
  run_save
  [[ "$(cat "$(state_file)")" == "$before" ]] ||
    fail "a second identical save changed the state file"
}

# Close saves before it kills the workspace: once the last one is gone the
# tmux server exits, and a save then would find nothing and keep the old state.
test_save_leaves_out_a_closing_workspace() {
  setup
  two_workspace_fixture
  run_devws_script save_state.sh --closing dev-one

  ! grep -q "dev-one" "$(state_file)" || fail "the closing workspace was saved"
  grep -q "^W${TAB}dev-two${TAB}" "$(state_file)" || fail "the workspace left open was not saved"
}

test_save_leaves_out_every_workspace_a_team_close_closes() {
  setup
  two_workspace_fixture
  run_devws_script save_state.sh --closing dev-one --closing dev-two

  ! grep -q "^W" "$(state_file)" || fail "a closing workspace was saved: $(cat "$(state_file)")"
}

test_closing_the_last_workspace_leaves_nothing_to_restore() {
  setup
  local one="$TEST_ROOT/project-one"
  mkdir -p "$one"
  printf 'dev-one\t%s\tclaude\tlvim\n' "$one" > "$TEST_ROOT/sessions"
  write_panes dev-one "%editor-one|1|editor||$one"
  FIXTURE_SESSIONS="$TEST_ROOT/sessions"
  run_save
  grep -q "^W${TAB}dev-one${TAB}" "$(state_file)" || fail "the open workspace was not saved"

  run_devws_script save_state.sh --closing dev-one
  ! grep -q "^W" "$(state_file)" || fail "a closed last workspace would be restored: $(cat "$(state_file)")"
}

test_save_skips_during_restore() {
  setup
  two_workspace_fixture
  mkdir "$TEST_ROOT/home/.devws-state/restore.lock"
  run_save
  [[ ! -f "$(state_file)" ]] ||
    fail "save should be a no-op while a restore holds the lock"
}

test_restore_replays_workspaces() {
  setup
  two_workspace_fixture
  run_save
  : > "$TEST_ROOT/tmuxinator.log"
  : > "$TEST_ROOT/tmux.log"
  run_restore

  # dev-one was saved with LunarVim, which devws no longer offers, so it comes
  # back with the default editor. Each agent resumes its conversation.
  grep -q "^start --no-attach dev project_root=$TEST_ROOT/project-one agent=claude editor=nvim resume=1$" \
    "$TEST_ROOT/tmuxinator.log" ||
    fail "dev-one was not replayed with nvim: $(cat "$TEST_ROOT/tmuxinator.log")"
  grep -q "^start --no-attach dev project_root=$TEST_ROOT/project-two agent=codex editor=nvim resume=1$" \
    "$TEST_ROOT/tmuxinator.log" || fail "dev-two was not replayed"
  [[ "$(sed -n '1p' "$TEST_ROOT/tmuxinator.log")" == *project-one* ]] ||
    fail "workspaces were not restored in file order"
  grep -q "split-window -d -h -t %terminal-one -c $TEST_ROOT/project-one -P -F" "$TEST_ROOT/tmux.log" ||
    fail "the extra terminal was not recreated: $(grep split-window "$TEST_ROOT/tmux.log" || true)"
  grep -q "set-option -p -t %split-1 @devws_role extra" "$TEST_ROOT/tmux.log" ||
    fail "a recreated terminal was not tagged with its role"
  grep -q "select-layout -t dev-one: LAYOUT-ONE" "$TEST_ROOT/tmux.log" ||
    fail "the saved layout was not applied"
  grep -q "send-keys -t %terminal-one cd $TEST_ROOT/project-one/sub Enter" "$TEST_ROOT/tmux.log" ||
    fail "the base terminal was not returned to its saved directory"
  grep -qx 'dev-one' "$TEST_ROOT/restore.out" ||
    fail "restore should report the sessions it rebuilt on stdout"
  [[ ! -d "$TEST_ROOT/home/.devws-state/restore.lock" ]] ||
    fail "the restore lock was not released"
}

# New panel's panels: an extra agent is saved with its agent and restored
# running it as an extra agent; an extra Neovim restored running Neovim; both
# beside the terminal, with their roles.
test_new_panels_are_saved_and_restored() {
  local one="$TEST_ROOT/project-one"
  setup
  mkdir -p "$one"
  printf 'dev-one\t%s\tclaude\tnvim\n' "$one" > "$TEST_ROOT/sessions"
  write_panes dev-one \
    "%editor-one|1|editor||$one" \
    "%agent-one|2|agent||$one|claude" \
    "%terminal-one|3|terminal||$one" \
    "%agent-two|4|extra-agent||$one|codex" \
    "%nvim-two|5|extra-editor||$one"
  FIXTURE_SESSIONS="$TEST_ROOT/sessions"
  run_save
  grep -q "^P${TAB}dev-one${TAB}4${TAB}extra-agent${TAB}$one${TAB}codex$" "$(state_file)" ||
    fail "the extra agent was not saved with its agent: $(cat "$(state_file)")"
  grep -q "^P${TAB}dev-one${TAB}5${TAB}extra-editor${TAB}$one$" "$(state_file)" ||
    fail "the extra Neovim was not saved"
  grep -q "^P${TAB}dev-one${TAB}2${TAB}agent${TAB}$one$" "$(state_file)" ||
    fail "the main agent's line changed"

  : > "$TEST_ROOT/tmux.log"
  run_restore
  grep -q "split-window -d -h -t %terminal-one -c $one -P -F #{pane_id} .*agent_runner.sh codex --extra" "$TEST_ROOT/tmux.log" ||
    fail "the extra agent was not restarted: $(grep split-window "$TEST_ROOT/tmux.log" || true)"
  grep -q "split-window -d -h -t %terminal-one -c $one -P -F #{pane_id} nvim \.$" "$TEST_ROOT/tmux.log" ||
    fail "the extra Neovim was not restarted: $(grep split-window "$TEST_ROOT/tmux.log" || true)"
  grep -q "set-option -p -t %split-1 @devws_role extra-agent" "$TEST_ROOT/tmux.log" &&
    grep -q "set-option -p -t %split-1 @devws_agent codex" "$TEST_ROOT/tmux.log" &&
    grep -q "set-option -p -t %split-2 @devws_role extra-editor" "$TEST_ROOT/tmux.log" ||
    fail "the restored panels were not tagged"
}

# A workspace saved with no main editor, where New panel's Neovim had taken
# its place: the template opens its own editor again, and that one stands in
# for the saved Neovim instead of a second Neovim being split beside it.
test_restore_does_not_open_a_second_editor() {
  local one="$TEST_ROOT/project-one"
  setup
  mkdir -p "$one"
  printf 'dev-one\t%s\tclaude\tnvim\n' "$one" > "$TEST_ROOT/sessions"
  write_panes dev-one \
    "%nvim-two|1|extra-editor||$one" \
    "%agent-one|2|agent||$one|claude" \
    "%terminal-one|3|terminal||$one" \
    "%shell-two|4|extra||$one"
  FIXTURE_SESSIONS="$TEST_ROOT/sessions"
  run_save
  grep -q "^P${TAB}dev-one${TAB}1${TAB}extra-editor${TAB}$one$" "$(state_file)" ||
    fail "the Neovim was not saved: $(cat "$(state_file)")"

  # The template brings the editor back.
  write_panes dev-one \
    "%editor-one|1|editor||$one" \
    "%agent-one|2|agent||$one|claude" \
    "%terminal-one|3|terminal||$one"
  : > "$TEST_ROOT/tmux.log"
  run_restore
  ! grep -q "split-window .* nvim \.$" "$TEST_ROOT/tmux.log" ||
    fail "a second Neovim was opened: $(grep split-window "$TEST_ROOT/tmux.log")"
  grep -q "set-option -p -t %split-1 @devws_role extra$" "$TEST_ROOT/tmux.log" ||
    fail "the other extra panel was not restored: $(grep -E 'split-window|set-option' "$TEST_ROOT/tmux.log")"
}

# Closing a panel saves: when its program exits (pane-exited) and when it is
# killed (kill-pane: C-b x, the Kill pane menu), which fires no pane-exited.
test_closing_a_panel_saves_the_workspace() {
  local event
  for event in pane-exited after-kill-pane; do
    grep -Eq "^set-hook -g $event +'run-shell -b \"~/.tmuxinator/save_state.sh\"'$" \
      "$ROOT/config/tmux/tmux.conf" ||
      fail "tmux.conf does not save the workspace on $event"
  done
}

test_restore_skips_open_and_missing() {
  setup
  two_workspace_fixture
  run_save
  rm -rf "$TEST_ROOT/project-two"
  : > "$TEST_ROOT/tmuxinator.log"
  FIXTURE_OPEN_SESSIONS="dev-one"
  run_restore

  [[ ! -s "$TEST_ROOT/tmuxinator.log" ]] ||
    fail "restore started a workspace it should have skipped: $(cat "$TEST_ROOT/tmuxinator.log")"
  [[ ! -s "$TEST_ROOT/restore.out" ]] ||
    fail "restore reported a session it did not rebuild"
  grep -q 'folder is gone' "$TEST_ROOT/restore.err" ||
    fail "a workspace whose folder was deleted should be reported on stderr"
}

test_restore_falls_back_to_default_agent() {
  setup
  mkdir -p "$TEST_ROOT/project-one"
  printf '#devws-state\t1\nW\tdev-one\t%s\tghostwriter\tedlin\t1\t\n' \
    "$TEST_ROOT/project-one" > "$(state_file)"
  write_panes dev-one "%terminal-one|1|terminal||$TEST_ROOT/project-one"
  run_restore

  grep -q 'agent=claude editor=nvim' "$TEST_ROOT/tmuxinator.log" ||
    fail "an unknown agent/editor should fall back to the configured defaults"
  grep -q 'unknown agent' "$TEST_ROOT/restore.err" ||
    fail "the fallback should be reported on stderr"
}

test_restore_reopens_database_pane() {
  setup
  mkdir -p "$TEST_ROOT/project-one"
  printf '#devws-state\t1\nW\tdev-one\t%s\tclaude\tnvim\t1\tLAYOUT-ONE\n' \
    "$TEST_ROOT/project-one" > "$(state_file)"
  printf 'P\tdev-one\t%s\t%s\t%s\n' 1 editor "$TEST_ROOT/project-one" \
    2 database "$TEST_ROOT/project-one" >> "$(state_file)"
  write_panes dev-one \
    "%picker-one|1||devws-picker|$TEST_ROOT/project-one" \
    "%editor-one|2|editor||$TEST_ROOT/project-one" \
    "%terminal-one|3|terminal||$TEST_ROOT/project-one"
  cat > "$TEST_ROOT/home/.tmuxinator/open_database.sh" <<EOF
#!/usr/bin/env bash
printf '%s\n' "\$*" >> "$TEST_ROOT/open_database.log"
EOF
  chmod +x "$TEST_ROOT/home/.tmuxinator/open_database.sh"
  run_restore

  grep -qx 'dev-one --no-focus' "$TEST_ROOT/open_database.log" 2>/dev/null ||
    fail "a saved database pane was not reopened in the background"
}

test_save_records_minimized_database() {
  setup
  local one="$TEST_ROOT/project-one"
  mkdir -p "$one"
  printf 'dev-one\t%s\tclaude\tnvim\n' "$one" > "$TEST_ROOT/sessions"
  FIXTURE_SESSIONS="$TEST_ROOT/sessions"
  write_panes dev-one \
    "%editor-one|1|editor||$one" \
    "%db-one|2|minimized-database||$one"
  run_save
  grep -q "^P${TAB}dev-one${TAB}2${TAB}database${TAB}" "$(state_file)" ||
    fail "a minimized database pane should be saved as the database"
}

test_restore_closes_picker() {
  setup
  mkdir -p "$TEST_ROOT/project-two"
  printf '#devws-state\t1\nW\tdev-two\t%s\tcodex\tnvim\t0\t\n' \
    "$TEST_ROOT/project-two" > "$(state_file)"
  write_panes dev-two \
    "%picker-two|1||devws-picker|$TEST_ROOT/project-two" \
    "%terminal-two|2|terminal||$TEST_ROOT/project-two"
  run_restore

  grep -q 'kill-pane -t %picker-two' "$TEST_ROOT/tmux.log" ||
    fail "a workspace saved with the picker closed should have it killed"
}

FAKE_BIN="$TEST_ROOT/bin"
make_fake_bin "$FAKE_BIN"

# A program (devAgentics) groups workspaces under a task and marks its agent
# panels as its own: the task comes back, those panels are left to the program
# that started them, and other extra agents are restarted as before.
test_tasks_and_team_panels_survive_a_restore() {
  local one="$TEST_ROOT/project-one"
  setup
  mkdir -p "$one"
  printf 'dev-one\t%s\tclaude\tnvim\tteam-1\n' "$one" > "$TEST_ROOT/sessions"
  write_panes dev-one \
    "%picker-one|0||devws-picker|$one" \
    "%editor-one|1|editor||$one" \
    "%agent-one|2|agent||$one|claude" \
    "%terminal-one|3|terminal||$one" \
    "%agent-two|4|extra-agent||$one|codex|1" \
    "%agent-three|5|extra-agent||$one|claude"
  FIXTURE_SESSIONS="$TEST_ROOT/sessions"
  FIXTURE_LAYOUT="LAYOUT-ONE"
  run_save
  grep -q "^W${TAB}dev-one${TAB}$one${TAB}claude${TAB}nvim${TAB}[01]${TAB}LAYOUT-ONE${TAB}team-1$" "$(state_file)" ||
    fail "the task was not saved: $(cat "$(state_file)")"
  grep -q "^P${TAB}dev-one${TAB}4${TAB}extra-agent${TAB}$one${TAB}codex${TAB}team$" "$(state_file)" ||
    fail "a team panel was not saved as one: $(cat "$(state_file)")"
  grep -q "^P${TAB}dev-one${TAB}5${TAB}extra-agent${TAB}$one${TAB}claude$" "$(state_file)" ||
    fail "another extra agent's line changed: $(cat "$(state_file)")"

  : > "$TEST_ROOT/tmux.log"
  run_restore
  grep -q "set-option -t =dev-one: @devws_task team-1" "$TEST_ROOT/tmux.log" ||
    fail "the task was not restored: $(cat "$TEST_ROOT/tmux.log")"
  ! grep -q "agent_runner.sh codex --extra" "$TEST_ROOT/tmux.log" || fail "a team panel was restarted"
  grep -q "agent_runner.sh claude --extra" "$TEST_ROOT/tmux.log" || fail "another extra agent was not restarted"

  # An older file, with neither, restores as before.
  printf '#devws-state\t1\nW\tdev-one\t%s\tclaude\tnvim\t1\tLAYOUT-ONE\n' "$one" > "$(state_file)"
  : > "$TEST_ROOT/tmux.log"
  run_restore
  ! grep -q "@devws_task" "$TEST_ROOT/tmux.log" || fail "a workspace without a task got one"
}

# An agent team (devws agentic) is saved with its template and task, but devws
# does not rebuild it: its leader and agents are devAgentics's to restart.
test_an_agent_team_is_saved_but_left_to_devagentics() {
  local team="$TEST_ROOT/project-team" one="$TEST_ROOT/project-one"
  setup
  mkdir -p "$team" "$one"
  printf 'dev-team\t%s\tclaude\tagent team\tteam-9\tagentic\ndev-one\t%s\tclaude\tnvim\n' "$team" "$one" > "$TEST_ROOT/sessions"
  write_panes dev-team \
    "%picker-team|0||devws-picker|$team" \
    "%leader-team|1|agent||$team|claude" \
    "%log-team|2|team-log||$team"
  write_panes dev-one \
    "%picker-one|0||devws-picker|$one" \
    "%editor-one|1|editor||$one" \
    "%agent-one|2|agent||$one|claude" \
    "%terminal-one|3|terminal||$one"
  FIXTURE_SESSIONS="$TEST_ROOT/sessions"
  FIXTURE_LAYOUT="LAYOUT"
  run_save
  grep -q "^W${TAB}dev-team${TAB}$team${TAB}claude${TAB}agent team${TAB}[01]${TAB}LAYOUT${TAB}team-9${TAB}agentic$" "$(state_file)" ||
    fail "the agent team was not saved with its task and template: $(cat "$(state_file)")"
  grep -q "^W${TAB}dev-one${TAB}$one${TAB}claude${TAB}nvim${TAB}[01]${TAB}LAYOUT$" "$(state_file)" ||
    fail "a workspace without a template changed its line: $(cat "$(state_file)")"

  # No task yet (tmux prints a "-" for it): the placeholder keeps the template
  # where restore reads it.
  printf 'dev-team\t%s\tclaude\tagent team\t-\tagentic\n' "$team" > "$TEST_ROOT/sessions"
  run_save
  grep -q "^W${TAB}dev-team${TAB}$team${TAB}claude${TAB}agent team${TAB}[01]${TAB}LAYOUT${TAB}-${TAB}agentic$" "$(state_file)" ||
    fail "a team without a task was not saved with a placeholder: $(cat "$(state_file)")"

  printf 'dev-team\t%s\tclaude\tagent team\tteam-9\tagentic\ndev-one\t%s\tclaude\tnvim\n' "$team" "$one" > "$TEST_ROOT/sessions"
  run_save
  : > "$TEST_ROOT/tmuxinator.log"
  run_restore
  ! grep -q "project_root=$team" "$TEST_ROOT/tmuxinator.log" || fail "restore rebuilt the agent team"
  grep -q "project_root=$one" "$TEST_ROOT/tmuxinator.log" || fail "restore skipped the other workspace too"
  grep -q "dev-team.*agent team.*team-9" "$TEST_ROOT/restore.err" || fail "restore did not say it left the team: $(cat "$TEST_ROOT/restore.err")"
  ! grep -qx 'dev-team' "$TEST_ROOT/restore.out" || fail "restore reported the team as restored"
}

# The system workspace has no agent or editor: restore starts its template
# again, and its log pane follows the log it had (system_panel.sh's own state).
test_the_system_workspace_is_restored() {
  local home="$TEST_ROOT/home"
  setup
  printf 'dev-system\t%s\tsystem\tmonitor\t-\tsystem\n' "$home" > "$TEST_ROOT/sessions"
  write_panes dev-system \
    "%picker-system|0||devws-picker|$home" \
    "%top-system|1|system-top||$home" \
    "%docker-system|2|system-docker||$home" \
    "%log-system|3|system-log||$home"
  FIXTURE_SESSIONS="$TEST_ROOT/sessions"
  FIXTURE_LAYOUT="LAYOUT"
  run_save
  grep -q "^W${TAB}dev-system${TAB}$home${TAB}system${TAB}monitor${TAB}[01]${TAB}LAYOUT${TAB}-${TAB}system$" "$(state_file)" ||
    fail "the system workspace was not saved with its template: $(cat "$(state_file)")"

  : > "$TEST_ROOT/tmuxinator.log"
  run_restore
  grep -qx 'start --no-attach system' "$TEST_ROOT/tmuxinator.log" ||
    fail "restore did not start the system template: $(cat "$TEST_ROOT/tmuxinator.log")"
  ! grep -q 'start --no-attach dev' "$TEST_ROOT/tmuxinator.log" ||
    fail "restore rebuilt the system workspace as a dev one"
  grep -qx 'dev-system' "$TEST_ROOT/restore.out" ||
    fail "restore did not report the system workspace: $(cat "$TEST_ROOT/restore.out") $(cat "$TEST_ROOT/restore.err")"
}

# With an agent team's tabs, the tab on screen is not the workspace: the save
# reads the window named "workspace".
test_save_reads_the_workspace_window_not_the_active_tab() {
  local team="$TEST_ROOT/project-tabs"
  setup
  mkdir -p "$team"
  printf 'dev-tabs\t%s\tclaude\tagent team\tteam-9\tagentic\n' "$team" > "$TEST_ROOT/sessions"
  write_panes dev-tabs "%leader|1|agent||$team|claude"
  FIXTURE_SESSIONS="$TEST_ROOT/sessions"
  FIXTURE_LAYOUT="LAYOUT"
  FIXTURE_WINDOWS="workspace Seniors" run_save
  grep -q -- "list-panes -t dev-tabs:workspace" "$TEST_ROOT/tmux.log" ||
    fail "the save did not read the workspace window: $(grep list-panes "$TEST_ROOT/tmux.log")"
  grep -q -- "display-message -p -t dev-tabs:workspace #{window_layout}" "$TEST_ROOT/tmux.log" ||
    fail "the layout was not the workspace window's"
}

test_save_writes_records
test_save_reads_the_workspace_window_not_the_active_tab
test_save_adopts_terminal_in_legacy_workspace
test_save_is_idempotent
test_save_skips_during_restore
test_save_leaves_out_a_closing_workspace
test_save_leaves_out_every_workspace_a_team_close_closes
test_closing_the_last_workspace_leaves_nothing_to_restore
test_restore_replays_workspaces
test_new_panels_are_saved_and_restored
test_restore_does_not_open_a_second_editor
test_closing_a_panel_saves_the_workspace
test_restore_skips_open_and_missing
test_restore_falls_back_to_default_agent
test_restore_reopens_database_pane
test_save_records_minimized_database
test_restore_closes_picker
test_tasks_and_team_panels_survive_a_restore
test_an_agent_team_is_saved_but_left_to_devagentics
test_the_system_workspace_is_restored

printf 'Workspace state tests passed.\n'
