#!/usr/bin/env bash
# The branch folders under DEVWS_HOME that no workspace is open on, each with
# what is left in it: uncommitted changes, commits not pushed, a PR still
# open (or draft), commits pushed but not merged into the default branch with
# no PR; or "clean". The sidebar lists them in its CLOSED APPS group, so a
# workspace can be closed without losing track of its folder.
#
#   closed_folders.sh list               "<folder><TAB><repo><TAB><branch><TAB><why>"
#                                        per folder, <why> as "2 changes · PR open"
#                                        or "clean"
#   closed_folders.sh refresh <cache>    writes the list to <cache>; succeeds
#                                        only when it changed (the sidebar
#                                        redraws then)
#   closed_folders.sh update <cache> <folder>
#                                        checks only <folder> in <cache>: a
#                                        workspace just closed on it, or the
#                                        folder removed
#   closed_folders.sh cache              the sidebar's cache file
#   closed_folders.sh open <folder>      reopens it with the agent and editor
#                                        it had (recent.sh), else asks for them
#   closed_folders.sh changes <folder>   pages its status, unpushed commits
#                                        and diff
#   closed_folders.sh remove <folder>    asks, then removes the folder; the
#                                        branch is kept, git keeps tracked
#                                        changes
#   closed_folders.sh menu <folder>      the three above, to choose from

set -u

script_dir="$(cd "$(dirname "$0")" && pwd)"

die() {
  printf 'devws closed folders: %s\n' "$1" >&2
  exit 2
}

plural() {
  [ "$1" = 1 ] && printf '%s %s' "$1" "$2" || printf '%s %ss' "$1" "$2"
}

# What GitHub has of <folder>'s branch: its upstream, else its branch on
# origin, else the repo's default branch.
pushed_base() {
  local folder="$1" branch
  branch="$(git -C "$folder" branch --show-current 2>/dev/null)"
  if git -C "$folder" rev-parse --verify --quiet '@{upstream}' >/dev/null 2>&1; then
    printf '@{upstream}\n'
  elif [ -n "$branch" ] && git -C "$folder" rev-parse --verify --quiet "refs/remotes/origin/$branch" >/dev/null; then
    printf 'origin/%s\n' "$branch"
  else
    printf 'origin/%s\n' "$("$script_dir/github_repo.sh" default-branch "$folder")"
  fi
}

# How many commits on <folder>'s branch GitHub does not have.
not_pushed() {
  git -C "$1" rev-list --count "$(pushed_base "$1")..HEAD" 2>/dev/null || printf '0\n'
}

# Succeeds when <folder>'s branch has commits off the default branch and no
# merged or closed PR. A PR never asked about is asked for once (and kept,
# github_repo.sh): a squash merge leaves the commits off the default branch,
# so only the PR tells it is done. Unknown (offline) counts as merged: a
# wrong "not merged" would list a finished branch.
not_merged() {
  local folder="$1" pr="$2" default
  case "$pr" in merged | closed) return 1 ;; esac
  default="origin/$("$script_dir/github_repo.sh" default-branch "$folder")"
  git -C "$folder" rev-parse --verify --quiet "$default" >/dev/null || return 1
  [ "$(git -C "$folder" rev-list --count "$default..HEAD" 2>/dev/null || printf 0)" != 0 ] || return 1
  [ -n "$pr" ] || pr="$("$script_dir/github_repo.sh" pr-query "$folder" 2>/dev/null)" || return 1
  case "$pr" in merged | closed) return 1 ;; esac
}

