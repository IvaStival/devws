#!/usr/bin/env bash
# The usage history (the devws menu's ◷ Usage history, `devws usage`): what
# every conversation of every agent devws runs (agent_names) used, from their own logs
# (header_tokens.sh), by workspace folder, by agent team and by account, for
# today, the last 7 and 30 days and all time, at API prices.
#
#   usage_history.sh show   the table
#   usage_history.sh page   the table in less (the menu's popup), saying
#                           first that the logs are being read
#   usage_history.sh team <task>
#                           one agent team's use, for its board: tab-separated
#                           "<section> <name> <period> <tokens> <US$>
#                           <unpriced>", section total, agent (leader, or a
#                           worker by id) or model; period today, 7d, 30d, all
#   usage_history.sh rows   every response: "<account> <folder> <id> <day>
#                           <input> <output> <cache> <US$> <unpriced>",
#                           tab-separated, a message repeated in other logs
#                           left in (show counts it once)
#
# A log's lines are kept in $TMPDIR/devws-usage-<uid>/ with its size and
# modification time; only a new or changed log is read again.
# DEVWS_TOKENS_NOW (epoch seconds) replaces the current time, for tests.

set -u
# Dollars and token counts print with a "." whatever the locale: awk follows
# LC_NUMERIC on Linux, and "$4,00" would not read as dollars.
export LC_NUMERIC=C

scripts_dir="$(cd "$(dirname "$0")" && pwd)"
# The agents and their folders (DEVWS_AGENTS, DEVWS_AGENT_<name>) are in .env,
# exported for agents.sh. DEVWS_ENV_FILE replaces .env, for tests.
env_file="${DEVWS_ENV_FILE:-$scripts_dir/.env}"
set -a
# shellcheck source=/dev/null
[ -r "$env_file" ] && . "$env_file"
set +a
# shellcheck source=agents.sh
. "$scripts_dir/agents.sh"
now="${DEVWS_TOKENS_NOW:-$(date +%s)}"
tasks_dir="${DEVAGENTICS_HOME:-$HOME/.devagentics}/tasks"
cache_dir="${TMPDIR:-/tmp}"
cache_dir="${cache_dir%/}/devws-usage-$(id -u)"
tab="$(printf '\t')"

# Every log under <folder> (named <name>, *.jsonl when not given), with its
# size and modification time (it changed when they did):
# "<size>:<mtime><TAB><path>". One stat for them all. GNU
# stat (Linux) first: its -f is about the filesystem and would print that
# before failing; BSD's (macOS) has no -c and prints nothing.
fingerprints() {
  local name="${2:-*.jsonl}"
  find "$1" -name "$name" -exec stat -c "%s:%Y$tab%n" {} + 2>/dev/null ||
    find "$1" -name "$name" -exec stat -f "%z:%m$tab%N" {} +
}

# <log> <fingerprint> <entry>: the log's cache entry, its fingerprint, its
# folder, then its responses (header_tokens.sh messages).
read_log() {
  local log="$1" print="$2" entry="$3" folder
  # Claude Code and Codex name the folder a conversation ran in near its
  # start; Antigravity's logs do not.
  folder="$(grep -m 1 -o '"cwd":"[^"]*"' "$log" | sed 's/^"cwd":"//; s/"$//')"
  {
    printf '%s\n%s\n' "$print" "${folder:--}"
    "$scripts_dir/header_tokens.sh" messages "$log"
  } > "$entry.$$" && mv "$entry.$$" "$entry"
}

# Only a new or changed log starts a process: the others are checked with
# the shell's own read, and every entry is printed by one awk.
rows() {
  local agent kind home root name seen="" print log entry stored
  mkdir -p "$cache_dir" && chmod 700 "$cache_dir"
  # Each line keeps its cost: a change of prices reads the logs again.
  local prices_stamp
  prices_stamp="$(cksum < "$scripts_dir/agent_prices.tsv" | cut -d ' ' -f 1)"
  # The list on fd 3: the loop's commands read their own stdin.
  while IFS= read -r agent <&3; do
    kind="$(agent_kind "$agent")" || continue
    home="$(agent_home "$agent")" || continue
    # A program that keeps its responses in one database reads them in one
    # query (the module's usage_rows); the others name the folder and file
    # its logs are (usage_logs).
    if agent_defines "$kind" usage_rows; then
      root="$(agent_hook "$kind" usage_database "$home")"
      case "$seen" in *"$tab$root$tab"*) continue ;; esac
      seen="$seen$tab$root$tab"
      agent_hook "$kind" usage_rows "$home" |
        awk -v account="$agent" -v OFS="$tab" -F "$tab" '{ print account, $0 }'
      continue
    fi
    IFS="$tab" read -r root name <<< "$(agent_hook "$kind" usage_logs "$home")"
    [ -n "$root" ] || continue
    # Two names for one folder are one account's logs, counted once.
    case "$seen" in *"$tab$root$tab"*) continue ;; esac
    seen="$seen$tab$root$tab"
    [ -d "$root" ] || continue
    local entries=()
    while IFS="$tab" read -r print log; do
      [ -n "$log" ] || continue
      entry="$cache_dir/${log//\//%}"
      stored=""
      [ -f "$entry" ] && IFS= read -r stored < "$entry"
      # v2: lines name their model; an entry from before is read again, as
      # one priced before agent_prices.tsv last changed.
      [ "$stored" = "v2-$prices_stamp:$print" ] || read_log "$log" "v2-$prices_stamp:$print" "$entry"
      [ -f "$entry" ] && entries+=("$entry")
    done < <(fingerprints "$root" "$name")
    [ "${#entries[@]}" -gt 0 ] || continue
    awk -v account="$agent" -v OFS="$tab" '
      FNR == 1 { next }
      FNR == 2 { folder = $0; next }
      { print account, folder, $1, $2, $3, $4, $5, $6, $7, ($8 == "" ? "-" : $8) }' "${entries[@]}"
  done 3< <(agent_names)
}

