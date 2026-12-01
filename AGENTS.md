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
- Linux, macOS, and Windows should have the same features and behavior. When a platform can't match, tell the user and work out a solution with them.
- No legacy code. When you replace something, delete the old path in the same change instead of keeping it behind a fallback or compat shim. Migrations and version bumps are fine when the data or protocol actually changes.

## Architecture

- The UI talks to the core only through its public interface: events, commands, and cache queries. It never reaches into gateway or HTTP internals.
- Every REST request and gateway command the client chooses to send passes through the outbound middleware, so plugins can filter or rewrite it. Heartbeats and resumes are protocol upkeep and skip it.
- Sessions are values, not globals. Several accounts, including bot accounts, can run at once.
- Discord's wire types live in `discidium-model`. Parse lists leniently, so one entry Discord changed doesn't drop the whole event.
- Plugins are their own crates and use only `discidium-core`'s public API, the same API the app uses.
- Views read the snapshot that `crates/discidium/src/snapshot.rs` builds from the cache, never the cache itself.

## Discord

- Tests never contact Discord. They run against recorded gateway and REST traffic replayed locally.
- `discidium --replay demo` runs the client against a local fake server with made-up data, so you can look at the UI without an account. `--record <file>` captures real traffic with tokens and emails redacted.
- Never commit tokens, or recordings that contain tokens or another person's private data.

## Code

- Break up god files. Shared logic goes in a shared module, not copied into each caller.
- Fix warnings instead of silencing them.
- Delete tests that don't test anything real.
- Unit tests for `foo.rs` go in `foo/tests.rs`, declared as `#[cfg(test)] mod tests;`. Never inline a test module. Split large ones into `foo/tests/*.rs`.
- Comments only for code so unusual that a reader can't infer why it must be written that way. Never comment to explain a change.
- Rust dependencies go in `[workspace.dependencies]` with a full version triple.

## Checks and CI

- `just check` and `nix flake check` are expensive. Run `just generate-cargo-nix` after changing dependencies and `just format` before finishing. Run narrow checks for what you touched: `just lint`, `cargo nextest run -p <crate> --all-features`, or the matching recipe in the `justfile`.
- Fix flaky tests, don't rerun them.
- CI tests Linux, macOS, and Windows.
- Profiles live in `Cargo.toml`. Rustflags live in `.cargo/config.toml`.
