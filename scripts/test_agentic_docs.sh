#!/usr/bin/env bash
# devAgentics's docs (agentic/docs/) keep up with its code: every leader tool,
# every `devagentics` command, every DEVAGENTICS_* variable and every task.toml
# key is named in its page, and every relative link resolves. A feature added
# without its docs fails here.

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DOCS="$ROOT/agentic/docs"
SRC="$ROOT/agentic/src"
missing=()

# <page> <name>: the page names it in backticks (alone or starting a phrase).
named_in() {
  grep -qE "\`$2([ \`]|\$)|\`[^\`]* $2([ \`])" "$DOCS/$1" 2>/dev/null
}

# The leader's tools: each `tool(` in mcp.rs's tools() names one on the next line.
leader_tools() {
  awk '/^fn tools\(\)/ { inside = 1 } inside && /^}/ { exit }
       inside && taking { if (match($0, /"[a-z_]+"/)) print substr($0, RSTART + 1, RLENGTH - 2); taking = 0 }
       inside && /tool\($/ { taking = 1 }' "$SRC/mcp.rs" | sort -u
}

# The CLI's subcommands: the variants of every clap Subcommand enum, kebab-cased.
cli_commands() {
  awk '/#\[derive\(Subcommand\)\]/ { next_enum = 1; next }
       next_enum && /^enum / { inside = 1; next_enum = 0; next }
       inside && /^}/ { inside = 0 }
       inside && /^    [A-Z][A-Za-z]*( \{|\(|,|$)/ { sub(/^    /, ""); sub(/[ ({,].*/, ""); print }' "$SRC/main.rs" |
    sed -E 's/([a-z0-9])([A-Z])/\1-\2/g' | tr '[:upper:]' '[:lower:]' | sort -u
}

# The task.toml keys: TaskConfig's fields, except those never written to the file.
task_keys() {
  awk '/^pub struct TaskConfig/ { inside = 1; next } inside && /^}/ { exit }
       inside && /skip_serializing\)/ { skip = 1; next }
       inside && /^    pub [a-z_]+:/ { if (!skip) { sub(/^    pub /, ""); sub(/:.*/, ""); print } skip = 0 }' "$SRC/task.rs"
}

while read -r tool; do
  [ -n "$tool" ] && ! named_in LEADER.md "$tool" && missing+=("leader tool $tool: not in LEADER.md")
done < <(leader_tools)
[ -n "$(leader_tools)" ] || missing+=("no leader tools found in mcp.rs: the test no longer reads it")

while read -r command; do
  [ -n "$command" ] && ! named_in CLI.md "$command" && missing+=("command $command: not in CLI.md")
done < <(cli_commands)
[ -n "$(cli_commands)" ] || missing+=("no commands found in main.rs: the test no longer reads it")

while read -r variable; do
  grep -qF "\`$variable\`" "$DOCS/CONFIGURATION.md" 2>/dev/null || missing+=("$variable: not in CONFIGURATION.md")
done < <(grep -rhoE 'DEVAGENTICS_[A-Z][A-Z_]*[A-Z]' "$SRC" "$ROOT/config" "$ROOT/bin" | sort -u)

while read -r key; do
  [ -n "$key" ] && ! grep -qF "\`$key\`" "$DOCS/CONFIGURATION.md" 2>/dev/null && missing+=("task.toml key $key: not in CONFIGURATION.md")
done < <(task_keys)

# Relative links resolve, from the page's own folder.
for page in "$DOCS"/*.md; do
  while read -r target; do
    target="${target%%#*}"
    [ -z "$target" ] && continue
    [ -e "$(dirname "$page")/$target" ] || missing+=("$(basename "$page"): broken link $target")
  done < <(grep -oE '\]\([^)]+\)' "$page" | sed -E 's/^\]\(//; s/\)$//' | grep -vE '^(https?:|mailto:|#)')
done

if [ "${#missing[@]}" -gt 0 ]; then
  printf 'Agentic docs test failed:\n' >&2
  printf '  %s\n' "${missing[@]}" >&2
  exit 1
fi
printf 'Agentic docs test passed.\n'
