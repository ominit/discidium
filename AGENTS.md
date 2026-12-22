# AGENTS.md

Discidium is a third-party Discord client written in Rust with Rune as the UI framework. Goals: full Discord capability, and a plugin system where the default client is itself a set of plugins.

Most of the repo is written by agents, so existing code is not proof of a deliberate decision. Don't copy a bad pattern. Point it out and ask before building on it.

## Priorities

1. Correctness and reliability, including gateway reconnects and resumes, rate limits, and partial or out-of-order events.
2. Performance. Keep startup minimal and the UI responsive to input.

## Scope

- Don't add flags, subcommands, config files, or just recipes the task didn't call for. A command earns its place only if someone would actually run it.
- Fix clear bugs and perf problems without asking. If a behavior might be intentional, ask before changing it.
- Don't restrict a user's own choices to protect them from themselves.
- Only plugins that recreate the official Discord client are on by default. Every other plugin stays off until the user turns it on.
- Linux, macOS, and Windows should have the same features and behavior. When a platform can't match, tell the user and work out a solution with them.
- No legacy code. When you replace something, delete the old path in the same change instead of keeping it behind a fallback or compat shim. Migrations and version bumps are fine when the data or protocol actually changes. Write experiments as production code.

## Discord

- Using Discidium should not get anyone banned. Act like the official client: send the requests it would send, when it would send them, and follow rate limits.
- Never automate a user account, spam, scrape, or otherwise abuse the API, not even in a plugin. Automation is for real bot accounts.
- Gray-area features are fine as plugins.
- Tests never contact Discord. They run against recorded gateway and REST traffic replayed locally.
- `discidium --replay demo` runs the client against a local fake server with made-up data, so you can look at the UI without an account. `--record <file>` captures real traffic with tokens, passwords, emails, and phone numbers redacted. Messages and usernames stay in the file.
- Never commit tokens, or recordings that contain tokens or another person's private data.

## Code

- Break up god files. Shared logic goes in a shared module, not copied into each caller.
- Fix warnings instead of silencing them.
- Delete tests that don't test anything real.
- Unit tests for `foo.rs` go in `foo/tests.rs`, declared as `#[cfg(test)] mod tests;`. Never inline a test module. Split large ones into `foo/tests/*.rs`.
- Comments only for code so unusual that a reader can't infer why it must be written that way. Never comment to explain a change.
- Rust dependencies go in `[workspace.dependencies]` with a full version triple.

## Checks and CI

- `just check` and `nix flake check` are expensive, and CI covers both, so you usually don't need to run them. Run `nix fmt` before finishing. Run narrow checks for what you touched: `just lint`, `cargo nextest run -p <crate> --all-features`, or the matching recipe in the `justfile`.
- Fix flaky tests, don't rerun them.
- CI tests Linux, macOS, and Windows.
