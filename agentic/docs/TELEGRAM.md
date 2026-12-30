# Telegram: the teams on your phone

`devagentics telegram` keeps the teams going while you are away from the
terminal. Each application gets a topic in a private Telegram group of yours. What
needs you arrives there with buttons, and what you write there goes to that
team's leader, exactly as from the board (`telegram.rs`, texts in
`telegram_view.rs`).

## Setting it up, once

1. In Telegram, talk to **@BotFather**: `/newbot`, a name, a username. It
   gives you a token like `123456:ABC…`.
2. Make a group with only you in it. In its settings, turn **Topics** on.
3. Add your bot to the group and make it an **admin** with *Manage topics*.
   An admin bot reads every message in the group; that is how your words
   reach it.
4. On this machine run `devagentics telegram setup` and paste the token (it
   isn't shown). It prints a code; send `/pair <code>` in the group.

From then on, the next board starts the service in the background, as it
starts the devws page; `devagentics telegram` runs it in the foreground.
`devagentics telegram status` says whether it is paired; `devagentics
telegram off` deletes its settings and token on this machine.

Each application (a team's repositories) has one topic. Teams on the same
application share it, and their messages then start with the branch; your
words go to the first of them, a reply to the one that asked. A team whose
workspace is closed is not followed.

## What it does

| In Telegram | What happens |
| --- | --- |
| A slice to start: **Go**, **Grill me**, **Add a note** | `slices::start`, as the board's start menu; a note asks you to reply with it |
| A slice to check: **Yes**, **Change**, **No** | `slices::verdict`; Change asks for your words; No asks "sure?" first, since it reverts the slice |
| **📷 Screenshots** on a slice | Its latest preview set's images, as photos |
| A plan revision: **Approve**, **Don't approve** | `needs_you::answer`, as the devws page |
| A designer's round: its contact sheet, then its tries by letter | **✅ Take…** asks the letters you take (C, with darker blacks) and closes the brief; **🔁 Another round…** or a plain reply sends your words to the designer, which starts the next round; **📷 Each try** sends every try as a photo (`references::quick_answer`) |
| A permission: **Allow**, **Deny** | What the leader wants to do and what it does on this machine, in plain words; the exact call is folded under it. `needs_you::answer`: the leader runs or drops that exact call |
| A reply to the leader's question (or to any item) | Your answer, about that item, to the leader |
| Any other message in an application's topic | To its team's leader (`leader::tell`) |
| `/status` | Every open team by its application's name, its branch under it: running or stopped, steps done, who works; closed teams in one last line. Inside an application's topic, its team in detail |

It also posts, without being asked:

- each new thing that needs you, once; when it is answered (from Telegram,
  the board or the page) its message is edited to say so;
- what the leader tells you with `tell_user` (its summaries);
- a team that went quiet: nobody working and nothing waiting for you, or
  its dispatcher stopped, once per quiet spell (after a minute).

## Security

- The token is in `~/.devagentics/telegram.toml`, readable by you only
  (mode 0600). curl reads each request on stdin, so the token never shows
  in `ps`, where other accounts on the machine could see it.
- Only the user who sent `/pair`, in the paired group, is listened to;
  anything else is ignored and noted in `~/.devagentics/telegram.log`.
- What is sent leaves this machine: slice cards, questions, permission
  arguments, the leader's summaries and screenshots go through Telegram's
  servers.
