#!/usr/bin/env bash
# Persistent devws sidebar: workspace switcher, plus the entry that opens the
# devws menu of workspace actions (devws_menu.sh).

set -u

# Absolute: fzf runs it again (--rows) from wherever it is.
picker_script="$(cd "$(dirname "$0")" && pwd)/$(basename "$0")"
tab="$(printf '\t')"

if ! command -v fzf >/dev/null 2>&1; then
  printf 'devws picker: fzf is required; run the devws installer and restart tmux.\n' >&2
  exit 127
fi

# The rows are drawn into rows_file with the spinner on its first frame (⠋).
# While fzf runs, nothing in this script polls: others talk to fzf through its
# socket (@devws_picker_socket). refresh_devws_pickers.sh --reload has it run
# "session_picker.sh --rows" when an agent's state changes, which redraws the
# rows in place. Between redraws, agent_spinner.sh turns the ⠋ of a sidebar on
# screen by reloading the drawn rows with each frame. fzf's info line is
# hidden: it animates a spinner of its own, ten frames a second, on reloads.
# So the git lookups run once per redraw and the cursor stays. A reload that came before fzf listened leaves
# rows_file.stale, which fzf checks once it starts.
#
#   session_picker.sh          the sidebar
#   session_picker.sh --rows   (fzf, internal) redraws the rows and prints them
#   session_picker.sh --position <workspace>
#                              (internal) its place among the rows, which the
#                              task headings count in
#   session_picker.sh --task-workspace <task>
#                              (internal) resolve a task after a live reload
#
# A workspace with a task (@devws_task, set by `devws open --task`) is listed
# under its task's heading, after the workspaces without one. An agent team's
# agents (@devagentics_agent) are listed under their workspace; Enter shows
# one (team_groups.sh go).
print_padded_row() {
  local style="$1"
  local width="$2"
  local text="$3"
  local padding=$((width - ${#text}))

  (( padding < 0 )) && padding=0
  printf '%b%s%*s\033[0m' "$style" "$text" "$padding" ""
}

# Expansion belongs to this picker pane; fzf reloads run as fresh processes.
picker_pane="${TMUX_PANE:-$(tmux display-message -p '#{pane_id}' 2>/dev/null)}"
# DEVWS_PICKER_CURRENT overrides the active workspace for tests.
picker_current="${DEVWS_PICKER_CURRENT:-$(tmux display-message -p '#S' 2>/dev/null)}"
picker_option() {
  tmux show-option -pqv -t "$picker_pane" "$1" 2>/dev/null
}
set_picker_option() {
  tmux set-option -p -t "$picker_pane" "$1" "$2" 2>/dev/null
}
set_expanded() {
  local key="$1" value="$2" entries
  entries="$(picker_option @devws_picker_expansion | awk -F '\t' -v key="$key" '$1 != key')"
  set_picker_option @devws_picker_expansion "$(printf '%s\n%s\t%s\n' "$entries" "$key" "$value")"
}
# Teams and groups start expanded, so every agent shows wherever you enter a
# team from; only a manual collapse hides them.
is_expanded() {
  local value
  [ -z "${picker_query:-}" ] || return 0
  value="$(printf '%s\n' "$picker_expansion" | awk -F '\t' -v key="$1" '$1 == key { print $2 }')"
  [ "$value" != closed ]
}
# A repo's group (repo:<folder>) starts closed instead: every workspace is
# in one, and open ones would fill the sidebar. The one you are in opens.
# Kept for every sidebar at once (the server's @devws_repo_expansion): each
# workspace has its own sidebar, and a group opened in one would show closed
# again in the next.
set_repo_expanded() {
  local key="$1" value="$2" entries
  entries="$(tmux show-option -gqv @devws_repo_expansion 2>/dev/null | awk -F '\t' -v key="$key" 'NF && $1 != key')"
  tmux set-option -g @devws_repo_expansion "$(printf '%s\n%s\t%s\n' "$entries" "$key" "$value")" 2>/dev/null
  repo_expansion="$(tmux show-option -gqv @devws_repo_expansion 2>/dev/null)"
}
is_repo_expanded() {
  [ -z "${picker_query:-}" ] || return 0
  # In bash, not awk: it is asked for every repo on every redraw.
  case $'\n'"${repo_expansion:-}"$'\n' in
    *$'\n'"repo:$1"$'\t'open$'\n'*) return 0 ;;
    *$'\n'"repo:$1"$'\t'closed$'\n'*) return 1 ;;
  esac
  # The unfinished closed apps are what you look for: open at first.
  [ "$1" = @closed-unfinished ]
}
# <folder>: the repo it belongs to, the same for its main folder and every
# worktree: the folder holding its git dir (a devws clone's .bare, a
# checkout's .git), or the git dir itself for any other bare repo.
repo_of() {
  local common
  common="$(git -C "$1" rev-parse --path-format=absolute --git-common-dir 2>/dev/null)" || return 1
  case "$common" in
    */.bare | */.git) printf '%s\n' "${common%/*}" ;;
    *) printf '%s\n' "$common" ;;
  esac
}
# <session>: sets root, agent_state, frozen, agent, editor, team_of and
# needs_reopen from the redraw's one list of the workspaces, in bash: a tmux
# call for each workspace made every redraw, and opening a group, slower.
session_fields() {
  local line name task group template
  root="" agent_state="" frozen="" agent="" editor="" team_of="" needs_reopen=""
  while IFS= read -r line; do
    [ "${line%%"$tab"*}" = "$1" ] || continue
    # A separator that is not whitespace: read would merge empty fields.
    IFS=$'\037' read -r name task team_of group root template editor agent_state frozen agent needs_reopen \
      <<<"${line//"$tab"/$'\037'}"
    return 0
  done <<<"$session_snapshot"
}

# "<session><TAB><repo>" for each dev workspace with a folder. Each folder's
# repo is looked up once and remembered (picker_cache/repos.tsv): it never
# changes, and git for every workspace on every redraw made opening a group
# slow.
repo_sessions() {
  local session root repo
  mkdir -p "$picker_cache" && touch "$picker_cache/repos.tsv"
  # One awk for every workspace, with the repos already known; read would
  # not do: a tab is whitespace to it, which would merge the empty fields.
  while IFS="$tab" read -r session root repo; do
    if [ -z "$repo" ]; then
      # A folder outside git is a group of its own.
      repo="$(repo_of "$root")" || repo="${root%/}"
      printf '%s\t%s\n' "$root" "$repo" >> "$picker_cache/repos.tsv"
    fi
    printf '%s\t%s\n' "$session" "$repo"
  done < <(printf '%s\n' "$session_snapshot" | awk -F '\t' '
    # By name: NR == FNR would hold for every line while the file is empty.
    FILENAME == ARGV[1] { known[$1] = $2; next }
    $1 ~ /^dev-/ && $5 != "" {
      repo = ""
      if ($5 in known) repo = known[$5]
      print $1 "\t" $5 "\t" repo
    }' "$picker_cache/repos.tsv" -)
}
# "<slug><TAB><name><TAB><folder>" per app of each workspace of several apps
# (contexts.sh), "<slug><TAB><name><TAB>" for one with none: read here, in
# bash and one readlink a workspace, as it is asked on every redraw.
context_rows() {
  local root folder name link
  local -a links
  root="$(devws_home)/workspaces"
  for folder in "$root"/*; do
    [ -f "$folder/.devws-name" ] || continue
    name="$(< "$folder/.devws-name")"
    links=()
    for link in "$folder"/*; do
      [ -L "$link" ] && links+=("$link")
    done
    if [ "${#links[@]}" -eq 0 ]; then
      printf '%s\t%s\t\n' "${folder##*/}" "$name"
      continue
    fi
    readlink "${links[@]}" | while IFS= read -r link; do
      printf '%s\t%s\t%s\n' "${folder##*/}" "$name" "$link"
    done
  done
}

# DEVWS_HOME as github_repo.sh home reads it, without a process a redraw.
devws_home() {
  local folder="${DEVWS_HOME:-~/.devws}"
  case "$folder" in
    "~") folder="$HOME" ;;
    "~/"*) folder="$HOME/${folder#\~/}" ;;
  esac
  printf '%s' "${folder%/}"
}

