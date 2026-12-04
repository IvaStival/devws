#!/usr/bin/env bash
# A tool server with one tool, for the check of a newly registered account
# (register_agent.sh check): the account's program, asked how many tools it
# sees from this server, must answer 1. It is how the leader's devAgentics
# tools reach it, so an account that would start a leader without its tools
# fails here first. Stdio MCP, one JSON-RPC message a line.

set -u

answer() {
  printf '%s\n' "$1"
}

while IFS= read -r line; do
  id="$(printf '%s' "$line" | jq -c '.id // empty' 2>/dev/null)"
  method="$(printf '%s' "$line" | jq -r '.method // empty' 2>/dev/null)"
  # A notification (no id) gets no answer.
  [ -n "$id" ] || continue
  case "$method" in
    initialize)
      version="$(printf '%s' "$line" | jq -r '.params.protocolVersion // "2025-06-18"')"
      answer "$(jq -cn --argjson id "$id" --arg version "$version" \
        '{jsonrpc: "2.0", id: $id, result: {protocolVersion: $version, capabilities: {tools: {}},
          serverInfo: {name: "devws_probe", version: "1"}}}')"
      ;;
    tools/list)
      answer "$(jq -cn --argjson id "$id" \
        '{jsonrpc: "2.0", id: $id, result: {tools: [{name: "ping",
          description: "Answers pong. devws checks that this tool can be seen.",
          inputSchema: {type: "object", properties: {}}}]}}')"
      ;;
    tools/call)
      answer "$(jq -cn --argjson id "$id" \
        '{jsonrpc: "2.0", id: $id, result: {content: [{type: "text", text: "pong"}], isError: false}}')"
      ;;
    ping)
      answer "$(jq -cn --argjson id "$id" '{jsonrpc: "2.0", id: $id, result: {}}')"
      ;;
    *)
      answer "$(jq -cn --argjson id "$id" --arg method "$method" \
        '{jsonrpc: "2.0", id: $id, error: {code: -32601, message: ("no such method: " + $method)}}')"
      ;;
  esac
done
