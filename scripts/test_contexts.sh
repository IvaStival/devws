#!/usr/bin/env bash
# Workspaces of app sessions (contexts.sh): a folder under
# DEVWS_HOME/workspaces per working context, holding a link to each app's
# folder. The links are the data; nothing here touches an app's folder.

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TEST_ROOT="$(mktemp -d "${TMPDIR:-/tmp}/devws-contexts.XXXXXX")"
TEST_ROOT="$(cd "$TEST_ROOT" && pwd -P)"
CONTEXTS="$ROOT/config/tmuxinator/contexts.sh"

cleanup() {
  rm -rf "$TEST_ROOT"
}
trap cleanup EXIT

fail() {
  printf 'Contexts test failed: %s\n' "$*" >&2
  exit 1
}

export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1 \
  GIT_AUTHOR_NAME=devws GIT_AUTHOR_EMAIL=devws@example.com \
  GIT_COMMITTER_NAME=devws GIT_COMMITTER_EMAIL=devws@example.com
export DEVWS_HOME="$TEST_ROOT/devws" DEVWS_CLONE_BASE="$TEST_ROOT/remotes/" HOME="$TEST_ROOT/home"
mkdir -p "$HOME/.tmuxinator" "$TEST_ROOT/bin"
for script in "$ROOT"/config/tmuxinator/*.sh "$ROOT/config/tmuxinator/agents"; do
  ln -s "$script" "$HOME/.tmuxinator/$(basename "$script")"
done

# tmux lists the open workspaces ("<name><TAB><folder>") from open.sessions.
# fzf answers each question with the next line of answers that one of its
# choices contains, so a test says what it picks, not where it is listed.
cat > "$TEST_ROOT/bin/tmux" <<EOF
#!/usr/bin/env bash
[ "\$1" = list-sessions ] && cat "$TEST_ROOT/open.sessions" 2>/dev/null
exit 0
EOF
cat > "$TEST_ROOT/bin/fzf" <<EOF
#!/usr/bin/env bash
answer="\$(head -n 1 "$TEST_ROOT/answers")"
sed -i.bak 1d "$TEST_ROOT/answers"
grep -m 1 -F -- "\$answer"
EOF
chmod +x "$TEST_ROOT/bin/"*
export PATH="$TEST_ROOT/bin:$PATH" DEVWS_UI=/nonexistent
unset TMUX TMUX_PANE
: > "$TEST_ROOT/open.sessions"

# acme/app with two branch folders, and acme/api with one.
for repo in app api; do
  git init -q --bare -b main "$TEST_ROOT/remotes/acme/$repo.git"
  git init -q -b main "$TEST_ROOT/seed-$repo"
  git -C "$TEST_ROOT/seed-$repo" commit -q --allow-empty -m first
  git -C "$TEST_ROOT/seed-$repo" remote add origin "$TEST_ROOT/remotes/acme/$repo.git"
  git -C "$TEST_ROOT/seed-$repo" push -q origin main
  "$ROOT/config/tmuxinator/github_repo.sh" ensure "acme/$repo" >/dev/null 2>&1
done
APP_BARE="$DEVWS_HOME/acme/app/.bare"
for branch in feat/cart feat/old; do
  "$ROOT/config/tmuxinator/worktree.sh" ensure "$APP_BARE" "$branch" origin/main >/dev/null 2>&1
done
"$ROOT/config/tmuxinator/worktree.sh" ensure "$DEVWS_HOME/acme/api/.bare" main >/dev/null 2>&1
CART="$DEVWS_HOME/acme/app/app-feat-cart"
OLD="$DEVWS_HOME/acme/app/app-feat-old"
API="$DEVWS_HOME/acme/api/api-main"
WORKSPACES="$DEVWS_HOME/workspaces"

test_create_makes_a_named_folder() {
  local slug
  slug="$("$CONTEXTS" create 'Orbit · ticket calls')" || fail "create failed"
  [ "$slug" = orbit-ticket-calls ] || fail "the slug: $slug"
  [ "$(cat "$WORKSPACES/$slug/.devws-name")" = 'Orbit · ticket calls' ] || fail "the name was not kept"
  [ "$("$CONTEXTS" create 'Orbit · ticket calls')" = orbit-ticket-calls-2 ] || fail "a second one with the name took the first's folder"
  [ "$("$CONTEXTS" list)" = $'orbit-ticket-calls\tOrbit · ticket calls\norbit-ticket-calls-2\tOrbit · ticket calls' ] ||
    fail "list: $("$CONTEXTS" list)"
  "$CONTEXTS" delete orbit-ticket-calls-2
}

test_add_links_each_app_once() {
  "$CONTEXTS" add orbit-ticket-calls "$CART" || fail "add failed"
  "$CONTEXTS" add orbit-ticket-calls "$CART"
  "$CONTEXTS" add orbit-ticket-calls "$API"
  [ "$(readlink "$WORKSPACES/orbit-ticket-calls/app-feat-cart")" = "$CART" ] || fail "no link to the app's folder"
  [ "$("$CONTEXTS" apps orbit-ticket-calls)" = "$API"$'\n'"$CART" ] || fail "apps: $("$CONTEXTS" apps orbit-ticket-calls)"
  ! "$CONTEXTS" add orbit-ticket-calls "$TEST_ROOT/nowhere" 2>/dev/null || fail "a folder that does not exist was added"
}

# One app session in two workspaces: both have it.
test_a_shared_app_belongs_to_both() {
  "$CONTEXTS" create 'Orbit · support' >/dev/null
  "$CONTEXTS" add orbit-support "$API"
  [ "$("$CONTEXTS" of "$API")" = $'orbit-support\norbit-ticket-calls' ] || fail "of: $("$CONTEXTS" of "$API")"
  [ "$("$CONTEXTS" of "$CART")" = orbit-ticket-calls ] || fail "of the unshared one: $("$CONTEXTS" of "$CART")"
}

test_a_missing_folder_is_still_listed() {
  "$CONTEXTS" add orbit-support "$OLD"
  "$ROOT/config/tmuxinator/worktree.sh" remove "$OLD" >/dev/null
  "$CONTEXTS" apps orbit-support | grep -qx "$OLD" || fail "the removed folder left the list: $("$CONTEXTS" apps orbit-support)"
}

test_drop_rename_and_delete_never_touch_the_apps() {
  "$CONTEXTS" drop orbit-support "$API"
  [ ! -e "$WORKSPACES/orbit-support/api-main" ] || fail "drop kept the link"
  [ -d "$API" ] || fail "drop touched the app's folder"
  "$CONTEXTS" rename orbit-support 'Orbit · support groups'
  [ "$(cat "$WORKSPACES/orbit-support/.devws-name")" = 'Orbit · support groups' ] || fail "rename"
  "$CONTEXTS" delete orbit-support
  [ ! -e "$WORKSPACES/orbit-support" ] || fail "delete kept the folder"
  [ -d "$API" ] && [ -d "$CART" ] || fail "delete touched an app's folder"
}

# Asked: the app, then one of its branch folders (or an open session).
test_add_app_asks_the_app_and_its_branch() {
  printf '%s\n' app 'feat/old' Done > "$TEST_ROOT/answers"
  "$ROOT/config/tmuxinator/worktree.sh" ensure "$APP_BARE" feat/old origin/main >/dev/null 2>&1
  "$CONTEXTS" add-app orbit-ticket-calls </dev/null >/dev/null 2>&1 || fail "add-app failed"
  "$CONTEXTS" apps orbit-ticket-calls | grep -qx "$OLD" || fail "the picked folder was not added: $("$CONTEXTS" apps orbit-ticket-calls)"
}

# A new branch: its folder is made (worktree.sh), linked, not opened.
test_add_app_makes_a_new_branch() {
  printf '%s\n' api 'New branch' main Done > "$TEST_ROOT/answers"
  printf 'feat/calls\n' | "$CONTEXTS" add-app orbit-ticket-calls >/dev/null 2>&1 || fail "add-app with a new branch failed"
  [ -d "$DEVWS_HOME/acme/api/api-feat-calls" ] || fail "the new branch has no folder"
  "$CONTEXTS" apps orbit-ticket-calls | grep -qx "$DEVWS_HOME/acme/api/api-feat-calls" ||
    fail "the new branch was not added: $("$CONTEXTS" apps orbit-ticket-calls)"
}

test_create_makes_a_named_folder
test_add_links_each_app_once
test_a_shared_app_belongs_to_both
test_a_missing_folder_is_still_listed
test_drop_rename_and_delete_never_touch_the_apps
test_add_app_asks_the_app_and_its_branch
test_add_app_makes_a_new_branch

printf 'Contexts tests passed.\n'
