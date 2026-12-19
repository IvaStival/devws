#!/usr/bin/env bash
# Redraw every devws sidebar in place: the workspaces or an agent's state
# changed. Picker panes identify themselves by title, so this works across all
# sessions without relying on fixed window/pane indexes.
#
#   refresh_devws_pickers.sh [--reload]
#   refresh_devws_pickers.sh --mark-groups [--except <pane>]
#                                  a repo group opened or closed: every other
#                                  sidebar is only marked (<rows>.groups);
#                                  redrawing them all at once made opening a
#                                  group slow
#   refresh_devws_pickers.sh --marked <session> [<left>]
#                                  (tmux.conf, on switching workspace, any
#                                  way) that workspace's sidebar redraws if
#                                  marked, with the rows it has
#                                  (DEVWS_PICKER_FAST), then puts its cursor
#                                  on the workspace's own row: else it stays
#                                  where it was left, a second bar beside
#                                  the current workspace's. The row is the
#                                  line fzf shows it on (asked over its
#                                  socket): rows counted apart from fzf
#                                  were off while a group opened. <left>'s
#                                  sidebar (the workspace you came from)
#                                  goes back to its own row too: else it
#                                  shows on the row you clicked to leave
#
# Every sidebar, on screen or not, so each is current when shown: its rows are
# drawn beside its fzf, which then reads them (session_picker.sh --redraw), so
# it never closes, flickers or stops answering keys and clicks; its cursor
# stays on its row. The mark stays when fzf is not listening yet, for it to
# redraw once it starts, and for a frozen workspace's, which redraws when it
# wakes (suspend_workspace.sh). --reload is the same; callers from before
# closed and restarted each sidebar without it.

set -u

picker="$(cd "$(dirname "$0")" && pwd)/session_picker.sh"

# <socket> <workspace>: the line its fzf shows the workspace on, if it does.
shown_line() {
  curl -s --max-time 2 --unix-socket "$1" 'http://localhost?limit=100000' 2>/dev/null |
    jq -r --arg workspace "$2" '
      first(.matches[] | (.text | split("\t")[0]) as $key
        | select($key == "workspace:" + $workspace or $key == "group:" + $workspace
                 # Its row in a workspace of several apps (in:<slug>:<session>).
                 or (($key | startswith("in:")) and ($key | endswith(":" + $workspace))))
        | .index + 1) // empty' 2>/dev/null
}

if [ "${1:-}" = --mark-groups ]; then
  except=""
  [ "${2:-}" != --except ] || except="${3:-}"
  tmux list-panes -a -F '#{pane_title}|#{pane_id}|#{@devws_picker_rows}' 2>/dev/null |
    while IFS='|' read -r pane_title pane rows_file; do
      [ "$pane_title" = devws-picker ] && [ -n "$rows_file" ] && [ "$pane" != "$except" ] || continue
      : > "$rows_file.groups"
    done
  exit 0
fi

# <session>: its sidebar's cursor on the session's own row, as fzf shows it.
point_sidebar() {
  tmux list-panes -s -t "=$1" -F '#{pane_title}|#{pane_id}|#{session_name}|#{@devws_picker_rows}|#{@devws_picker_socket}' 2>/dev/null |
    while IFS='|' read -r pane_title pane session rows_file socket; do
      [ "$pane_title" = devws-picker ] && [ -n "$rows_file" ] || continue
      # Not listening yet: it redraws once it starts, on its own row.
      if [ ! -S "$socket" ]; then
        [ ! -e "$rows_file.groups" ] || { rm -f "$rows_file.groups"; : > "$rows_file.stale"; }
        continue
      fi
      (
        export TMUX_PANE="$pane" DEVWS_PICKER_ROWS="$rows_file" DEVWS_PICKER_CURRENT="$session"
        line=""
        [ -e "$rows_file.groups" ] || line="$(shown_line "$socket" "$session")"
        # Marked, or not showing it (its group closed when drawn): redrawn
        # first, with the rows it has; the redraw opens the group you are in.
        if [ -z "$line" ]; then
          rm -f "$rows_file.groups"
          DEVWS_PICKER_FAST=1 "$picker" --redraw "$socket"
          line="$(shown_line "$socket" "$session")"
        fi
        [ -z "$line" ] || curl -s --max-time 2 --unix-socket "$socket" http://localhost -d "pos($line)"
      ) </dev/null >/dev/null 2>&1 &
    done
}

if [ "${1:-}" = --marked ]; then
  point_sidebar "${2:-}"
  # The workspace left: its sidebar, hidden now, goes back to its own row
  # from the one you clicked to leave, so it shows there when you return.
  [ -z "${3:-}" ] || [ "${3:-}" = "${2:-}" ] || point_sidebar "$3"
  exit 0
fi
tmux list-panes -a -F '#{pane_title}|#{pane_id}|#{session_name}|#{@devws_frozen}|#{@devws_picker_rows}|#{@devws_picker_socket}' 2>/dev/null |
  while IFS='|' read -r pane_title pane session frozen rows_file socket; do
    [ "$pane_title" = "devws-picker" ] && [ -n "$rows_file" ] || continue
    : > "$rows_file.stale"
    [ -z "$frozen" ] && [ -S "$socket" ] || continue
    # In the background: the agent's hook that changed the state must not
    # wait on the sidebars.
    TMUX_PANE="$pane" DEVWS_PICKER_ROWS="$rows_file" DEVWS_PICKER_CURRENT="$session" \
      "$picker" --redraw "$socket" </dev/null >/dev/null 2>&1 &
  done
exit 0