prepare_expansion() {
  local previous team repo root slug
  session_snapshot="$(tmux list-sessions -F "#{session_name}${tab}#{@devws_task}${tab}#{@devws_team_of}${tab}#{@devws_group}${tab}#{@devws_root}${tab}#{@devws_template}${tab}#{@devws_editor}${tab}#{@devws_agent_state}${tab}#{@devws_frozen}${tab}#{@devws_agent}${tab}#{@devws_needs_reopen}" 2>/dev/null)"
  repo_snapshot="$(repo_sessions)"
  group_snapshot="$(group_order)"
  pane_snapshot="$(tmux list-panes -a -F "#{session_name}${tab}#{pane_id}${tab}#{@devagentics_agent}${tab}#{@devws_pane_state}${tab}#{@devws_role}${tab}#{@devws_model}${tab}#{@devws_model_configured}" 2>/dev/null)"
  team_snapshot="$(team_sessions)"
  context_snapshot="$(context_rows)"
  # The closed folders, as the background refresh found them (refresh_states):
  # git on each folder here made every redraw slow. A folder a workspace is
  # open on again leaves it at once, and one in a workspace of several apps
  # is listed there instead.
  closed_snapshot="$({
    printf '%s\n' "$session_snapshot" | awk -F '\t' '$5 != "" { print $5 }'
    printf '%s\n' "$context_snapshot" | awk -F '\t' '$3 != "" { print $3 }'
  } | awk -F '\t' '
    FILENAME == "-" { taken[$1] = 1; next }
    NF && !($1 in taken)' - "$picker_cache/closed.tsv" 2>/dev/null)"
  previous="$(picker_option @devws_picker_current)"
  if [ "$previous" != "$picker_current" ]; then
    set_picker_option @devws_picker_current "$picker_current"
    set_expanded "$picker_current" open
    team="$(tmux display-message -p -t "=$picker_current:" '#{@devws_team_of}' 2>/dev/null)"
    [ -z "$team" ] || set_expanded "$team" open
    repo="$(printf '%s\n' "$repo_snapshot" | awk -F '\t' -v session="$picker_current" '$1 == session { print $2; exit }')"
    [ -z "$repo" ] || set_repo_expanded "repo:$repo" open
    # And every workspace of several apps holding it.
    root="$(printf '%s\n' "$session_snapshot" | awk -F '\t' -v session="$picker_current" '$1 == session { print $5; exit }')"
    if [ -n "$root" ]; then
      while IFS= read -r slug; do
        [ -z "$slug" ] || set_repo_expanded "repo:@ctx:$slug" open
      done < <(printf '%s\n' "$context_snapshot" | awk -F '\t' -v root="$root" '$3 == root { print $1 }')
    fi
  fi
  repo_expansion="$(tmux show-option -gqv @devws_repo_expansion 2>/dev/null)"
  picker_query="$(picker_option @devws_picker_query)"
  picker_expansion="$(picker_option @devws_picker_expansion)"
}

# Hidden search text lets fzf retain parent paths when a descendant matches.
search_text() {
  printf '%s ' "$1"
  printf '%s\n' "$session_snapshot" | awk -F '\t' -v session="$1" '$1 == session || $3 == session { printf "%s ", $4 }'
  team_panes "$1" | awk -F '\t' '{ printf "%s %s %s %s %s ", $1, $3, $4, $6, $7 }'
}
# Both the summary and search index use one pane snapshot per redraw, rather
# than adding tmux requests for each workspace, group, and descendant.
team_panes() {
  printf '%s\n' "$pane_snapshot" | group_rows="$group_snapshot" awk -F '\t' -v session="$1" '
    BEGIN {
      members[session] = 1
      count = split(ENVIRON["group_rows"], rows, "\n")
      for (row_index = 1; row_index <= count; row_index++) {
        split(rows[row_index], fields, "\t")
        if (fields[1] == session) members[fields[2]] = 1
      }
    }
    $1 in members'
}
activity_counts() {
  team_panes "$1" | awk -F '\t' '
    $4 == "working" { working++ }
    $4 == "waiting" { waiting++ }
    END {
      if (working) printf " ⠋%d", working
      if (waiting) printf " ●%d", waiting
    }'
}