# The day <days> days before today, local: 2026-11-07.
days_ago() {
  date -r "$now" -v-"$1"d +%F 2>/dev/null || date -d "@$((now - $1 * 86400))" +%F
}

# Each task's own folders (its lanes, its agents') and its repos' worktrees,
# where its leader and seniors work: "<task> <folder>" per line. A task that
# is gone still has its folders named in the logs (tasks/<task>/…).
team_folders() {
  local task_file task
  for task_file in "$tasks_dir"/*/task.toml; do
    [ -f "$task_file" ] || continue
    task="$(basename "$(dirname "$task_file")")"
    sed -n 's/^worktree = "\(.*\)"$/\1/p' "$task_file" | while IFS= read -r folder; do
      case "$folder" in "$tasks_dir"/*) ;; *) printf '%s\t%s\n' "$task" "$folder" ;; esac
    done
  done
}

show() {
  local today week month
  today="$(days_ago 0)"
  week="$(days_ago 6)"
  month="$(days_ago 29)"
  # The teams' folders go through the environment: macOS's awk refuses a
  # -v value with a newline in it, and there is one per team.
  rows | DEVWS_TEAM_FOLDERS="$(team_folders)" awk -F "$tab" -v today="$today" -v week="$week" \
    -v month="$month" -v tasks="$tasks_dir/" -v home="$HOME" '
    BEGIN {
      count = split(ENVIRON["DEVWS_TEAM_FOLDERS"], lines, "\n")
      for (line = 1; line <= count; line++) {
        split(lines[line], fields, "\t")
        if (fields[2] != "") leader_team[fields[2]] = fields[1]
      }
      period[1] = "today"; period[2] = "7 days"; period[3] = "30 days"; period[4] = "all time"
    }
    # A Claude message repeated in a resumed conversation counts once.
    $3 != "-" { if (($3) in seen) next; seen[$3] = 1 }
    {
      folder = $2; day = $4
      tokens = $5 + $6 + $7
      team = ""
      if (index(folder, tasks) == 1) {
        rest = substr(folder, length(tasks) + 1)
        team = substr(rest, 1, index(rest "/", "/") - 1)
      } else if (folder in leader_team) {
        team = leader_team[folder]
      }
      for (p = 1; p <= 4; p++) {
        if ((p == 1 && day != today) || (p == 2 && day < week) || (p == 3 && day < month)) continue
        add("account", $1, p, tokens, $8, $9)
        add("total", "all agents", p, tokens, $8, $9)
        add("model", ($10 == "" ? "-" : $10), p, tokens, $8, $9)
        if (team != "") add("team", team, p, tokens, $8, $9)
        if (index(folder, tasks) != 1) add("workspace", workspace_name(folder), p, tokens, $8, $9)
      }
    }
    function workspace_name(folder,    parts, count) {
      if (folder == "-" || folder == "") return "(unknown folder)"
      if (folder == home) return "~"
      count = split(folder, parts, "/")
      return parts[count]
    }
    function add(section, name, p, tokens, cost, unpriced,    key) {
      key = section SUBSEP name
      names[key] = 1
      used[key, p] += tokens
      spent[key, p] += cost
      if (unpriced) partial[key, p] = 1
    }
    function human(count) {
      if (count < 1000) return sprintf("%d", count)
      if (count < 1000000) return sprintf("%dk", count / 1000)
      if (count < 1000000000) return sprintf("%.1fM", count / 1000000)
      return sprintf("%.1fB", count / 1000000000)
    }
    function cell(key, p) {
      if (!((key, p) in used)) return sprintf("%-17s", "·")
      return sprintf("%-17s", sprintf("$%.2f%s %s", spent[key, p], ((key, p) in partial) ? "+" : "", human(used[key, p])))
    }
    function section(title, kind,    key, split_key, order, total, i, j, swap) {
      total = 0
      for (key in names) {
        split(key, split_key, SUBSEP)
        if (split_key[1] == kind) order[++total] = key
      }
      if (total == 0) return
      # Most spent all time first.
      for (i = 2; i <= total; i++)
        for (j = i; j > 1 && spent[order[j], 4] > spent[order[j - 1], 4]; j--) {
          swap = order[j]; order[j] = order[j - 1]; order[j - 1] = swap
        }
      printf "\n%s\n", title
      for (i = 1; i <= total; i++) {
        split(order[i], split_key, SUBSEP)
        printf "  %-34s %s %s %s %s\n", substr(split_key[2], 1, 34), cell(order[i], 1), cell(order[i], 2), cell(order[i], 3), cell(order[i], 4)
      }
    }
    END {
      printf "USAGE HISTORY · cost at API prices (+: a model without a price) and tokens\n"
      printf "  %-34s %-17s %-17s %-17s %-17s\n", "", period[1], period[2], period[3], period[4]
      section("WORKSPACES", "workspace")
      section("AGENT TEAMS", "team")
      section("ACCOUNTS", "account")
      section("BY MODEL", "model")
      section("TOTAL", "total")
    }'
}

# Reading every log the first time takes a while: say so, then page it.
page() {
  local output status
  output="$(mktemp "${TMPDIR:-/tmp}/devws-usage-page.XXXXXX")" || return
  printf "Reading the agents' logs…\n"
  show > "$output"
  status=$?
  if [ -t 1 ] && command -v less >/dev/null 2>&1; then
    less -+F -S "$output"
  else
    cat "$output"
  fi
  rm -f "$output"
  return "$status"
}

# <task>: the team's use, by period: in all, per agent (its leader in the
# repo worktrees, its workers in their folders under the task) and per model.
team() {
  local task="$1" today week month
  today="$(days_ago 0)"
  week="$(days_ago 6)"
  month="$(days_ago 29)"
  rows | DEVWS_TEAM_FOLDERS="$(team_folders)" awk -F "$tab" -v OFS="$tab" -v task="$task" \
    -v today="$today" -v week="$week" -v month="$month" -v tasks="$tasks_dir/" '
    BEGIN {
      count = split(ENVIRON["DEVWS_TEAM_FOLDERS"], lines, "\n")
      for (line = 1; line <= count; line++) {
        split(lines[line], fields, "\t")
        if (fields[1] == task && fields[2] != "") leader[fields[2]] = 1
      }
      period[1] = "today"; period[2] = "7d"; period[3] = "30d"; period[4] = "all"
    }
    $3 != "-" { if (($3) in seen) next; seen[$3] = 1 }
    {
      folder = $2; agent = ""
      mine = tasks task "/"
      if (index(folder, mine) == 1) {
        rest = substr(folder, length(mine) + 1)
        if (rest ~ /^workers\//) {
          rest = substr(rest, 9)
          agent = substr(rest, 1, index(rest "/", "/") - 1)
        } else if (rest ~ /^lanes\//) {
          rest = substr(rest, 7)
          agent = "lane " substr(rest, 1, index(rest "/", "/") - 1)
        } else {
          agent = "leader"
        }
      } else if (folder in leader) {
        agent = "leader"
      }
      if (agent == "") next
      model = ($10 == "" ? "-" : $10)
      for (p = 1; p <= 4; p++) {
        if ((p == 1 && $4 != today) || (p == 2 && $4 < week) || (p == 3 && $4 < month)) continue
        add("total", "team", p)
        add("agent", agent, p)
        add("model", model, p)
      }
    }
    function add(section, name, p,    key) {
      key = section SUBSEP name
      names[key] = 1
      used[key, p] += $5 + $6 + $7
      spent[key, p] += $8
      if ($9) partial[key, p] = 1
    }
    END {
      for (key in names) {
        split(key, parts, SUBSEP)
        for (p = 1; p <= 4; p++)
          print parts[1], parts[2], period[p], used[key, p] + 0, sprintf("%.2f", spent[key, p]), (partial[key, p] ? 1 : 0)
      }
    }' | sort
}

case "${1:-show}" in
  show) show ;;
  page) page ;;
  rows) rows ;;
  team)
    [ -n "${2:-}" ] || { printf 'usage: usage_history.sh team <task>\n' >&2; exit 2; }
    team "$2"
    ;;
  *)
    printf 'usage: usage_history.sh [show|page|rows|team <task>]\n' >&2
    exit 2
    ;;
esac
