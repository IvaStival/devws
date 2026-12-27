#!/usr/bin/env bash
# The branch folders no workspace is open on (closed_folders.sh), each with
# what is left in it: uncommitted changes, commits not pushed, a PR open, not
# merged; or clean. The sidebar lists them in its CLOSED APPS group.

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TEST_ROOT="$(mktemp -d "${TMPDIR:-/tmp}/devws-closed.XXXXXX")"
TEST_ROOT="$(cd "$TEST_ROOT" && pwd -P)"
CLOSED="$ROOT/config/tmuxinator/closed_folders.sh"

cleanup() {
  rm -rf "$TEST_ROOT"
}
trap cleanup EXIT

fail() {
  printf 'Closed folders test failed: %s\n' "$*" >&2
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

# tmux lists the open workspaces' folders from open.roots; tmuxinator records
# what it was asked to start.
cat > "$TEST_ROOT/bin/tmux" <<EOF
#!/usr/bin/env bash
[ "\$1" = list-sessions ] && cat "$TEST_ROOT/open.roots" 2>/dev/null
exit 0
EOF
cat > "$TEST_ROOT/bin/tmuxinator" <<EOF
#!/usr/bin/env bash
printf '%s\n' "\$*" >> "$TEST_ROOT/tmuxinator.log"
EOF
chmod +x "$TEST_ROOT/bin/"*
export PATH="$TEST_ROOT/bin:$PATH"
unset TMUX TMUX_PANE

# acme/app with branch folders: clean, changed, ahead (a commit not pushed),
# pushed (its commit on GitHub, its PR merged), proposed (pushed, no PR),
# reviewed (a PR open), opened (changed, but a workspace is on it) and linked
# (only a shared file linked in). GitHub has no PR for any branch it is asked
# about.
REMOTE="$TEST_ROOT/remotes/acme/app.git"
git init -q --bare -b main "$REMOTE"
SEED="$TEST_ROOT/seed"
git init -q -b main "$SEED"
git -C "$SEED" commit -q --allow-empty -m first
git -C "$SEED" remote add origin "$REMOTE"
git -C "$SEED" push -q origin main
BARE="$("$ROOT/config/tmuxinator/github_repo.sh" ensure acme/app 2>/dev/null)"
APP="$DEVWS_HOME/acme/app"
cat > "$TEST_ROOT/bin/gh" <<'EOF'
#!/usr/bin/env bash
echo 'no pull requests found for branch' >&2
exit 1
EOF
chmod +x "$TEST_ROOT/bin/gh"
for branch in clean changed ahead pushed proposed reviewed opened linked; do
  "$ROOT/config/tmuxinator/worktree.sh" ensure "$BARE" "feat/$branch" origin/main >/dev/null 2>&1
done
printf 'draft\n' > "$APP/app-feat-changed/notes.txt"
printf 'draft\n' > "$APP/app-feat-opened/notes.txt"
git -C "$APP/app-feat-ahead" commit -q --allow-empty -m 'not pushed'
git -C "$APP/app-feat-pushed" commit -q --allow-empty -m 'pushed'
git -C "$APP/app-feat-pushed" push -q -u origin feat/pushed 2>/dev/null
printf '0 merged\n' > "$(git -C "$APP/app-feat-pushed" rev-parse --path-format=absolute --git-dir)/devws-pr"
git -C "$APP/app-feat-proposed" commit -q --allow-empty -m 'proposed'
git -C "$APP/app-feat-proposed" push -q -u origin feat/proposed 2>/dev/null
git -C "$BARE" fetch -q origin
printf '0 open\n' > "$(git -C "$APP/app-feat-reviewed" rev-parse --path-format=absolute --git-dir)/devws-pr"
mkdir -p "$APP/.shared"
printf 'SECRET=1\n' > "$APP/.shared/.env"
"$ROOT/config/tmuxinator/shared_files.sh" link "$APP" "$APP/app-feat-linked" >/dev/null
# A checkout outside DEVWS_HOME that devws opened (recent.sh): not a branch
# folder, never listed.
SOLO="$TEST_ROOT/projects/solo"
git init -q -b main "$SOLO"
printf 'draft\n' > "$SOLO/notes.txt"
"$HOME/.tmuxinator/recent.sh" add "$SOLO" claude nvim
printf '%s\n' "$APP/app-feat-opened" > "$TEST_ROOT/open.roots"

listed() {
  "$CLOSED" list | cut -f1 | sed "s|^$APP/||" | LC_ALL=C sort | tr '\n' ' '
}

# Every branch folder no workspace is open on, clean or not.
test_every_closed_branch_folder_is_listed() {
  [ "$(listed)" = "app-feat-ahead app-feat-changed app-feat-clean app-feat-linked app-feat-proposed app-feat-pushed app-feat-reviewed " ] ||
    fail "the closed folders are: $(listed)"
}

test_a_row_says_what_is_left_in_it() {
  local rows
  rows="$("$CLOSED" list)"
  grep -qx "$APP/app-feat-changed"$'\tapp\tfeat/changed\t1 change' <<<"$rows" || fail "changes: $rows"
  grep -qx "$APP/app-feat-ahead"$'\tapp\tfeat/ahead\t1 not pushed' <<<"$rows" || fail "not pushed: $rows"
  grep -qx "$APP/app-feat-reviewed"$'\tapp\tfeat/reviewed\tPR open' <<<"$rows" || fail "PR open: $rows"
  grep -qx "$APP/app-feat-proposed"$'\tapp\tfeat/proposed\tnot merged' <<<"$rows" || fail "not merged: $rows"
  grep -qx "$APP/app-feat-clean"$'\tapp\tfeat/clean\tclean' <<<"$rows" || fail "clean: $rows"
  grep -qx "$APP/app-feat-pushed"$'\tapp\tfeat/pushed\tclean' <<<"$rows" || fail "merged by its PR: $rows"
  grep -qx "$APP/app-feat-linked"$'\tapp\tfeat/linked\tclean' <<<"$rows" || fail "a shared link is a change: $rows"
}

# The cache the sidebar reads: written, and "changed" only when it did.
test_refresh_says_whether_the_list_changed() {
  local cache="$TEST_ROOT/closed.tsv"
  export DEVWS_CLOSED_EVERY=0
  "$CLOSED" refresh "$cache" || fail "a first refresh did not say it changed"
  [ "$(cut -f1 "$cache" | wc -l | tr -d ' ')" = 7 ] || fail "the cache holds: $(cat "$cache")"
  ! "$CLOSED" refresh "$cache" || fail "a refresh with nothing new said it changed"
}

# Under load a refresh can outlast the sidebar's 30 seconds: one already
# running, or one done less than DEVWS_CLOSED_EVERY seconds ago, is enough.
test_a_refresh_never_runs_twice_at_once() {
  local cache="$TEST_ROOT/once.tsv"
  mkdir "$cache.lock"
  ! "$CLOSED" refresh "$cache" || fail "a refresh ran beside another"
  [ ! -e "$cache" ] || fail "a refresh beside another wrote the cache"
  rmdir "$cache.lock"
  "$CLOSED" refresh "$cache" || fail "the first refresh did not run"
  printf 'old\n' > "$cache"
  ! DEVWS_CLOSED_EVERY=600 "$CLOSED" refresh "$cache" || fail "a refresh ran again too soon"
  [ "$(cat "$cache")" = old ] || fail "a refresh too soon rewrote the cache"
  DEVWS_CLOSED_EVERY=0 "$CLOSED" refresh "$cache" || fail "a refresh with no wait did not run"
  [ ! -e "$cache.lock" ] || fail "a refresh left its lock"
}

# Closing a workspace checks only its folder: added when it holds work,
# dropped when it does not (or is gone); the other rows stay as they were.
test_update_checks_only_the_folder_given() {
  local cache="$TEST_ROOT/update.tsv"
  printf '%s\tapp\tfeat/other\tPR open\n' /elsewhere/app-feat-other > "$cache"
  "$CLOSED" update "$cache" "$APP/app-feat-changed" || fail "update failed"
  grep -qx "$APP/app-feat-changed"$'\tapp\tfeat/changed\t1 change' "$cache" || fail "the folder with work was not added: $(cat "$cache")"
  grep -q '^/elsewhere/app-feat-other' "$cache" || fail "another row was lost: $(cat "$cache")"
  "$CLOSED" update "$cache" "$APP/app-feat-changed"
  [ "$(grep -c "^$APP/app-feat-changed" "$cache")" = 1 ] || fail "a second update repeated the row: $(cat "$cache")"
  "$CLOSED" update "$cache" "$APP/app-feat-clean"
  grep -qx "$APP/app-feat-clean"$'\tapp\tfeat/clean\tclean' "$cache" || fail "a clean folder was not added: $(cat "$cache")"
  "$CLOSED" update "$cache" /elsewhere/app-feat-other
  ! grep -q '^/elsewhere/app-feat-other' "$cache" || fail "a folder that is gone kept its row"
}

test_reopening_uses_the_agent_and_editor_it_had() {
  "$HOME/.tmuxinator/recent.sh" add "$APP/app-feat-changed" claude nvim
  : > "$TEST_ROOT/tmuxinator.log"
  "$CLOSED" open "$APP/app-feat-changed" >/dev/null 2>&1 || fail "reopening failed"
  grep -qx "start dev project_root=$APP/app-feat-changed agent=claude editor=nvim" "$TEST_ROOT/tmuxinator.log" ||
    fail "tmuxinator was asked: $(cat "$TEST_ROOT/tmuxinator.log")"
}

# Asked first; git keeps a folder with a tracked change; the branch stays.
test_removing_asks_and_keeps_the_branch() {
  printf 'n\n' | "$CLOSED" remove "$APP/app-feat-changed" >/dev/null 2>&1 || true
  [ -d "$APP/app-feat-changed" ] || fail "the folder went though the answer was no"
  printf 'y\n' | "$CLOSED" remove "$APP/app-feat-changed" >/dev/null 2>&1 || fail "removing the untracked folder failed"
  [ ! -e "$APP/app-feat-changed" ] || fail "the folder with only untracked files is still there"
  git -C "$BARE" show-ref --verify --quiet refs/heads/feat/changed || fail "removing deleted the branch"
  printf 'tracked\n' > "$APP/app-feat-clean/tracked.txt"
  git -C "$APP/app-feat-clean" add tracked.txt
  printf 'y\n' | "$CLOSED" remove "$APP/app-feat-clean" >/dev/null 2>&1 && fail "a folder with a tracked change was removed"
  [ -f "$APP/app-feat-clean/tracked.txt" ] || fail "the tracked change was lost"
}

test_every_closed_branch_folder_is_listed
test_a_row_says_what_is_left_in_it
test_refresh_says_whether_the_list_changed
test_a_refresh_never_runs_twice_at_once
test_update_checks_only_the_folder_given
test_reopening_uses_the_agent_and_editor_it_had
test_removing_asks_and_keeps_the_branch

printf 'Closed folders tests passed.\n'