# The rows in order, as "workspace<TAB><session>", "task<TAB><id>",
# "group<TAB><session><TAB><place>" and "agent<TAB><pane><TAB><place>": the
# workspaces without a task, then each task's heading and its workspaces. An
# agent team's workspace is followed by its peeked agents (place "peeked"),
# then a tree of its groups' workspaces (team_groups.sh), each with its
# agents; the last group's rows have place "last", the others "mid". The
# order the rows are drawn in and fzf's cursor is placed by.
row_order() {
  local kind name groups group place index
  local -a team_groups
  groups="$group_snapshot"
  local repo_open=0 closed_open=0
  workspace_order | while IFS="$tab" read -r kind name place; do
    if [ "$kind" = repo ] && [ "$place" = in-closed ]; then
      # A group inside CLOSED APPS: shown, and open, only while it is.
      [ "$closed_open" = 1 ] || continue
      repo_open=1
      is_repo_expanded "$name" || repo_open=0
    elif [ "$kind" = repo ]; then
      repo_open=1
      is_repo_expanded "$name" || repo_open=0
      [ "$name" != @closed ] || closed_open="$repo_open"
    fi
    case "$place" in repo | repo-last) [ "$repo_open" = 1 ] || continue ;; esac
    printf '%s\t%s\t%s\n' "$kind" "$name" "$place"
    [ "$kind" = workspace ] || continue
    is_expanded "$name" || continue
    agents_in "$name" | sed "s/^/agent${tab}/; s/\$/${tab}peeked/"
    team_groups=()
    while IFS="$tab" read -r _ group; do
      [ -n "$group" ] && team_groups+=("$group")
    done < <(awk -F '\t' -v team="$name" '$1 == team' <<<"$groups")
    for index in "${!team_groups[@]}"; do
      place=mid
      [ "$index" -eq $((${#team_groups[@]} - 1)) ] && place=last
      printf 'group\t%s\t%s\n' "${team_groups[$index]}" "$place"
      is_expanded "${team_groups[$index]}" || continue
      agents_in "${team_groups[$index]}" | sed "s/^/agent${tab}/; s/\$/${tab}${place}/"
    done
  done
}

# A workspace's team agents (@devagentics_agent), one pane per line.
agents_in() {
  printf '%s\n' "$pane_snapshot" | awk -F '\t' -v session="$1" '$1 == session && $3 != "" { print $2 }'
}

# "<team><TAB><group workspace>" for the groups of teams that are open:
# Seniors first, then the Floor's (Floor, Floor 2…), then any other.
group_order() {
  printf '%s\n' "$session_snapshot" |
    awk -F '\t' '
      { open[$1] = 1; team[NR] = $3; group[NR] = $4; name[NR] = $1 }
      END {
        for (row = 1; row <= NR; row++) {
          if (team[row] == "" || !(team[row] in open)) continue
          rank = tolower(group[row]) == "seniors" ? 1 : (tolower(group[row]) == "floor" ? 2 : 3)
          printf "%s\t%s\t%s\t%s\n", team[row], rank, group[row], name[row]
        }
      }' | LC_ALL=C sort -t "$tab" -k1,1 -k2,2n -k3,3 -k4,4 | cut -f1,4
}

# The workspaces and task headings, in a section each ("section<TAB><name>",
# shown only with something in it): the system monitor (system.yml), the dev
# workspaces with the tasks a program grouped, then the agent teams. A
# group's workspace is not listed here while its team's is open (row_order
# lists it under the team). A task with an agent team has no heading of its
# own: the team's workspace leads it (place "heading"), so the project is not
# listed twice.
workspace_order() {
  printf '%s\n' "$session_snapshot" |
    awk -F '\t' '
      { open[$1] = 1; rows[NR] = $0 }
      END {
        for (row = 1; row <= NR; row++) {
          split(rows[row], field, "\t")
          if (field[3] != "" && (field[3] in open)) continue
          print field[1] "\t" field[2] "\t" field[6] "\t" field[5]
        }
      }' |
    teams="$team_snapshot" repos="$repo_snapshot" closed="$closed_snapshot" contexts="$context_snapshot" awk -F '\t' '
      BEGIN {
        # Workspaces of several apps: "<slug><TAB><name><TAB><folder>" a
        # line, in order; a folder in one is listed there, not by repo.
        count = split(ENVIRON["contexts"], context_list, "\n")
        for (i = 1; i <= count; i++) {
          split(context_list[i], context_fields, "\t")
          if (context_fields[1] == "") continue
          if (!(context_fields[1] in context_seen)) { context_seen[context_fields[1]] = 1; context_order[++contexts] = context_fields[1] }
          if (context_fields[3] == "") continue
          context_folders[context_fields[1]] = context_folders[context_fields[1]] context_fields[3] "\n"
          in_context[context_fields[3]] = 1
        }
        count = split(ENVIRON["teams"], team_list, "\n")
        for (i = 1; i <= count; i++) team[team_list[i]] = 1
        count = split(ENVIRON["repos"], repo_list, "\n")
        for (i = 1; i <= count; i++) {
          split(repo_list[i], pair, "\t")
          repo[pair[1]] = pair[2]
        }
      }
      $1 !~ /^dev-/ { next }
      $3 == "system" { systems[++system_count] = $1; next }
      $2 == "" && ($1 in team) { lone_teams[++lone_team_count] = $1; next }
      $2 == "" && $4 != "" && ($4 in in_context) { context_session[$4] = $1; next }
      $2 == "" { plain[++plains] = $1; next }
      {
        if (!seen[$2]++) order[++tasks] = $2
        if (($1 in team) && !($2 in leader)) leader[$2] = $1
        else members[$2] = members[$2] $1 "\t"
      }
      function task_rows(t,    n, i, list) {
        if (order[t] in leader) print "workspace\t" leader[order[t]] "\theading"
        else print "task\t" order[t]
        n = split(members[order[t]], list, "\t")
        for (i = 1; i < n; i++) print "workspace\t" list[i]
      }
      END {
        if (system_count) print "section\tsystem"
        for (i = 1; i <= system_count; i++) print "workspace\t" systems[i]
        if (contexts) print "section\tcontexts"
        for (c = 1; c <= contexts; c++) {
          slug = context_order[c]
          print "repo\t@ctx:" slug
          n = split(context_folders[slug], folder_list, "\n")
          for (i = 1; i < n; i++) {
            place = (i == n - 1 ? "repo-last" : "repo")
            if (folder_list[i] in context_session) print "in\t" slug ":" context_session[folder_list[i]] "\t" place
            else print "infolder\t" slug ":" folder_list[i] "\t" place
          }
        }
        for (t = 1; t <= tasks; t++) if (!(order[t] in leader)) led_by_program++
        if (plains || led_by_program) print "section\tworkspaces"
        # Each repo: a heading where its first one was, its workspaces under
        # it ("repo", the last "repo-last"). A workspace with no folder has
        # none.
        for (i = 1; i <= plains; i++) if (plain[i] in repo) in_repo[repo[plain[i]]]++
        for (i = 1; i <= plains; i++) {
          key = ""
          if (plain[i] in repo) key = repo[plain[i]]
          if (key == "") { print "workspace\t" plain[i]; continue }
          if (listed[key]++) continue
          repo_members = ""; shown = 0
          for (j = i; j <= plains; j++) if ((plain[j] in repo) && repo[plain[j]] == key) repo_members = repo_members (repo_members == "" ? "" : ",") plain[j]
          print "repo\t" key "\t" repo_members
          for (j = i; j <= plains; j++) {
            if (!(plain[j] in repo) || repo[plain[j]] != key) continue
            print "workspace\t" plain[j] "\t" (++shown == in_repo[key] ? "repo-last" : "repo")
          }
        }
        for (t = 1; t <= tasks; t++) if (!(order[t] in leader)) task_rows(t)
        # The closed folders with work left: a heading of their own, opened
        # and closed as a repo'"'"'s is.
        closed_count = split(ENVIRON["closed"], closed_list, "\n")
        while (closed_count && closed_list[closed_count] == "") closed_count--
        # Inside, a group of the unfinished ones and one of the clean ones
        # ("in-closed": shown only while the outer heading is open).
        if (closed_count) print "repo\t@closed"
        unfinished_count = clean_count = 0
        for (i = 1; i <= closed_count; i++) {
          split(closed_list[i], closed_fields, "\t")
          if (closed_fields[4] == "clean") clean[++clean_count] = closed_fields[1]
          else unfinished[++unfinished_count] = closed_fields[1]
        }
        if (unfinished_count) print "repo\t@closed-unfinished\tin-closed"
        for (i = 1; i <= unfinished_count; i++) print "closed\t" unfinished[i] "\t" (i == unfinished_count ? "repo-last" : "repo")
        if (clean_count) print "repo\t@closed-clean\tin-closed"
        for (i = 1; i <= clean_count; i++) print "closed\t" clean[i] "\t" (i == clean_count ? "repo-last" : "repo")
        if (lone_team_count || tasks > led_by_program) print "section\tteams"
        for (i = 1; i <= lone_team_count; i++) print "workspace\t" lone_teams[i]
        for (t = 1; t <= tasks; t++) if (order[t] in leader) task_rows(t)
      }'
}

# The agent teams' workspaces, one per line: started from the agentic
# template, holding the team's log, or with groups of their own.
team_sessions() {
  {
    printf '%s\n' "$session_snapshot" | awk -F '\t' '$6 == "agentic" || $7 == "agent team" { print $1 } $3 != "" { print $3 }'
    printf '%s\n' "$pane_snapshot" | awk -F '\t' '$5 == "team-log" { print $1 }'
  } | sort -u
}

# The project a task's workspaces are in: their folders' names.
task_project() {
  printf '%s\n' "$session_snapshot" | awk -F '\t' -v task="$1" '
    $2 == task && $5 != "" && !seen[$5]++ { sub(/\/+$/, "", $5); count = split($5, parts, "/"); names = names sep parts[count]; sep = ", " }
    END { print names }'
}

truncate_label() {
  local text="$1" room="$2"
  if [ "$room" -le 0 ]; then return; fi
  if [ "${#text}" -gt "$room" ]; then
    printf '%s…' "${text:0:$((room - 1))}"
  else
    printf '%s' "$text"
  fi
}

# Model metadata has its own dim line and never consumes the name's budget.
# Wrap long model identifiers instead of silently clipping their version suffix.
# The prefix begins each line: spaces, or a tree's guide (`    │    `) so the
# tree stays drawn down to the next group.
model_lines() {
  local model="$1" prefix="$2" room="$3" content_width
  [ -n "$model" ] || return 0
  (( ${#prefix} < room )) || prefix=""
  content_width=$((room - ${#prefix}))
  (( content_width > 0 )) || content_width=1
  while [ -n "$model" ]; do
    printf '\n\033[2m%s%s\033[0m' "$prefix" "${model:0:content_width}"
    model="${model:content_width}"
  done
}

# An agent of a team: its id and state, in the tree of its team's groups, or
# under the team's workspace when peeked there.
agent_row() {
  local pane="$1" place="$2" id agent_state mark mark_plain session team model prefix label
  IFS='|' read -r session id agent_state model <<< "$(printf '%s\n' "$pane_snapshot" |
    awk -F '\t' -v pane="$pane" '$2 == pane { print $1 "|" $3 "|" $4 "|" ($6 != "" ? $6 : $7) }')"
  case "$agent_state" in
    working) mark=" ⠋"; mark_plain=" ⠋" ;;
    waiting) mark=" \033[33m● needs you\033[0;2m"; mark_plain=" ● needs you" ;;
    done) mark=" \033[32m✓ done\033[0;2m"; mark_plain=" ✓ done" ;;
    *) mark=""; mark_plain="" ;;
  esac
  team="$(printf '%s\n' "$group_snapshot" | awk -F '\t' -v session="$session" '$2 == session { print $1 }')"
  case "$place" in
    peeked) prefix="    ◦ " ;;
    last) prefix="       ◦ " ;;
    *) prefix="    │  ◦ " ;;
  esac
  if [ "${row_width:-80}" -lt 32 ]; then
    prefix="    "
    case "$agent_state" in
      working) mark=" ⠋"; mark_plain=" ⠋" ;;
      waiting) mark=" \033[33m●\033[0m"; mark_plain=" ●" ;;
      done) mark=" \033[32m✓\033[0m"; mark_plain=" ✓" ;;
    esac
  fi
  label="$(truncate_label "$id" "$((${row_width:-80} - ${#prefix} - ${#mark_plain}))")"
  printf 'agent:%s\t\033[2m%s\033[0m%s%b\033[0m' "$pane" "$prefix" "$label" "$mark"
  # Under a group with another below it, the model line carries the │ on.
  local model_prefix
  model_prefix="$(printf '%*s' "${#prefix}" '')"
  [[ "$prefix" == "    │"* ]] && model_prefix="    │${model_prefix:5}"
  model_lines "$model" "$model_prefix" "${row_width:-80}"
  printf '\t%s %s %s %s %s ' "$session" "$team" "$id" "$agent_state" "$model"
  printf '%s\n' "$session_snapshot" | awk -F '\t' -v session="$session" '$1 == session { printf "%s", $4 }'
  printf '\0'
}

# A group's workspace in its team's tree: ├ Seniors, └ Floor 2 for the last;
# ● while one of its agents waits; highlighted when you are in it.
group_row() {
  local session="$1" place="$2" current="$3" row_width="$4" team group alert number branch="├" mark="" mark_plain="" indent="    "
  IFS='|' read -r team group alert <<< "$(tmux display-message -p -t "=$session:" \
    '#{@devws_team_of}|#{@devws_group}|#{@devws_tab_alert}' 2>/dev/null)"
  # dev-app-floor-2 is Floor 2 (team_groups.sh names them so).
  number="${session#"$team-$(printf '%s' "$group" | tr '[:upper:] ' '[:lower:]-')"}"
  case "$number" in -[0-9]*) group="$group ${number#-}" ;; esac
  [ "$place" = last ] && branch="└"
  if is_expanded "$session"; then group="▾ $group"; else group="▸ $group"; fi
  mark_plain="$(activity_counts "$session")"
  mark="$mark_plain"
  [ -n "$mark_plain" ] || { [ -z "$alert" ] || { mark=" ●"; mark_plain=" ●"; }; }
  [ "$row_width" -ge 32 ] || indent="  "
  printf 'group:%s\t' "$session"
  if [ "$session" = "$current" ]; then
    print_padded_row '\033[1;37;48;5;238m' "$row_width" "$indent$branch $group$mark_plain"
  else
    printf '%s\033[2m%s\033[0m %s%b' "$indent" "$branch" "$group" "$mark"
  fi
  printf '\t%s\0' "$(search_text "$session")"
}

# A repo's heading: ▸ shop (3) in bold green, with how many of its agents
# work (⠋), wait for you (●) or are done (✓); highlighted, while closed, when
# you are in one of its workspaces. <members>: its workspaces, comma-separated.
repo_row() {
  local repo="$1" members="$2" current="$3" row_width="$4" name count disclosure="▸" marks="" member
  local working=0 waiting=0 done=0 here=0
  name="${repo##*/}"
  IFS=',' read -r -a member_list <<<"$members"
  count="${#member_list[@]}"
  for member in "${member_list[@]}"; do
    [ "$member" != "$current" ] || here=1
  done
  # Its agents' states, from the redraw's one list of the workspaces.
  read -r working waiting done <<<"$(printf '%s\n' "$session_snapshot" | awk -F '\t' -v members=",$members," '
    index(members, "," $1 ",") { count[$8]++ }
    END { print count["working"] + 0, count["waiting"] + 0, count["done"] + 0 }')"
  [ "$working" = 0 ] || marks="$marks ⠋$working"
  [ "$waiting" = 0 ] || marks="$marks ●$waiting"
  [ "$done" = 0 ] || marks="$marks ✓$done"
  is_repo_expanded "$repo" && disclosure="▾"
  name="$(truncate_label "$name" "$((row_width - 6 - ${#count} - ${#marks}))")"
  printf 'repo:%s\t' "$repo"
  if [ "$here" = 1 ] && [ "$disclosure" = "▸" ]; then
    print_padded_row '\033[1;37;48;5;238m' "$row_width" "$disclosure $name ($count)$marks"
  else
    printf '\033[1;32m%s %s\033[0m \033[2m(%s)\033[0m%s' "$disclosure" "$name" "$count" "$marks"
  fi
  # Its workspaces' names: a search matching one keeps the heading above it.
  printf '\t%s %s\0' "$name" "${members//,/ }"
}

# The closed apps' heading: ▸ CLOSED APPS (3), as a section's
# but opening and closing as a repo's (repo:@closed). Its search text lists
# their folders, so a search matching one keeps it.
closed_heading_row() {
  local disclosure="▸" count folders
  count="$(grep -c . <<<"$closed_snapshot")"
  folders="$(cut -f1 <<<"$closed_snapshot" | sed 's/^/closed:/' | tr '\n' ' ')"
  is_repo_expanded @closed && disclosure="▾"
  printf 'repo:@closed\t\n\033[2m%s CLOSED APPS (%s)\033[0m' "$disclosure" "$count"
  printf '\tclosed apps %s\0' "$folders"
}

# <unfinished|clean>: a group inside it, ▾ Unfinished (2), with its folders
# as its search text.
closed_group_row() {
  local group="$1" disclosure="▸" title rows folders
  if [ "$group" = clean ]; then
    title=Clean
    rows="$(awk -F '\t' '$4 == "clean"' <<<"$closed_snapshot")"
  else
    title=Unfinished
    rows="$(awk -F '\t' 'NF && $4 != "clean"' <<<"$closed_snapshot")"
  fi
  folders="$(cut -f1 <<<"$rows" | sed 's/^/closed:/' | tr '\n' ' ')"
  is_repo_expanded "@closed-$group" && disclosure="▾"
  printf 'repo:@closed-%s\t  \033[1m%s %s\033[0m \033[2m(%s)\033[0m' "$group" "$disclosure" "$title" "$(grep -c . <<<"$rows")"
  printf '\t%s %s\0' "$group" "$folders"
}

# A closed folder (closed_folders.sh): its repo and branch, yellow ● with
# work left in it or green ✓ when clean, as a workspace's; dim below, what
# is left.
closed_row() {
  local folder="$1" place="$2" repo branch why tree="├" under="│" mark="\033[33m●\033[0m"
  IFS="$tab" read -r _ repo branch why < <(awk -F '\t' -v folder="$folder" '$1 == folder' <<<"$closed_snapshot")
  [ "$place" = repo-last ] && { tree="└"; under=" "; }
  [ "$why" != clean ] || mark="\033[32m✓\033[0m"
  printf 'closed:%s\t    \033[2m%s\033[0m %b %s · %s\n    \033[2m%s   %s\033[0m' \
    "$folder" "$tree" "$mark" "$repo" "$branch" "$under" "$why"
  printf '\t%s %s %s\0' "$repo" "$branch" "$why"
}

# A workspace of several apps (contexts.sh): ▸ Orbit · tickets (5) in bold,
# with how many of its open app sessions' agents work (⠋), wait for you (●)
# or are done (✓), as a repo's heading. Its search text lists its rows.
context_row() {
  local slug="$1" row_width="$2" name count disclosure="▸" marks="" sessions keys working waiting done
  name="$(awk -F '\t' -v slug="$slug" '$1 == slug { print $2; exit }' <<<"$context_snapshot")"
  count="$(awk -F '\t' -v slug="$slug" '$1 == slug && $3 != ""' <<<"$context_snapshot" | grep -c .)"
  # Its open app sessions: those whose folder is one of its apps.
  sessions="$(awk -F '\t' -v slug="$slug" '
    FNR == NR { if ($1 == slug && $3 != "") app[$3] = 1; next }
    $5 != "" && ($5 in app) { print $1 "\t" $8 }' <(printf '%s\n' "$context_snapshot") <(printf '%s\n' "$session_snapshot"))"
  read -r working waiting done <<<"$(awk -F '\t' '{ count[$2]++ } END { print count["working"] + 0, count["waiting"] + 0, count["done"] + 0 }' <<<"$sessions")"
  [ "$working" = 0 ] || marks="$marks ⠋$working"
  [ "$waiting" = 0 ] || marks="$marks ●$waiting"
  [ "$done" = 0 ] || marks="$marks ✓$done"
  is_repo_expanded "@ctx:$slug" && disclosure="▾"
  name="$(truncate_label "$name" "$((row_width - 6 - ${#count} - ${#marks}))")"
  keys="$(awk -F '\t' -v slug="$slug" '
    FNR == NR { if ($5 != "") session[$5] = $1; next }
    $1 == slug && $3 != "" { print (($3 in session) ? "in:" slug ":" session[$3] : "infolder:" slug ":" $3) }' \
    <(printf '%s\n' "$session_snapshot") <(printf '%s\n' "$context_snapshot") | tr '\n' ' ')"
  printf 'repo:@ctx:%s\t\033[1;36m%s %s\033[0m \033[2m(%s)\033[0m%s' "$slug" "$disclosure" "$name" "$count" "$marks"
  printf '\t%s %s\0' "$name" "$keys"
}

# An app of a workspace of several apps with no session open: dim ○ and its
# repo and branch (from the closed folders' list, else its folder's name);
# ✗ when its folder is gone.
context_folder_row() {
  local slug="$1" folder="$2" place="$3" tree="├" under="│" repo branch why label
  [ "$place" = repo-last ] && { tree="└"; under=" "; }
  IFS="$tab" read -r _ repo branch why < <(awk -F '\t' -v folder="$folder" '$1 == folder' "$picker_cache/closed.tsv" 2>/dev/null)
  label="${repo:-${folder##*/}}${branch:+ · $branch}"
  if [ ! -d "$folder" ]; then
    printf 'infolder:%s:%s\t  \033[2m%s ✗ %s · folder missing\033[0m' "$slug" "$folder" "$tree" "${folder##*/}"
  else
    printf 'infolder:%s:%s\t  \033[2m%s ○ %s\n  %s   not open%s\033[0m' "$slug" "$folder" "$tree" "$label" "$under" "${why:+ · $why}"
  fi
  printf '\t%s %s\0' "$label" "${folder##*/}"
}

# Normal development workspaces retain their branch, repository state and
# agent/editor details. Team trees use the compact renderer below.
normal_workspace_row() {
  local session="$1" current="$2" row_width="$3" agent="$4" editor="$5" root="$6" agent_state="$7" frozen="$8" needs_reopen="$9"
  # <key>: the row's own, for one in a workspace of several apps (in:…).
  local model="${10:-}" place="${11:-}" key="${12:-}"
  local branch="—" state="  " state_plain="  " activity="" activity_plain="" pause_mark="" pr_file pr_state
  case "$agent_state" in
    working) activity=" ⠋"; activity_plain=" ⠋" ;;
    waiting) activity=" \033[33m● needs you\033[0;2m"; activity_plain=" ● needs you" ;;
    done) activity=" \033[32m✓ done\033[0;2m"; activity_plain=" ✓ done" ;;
  esac
  if [ -n "$frozen" ] && [ -n "$needs_reopen" ]; then
    pause_mark=" · partly paused"
  elif [ -n "$frozen" ]; then
    pause_mark=" · paused"
  elif [ -n "$needs_reopen" ]; then
    pause_mark=" · reopen to pause"
  fi
  if [ -n "$root" ] && git -C "$root" rev-parse --is-inside-work-tree >/dev/null 2>&1; then
    branch="$(git -C "$root" branch --show-current 2>/dev/null)"
    branch="${branch:-detached}"
    pr_file="$(git -C "$root" rev-parse --path-format=absolute --git-dir 2>/dev/null)/devws-pr"
    if [ -r "$pr_file" ]; then
      read -r _ pr_state < "$pr_file"
      case "${pr_state:-none}" in none) ;; *) branch="$branch · PR $pr_state" ;; esac
    fi
    grep -qxF "$root" "$running_file" 2>/dev/null && branch="$branch · ▶ running"
    # In a workspace of several apps the rows are of several repos: named.
    if [[ "$key" == in:* ]]; then
      branch="$(awk -F '\t' -v session="$session" '$1 == session { n = split($2, part, "/"); print part[n]; exit }' <<<"$repo_snapshot") · $branch"
    fi
    # A cancelled redraw must never leave Git holding the worktree index lock.
    if [ -n "$(git --no-optional-locks -C "$root" status --porcelain 2>/dev/null)" ]; then
      state="\033[33m●\033[0m "; state_plain="● "
    else
      state="\033[32m✓\033[0m "; state_plain="✓ "
    fi
  fi
  printf '%s\t' "${key:-workspace:$session}"
  # Under its repo's heading, by its branch (the name repeats the repo):
  # ├ ✓ feat/cart, the agent below; └ for the last.
  if [ -n "$place" ]; then
    local tree="├" under="│"
    [ "$place" = repo-last ] && { tree="└"; under=" "; }
    if [ "$session" = "$current" ]; then
      print_padded_row '\033[1;37;48;5;238m' "$row_width" "  $tree $state_plain$branch"
      printf '\n'
      print_padded_row '\033[2;37;48;5;238m' "$row_width" "  $under   ${agent:-unknown}$activity_plain$pause_mark · ${editor:-unknown}"
    else
      printf '  \033[2m%s\033[0m %b%s\033[0m\n  \033[2m%s   %s%b%s · %s\033[0m' "$tree" "$state" "$branch" \
        "$under" "${agent:-unknown}" "$activity" "$pause_mark" "${editor:-unknown}"
    fi
    model_lines "$model" "  $under   " "$row_width"
    return
  fi
  if [ "$session" = "$current" ]; then
    print_padded_row '\033[1;37;48;5;238m' "$row_width" "$state_plain  $session"
    printf '\n'
    print_padded_row '\033[2;37;48;5;238m' "$row_width" "    $branch"
    printf '\n'
    print_padded_row '\033[2;37;48;5;238m' "$row_width" "    ${agent:-unknown}$activity_plain$pause_mark · ${editor:-unknown}"
  else
    printf '%b  %s\033[0m\n    \033[2m%s\033[0m\n    \033[2m%s%b%s · %s\033[0m' "$state" "$session" "$branch" "${agent:-unknown}" "$activity" "$pause_mark" "${editor:-unknown}"
  fi
  model_lines "$model" "    " "$row_width"
}

# A task's heading: its workspaces' project in bold green, the task (its
# branch) dim below; just the task when no workspace has a project folder.
task_row() {
  local task="$1" row_width="$2" project
  project="$(task_project "$task")"
  printf 'task:%s\t' "$task"
  if [ -z "$project" ]; then
    printf '\033[36m▸ %s\033[0m\t' "$(truncate_label "$task" "$((row_width - 2))")"
    return
  fi
  printf '\033[1;32m▸ %s\033[0m\n  \033[2m%s\033[0m\t' \
    "$(truncate_label "$project" "$((row_width - 2))")" "$(truncate_label "$task" "$((row_width - 2))")"
}

# A section's heading, dim capitals; a blank line above every one but the
# first sets the sections apart. Enter on it does nothing (go_to).
section_row() {
  local section="$1" is_first="$2" title
  case "$section" in
    system) title=SYSTEM ;;
    contexts) title=WORKSPACES ;;
    # The app sessions in no workspace of several apps.
    workspaces) title=APPS ;;
    teams) title=TEAMS ;;
    *) title="$(printf '%s' "$section" | tr '[:lower:]' '[:upper:]')" ;;
  esac
  printf 'section:%s\t' "$section"
  [ "$is_first" = 1 ] || printf '\n'
  printf '\033[2m%s\033[0m\t\0' "$title"
}

