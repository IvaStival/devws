#!/usr/bin/env bash
# Workspaces of app sessions: a working context (Orbit · ticket calls) that
# holds the app sessions it needs, one app on one branch each (what the rest
# of devws calls a workspace: its own agent and editor). One app session can
# be in several. Called a context here, as "workspace" means a tmux session
# everywhere else in the code; the UI says Workspace.
#
# Each is a folder, DEVWS_HOME/workspaces/<slug>, for organization only: its
# name in .devws-name and a link to each app's folder, named as the folder.
# The links are the data, and nothing here touches an app's folder.
#
#   contexts.sh list                     "<slug><TAB><name>" each
#   contexts.sh name <slug>              its name
#   contexts.sh apps <slug>              its apps' folders, one a line (a
#                                        folder since removed included)
#   contexts.sh of <folder>              the slugs holding <folder>
#   contexts.sh create <name>            a new one; prints its slug
#   contexts.sh rename <slug> <name>
#   contexts.sh add <slug> <folder>      links <folder> in, once
#   contexts.sh drop <slug> <folder>     unlinks it
#   contexts.sh delete <slug>            the folder and its links
#   contexts.sh new                      asks a name, then its apps
#   contexts.sh add-app <slug>           asks apps to add, until Done: the
#                                        app, then an open session, a branch
#                                        folder or a new branch
#   contexts.sh add-to <folder>          asks the workspace to add it to (or
#                                        a new one)
#   contexts.sh menu <slug>              add an app, rename, delete

set -u

script_dir="$(cd "$(dirname "$0")" && pwd)"
tab=$'\t'

die() {
  printf 'devws workspaces: %s\n' "$1" >&2
  exit 2
}

home() {
  "$script_dir/github_repo.sh" home
}

root() {
  printf '%s/workspaces\n' "$(home)"
}

folder_of() {
  local folder
  folder="$(root)/$1"
  [ -n "$1" ] && [ -f "$folder/.devws-name" ] || die "no workspace $1"
  printf '%s\n' "$folder"
}

slugify() {
  local slug
  slug="$(printf '%s' "$1" | tr '[:upper:]' '[:lower:]' | LC_ALL=C sed -e 's/[^a-z0-9]\{1,\}/-/g' -e 's/^-//' -e 's/-$//')"
  printf '%s\n' "${slug:-workspace}"
}