# What is left in <folder>, or nothing when it is clean and done with.
why_unfinished() {
  local folder="$1" status changes pr ahead reasons=()
  status="$("$script_dir/worktree.sh" status "$folder" 2>/dev/null)" || return 0
  if [ "$status" != clean ]; then
    changes="$(grep -c . <<<"$status")"
    reasons+=("$(plural "$changes" change)")
  fi
  pr="$("$script_dir/github_repo.sh" pr "$folder" 2>/dev/null)"
  # A merged or closed PR's branch is done with, though a squash merge leaves
  # its commits off the default branch.
  case "$pr" in
    merged | closed) ;;
    *)
      ahead="$(not_pushed "$folder")"
      [ "$ahead" = 0 ] || reasons+=("$ahead not pushed")
      ;;
  esac
  case "$pr" in open | draft) reasons+=("PR $pr") ;; esac
  # Pushed, with no PR yet: GitHub has it, the default branch does not.
  if [ "${ahead:-0}" = 0 ] && [ "$pr" != open ] && [ "$pr" != draft ] && not_merged "$folder" "$pr"; then
    reasons+=("not merged")
  fi
  [ "${#reasons[@]}" -gt 0 ] || return 0
  local IFS='·'
  printf '%s' "${reasons[*]}" | sed 's/·/ · /g'
}

# The repo <folder> belongs to: a devws clone's, or the checkout's folder.
repo_name() {
  local common
  common="$(git -C "$1" rev-parse --path-format=absolute --git-common-dir 2>/dev/null)" || return 1
  basename "$(dirname "$common")"
}

# "<folder><TAB><repo><TAB><branch><TAB><why>"; <why> "clean" when nothing
# is left in it.
row() {
  local folder="$1" why
  why="$(why_unfinished "$folder")"
  printf '%s\t%s\t%s\t%s\n' "$folder" "$(repo_name "$folder")" "$(git -C "$folder" branch --show-current)" "${why:-clean}"
}