# The system monitor (system.yml): its name and, dim below, the log command
# its log pane follows (system_panel.sh keeps it); no branch, agent or editor.
system_workspace_row() {
  local session="$1" current="$2" row_width="$3" command
  command="$(head -n 1 "$HOME/.devws-state/system-log-command" 2>/dev/null)"
  command="$(truncate_label "${command:-no log chosen}" "$((row_width - 4))")"
  printf 'workspace:%s\t' "$session"
  if [ "$session" = "$current" ]; then
    print_padded_row '\033[1;37;48;5;238m' "$row_width" "≡  $session"
    printf '\n'
    print_padded_row '\033[2;37;48;5;238m' "$row_width" "    $command"
  else
    printf '≡  %s\n    \033[2m%s\033[0m' "$session" "$command"
  fi
}

is_system_workspace() {
  printf '%s\n' "$session_snapshot" | awk -F '\t' -v session="$1" '$1 == session && $6 == "system" { found = 1 } END { exit !found }'
}

is_team_workspace() {
  [ -n "$2" ] || grep -qxF "$1" <<<"$team_snapshot"
}

workspace_rows() {
  local current="$1"
  local kind session place root agent_state frozen row_width disclosure counts pause_mark member agent editor team_of needs_reopen model label task cached

  row_width="$(
    tmux display-message -p -t "$picker_pane" '#{pane_width}' 2>/dev/null
  )"
  case "$row_width" in
    ''|*[!0-9]*) row_width=80 ;;
  esac
  # fzf reserves gutter/marker columns beyond the text area. Leave them out
  # of the label budget so model names never push status behind its ellipsis.
  (( row_width > 4 )) && row_width=$((row_width - 4))

  local sections_shown=0
  while IFS="$tab" read -r kind session place; do
    if [ "$kind" = section ]; then
      section_row "$session" "$([ "$sections_shown" = 0 ] && echo 1 || echo 0)"
      sections_shown=$((sections_shown + 1))
      continue
    fi
    if [ "$kind" = workspace ] && is_system_workspace "$session"; then
      system_workspace_row "$session" "$current" "$row_width"
      printf '\t%s\0' "$(search_text "$session")"
      continue
    fi
    if [ "$kind" = task ]; then
      task_row "$session" "$row_width"
      while IFS="$tab" read -r _ member; do
        [ -z "$member" ] || search_text "$member"
      done < <(printf '%s\n' "$session_snapshot" | awk -F '\t' -v task="$session" '$2 == task { print $2 "\t" $1 }')
      printf '\0'
      continue
    fi
    if [ "$kind" = agent ]; then
      agent_row "$session" "$place"
      continue
    fi
    if [ "$kind" = group ]; then
      group_row "$session" "$place" "$current" "$row_width"
      continue
    fi
    if [ "$kind" = repo ] && [ "$session" = @closed ]; then
      closed_heading_row
      continue
    fi
    if [ "$kind" = repo ] && [[ "$session" == @ctx:* ]]; then
      context_row "${session#@ctx:}" "$row_width"
      continue
    fi
    if [ "$kind" = infolder ]; then
      context_folder_row "${session%%:*}" "${session#*:}" "$place"
      continue
    fi
    # An app session in a workspace of several apps: drawn as any, under its
    # own key there, as it can be in two.
    row_key=""
    if [ "$kind" = in ]; then
      row_key="in:$session"
      session="${session#*:}"
    fi
    if [ "$kind" = repo ] && [[ "$session" == @closed-* ]]; then
      closed_group_row "${session#@closed-}"
      continue
    fi
    if [ "$kind" = repo ]; then
      repo_row "$session" "$place" "$current" "$row_width"
      continue
    fi
    if [ "$kind" = closed ]; then
      closed_row "$session" "$place"
      continue
    fi
    session_fields "$session"
    [ -z "$root" ] || pr_roots+=("$root")
    if ! is_team_workspace "$session" "$team_of"; then
      case "$place" in repo | repo-last) ;; *) place="" ;; esac
      # Opening or closing a group (DEVWS_PICKER_FAST) changes no workspace:
      # its row as last drawn is used again, without its git lookups. That
      # is what the sidebar already shows, however old: whatever changes a
      # row (an agent's state, a PR, a running app) redraws in full, which
      # draws it afresh and keeps it.
      cached="$picker_cache/rows/$session.$row_width.$place.$([ "$session" = "$current" ] && echo here)${row_key:+.${row_key%%:"$session"}}"
      if [ -n "${DEVWS_PICKER_FAST:-}" ] && [ -f "$cached" ]; then
        cat "$cached"
        continue
      fi
      model="$(printf '%s\n' "$pane_snapshot" | awk -F '\t' -v session="$session" '$1 == session && $5 == "agent" { print ($6 != "" ? $6 : $7); exit }')"
      mkdir -p "$picker_cache/rows"
      {
        normal_workspace_row "$session" "$current" "$row_width" "$agent" "$editor" "$root" "$agent_state" "$frozen" "$needs_reopen" "$model" "$place" "$row_key"
        printf '\t%s\0' "$(search_text "$session")"
      } | tee "$cached.$$"
      mv "$cached.$$" "$cached"
      continue
    fi
    model="$(printf '%s\n' "$pane_snapshot" | awk -F '\t' -v session="$session" '$1 == session && $5 == "agent" { print ($6 != "" ? $6 : $7); exit }')"
    pause_mark=""
    [ -z "$frozen" ] || pause_mark=" · paused"

    disclosure="▸"
    is_expanded "$session" && disclosure="▾"
    counts="$(activity_counts "$session")"
    if [ -z "$counts" ]; then
      case "$agent_state" in
        working) counts=" ⠋ working" ;;
        waiting) counts=" ● needs you" ;;
        done) counts=" ✓ done" ;;
      esac
    fi
    label="$session"
    task=""
    if [ "$place" = heading ]; then
      task="$(printf '%s\n' "$session_snapshot" | awk -F '\t' -v session="$session" '$1 == session { print $2 }')"
      label="$(task_project "$task")"
      label="${label:-$session}"
    fi
    if [ "$row_width" -lt 32 ]; then
      [ "$label" != "$session" ] || label="${session#dev-}"
      case "$counts" in
        *●*) counts=" ●" ;;
        *⠋*) counts=" ⠋" ;;
        *✓*) counts=" ✓" ;;
      esac
    fi
    label="$(truncate_label "$label" "$((row_width - 2 - ${#counts} - ${#pause_mark}))")"
    printf 'workspace:%s\t' "$session"
    if [ "$session" = "$current" ]; then
      print_padded_row '\033[1;37;48;5;238m' "$row_width" "$disclosure $label$counts$pause_mark"
    elif [ -n "$task" ]; then
      printf '%s \033[1;32m%s\033[0m%s%s' "$disclosure" "$label" "$counts" "$pause_mark"
    else
      printf '%s %s%s%s' "$disclosure" "$label" "$counts" "$pause_mark"
    fi
    # A team leading its task shows the task (its branch) dim below.
    [ -z "$task" ] || printf '\n  \033[2m%s\033[0m' "$(truncate_label "$task" "$((row_width - 2))")"
    model_lines "$model" "  " "$row_width"
    printf '\t%s\0' "$(search_text "$session")"
  done < <(row_order)
}

# The folders jungleforge's apps run from (jungleforge.sh running-folders),
# one per line, shared by every sidebar.
tmp_dir="${TMPDIR:-/tmp}"
running_file="${tmp_dir%/}/devws-running-$(id -u)"
# Shared by every sidebar: the folders' repos, and the workspace rows a
# quick redraw uses again.
picker_cache="${tmp_dir%/}/devws-picker-cache-$(id -u)"

# A background refresh that fails says so in the header (an error note), at
# most once an hour: it runs every 30 s, and the same error would flood it.
report_refresh_errors() {
  local errors="$1" stamp="$1.reported" reported
  [ -s "$errors" ] || return 0
  reported="$(cat "$stamp" 2>/dev/null)"
  case "$reported" in ''|*[!0-9]*) reported=0 ;; esac
  [ $(($(date +%s) - reported)) -ge 3600 ] || return 0
  date +%s > "$stamp"
  "$HOME/.tmuxinator/job.sh" note "Sidebar refresh failed: $(head -n 1 "$errors")" --error >/dev/null 2>&1
}

# The workspaces' PR states and running apps are asked again in the
# background, at most every 30 seconds across all sidebars (github_repo.sh
# keeps each PR state for five minutes); a change redraws the sidebars. Run
# and Stop clear @devws_states_checked to have it asked at once.
refresh_states() {
  local checked now
  [ "${#pr_roots[@]}" -gt 0 ] || return 0
  checked="$(tmux show-option -gqv @devws_states_checked 2>/dev/null)"
  now="$(date +%s)"
  case "$checked" in ''|*[!0-9]*) checked=0 ;; esac
  [ $((now - checked)) -ge 30 ] || return 0
  tmux set-option -g @devws_states_checked "$now" 2>/dev/null
  (
    changed=1
    "$HOME/.tmuxinator/github_repo.sh" pr-refresh "${pr_roots[@]}" && changed=0
    running="$("$HOME/.tmuxinator/jungleforge.sh" running-folders "${pr_roots[@]}" 2>"$running_file.errors")"
    report_refresh_errors "$running_file.errors"
    if [ "$running" != "$(cat "$running_file" 2>/dev/null)" ]; then
      printf '%s\n' "$running" > "$running_file"
      changed=0
    fi
    "$HOME/.tmuxinator/closed_folders.sh" refresh "$picker_cache/closed.tsv" && changed=0
    [ "$changed" = 1 ] || "$HOME/.tmuxinator/refresh_devws_pickers.sh" --reload
  ) </dev/null >/dev/null 2>&1 &
}

