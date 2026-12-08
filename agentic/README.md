# devAgentics

A reviewed team of AI agents for devws, the module in this folder. You talk
to a leader that plans with you and writes no code; workers write the code in
sealed containers, an independent reviewer reads every change, and you check
the result in small slices. At the end the team opens linked draft pull
requests.

devws stays the screen and workspace layer (panes, agent states, worktrees);
devAgentics adds the team: roles, tasks across repos, orders, reviews, checks,
the log and the leader's tools.

- Using a team: [docs/usage.md](docs/usage.md).
- How it works, for developers: [docs/README.md](docs/README.md), starting
  with [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

```sh
cargo test                                    # unit tests and a whole task through the binary
cargo clippy --all-targets -- -D warnings
cargo install --path . --locked              # puts `devagentics` on your PATH (./install.sh does it)
```
