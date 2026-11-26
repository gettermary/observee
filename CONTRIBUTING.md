# Contributing to observee

Thanks for helping. Bug reports, fixes and platform work are all welcome. The Linux and Windows
backends haven't been started, so they're open for the taking.

## Before you start

- For anything bigger than a small fix, open an issue first so we can agree on the approach.
- [DESIGN.md](DESIGN.md) explains how observee is put together and what's planned. Read the part
  that covers the area you're changing.

## Build and test

```sh
cargo build
cargo test                            # unit tests against an in-memory fake platform; any OS, no permissions
cargo fmt --check
cargo clippy --all-targets -- -D warnings
scripts/e2e.sh                        # macOS only: drives a small test app on your real screen
```

CI runs `fmt`, `clippy` and `test` on macOS, Linux and Windows. A pull request needs all three green.
`scripts/e2e.sh` moves the real mouse and keyboard, so don't touch them while it runs.

## Pull requests

- Keep each pull request to one change, with a title that says what it does.
- Add or update a test for behaviour you change. Most logic can be tested against the fake platform
  in `cargo test`.
- If a change touches the real screen (input, capture, accessibility), say in the description which
  OS you checked it on.
- Tools that act (click, type, press keys) must keep the safety rules in the README: keystrokes need
  a target, blocked apps stay blocked, typed text is never logged.

## Releases (maintainers)

Releases are built on a Mac, not in CI. Bump `version` in `Cargo.toml`, commit, then run
`scripts/release.sh`: it checks, builds a universal macOS binary, tags `v<version>` and publishes
the GitHub Release. `scripts/release.sh --dry-run` only builds `dist/`.

## Reporting a security issue

Don't open a public issue for anything that lets observee act outside what the user allowed. Email
security@termary.com instead.