list() {
  local folder
  # Not */: the slash sorts calls-2/ before calls/.
  for folder in "$(root)"/*; do
    [ -f "$folder/.devws-name" ] || continue
    printf '%s\t%s\n' "$(basename "$folder")" "$(cat "$folder/.devws-name")"
  done
}

name() {
  cat "$(folder_of "$1")/.devws-name"
}

apps() {
  local folder link
  folder="$(folder_of "$1")" || exit
  for link in "$folder"/*; do
    [ -L "$link" ] && readlink "$link"
  done
  return 0
}

of() {
  local slug
  while IFS="$tab" read -r slug _; do
    [ -n "$slug" ] || continue
    apps "$slug" | grep -qxF "$1" && printf '%s\n' "$slug"
  done < <(list)
  return 0
}

create() {
  local name="$1" slug candidate count=1
  [ -n "$name" ] || die "no name given"
  slug="$(slugify "$name")"
  candidate="$slug"
  while [ -e "$(root)/$candidate" ]; do
    count=$((count + 1))
    candidate="$slug-$count"
  done
  mkdir -p "$(root)/$candidate" || die "cannot create $(root)/$candidate"
  printf '%s\n' "$name" > "$(root)/$candidate/.devws-name"
  printf '%s\n' "$candidate"
}

rename() {
  [ -n "$2" ] || die "no name given"
  printf '%s\n' "$2" > "$(folder_of "$1")/.devws-name"
}

add() {
  local folder target link count=1 name
  folder="$(folder_of "$1")" || exit
  target="$(cd "$2" 2>/dev/null && pwd -P)" || die "no folder $2"
  apps "$1" | grep -qxF "$target" && return 0
  # Named as the folder (app-feat-cart); another app's folder of that name
  # gets a number.
  name="$(basename "$target")"
  link="$folder/$name"
  while [ -e "$link" ] || [ -L "$link" ]; do
    count=$((count + 1))
    link="$folder/$name-$count"
  done
  ln -s "$target" "$link"
}

drop() {
  local folder link
  folder="$(folder_of "$1")" || exit
  for link in "$folder"/*; do
    [ -L "$link" ] && [ "$(readlink "$link")" = "$2" ] && rm "$link"
  done
  return 0
}

delete() {
  local folder link
  folder="$(folder_of "$1")" || exit
  for link in "$folder"/*; do
    [ -L "$link" ] && rm "$link"
  done
  rm -f "$folder/.devws-name"
  # Anything else put there is kept, with the folder.
  rmdir "$folder" 2>/dev/null || printf 'Kept %s: it holds other files.\n' "$folder" >&2
}

# --- Asked in the menus' popups ---

pick() {
  "$script_dir/picker.sh" "$@"
}

# "<label><TAB><path>": the repos devws manages (their .bare), then the
# folders it opened elsewhere.
app_choices() {
  local home bare folder
  home="$(home)"
  for bare in "$home"/*/*/.bare; do
    [ -d "$bare" ] || continue
    printf '%s  \033[2m%s\033[0m\t%s\n' "$(basename "$(dirname "$bare")")" "$(basename "$(dirname "$(dirname "$bare")")")" "$bare"
  done
  [ -r "$HOME/.devws-state/recent.tsv" ] || return 0
  while IFS="$tab" read -r folder _; do
    case "$folder" in "$home"/*) continue ;; esac
    [ -d "$folder" ] && printf '%s  \033[2m%s\033[0m\t%s\n' "$(basename "$folder")" "$folder" "$folder"
  done < "$HOME/.devws-state/recent.tsv"
}

# <bare>: its open sessions, then its other branch folders, then a new one.
branch_choices() {
  local bare="$1" open branch folder
  open="$(tmux list-sessions -F "#{session_name}${tab}#{@devws_root}" 2>/dev/null)"
  printf '＋ New branch…\tnew\n'
  while IFS="$tab" read -r branch folder; do
    [ -d "$folder" ] || continue
    if awk -F '\t' -v folder="$folder" '$2 == folder { found = 1 } END { exit !found }' <<<"$open"; then
      printf '\033[32m●\033[0m %s  \033[2mopen\033[0m\t%s\n' "$branch" "$folder"
    else
      printf '○ %s\t%s\n' "$branch" "$folder"
    fi
  done < <("$script_dir/github_repo.sh" worktrees "$bare")
}

# <bare>: a new branch's folder, as ⑂ New worktree workspace makes one; it
# is not opened.
new_branch() {
  local bare="$1" branch base folder
  read -e -r -p 'New branch name: ' branch || return 1
  [ -n "$branch" ] || return 1
  git check-ref-format --branch "$branch" >/dev/null 2>&1 || { printf 'Not a valid branch name: %s\n' "$branch" >&2; return 1; }
  # shellcheck source=workspace_actions.sh
  . "$script_dir/workspace_actions.sh"
  base=""
  if ! git -C "$bare" show-ref --quiet --verify "refs/heads/$branch" &&
    ! git -C "$bare" show-ref --quiet --verify "refs/remotes/origin/$branch"; then
    base="$(choose_base "$bare")" || return 1
  fi
  folder="$("$script_dir/worktree.sh" ensure "$bare" "$branch" ${base:+"$base"})" || return 1
  "$script_dir/shared_files.sh" link "$(dirname "$bare")" "$folder" >/dev/null 2>&1
  printf '%s\n' "$folder"
}

add_app() {
  local slug="$1" choice path folder
  folder_of "$slug" >/dev/null || exit
  while :; do
    printf '\033c' >&2
    printf 'Workspace %s: %s\n' "$(name "$slug")" "$(apps "$slug" | xargs -n 1 basename 2>/dev/null | paste -sd ' ' -)" >&2
    choice="$({ printf '✓ Done\t\n'; app_choices; } |
      pick App 'The app to add (Done when they are all in)' --delimiter="$tab" --with-nth=1)" || return 0
    path="${choice##*"$tab"}"
    [ -n "$path" ] || return 0
    if [ "$(basename "$path")" = .bare ]; then
      choice="$(branch_choices "$path" |
        pick Branch "$(basename "$(dirname "$path")"): an open session, a branch folder or a new branch" \
          --delimiter="$tab" --with-nth=1)" || continue
      folder="${choice##*"$tab"}"
      if [ "$folder" = new ]; then
        folder="$(new_branch "$path")" || continue
      fi
    else
      folder="$path"
    fi
    [ -n "$folder" ] && add "$slug" "$folder"
  done
}

new() {
  local name slug
  printf '\033c'
  printf 'New workspace: a working context with the apps it needs.\n\n'
  read -e -r -p 'Name (e.g. Orbit · ticket calls): ' name || return 0
  [ -n "$name" ] || return 0
  slug="$(create "$name")" || return
  add_app "$slug"
  refresh
}

add_to() {
  local folder="$1" choice slug
  choice="$({ printf '＋ New workspace…\tnew\n'; list | awk -F '\t' '{ print $2 "\t" $1 }'; } |
    pick Workspace "Add $(basename "$folder") to" --delimiter="$tab" --with-nth=1)" || return 0
  slug="${choice##*"$tab"}"
  if [ "$slug" = new ]; then
    local name
    read -e -r -p 'Name (e.g. Orbit · ticket calls): ' name || return 0
    [ -n "$name" ] || return 0
    slug="$(create "$name")" || return
  fi
  add "$slug" "$folder"
  refresh
}

menu() {
  local slug="$1" choice name answer
  choice="$(printf '%s\n' '＋ Add app…' '✎ Rename' '✕ Delete workspace…' |
    pick Workspace "$(name "$slug")")" || return 0
  case "$choice" in
    '＋ Add app…') add_app "$slug" ;;
    '✎ Rename')
      read -e -r -p 'New name: ' -i "$(name "$slug")" name || return 0
      [ -z "$name" ] || rename "$slug" "$name"
      ;;
    '✕ Delete workspace…')
      printf 'Delete the workspace %s? Its apps and their folders stay. [y/N] ' "$(name "$slug")"
      read -r answer
      case "$answer" in y | Y | yes | Yes) delete "$slug" ;; *) return 0 ;; esac
      ;;
  esac
  refresh
}

refresh() {
  "$script_dir/refresh_devws_pickers.sh" >/dev/null 2>&1 || true
}

command="${1:-}"
[ "$#" -gt 0 ] && shift
case "$command" in
  list) list ;;
  name) [ -n "${1:-}" ] || die "no workspace given"; name "$1" ;;
  apps) [ -n "${1:-}" ] || die "no workspace given"; apps "$1" ;;
  of) [ -n "${1:-}" ] || die "no folder given"; of "$1" ;;
  create) create "${1:-}" ;;
  rename) [ "$#" -eq 2 ] || die "usage: contexts.sh rename <slug> <name>"; rename "$1" "$2" ;;
  add) [ "$#" -eq 2 ] || die "usage: contexts.sh add <slug> <folder>"; add "$1" "$2" ;;
  drop) [ "$#" -eq 2 ] || die "usage: contexts.sh drop <slug> <folder>"; drop "$1" "$2" ;;
  delete) [ -n "${1:-}" ] || die "no workspace given"; delete "$1" ;;
  new) new ;;
  add-app) [ -n "${1:-}" ] || die "no workspace given"; add_app "$1" ;;
  add-to) [ -n "${1:-}" ] || die "no folder given"; add_to "$1" ;;
  menu) [ -n "${1:-}" ] || die "no workspace given"; menu "$1" ;;
  *) die "usage: contexts.sh <list|name|apps|of|create|rename|add|drop|delete|new|add-app|add-to|menu> …" ;;
esac