# <all rows> <matched rows>: the matched rows, with the heading of every repo
# one of whose workspaces matched put back above it. A search can match a
# workspace by what only its row shows (agent, editor, branch); without its
# heading, its row read as one of the group above's.
keep_repo_headings() {
  local all="$1" matched="$2" kept="$2.kept" record key members member shown_keys=""
  while IFS= read -r -d '' record; do
    shown_keys="$shown_keys${record%%"$tab"*}"$'\n'
  done < "$matched"
  while IFS= read -r -d '' record; do
    key="${record%%"$tab"*}"
    if [[ $'\n'"$shown_keys" == *$'\n'"$key"$'\n'* ]]; then
      printf '%s\0' "$record"
      continue
    fi
    [[ "$key" == repo:* ]] || continue
    # Its search text: the repo's name, then its workspaces.
    read -r -a members <<<"${record##*"$tab"}"
    for member in "${members[@]:1}"; do
      # A workspace's name, or a row's whole key (closed:<folder>).
      [[ "$member" == *:* ]] || member="workspace:$member"
      if [[ $'\n'"$shown_keys" == *$'\n'"$member"$'\n'* ]]; then
        printf '%s\0' "$record"
        break
      fi
    done
  done < "$all" > "$kept"
  mv "$kept" "$matched"
}