list() {
  local home open bare branch folder
  home="$("$script_dir/github_repo.sh" home)"
  open="$(tmux list-sessions -F '#{@devws_root}' 2>/dev/null)"
  for bare in "$home"/*/*/.bare; do
    [ -d "$bare" ] || continue
    while IFS=$'\t' read -r branch folder; do
      [ -d "$folder" ] || continue
      # devAgentics' lanes are worktrees of these repos too, elsewhere.
      case "$folder" in "$home"/*) ;; *) continue ;; esac
      grep -qxF "$folder" <<<"$open" && continue
      row "$folder"
    done < <("$script_dir/github_repo.sh" worktrees "$bare")
  done
}

# Seconds since <file> changed; large when there is none.
age() {
  local changed
  # GNU stat first: its -f is "file system status", which succeeds and
  # prints a report, so BSD's `stat -f %m` cannot come first.
  changed="$(stat -c %Y "$1" 2>/dev/null || stat -f %m "$1" 2>/dev/null)" || { printf '999999\n'; return; }
  printf '%s\n' $(($(date +%s) - changed))
}

# The whole list, for what changes with no workspace open: a PR merged, a
# branch pushed from elsewhere. Closing a workspace updates its folder at
# once (update), and the sidebar leaves out the open ones itself, so this
# runs rarely: at most every DEVWS_CLOSED_EVERY seconds (10 minutes), one at
# a time (<cache>.lock), at low priority. Under load git on every folder
# outlasted the sidebar's 30 seconds, and refreshes piled up beside its
# redraws. A lock left by a refresh that died goes after 5 minutes.
refresh() {
  local cache="$1" lock="$1.lock" rows before
  [ "$(age "$cache")" -ge "${DEVWS_CLOSED_EVERY:-600}" ] || return 1
  mkdir -p "$(dirname "$cache")"
  if ! mkdir "$lock" 2>/dev/null; then
    [ "$(age "$lock")" -ge 300 ] || return 1
    rmdir "$lock" 2>/dev/null
    mkdir "$lock" 2>/dev/null || return 1
  fi
  # Its path now: the function's variables are gone when the script exits.
  trap "rmdir $(printf '%q' "$lock") 2>/dev/null" EXIT
  before="$(cat "$cache" 2>/dev/null)"
  rows="$(nice -n 10 "$0" list)"
  # A workspace closed meanwhile (update) is newer than this list.
  [ "$before" = "$(cat "$cache" 2>/dev/null)" ] || return 1
  if [ "$rows" = "$before" ]; then
    # Checked: the wait counts from now.
    touch "$cache"
    return 1
  fi
  printf '%s\n' "$rows" > "$cache.$$" && mv "$cache.$$" "$cache"
}

update() {
  local cache="$1" folder="$2" rows
  mkdir -p "$(dirname "$cache")"
  rows="$(awk -F '\t' -v folder="$folder" 'NF && $1 != folder' "$cache" 2>/dev/null)"
  [ -d "$folder" ] && rows="$rows${rows:+$'\n'}$(row "$folder")"
  printf '%s\n' "$rows" | awk 'NF' > "$cache.$$" && mv "$cache.$$" "$cache"
}

cache_file() {
  local tmp="${TMPDIR:-/tmp}"
  printf '%s/devws-picker-cache-%s/closed.tsv\n' "${tmp%/}" "$(id -u)"
}

open_folder() {
  local folder="$1" agent editor
  [ -d "$folder" ] || die "no folder $folder"
  read -r agent editor <<<"$("$script_dir/recent.sh" get "$folder")"
  # shellcheck source=workspace_actions.sh
  . "$script_dir/workspace_actions.sh"
  start_workspace_at "$folder" "${agent:-}" "${editor:-}"
}

changes() {
  local folder="$1"
  [ -d "$folder" ] || die "no folder $folder"
  {
    printf '\033[1m%s\033[0m  %s\n\n' "$(git -C "$folder" branch --show-current)" "$folder"
    git -C "$folder" -c color.status=always status --short
    if [ "$(not_pushed "$folder")" != 0 ]; then
      printf '\n\033[1mNot pushed\033[0m\n'
      git -C "$folder" log --color=always --oneline "$(pushed_base "$folder")..HEAD"
    fi
    printf '\n'
    git -C "$folder" diff --color=always HEAD
  } | ${DEVWS_PAGER:-less -R}
}

remove() {
  local folder="$1" branch status answer untracked=""
  [ -d "$folder" ] || die "no folder $folder"
  branch="$(git -C "$folder" branch --show-current 2>/dev/null)"
  status="$("$script_dir/worktree.sh" status "$folder")" || return 2
  if [ "$status" != clean ]; then
    printf '%s\n' "$status" | head -n 10
    if grep -qv '^?? ' <<<"$status"; then
      printf '\nKeeping %s: it has uncommitted changes (above). Commit or discard them first.\n' "$folder"
      return 1
    fi
    printf '\nOnly untracked files (above) are left; they go with the folder.\n'
    untracked=--untracked
  fi
  printf 'Remove the folder %s? The branch %s is kept. [y/N] ' "$folder" "${branch:-(detached)}"
  read -r answer
  case "$answer" in y | Y | yes | Yes) ;; *) return 1 ;; esac
  "$script_dir/worktree.sh" remove "$folder" $untracked
}

menu() {
  local folder="$1" choice
  choice="$(printf '%s\n' '▶ Reopen' '≡ Show changes' '✕ Remove folder…' |
    "$script_dir/picker.sh" Folder "$(basename "$folder")")" || return 0
  case "$choice" in
    '▶ Reopen') open_folder "$folder" ;;
    '≡ Show changes') changes "$folder" ;;
    '✕ Remove folder…')
      printf '\033c'
      remove "$folder" || { printf 'Press Enter to return…'; read -r _; }
      update "$(cache_file)" "$folder"
      "$script_dir/refresh_devws_pickers.sh" >/dev/null 2>&1
      ;;
  esac
}

command="${1:-}"
[ "$#" -gt 0 ] && shift
case "$command" in
  list) list ;;
  refresh) [ -n "${1:-}" ] || die "no cache file given"; refresh "$1" ;;
  update) [ -n "${2:-}" ] || die "usage: closed_folders.sh update <cache> <folder>"; update "$1" "$2" ;;
  cache) cache_file ;;
  open) [ -n "${1:-}" ] || die "no folder given"; open_folder "$1" ;;
  changes) [ -n "${1:-}" ] || die "no folder given"; changes "$1" ;;
  remove) [ -n "${1:-}" ] || die "no folder given"; remove "$1" ;;
  menu) [ -n "${1:-}" ] || die "no folder given"; menu "$1" ;;
  *) die "usage: closed_folders.sh <list|refresh|update|cache|open|changes|remove|menu> …" ;;
esac
