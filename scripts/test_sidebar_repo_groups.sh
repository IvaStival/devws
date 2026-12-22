#!/usr/bin/env bash
# The sidebar's repo groups (session_picker.sh): every workspace is listed
# under its repo's heading, the workspaces on one repo (its worktrees, or its
# main folder and a worktree) under the same one; a folder outside git is a
# group of its own. Closed until opened, except the one you are in.

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TEST_ROOT="$(mktemp -d "${TMPDIR:-/tmp}/devws-repo-groups.XXXXXX")"
# Resolved, as git reports folders: /var is a link to /private/var on macOS.
TEST_ROOT="$(cd "$TEST_ROOT" && pwd -P)"
SCRIPTS_SRC="$ROOT/config/tmuxinator"
REAL_TMUX="$(command -v tmux)"
SOCKET="devws-repo-groups-test-$$"

HOLDER="" FAKE_FZF=""
cleanup() {
  [ -z "$HOLDER" ] || kill "$HOLDER" 2>/dev/null || true
  [ -z "$FAKE_FZF" ] || kill "$FAKE_FZF" 2>/dev/null || true
  "$REAL_TMUX" -L "$SOCKET" kill-server 2>/dev/null || true
  rm -rf "$TEST_ROOT" 2>/dev/null || { sleep 0.5; rm -rf "$TEST_ROOT"; }
}
trap cleanup EXIT

fail() {
  printf 'Sidebar repo groups test failed: %s\n' "$*" >&2
  exit 1
}