# Swapped in whole, so a spinner frame never reads half of the rows. Its own
# drafts (.$$): a redraw (--redraw) and fzf's --rows may draw at once.
write_rows() {
  local new="$rows_file.new.$$" filtered="$rows_file.filtered.$$" display="$rows_file.display.$$"
  pr_roots=()
  picker_current="${DEVWS_PICKER_CURRENT:-$(tmux display-message -p '#S' 2>/dev/null)}"
  # Not a subshell: the rows collect pr_roots.
  prepare_expansion
  workspace_rows "$picker_current" > "$new"
  [ -z "${DEVWS_PICKER_TEST_DURING_DRAW:-}" ] || eval "$DEVWS_PICKER_TEST_DURING_DRAW"
  # A group opened or closed while this drew (a click redraws at once, not
  # waiting for this one): these rows show it as it was. Drawn again instead.
  if [ "$(tmux show-option -gqv @devws_repo_expansion 2>/dev/null)" != "${repo_expansion:-}" ]; then
    rm -f "$new"
    : > "$rows_file.again"
    return 0
  fi
  if [ -n "$picker_query" ]; then
    local filter_status=0
    # Filtering the complete records preserves matching ancestors while the
    # interactive picker displays only field two (the hidden index stays hidden).
    fzf --filter "$picker_query" --no-sort --read0 --print0 --delimiter="$tab" --nth=2.. \
      < "$new" > "$filtered" || filter_status=$?
    [ "$filter_status" -le 1 ] || { rm -f "$new" "$filtered"; return "$filter_status"; }
    keep_repo_headings "$new" "$filtered"
    mv "$filtered" "$new"
  fi
  # Search indexes are private to filtering. Emit only key + visible label so
  # already-running pickers using --with-nth=2.. cannot display metadata.
  local record
  while IFS= read -r -d '' record; do
    printf '%s\0' "${record%$'\t'*}"
  done < "$new" > "$display"
  mv "$display" "$rows_file"
  rm -f "$new"
  refresh_states
}

