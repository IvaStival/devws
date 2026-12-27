# Control the teams from your phone through Telegram

**Status:** Built, not yet tried against Telegram itself: `scripts/check.sh` passes. Tests use a fake Bot API (a Rust `Api` trait) rather than a fake curl on PATH; the curl request format is tested on its own. Images to approve get a text message pointing to the devws page, without photos.

## Context

Teams wait hours for you when you are away from the terminal. The board and the devws page only work on this machine (the page through an SSH tunnel), and ntfy only tells you something happened. You want to keep the teams going from your phone: see what needs you and answer it, talk to the leader, and follow progress, in Telegram.

What you chose: answer what needs you, talk to the leader, status and progress; one Telegram topic per team; pushed to you: what needs you, the leader's summaries, a team that stopped.

## In plain words

1. **Setup, once:** create a bot with @BotFather (it gives a token), create a private Telegram group with Topics on, add the bot as admin. Then run `devagentics telegram setup`: it asks the token (typed, never on the command line), prints a one-time code, and you send `/pair <code>` in the group. From then on the bot answers only you, in that group.
2. **Each team gets its own topic**, made automatically: "Owl · feat-refactor", "publisherProvider · feat-system-observer".
3. **What needs you arrives in the team's topic at once, with buttons:**
   ```
   ⚠ Slice SL2F · Webhooks endpoint filter — needs your check
   Do: … Expect: … Not verified: …
   [ ✅ Yes ] [ ✏️ Change ] [ ❌ No ] [ 📷 Screenshots ]
   ```
   - slice to start: Go / Grill me / Add a note; slice to check: Yes / Change / No (No asks "sure?" first);
   - permission: Allow / Deny, with the exact call;
   - plan revision: Approve / Don't approve, with its changes;
   - the leader's question: **reply** to the message to answer;
   - Change and "Add a note" ask you to reply with your words.
   After an answer the message is edited to show what you chose, so the topic reads as a history.
4. **Talk to the leader:** any message you write in a team's topic goes to its leader, exactly as the board's message box does. The leader's summaries to you come back into the topic.
5. **Status:** `/status` in the main topic lists every team (running or stopped, phase, steps done/total, who works on what, usage). `/status` inside a team's topic shows that team in detail. 📷 sends a slice's preview screenshots as photos.
6. **A team that stopped** (nobody working, nothing queued) gets one message in its topic.

## Approach

### A `devagentics telegram` service, one per machine

- New module `agentic/src/telegram.rs` (+ `telegram_view.rs` for the texts and buttons, so the protocol and the wording stay separate).
- Runs like the page server: `devagentics telegram` in the foreground, and the board starts it in the background when Telegram is set up (same pattern as `web::start_in_background`, `main.rs` ~1680), one instance held by a lock file.
- **Telegram API through `curl`**, already required by devws (alerts), so no new Rust HTTP/TLS dependency. The token never appears on a command line (other accounts on this machine can read `ps`): the request goes to curl on stdin as a config (`curl -K -`), the body as JSON on stdin.
- Long polling (`getUpdates`, 50 s): nothing listens on a port; it works behind NAT and from anywhere.
- **Settings** in `~/.devagentics/telegram.toml`, mode 0600: token, group chat id, your Telegram user id, each task's topic id, the update offset. Messages from anyone but your user id, or from another chat, are ignored and logged.

### Pushing (every 5 s, per task in `~/.devagentics/tasks`)

- What needs you: `needs_you::items` (`needs_you.rs`), diffed against the items already sent (kept in the settings file with each message id, to edit it once answered or gone).
- The leader's summaries: a new leader tool **`tell_user(text)`** (`mcp.rs`), logged as a new `log::Kind::User` line. The role (`roles/leader.md`) tells the leader to call it with what it would tell you at the end of a turn. Program-neutral (Claude or Codex leader). The board's Activity shows these lines too.
- A stopped team: `watch::is_running` plus the same "nobody working, nothing queued" rule `team_alert.sh` uses, once per quiet spell.

### Answering (reuse, no second path)

- Buttons: `callback_data` is a short key (`k17`) mapped in the settings to `(task, item id, choice)`; Telegram limits it to 64 bytes.
- Slices: `slices::start` / `slices::verdict` (as `web_slices.rs` does). Permissions, revisions, questions: `needs_you::answer`. Free text: `leader::tell(task, &About::General, text)`; a reply to an item's message: `leader::tell` about that item.
- Status: built from `status.rs` (`task_status` summary) and `web_team::members`; screenshots from the slice's preview set (`state.previews`), sent with `sendPhoto`.

### CLI

- `devagentics telegram setup | status | off` (off deletes the settings; the bot stays yours in Telegram).
- Documented in `agentic/docs/CLI.md`, plus a short guide `agentic/docs/TELEGRAM.md` (setup with screenshots-free steps, what each button does, security: the token file, only your user id, what leaves the machine — item texts and screenshots go to Telegram's servers).

## Files

- New: `agentic/src/telegram.rs`, `agentic/src/telegram_view.rs`, `agentic/docs/TELEGRAM.md`
- `agentic/src/main.rs` (command, `mod`), `agentic/src/board_tui.rs` (start in background)
- `agentic/src/mcp.rs` (`tell_user`), `agentic/src/log.rs` (`Kind::User`), `agentic/roles/leader.md`, `agentic/docs/LEADER.md`, `agentic/docs/CLI.md`

## Tests first

- `telegram_view`: each kind of item gives its text and buttons; long texts are cut to Telegram's 4096 chars; text is escaped for Telegram's HTML mode.
- `telegram`, with a fake `curl` on PATH that records requests and replays canned updates:
  - a new item is sent once, to its team's topic; answered or gone, its message is edited;
  - a button press calls the same answer as the page (slice Yes recorded; permission Allow reaches the leader's inbox);
  - a text in a topic reaches that team's leader; a reply answers its item;
  - a message from another user or chat is ignored;
  - the token is never in curl's arguments;
  - pairing: only the printed code pairs, once.
- `tell_user` logs `Kind::User` and the push sends it.

## Verification

1. First: pull the new `main` (you said there are updates) and branch from it; PR #107/#109 status checked.
2. `cd agentic && cargo test`, then `scripts/check.sh`.
3. Install; you create the bot and the group, run `devagentics telegram setup`, pair.
4. On a real team: a slice check arrives with buttons; Yes from the phone shows on the board; a text reaches the leader's inbox; `/status` answers; the leader's next summary arrives.
