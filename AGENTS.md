# AGENTS.md

Instructions for any coding agent working in this repository. `CLAUDE.md` is a symbolic link to this
file.

bugle is a small Rust library: one program announces that something happened (`emit`), any other
program of the same user hears it (`listen`). Read `README.md` first: what it promises is the
specification, and what it says bugle is not is not to be added.

## Commands

```
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test                      # Linux; needs dbus-daemon and busctl
BUGLE_TEST_BUS=dbus-broker cargo test   # the scenarios on the other bus of Linux
cargo deny check
```

CI runs these, with both zbus features, and runs `cargo test --lib` on macOS and Windows.

## Where things are

- `src/lib.rs`: the calls, and their documentation. Nothing public names a system's own channel.
- `src/declared.rs`: what a program declares, and what is announced held to it.
- `src/events.rs`: the bounded queue between what hears and what reads, the same for every system.
- `src/system/<system>.rs`: one module a system, with `emit` and `listen`.
- `tests/session.rs`: the scenarios, each on a private bus.

## What must hold

- **`emit` never harms the program that calls it**: every wait is bounded, the connection included;
  no panic, no thread or connection left behind, no runtime asked for.
- **What a listener hears is hostile until checked**: it may not panic, block, grow without end or
  spin on it. What cannot be given is dropped and counted.
- **Nothing wakes while nothing is said**: no timer, no polling.
- **No async runtime is forced on anyone**, and as few dependencies as possible. A new one is
  justified in its pull request. No `unsafe`.

## Working

- Minimum code: no feature, option or abstraction nobody asked for.
- The failing test first. Each scenario of an issue is a test of that name.
- Tests start a bus of their own in a temporary folder, never the user's, and give its address to
  child processes: never change an environment variable inside a test process.
- The Rust of the README is in `examples/readme.rs`, word for word: a test compares them.
- English, short. A comment says why, not what.
- **Public and neutral**: examples are invented (`app.timer`, `Finished`), no program that uses bugle
  is named, and no personal name, path, host or address appears anywhere.

## Git and releases

- Never commit on `main`: a branch `<type>/<issue>-<topic>` and a pull request that ends with
  `Closes #<n>`. No `--no-verify`, no rewriting of what is published.
- One commit, one intent: `<type>(<scope>): <subject>`, 72 characters at most, lowercase start, no
  final period.
- Types: feat, fix, refactor, test, docs, chore, build, ci, perf.
- Scopes: `api`, `linux`, `macos`, `windows`, `repo`, `ci`.
- Semantic versions, and `Cargo.toml` is the only place that says the version. Before 1.0, a change
  that breaks a call raises the minor version. The maintainer starts the `Release` workflow by hand: it
  makes the tag and the GitHub release, whose notes are the titles of the pull requests.