# --redraw <socket>: a state changed (refresh_devws_pickers.sh --reload). The
# rows are drawn here, beside fzf, which then only reads them: drawing them in
# fzf (reload-sync of --rows) blocked its keys and clicks the whole time, on
# every change. Redraws asked while one runs fold into one more; a lock left
# by a redraw that was killed is taken over.
redraw() {
  local socket="$1" lock="$rows_file.lock" holder
  # A group opened or closed (DEVWS_PICKER_FAST) is drawn at once: waiting
  # for a redraw that holds the lock (an agent's state changed) took
  # seconds. That one draws again after it (.again), and throws away what it
  # drew before the group changed (write_rows).
  if [ -n "${DEVWS_PICKER_FAST:-}" ]; then
    write_rows
    rm -f "$rows_file.again"
    curl -s --max-time 2 --unix-socket "$socket" http://localhost \
      -d "reload-sync(cat $(printf '%q' "$rows_file"))" >/dev/null 2>&1 || : > "$rows_file.stale"
    [ ! -d "$lock" ] || : > "$rows_file.again"
    return 0
  fi
  : > "$rows_file.again"
  while [ -e "$rows_file.again" ]; do
    if ! mkdir "$lock" 2>/dev/null; then
      holder="$(cat "$lock/pid" 2>/dev/null)"
      # Another redraw runs: it sees .again and draws once more.
      [ -z "$holder" ] || kill -0 "$holder" 2>/dev/null && return 0
      rm -rf "$lock"
      continue
    fi
    printf '%s\n' "$$" > "$lock/pid"
    while [ -e "$rows_file.again" ]; do
      rm -f "$rows_file.again" "$rows_file.stale"
      write_rows
      curl -s --max-time 2 --unix-socket "$socket" http://localhost \
        -d "reload-sync(cat $(printf '%q' "$rows_file"))" >/dev/null 2>&1 ||
        : > "$rows_file.stale"
    done
    rm -rf "$lock"
  done
}

if [ "${1:-}" = --expand ] || [ "${1:-}" = --collapse ]; then
  # A repo's group is kept apart from this sidebar's state: nothing to look
  # up. The workspace shown is recorded, so the next redraw does not take it
  # for one you just went to and open its group again.
  if [[ "${2:-}" == repo:* ]]; then
    set_picker_option @devws_picker_current "$picker_current"
  else
    prepare_expansion
  fi
  key="${2:-}"
  key="${key#*:}"
  value=open
  [ "$1" != --collapse ] || value=closed
  case "${2:-}" in
    workspace:*|group:*) set_expanded "$key" "$value" ;;
    repo:*)
      set_repo_expanded "${2}" "$value"
      # The redraw fzf runs next (--rows) reuses the rows. The other
      # workspaces' sidebars redraw when you go there (only marked now).
      [ -z "${DEVWS_PICKER_ROWS:-}" ] || : > "$DEVWS_PICKER_ROWS.fast"
      "$HOME/.tmuxinator/refresh_devws_pickers.sh" --mark-groups --except "$picker_pane"
      ;;
  esac
  exit 0
fi

if [ "${1:-}" = --search ]; then
  set_picker_option @devws_picker_query "${2:-}"
  set -- --rows
fi

# Navigation runs after an fzf callback may have discovered a new task.
workspace_for_task() {
  prepare_expansion
  workspace_order | awk -F '\t' -v task="$1" '
    $1 == "task" && $2 == task { found = 1; next }
    found && $1 == "workspace" { print $2; exit }
    found { exit }'
}

if [ "${1:-}" = --task-workspace ]; then
  workspace_for_task "${2:-}"
  exit 0
fi

if [ "${1:-}" = --position ]; then
  prepare_expansion
  # In a workspace of several apps its row is "in", as "<slug>:<session>".
  row_order | awk -F '\t' -v workspace="${2:-}" '
    (($1 == "workspace" || $1 == "group") && $2 == workspace) ||
    ($1 == "in" && substr($2, index($2, ":") + 1) == workspace) { print NR; exit }'
  exit 0
fi

if [ "${1:-}" = --rows ]; then
  rows_file="${DEVWS_PICKER_ROWS:?}"
  rm -f "$rows_file.stale"
  # Right after opening or closing a group (--expand, --collapse).
  if [ -e "$rows_file.fast" ]; then
    rm -f "$rows_file.fast"
    export DEVWS_PICKER_FAST=1
  fi
  write_rows
  cat "$rows_file"
  exit 0
fi

if [ "${1:-}" = --redraw ]; then
  rows_file="${DEVWS_PICKER_ROWS:?}"
  redraw "${2:?a sidebar socket}"
  exit 0
fi