mkdir -p "$TEST_ROOT/bin" "$TEST_ROOT/home/.tmuxinator" "$TEST_ROOT/tmp"
cat > "$TEST_ROOT/bin/tmux" <<EOF
#!/usr/bin/env bash
exec "$REAL_TMUX" -L "$SOCKET" -f /dev/null "\$@"
EOF
chmod +x "$TEST_ROOT/bin/tmux"
for script in "$SCRIPTS_SRC"/*.sh "$SCRIPTS_SRC"/agents; do
  ln -s "$script" "$TEST_ROOT/home/.tmuxinator/$(basename "$script")"
done
export PATH="$TEST_ROOT/bin:$PATH" HOME="$TEST_ROOT/home" TMPDIR="$TEST_ROOT/tmp" \
  GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1 \
  GIT_AUTHOR_NAME=devws GIT_AUTHOR_EMAIL=devws@example.com \
  GIT_COMMITTER_NAME=devws GIT_COMMITTER_EMAIL=devws@example.com
unset TMUX

# shop: its main folder and a worktree; notes: one folder; plain: no repo.
SHOP="$TEST_ROOT/projects/shop"
git init -q -b main "$SHOP"
git -C "$SHOP" commit -q --allow-empty -m first
git -C "$SHOP" worktree add -q -b feat/cart "$TEST_ROOT/projects/shop-feat-cart"
git init -q -b main "$TEST_ROOT/projects/notes"
mkdir -p "$TEST_ROOT/projects/plain"
SHOP_KEY="repo:$SHOP"
NOTES_KEY="repo:$TEST_ROOT/projects/notes"
PLAIN_KEY="repo:$TEST_ROOT/projects/plain"

workspace() {
  tmux new-session -d -s "$1" -x 120 -y 40 'sleep 600'
  tmux set-option -t "=$1:" @devws_root "$2"
  tmux set-option -t "=$1:" @devws_agent claude
  tmux set-option -t "=$1:" @devws_editor nvim
}
workspace dev-notes "$TEST_ROOT/projects/notes"
workspace dev-plain "$TEST_ROOT/projects/plain"
workspace dev-shop "$SHOP"
workspace dev-shop-feat-cart "$TEST_ROOT/projects/shop-feat-cart"
tmux set-option -t =dev-shop-feat-cart: @devws_agent_state waiting

# The sidebar is this pane: its expansion is kept on it.
export TMUX_PANE="$(tmux display-message -p -t =dev-plain: '#{pane_id}')"
SIDEBAR="$HOME/.tmuxinator/session_picker.sh"

rows() {
  DEVWS_PICKER_ROWS="$TEST_ROOT/rows" "$SIDEBAR" --rows | tr '\0' '\n'
}

keys() {
  rows | grep -E '^(section|workspace|task|group|agent|repo|closed|in|infolder):' | cut -f1
}

# The record whose key is <key>: its key and display, lines joined by "|".
record() {
  # A record separator macOS's awk takes: it has none for NUL. awk reads to
  # the end instead of exiting at the match: an early exit closes the pipe,
  # tr dies of SIGPIPE, and pipefail fails the whole record (seen on Linux).
  DEVWS_PICKER_ROWS="$TEST_ROOT/rows" "$SIDEBAR" --rows | tr '\0' '\036' |
    awk -v RS='\036' -v key="$1" '!found && index($0, key "\t") == 1 { gsub(/\n/, "|"); print; found = 1 }' |
    sed 's/\x1b\[[0-9;]*m//g'
}

test_a_repos_workspaces_are_listed_under_one_closed_heading() {
  local expected
  export DEVWS_PICKER_CURRENT=dev-notes
  "$SIDEBAR" --collapse "$NOTES_KEY"
  expected="section:workspaces
$NOTES_KEY
$PLAIN_KEY
$SHOP_KEY"
  [ "$(keys)" = "$expected" ] || fail "shop's workspaces are not under one closed heading: $(keys | tr '\n' ' ')"
  record "$SHOP_KEY" | grep -q '▸ shop (2)' || fail "the heading does not name the repo and count: $(record "$SHOP_KEY")"
  record "$SHOP_KEY" | grep -q '●1' || fail "the heading does not show the waiting agent: $(record "$SHOP_KEY")"
}

test_opening_a_heading_lists_its_workspaces_by_branch() {
  local expected
  export DEVWS_PICKER_CURRENT=dev-notes
  "$SIDEBAR" --expand "$SHOP_KEY"
  expected="section:workspaces
$NOTES_KEY
$PLAIN_KEY
$SHOP_KEY
workspace:dev-shop
workspace:dev-shop-feat-cart"
  [ "$(keys)" = "$expected" ] || fail "the opened heading does not list its workspaces: $(keys | tr '\n' ' ')"
  record "$SHOP_KEY" | grep -q '▾ shop (2)' || fail "the opened heading is not marked open: $(record "$SHOP_KEY")"
  record workspace:dev-shop-feat-cart | grep -q '└ .*feat/cart' ||
    fail "the last workspace is not shown by its branch: $(record workspace:dev-shop-feat-cart)"
  "$SIDEBAR" --collapse "$SHOP_KEY"
  [ "$(keys | grep -c '^workspace:dev-shop')" = 0 ] || fail "the closed heading still lists its workspaces"
}

test_the_group_you_are_in_starts_open() {
  export DEVWS_PICKER_CURRENT=dev-shop-feat-cart
  keys | grep -qx workspace:dev-shop-feat-cart || fail "the group of the workspace you are in is closed: $(keys | tr '\n' ' ')"
  [ "$("$SIDEBAR" --position dev-shop-feat-cart)" -gt 0 ] || fail "the sidebar cannot point at the workspace you are in"
}

test_a_search_finds_a_workspace_inside_a_closed_group() {
  export DEVWS_PICKER_CURRENT=dev-notes
  "$SIDEBAR" --collapse "$SHOP_KEY"
  DEVWS_PICKER_ROWS="$TEST_ROOT/rows" "$SIDEBAR" --search cart >/dev/null
  keys | grep -qx workspace:dev-shop-feat-cart || fail "a search does not reach inside a closed group: $(keys | tr '\n' ' ')"
  keys | grep -qx "$SHOP_KEY" || fail "the matching workspace lost its heading: $(keys | tr '\n' ' ')"
  DEVWS_PICKER_ROWS="$TEST_ROOT/rows" "$SIDEBAR" --search '' >/dev/null
}

# A search can match a workspace by what only its row shows (its editor),
# not its heading: the heading stays, or the row reads as the group above's.
test_a_workspace_matched_by_its_row_keeps_its_heading() {
  local expected
  export DEVWS_PICKER_CURRENT=dev-notes
  "$SIDEBAR" --expand "$SHOP_KEY"
  DEVWS_PICKER_ROWS="$TEST_ROOT/rows" "$SIDEBAR" --search nvim >/dev/null
  expected="$NOTES_KEY
workspace:dev-notes
$PLAIN_KEY
workspace:dev-plain
$SHOP_KEY
workspace:dev-shop
workspace:dev-shop-feat-cart"
  [ "$(keys | grep -v '^section:')" = "$expected" ] ||
    fail "a workspace matched by its row lost its heading: $(keys | tr '\n' ' ')"
  DEVWS_PICKER_ROWS="$TEST_ROOT/rows" "$SIDEBAR" --search '' >/dev/null
  "$SIDEBAR" --collapse "$SHOP_KEY"
}

# The branch folders no workspace is open on (closed_folders.sh, cached by
# the background refresh): one closed CLOSED APPS heading; inside,
# Unfinished (open at first) and Clean (closed at first); found by a search.
test_closed_apps_are_grouped_by_unfinished_and_clean() {
  local cache="$TMPDIR/devws-picker-cache-$(id -u)/closed.tsv" expected
  export DEVWS_PICKER_CURRENT=dev-notes
  # The background refresh would write the real (empty) list over it.
  tmux set-option -g @devws_states_checked 99999999999
  mkdir -p "$(dirname "$cache")"
  printf '%s\t%s\t%s\t%s\n' /work/shop-feat-old shop feat/old clean \
    /work/shop-feat-wip shop feat/wip '1 not pushed · PR open' \
    /work/shop-feat-new shop feat/new '2 changes' > "$cache"
  closed_keys() { keys | grep -E '^(repo:@closed|closed:)' | tr '\n' ' '; }
  [ "$(closed_keys)" = "repo:@closed " ] || fail "the closed heading shows: $(closed_keys)"
  record 'repo:@closed' | grep -q '▸ CLOSED APPS (3)' || fail "the heading: $(record 'repo:@closed')"
  "$SIDEBAR" --expand 'repo:@closed'
  expected="repo:@closed repo:@closed-unfinished closed:/work/shop-feat-wip closed:/work/shop-feat-new repo:@closed-clean "
  [ "$(closed_keys)" = "$expected" ] || fail "the opened heading shows: $(closed_keys)"
  record 'repo:@closed-unfinished' | grep -q '▾ Unfinished (2)' || fail "Unfinished: $(record 'repo:@closed-unfinished')"
  record 'repo:@closed-clean' | grep -q '▸ Clean (1)' || fail "Clean: $(record 'repo:@closed-clean')"
  record closed:/work/shop-feat-new | grep -q '└ ● shop · feat/new|.*2 changes' ||
    fail "a folder with work left: $(record closed:/work/shop-feat-new)"
  "$SIDEBAR" --expand 'repo:@closed-clean'
  "$SIDEBAR" --collapse 'repo:@closed-unfinished'
  expected="repo:@closed repo:@closed-unfinished repo:@closed-clean closed:/work/shop-feat-old "
  [ "$(closed_keys)" = "$expected" ] || fail "with Unfinished closed and Clean open: $(closed_keys)"
  record closed:/work/shop-feat-old | grep -q '└ ✓ shop · feat/old|.*clean' ||
    fail "a clean folder: $(record closed:/work/shop-feat-old)"
  # Closing the outer heading hides the groups, whatever their state.
  "$SIDEBAR" --collapse 'repo:@closed'
  [ "$(closed_keys)" = "repo:@closed " ] || fail "the closed heading still shows: $(closed_keys)"
  # Reopened, a folder leaves the list at once, before any refresh.
  printf '%s\t%s\t%s\t%s\n' "$SHOP" shop main '1 change' >> "$cache"
  record 'repo:@closed' | grep -q 'CLOSED APPS (3)' || fail "the count includes an open folder: $(record 'repo:@closed')"
  DEVWS_PICKER_ROWS="$TEST_ROOT/rows" "$SIDEBAR" --search wip >/dev/null
  [ "$(closed_keys)" = "repo:@closed repo:@closed-unfinished closed:/work/shop-feat-wip " ] ||
    fail "a search for a folder's branch shows: $(closed_keys)"
  DEVWS_PICKER_ROWS="$TEST_ROOT/rows" "$SIDEBAR" --search '' >/dev/null
  "$SIDEBAR" --expand 'repo:@closed-unfinished'
  "$SIDEBAR" --collapse 'repo:@closed-clean'
  rm -f "$cache"
  ! keys | grep -q 'repo:@closed' || fail "the heading stays with no closed folder"
}

# Workspaces of several apps (contexts.sh): a heading each, under
# WORKSPACES; inside, its open app sessions (in:<slug>:<session>, one key per
# workspace, as a session can be in two) and the folders not open
# (infolder:<slug>:<folder>). A session in one is no longer listed by repo.
test_workspaces_of_several_apps_hold_their_app_sessions() {
  local workspaces="$HOME/.devws/workspaces" idle="$TEST_ROOT/projects/idle" expected
  mkdir -p "$workspaces/orbit" "$workspaces/support" "$idle"
  printf 'Orbit · tickets\n' > "$workspaces/orbit/.devws-name"
  printf 'Support\n' > "$workspaces/support/.devws-name"
  ln -s "$idle" "$workspaces/orbit/idle"
  ln -s "$TEST_ROOT/projects/notes" "$workspaces/orbit/notes"
  ln -s "$SHOP" "$workspaces/orbit/shop"
  ln -s "$TEST_ROOT/projects/notes" "$workspaces/support/notes"
  export DEVWS_PICKER_CURRENT=dev-plain
  # Let the sidebar take dev-plain for one you just went to.
  tmux set-option -pu -t "$TMUX_PANE" @devws_picker_current
  expected="section:contexts
repo:@ctx:orbit
repo:@ctx:support
section:workspaces
$PLAIN_KEY
workspace:dev-plain
$SHOP_KEY"
  [ "$(keys | grep -v '^closed:\|^repo:@closed')" = "$expected" ] ||
    fail "the workspaces and the apps in none: $(keys | tr '\n' ' ')"
  record 'repo:@ctx:orbit' | grep -q '▸ Orbit · tickets (3)' || fail "the heading: $(record 'repo:@ctx:orbit')"
  record 'section:contexts' | grep -q 'WORKSPACES' || fail "the section: $(record 'section:contexts')"
  record 'section:workspaces' | grep -q 'APPS' || fail "the apps' section: $(record 'section:workspaces')"
  "$SIDEBAR" --expand 'repo:@ctx:orbit'
  "$SIDEBAR" --expand 'repo:@ctx:support'
  expected="repo:@ctx:orbit
infolder:orbit:$idle
in:orbit:dev-notes
in:orbit:dev-shop
repo:@ctx:support
in:support:dev-notes"
  [ "$(keys | grep -E '^(repo:@ctx|in:|infolder:)')" = "$expected" ] ||
    fail "the opened workspaces: $(keys | tr '\n' ' ')"
  record "infolder:orbit:$idle" | grep -q '├ ○ idle' || fail "a folder not open: $(record "infolder:orbit:$idle")"
  # Unlike under a repo's heading, the app is named: the rows are of several.
  record in:orbit:dev-shop | grep -q '└ .*shop · main' || fail "an open app session: $(record in:orbit:dev-shop)"
  "$SIDEBAR" --collapse 'repo:@ctx:orbit'
  "$SIDEBAR" --collapse 'repo:@ctx:support'
  # Going to an app session opens the workspaces holding it.
  export DEVWS_PICKER_CURRENT=dev-shop
  keys | grep -qx in:orbit:dev-shop || fail "the workspace of the session you are in is closed: $(keys | tr '\n' ' ')"
  ! keys | grep -q '^in:support:' || fail "a workspace without it opened"
  "$SIDEBAR" --collapse 'repo:@ctx:orbit'
  DEVWS_PICKER_ROWS="$TEST_ROOT/rows" "$SIDEBAR" --search idle >/dev/null
  [ "$(keys | grep -E '^(repo:@ctx|in:|infolder:)' | tr '\n' ' ')" = "repo:@ctx:orbit infolder:orbit:$idle " ] ||
    fail "a search for an app in a closed workspace: $(keys | tr '\n' ' ')"
  DEVWS_PICKER_ROWS="$TEST_ROOT/rows" "$SIDEBAR" --search '' >/dev/null
  rm -rf "$workspaces"
  tmux set-option -gu @devws_repo_expansion
}

# Enter or a click on a heading (--go) opens it, and again closes it.
test_enter_on_a_heading_opens_and_closes_it() {
  export DEVWS_PICKER_CURRENT=dev-notes
  "$SIDEBAR" --collapse "$SHOP_KEY"
  "$SIDEBAR" --go "$SHOP_KEY"
  keys | grep -qx workspace:dev-shop || fail "Enter did not open the heading: $(keys | tr '\n' ' ')"
  "$SIDEBAR" --go "$SHOP_KEY"
  ! keys | grep -qx workspace:dev-shop || fail "Enter again did not close the heading"
}

# A group opened in one workspace's sidebar stays open in every other one:
# switching workspaces shows another sidebar, which must not close it again.
test_an_opened_group_stays_open_in_every_sidebar() {
  local other
  export DEVWS_PICKER_CURRENT=dev-notes
  "$SIDEBAR" --collapse "$SHOP_KEY"
  "$SIDEBAR" --expand "$SHOP_KEY"
  other="$(tmux display-message -p -t =dev-shop: '#{pane_id}')"
  TMUX_PANE="$other" DEVWS_PICKER_CURRENT=dev-plain keys | grep -qx workspace:dev-shop ||
    fail "another workspace's sidebar shows the opened group closed"
  # Going to a workspace keeps the groups opened elsewhere open.
  TMUX_PANE="$other" DEVWS_PICKER_CURRENT=dev-notes keys >/dev/null
  TMUX_PANE="$other" DEVWS_PICKER_CURRENT=dev-plain keys | grep -qx workspace:dev-shop ||
    fail "going to another workspace closed the opened group"
}

# Opening a group redraws with the rows just drawn: no git lookups, which
# made it slow. A redraw for anything else reads git again.
test_opening_a_group_reuses_the_rows_just_drawn() {
  local real_git
  export DEVWS_PICKER_CURRENT=dev-notes
  real_git="$(PATH="${PATH#"$TEST_ROOT/bin:"}" command -v git)"
  "$SIDEBAR" --expand "$SHOP_KEY"
  keys >/dev/null
  cat > "$TEST_ROOT/bin/git" <<EOF
#!/usr/bin/env bash
printf '%s\n' "\$*" >> "$TEST_ROOT/git-calls"
exec "$real_git" "\$@"
EOF
  chmod +x "$TEST_ROOT/bin/git"
  rm -f "$TEST_ROOT/git-calls"
  DEVWS_PICKER_ROWS="$TEST_ROOT/rows" "$SIDEBAR" --collapse "$SHOP_KEY"
  DEVWS_PICKER_ROWS="$TEST_ROOT/rows" "$SIDEBAR" --rows >/dev/null
  ! grep -q status "$TEST_ROOT/git-calls" 2>/dev/null || fail "opening a group ran git status: $(cat "$TEST_ROOT/git-calls")"
  keys >/dev/null
  grep -q status "$TEST_ROOT/git-calls" || fail "a normal redraw did not read git again"
  rm -f "$TEST_ROOT/bin/git"
}

# Opening a group redraws only your sidebar: redrawing every workspace's at
# once made it slow. The others are marked, and each redraws when you go to
# its workspace (the switch hook runs refresh_devws_pickers.sh --marked).
test_the_other_sidebars_redraw_when_you_go_there() {
  local other other_rows="$TEST_ROOT/other-rows"
  export DEVWS_PICKER_CURRENT=dev-notes
  other="$(tmux display-message -p -t =dev-shop: '#{pane_id}')"
  tmux select-pane -t "$other" -T devws-picker
  tmux set-option -p -t "$other" @devws_picker_rows "$other_rows"
  rm -f "$other_rows".*
  DEVWS_PICKER_ROWS="$TEST_ROOT/rows" "$SIDEBAR" --expand "$SHOP_KEY"
  sleep 0.5
  [ -e "$other_rows.groups" ] || fail "the other sidebar was not marked to redraw"
  [ ! -e "$other_rows.stale" ] || fail "the other sidebar was redrawn at once"
  "$HOME/.tmuxinator/refresh_devws_pickers.sh" --marked dev-notes
  [ -e "$other_rows.groups" ] || fail "going to another workspace redrew this one's sidebar"
  "$HOME/.tmuxinator/refresh_devws_pickers.sh" --marked dev-shop
  [ ! -e "$other_rows.groups" ] || fail "going to its workspace did not redraw the marked sidebar"
  tmux set-option -pu -t "$other" @devws_picker_rows
  tmux select-pane -t "$other" -T ''
}

# A click on a heading redraws at once, even while another redraw (an
# agent's state changing) holds the lock: waiting for it took seconds. That
# redraw draws again after, with the group as it is now.
test_a_heading_click_does_not_wait_for_another_redraw() {
  local socket="$TEST_ROOT/tmp/sidebar.sock" holder
  export DEVWS_PICKER_CURRENT=dev-notes
  python3 -c 'import socket, sys; s = socket.socket(socket.AF_UNIX); s.bind(sys.argv[1])' "$socket"
  tmux set-option -p -t "$TMUX_PANE" @devws_picker_socket "$socket"
  "$SIDEBAR" --collapse "$SHOP_KEY"
  sleep 600 >/dev/null 2>&1 &
  holder=$!
  HOLDER="$holder"
  mkdir -p "$TEST_ROOT/rows.lock"
  printf '%s\n' "$holder" > "$TEST_ROOT/rows.lock/pid"
  rm -f "$TEST_ROOT/rows" "$TEST_ROOT/rows.again"
  DEVWS_PICKER_ROWS="$TEST_ROOT/rows" "$SIDEBAR" --go "$SHOP_KEY"
  tr '\0' '\n' < "$TEST_ROOT/rows" 2>/dev/null | grep -q '^workspace:dev-shop' ||
    fail "the click waited for the other redraw instead of drawing the opened group"
  [ -e "$TEST_ROOT/rows.again" ] || fail "the other redraw was not told to draw again"
  kill "$holder"
  rm -rf "$TEST_ROOT/rows.lock" "$TEST_ROOT/rows.again" "$socket"
  tmux set-option -pu -t "$TMUX_PANE" @devws_picker_socket
}

# A redraw that began before a group opened or closed keeps nothing it drew:
# it would show the group as it was.
test_a_redraw_older_than_a_toggle_is_thrown_away() {
  export DEVWS_PICKER_CURRENT=dev-notes
  "$SIDEBAR" --collapse "$SHOP_KEY"
  printf 'old rows\0' > "$TEST_ROOT/rows"
  DEVWS_PICKER_ROWS="$TEST_ROOT/rows" DEVWS_PICKER_TEST_DURING_DRAW="tmux set-option -g @devws_repo_expansion 'repo:$SHOP	open'" \
    "$SIDEBAR" --rows >/dev/null
  [ "$(tr '\0' '\n' < "$TEST_ROOT/rows")" = "old rows" ] || fail "a redraw older than the toggle replaced the rows"
  [ -e "$TEST_ROOT/rows.again" ] || fail "the outdated redraw did not ask to draw again"
  rm -f "$TEST_ROOT/rows.again"
}

# A sidebar's cursor (fzf's) and its current workspace's row are one bar:
# on going to a workspace, by any way, its sidebar puts the cursor on the
# line fzf shows that workspace on, redrawing first when it was marked or
# does not show it yet (its group closed). Counting rows apart from fzf
# landed on the wrong line, a group opening as it counted. A fake fzf shows
# the rows file and records what it is sent.
test_going_to_a_workspace_puts_its_sidebar_cursor_on_it() {
  local other other_rows="$TEST_ROOT/other-rows" socket="$TEST_ROOT/tmp/fzf.sock" attempt line
  other="$(tmux display-message -p -t =dev-shop: '#{pane_id}')"
  tmux select-pane -t "$other" -T devws-picker
  tmux set-option -p -t "$other" @devws_picker_rows "$other_rows"
  tmux set-option -p -t "$other" @devws_picker_socket "$socket"
  rm -f "$socket" "$TEST_ROOT/fzf.log"
  python3 -c '
import json, socket, sys
server = socket.socket(socket.AF_UNIX)
server.bind(sys.argv[1])
server.listen(8)
while True:
    connection, _ = server.accept()
    request = connection.recv(65536).decode()
    if request.startswith("GET"):
        try:
            rows = open(sys.argv[3]).read().split("\0")
        except OSError:
            rows = []
        matches = [{"index": index, "text": row} for index, row in enumerate(row for row in rows if row)]
        body = json.dumps({"matches": matches}).encode()
    else:
        sent = request.split("\r\n\r\n", 1)[-1]
        with open(sys.argv[2], "a") as log:
            log.write(sent.split("(", 1)[0] + "|" + sent + "\n")
        body = b""
    connection.sendall(b"HTTP/1.1 200 OK\r\nContent-Length: %d\r\n\r\n" % len(body) + body)
    connection.close()
' "$socket" "$TEST_ROOT/fzf.log" "$other_rows" >/dev/null 2>&1 &
  FAKE_FZF=$!
  for attempt in $(seq 1 30); do [ -S "$socket" ] && break; sleep 0.1; done
  # The line fzf shows dev-shop on, once drawn.
  shown_line() { tr '\0' '\n' < "$other_rows" | awk -F '\t' '/^[a-z]+:/ { line++ } $1 == "workspace:dev-shop" { print line; exit }'; }
  logged() { cut -d '|' -f 1 "$TEST_ROOT/fzf.log" 2>/dev/null | tr '\n' ' '; }

  # Its sidebar shows the group closed (drawn while you were elsewhere).
  printf 'section:workspaces\tWORKSPACES\0%s\t▸ shop (2)\0' "$SHOP_KEY" > "$other_rows"
  "$HOME/.tmuxinator/refresh_devws_pickers.sh" --marked dev-shop
  for attempt in $(seq 1 50); do grep -q '^pos|' "$TEST_ROOT/fzf.log" 2>/dev/null && break; sleep 0.1; done
  [ "$(logged)" = "reload-sync pos " ] ||
    fail "a sidebar not showing the workspace did not redraw, then move its cursor: $(cat "$TEST_ROOT/fzf.log")"
  line="$(shown_line)"
  [ -n "$line" ] && [ "$(tail -n 1 "$TEST_ROOT/fzf.log")" = "pos|pos($line)" ] ||
    fail "the cursor did not go to the line showing the workspace ($line): $(cat "$TEST_ROOT/fzf.log")"

  # Showing it already: only the cursor moves, at once.
  : > "$TEST_ROOT/fzf.log"
  "$HOME/.tmuxinator/refresh_devws_pickers.sh" --marked dev-shop
  for attempt in $(seq 1 50); do [ -s "$TEST_ROOT/fzf.log" ] && break; sleep 0.1; done
  [ "$(cat "$TEST_ROOT/fzf.log")" = "pos|pos($line)" ] ||
    fail "a sidebar showing the workspace did not just move its cursor: $(cat "$TEST_ROOT/fzf.log")"

  # In a workspace of several apps, the session's row there (in:…) is it.
  cp "$other_rows" "$other_rows.saved"
  printf 'section:contexts\tWORKSPACES\0repo:@ctx:orbit\t▾ Orbit (1)\0in:orbit:dev-shop\t└ main\0' > "$other_rows"
  : > "$TEST_ROOT/fzf.log"
  "$HOME/.tmuxinator/refresh_devws_pickers.sh" --marked dev-shop
  for attempt in $(seq 1 50); do [ -s "$TEST_ROOT/fzf.log" ] && break; sleep 0.1; done
  [ "$(cat "$TEST_ROOT/fzf.log")" = "pos|pos(3)" ] ||
    fail "the cursor did not go to the session's row in its workspace: $(cat "$TEST_ROOT/fzf.log")"
  mv "$other_rows.saved" "$other_rows"

  # Marked while a group changed elsewhere: redrawn first, even showing it.
  : > "$TEST_ROOT/fzf.log"
  : > "$other_rows.groups"
  "$HOME/.tmuxinator/refresh_devws_pickers.sh" --marked dev-shop
  for attempt in $(seq 1 50); do grep -q '^pos|' "$TEST_ROOT/fzf.log" 2>/dev/null && break; sleep 0.1; done
  [ "$(logged)" = "reload-sync pos " ] || fail "the marked sidebar did not redraw first: $(cat "$TEST_ROOT/fzf.log")"

  # Leaving it (dev-notes shown now): its sidebar, hidden, goes back to its
  # own row, from the one you clicked to leave; coming back, it is there.
  : > "$TEST_ROOT/fzf.log"
  "$HOME/.tmuxinator/refresh_devws_pickers.sh" --marked dev-notes dev-shop
  for attempt in $(seq 1 50); do [ -s "$TEST_ROOT/fzf.log" ] && break; sleep 0.1; done
  [ "$(cat "$TEST_ROOT/fzf.log")" = "pos|pos($line)" ] ||
    fail "the sidebar of the workspace left did not go back to its own row: $(cat "$TEST_ROOT/fzf.log")"

  kill "$FAKE_FZF"
  FAKE_FZF=""
  rm -f "$socket" "$other_rows" "$other_rows".*
  tmux set-option -pu -t "$other" @devws_picker_rows
  tmux set-option -pu -t "$other" @devws_picker_socket
  tmux select-pane -t "$other" -T ''
}

# A repo with one workspace, and a folder outside git, get a heading too.
test_a_lone_workspace_gets_a_heading_too() {
  export DEVWS_PICKER_CURRENT=dev-notes
  "$SIDEBAR" --expand "$PLAIN_KEY"
  record "$NOTES_KEY" | grep -q 'notes (1)' || fail "the lone repo has no heading: $(record "$NOTES_KEY")"
  keys | grep -qx workspace:dev-plain || fail "the folder outside git is not under its heading: $(keys | tr '\n' ' ')"
  record workspace:dev-plain | grep -q '└ ' || fail "the folder outside git is not drawn under its heading: $(record workspace:dev-plain)"
}

test_a_repos_workspaces_are_listed_under_one_closed_heading
test_opening_a_heading_lists_its_workspaces_by_branch
test_the_group_you_are_in_starts_open
test_a_search_finds_a_workspace_inside_a_closed_group
test_a_workspace_matched_by_its_row_keeps_its_heading
test_closed_apps_are_grouped_by_unfinished_and_clean
test_workspaces_of_several_apps_hold_their_app_sessions
test_enter_on_a_heading_opens_and_closes_it
test_an_opened_group_stays_open_in_every_sidebar
test_opening_a_group_reuses_the_rows_just_drawn
test_the_other_sidebars_redraw_when_you_go_there
test_a_heading_click_does_not_wait_for_another_redraw
test_a_redraw_older_than_a_toggle_is_thrown_away
test_going_to_a_workspace_puts_its_sidebar_cursor_on_it
test_a_lone_workspace_gets_a_heading_too
printf 'Sidebar repo groups tests passed.\n'