# <key>: what a row (or the header's ☰ Menu, "menu") leads to. Run by fzf
# itself (--go) on Enter or a click, so the sidebar never closes to do it:
# closing and drawing it again flickered, and left no sidebar when anything
# failed in between.
go_to() {
  local key="$1" workspace
  case "$key" in
    # Every workspace action is in the tabbed menu (devws_menu.sh).
    menu) "$HOME/.tmuxinator/devws_menu.sh" --popup ;;
    workspace:*) workspace="${key#workspace:}" ;;
    # A group of an agent team: its workspace.
    group:*) workspace="${key#group:}" ;;
    # An agent of a team: its group's workspace, the agent.
    agent:*)
      tmux switch-client -t "${key#agent:}" 2>/dev/null
      "$HOME/.tmuxinator/team_groups.sh" go "${key#agent:}" 2>/dev/null
      workspace="$(tmux display-message -p -t "${key#agent:}" '#S' 2>/dev/null)"
      ;;
    # A task's heading takes you to its first workspace.
    task:*) workspace="$(workspace_for_task "${key#task:}")" ;;
    # An app session in a workspace of several apps: that session.
    in:*) workspace="${key#in:*:}" ;;
    # An app of one with no session open: started, as a closed folder is.
    infolder:*)
      tmux display-popup -E -w 70 -h 20 -T ' Open ' \
        "$(printf '%q open %q' "$HOME/.tmuxinator/closed_folders.sh" "${key#infolder:*:}")"
      return 0
      ;;
    # A closed folder with work left: its workspace again, in a popup, which
    # asks for the agent and editor when they are not remembered.
    closed:*)
      tmux display-popup -E -w 70 -h 20 -T ' Reopen ' \
        "$(printf '%q open %q' "$HOME/.tmuxinator/closed_folders.sh" "${key#closed:}")"
      return 0
      ;;
    # A repo's heading opens or closes, as → and ← do, and is drawn again.
    repo:*)
      # Only the groups' state: the redraw below reads the rest.
      picker_query="$(picker_option @devws_picker_query)"
      repo_expansion="$(tmux show-option -gqv @devws_repo_expansion 2>/dev/null)"
      if is_repo_expanded "${key#repo:}"; then set_repo_expanded "$key" closed; else set_repo_expanded "$key" open; fi
      # This sidebar redraws with the rows it has; the others when you go to
      # their workspace (only marked now).
      export DEVWS_PICKER_FAST=1
      "$HOME/.tmuxinator/refresh_devws_pickers.sh" --mark-groups --except "$picker_pane"
      if [ -n "${DEVWS_PICKER_ROWS:-}" ] && [ -S "$(picker_option @devws_picker_socket)" ]; then
        rows_file="$DEVWS_PICKER_ROWS"
        redraw "$(picker_option @devws_picker_socket)"
      fi
      return 0
      ;;
  esac
  [ -n "${workspace:-}" ] || return 0
  # Its sidebar's cursor goes to its row on the switch (tmux.conf's
  # client-session-changed hook, refresh_devws_pickers.sh --marked).
  [[ "$key" == agent:* ]] || tmux switch-client -t "$workspace" 2>/dev/null
}

if [ "${1:-}" = --go ]; then
  go_to "${2:-}"
  exit 0
fi

# <key>: the Space menu of the row's workspace (devws_menu.sh), for it
# without going there: a group's own workspace, an agent's group's, a task's
# first.
row_menu() {
  local key="$1" workspace=""
  case "$key" in
    workspace:*) workspace="${key#workspace:}" ;;
    group:*) workspace="${key#group:}" ;;
    agent:*) workspace="$(tmux display-message -p -t "${key#agent:}" '#S' 2>/dev/null)" ;;
    task:*) workspace="$(workspace_for_task "${key#task:}")" ;;
    closed:* | infolder:*)
      key="${key#closed:}"
      key="${key#infolder:*:}"
      tmux display-popup -E -w 100 -h 30 -T " ${key##*/} " \
        "$(printf '%q menu %q' "$HOME/.tmuxinator/closed_folders.sh" "$key")"
      return 0
      ;;
    # A workspace of several apps: add an app, rename, delete.
    repo:@ctx:*)
      tmux display-popup -E -w 100 -h 30 -T ' Workspace ' \
        "$(printf '%q menu %q' "$HOME/.tmuxinator/contexts.sh" "${key#repo:@ctx:}")"
      return 0
      ;;
    # Its app session's menu, which can take it out of that workspace.
    in:*)
      key="${key#in:}"
      DEVWS_ACTION_CONTEXT="${key%%:*}" "$HOME/.tmuxinator/devws_menu.sh" --row-popup "${key#*:}"
      return 0
      ;;
  esac
  [ -n "$workspace" ] || return 0
  "$HOME/.tmuxinator/devws_menu.sh" --row-popup "$workspace"
}

if [ "${1:-}" = --row-menu ]; then
  row_menu "${2:-}"
  exit 0
fi

# <query>: what Space does. Typing a search, it is a space; else it opens
# the row's menu, in the background as Enter's --go, so the sidebar stays.
if [ "${1:-}" = --space-action ]; then
  if [ -n "${2:-}" ]; then
    printf 'put( )\n'
  else
    printf "execute-silent('%s' --row-menu {1} >/dev/null 2>&1 &)\n" "$picker_script"
  fi
  exit 0
fi

# Always title this script's own pane. Without an explicit target tmux titles
# the client's active pane, which may be the editor or terminal.
tmux select-pane -t "$TMUX_PANE" -T devws-picker 2>/dev/null

rows_file="$(mktemp "${tmp_dir%/}/devws-picker.XXXXXX")"
# Where refresh_devws_pickers.sh --reload marks the rows stale.
tmux set-option -p -t "$TMUX_PANE" @devws_picker_rows "$rows_file" 2>/dev/null
# Short and in TMPDIR: a Unix socket path is limited to about 100 bytes.
fzf_socket="${tmp_dir%/}/devws-picker-$$.sock"
tmux set-option -p -t "$TMUX_PANE" @devws_picker_socket "$fzf_socket" 2>/dev/null
# fzf runs "--rows" with its environment.
export DEVWS_PICKER_ROWS="$rows_file"
trap 'rm -rf "$rows_file" "$rows_file".* "$fzf_socket"' EXIT

# fzf runs only once a sidebar: Enter and clicks act from inside it (--go),
# in the background. fzf stops tracking the mouse at the next key after a
# command it waited on for a while (the menu's popup, waking a frozen
# workspace), and the sidebar no longer answered clicks.
# It ends only on Esc, or when refresh_devws_pickers.sh restarts it, and
# starts again on the current workspace with an empty search.
while tmux list-sessions >/dev/null 2>&1; do
  set_picker_option @devws_picker_query ""
  picker_current="${DEVWS_PICKER_CURRENT:-$(tmux display-message -p '#S' 2>/dev/null)}"
  current="$picker_current"
  current_position="$("$picker_script" --position "$current")"
  [ -n "$current_position" ] || current_position=1
  rm -f "$rows_file.stale"
  write_rows
  go="execute-silent('$picker_script' --go {1} >/dev/null 2>&1 &)"
  fzf --height=100% --layout=reverse --ansi --read0 --gap=0 --track --id-nth=1 --disabled --no-sort \
      --highlight-line \
      --listen="$fzf_socket" \
      --color='bg+:244,fg+:255' \
      --delimiter=$'\t' --with-nth=2 \
      --bind="right:execute-silent('$picker_script' --expand {1})+reload-sync('$picker_script' --rows)" \
      --bind="left:execute-silent('$picker_script' --collapse {1})+reload-sync('$picker_script' --rows)" \
      --bind="change:reload-sync('$picker_script' --search {q})" \
      --bind="load:pos($current_position)+unbind(load)" \
      --bind="enter:$go" --bind="left-click:$go" --bind="double-click:$go" \
      --bind="space:transform:'$picker_script' --space-action {q}" \
      --bind="start:transform:[ -e '$rows_file.stale' ] && printf 'reload-sync(%q --rows)' '$picker_script'" \
      --bind="click-header:transform:
        [ \"\$FZF_CLICK_HEADER_LINE\" = 1 ] && printf '%s\\n' \"execute-silent('$picker_script' --go menu >/dev/null 2>&1 &)\"" \
      --header=$'\033[36m☰ Menu\033[0m  \033[2mC-b Space\033[0m\n' \
      --prompt='Find › ' --footer='← collapse · → expand · Space actions' \
      --info=hidden --no-separator --border=none --margin=0 --padding=0 \
      < "$rows_file" >/dev/null
done
