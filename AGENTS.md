# Repository Guidelines

## Project Structure

This Rust 2021 workspace has two applications. `crates/sdrtop/` contains the terminal UI and its presets in `src/config/presets/`. `crates/monasd/` provides the headless HTTP and WebSocket API. `crates/monas/` owns the shared engine, hardware backends, and signal workers. The `crates/monas-*/` libraries contain DSP, spectrum analysis, demodulation, and protocol decoders.

User documentation and screenshots live in `user_docs/` and `user_docs/pics/`. Engineering notes live in `dev_docs/`, standalone experiments in `research/`, and installer scripts and service files in `packaging/`.

## Build and Development

Run these commands from the repository root.

- `cargo build --workspace --locked` builds the workspace using the committed lockfile.
- `cargo run -p sdrtop -- --help` and `cargo run -p monasd -- --help` show local launch options.
- `cargo fmt --all -- --check` checks formatting. `cargo clippy --workspace --all-targets -- -D warnings` lints code and test targets.
- `cargo +1.88 check --workspace --locked --all-targets` checks the minimum supported Rust version.

## Coding Style

Use rustfmt's four-space indentation, `snake_case` for modules and functions, and `UpperCamelCase` for types. Start every new Rust file with `// SPDX-License-Identifier: GPL-3.0-or-later`. Keep stateless decoders in their own `monas-*` crates and their workers in `monas`. Keep signal processing in-tree except for `rustfft` and `num-complex`. Represent unknown measurements explicitly. [Project policy](POLICY.md)

## Testing

Run `cargo test --workspace --locked` or narrow the run with `cargo test -p monas --locked <filter>`. Place Rust unit tests alongside the implementation in `#[cfg(test)]` modules and use behavior-based names such as `the_same_seed_gives_the_same_signal`. Use deterministic fixtures where possible. See `crates/sdrtop/src/ui/golden.rs` for fixture-based terminal renders. CI runs the workspace tests without a numeric coverage threshold.

## Commits and Pull Requests

Use lowercase subjects such as `fix(soapy): keep the remote address in the open markup` and explain why in the body. Keep each PR to one topic. Agree on substantial changes and new dependencies in an issue first, then link it in the PR. Describe what changed, why, and how you tested it. Include the radio, firmware, host, sample rate, and procedure for hardware tests. Disclose AI assistance and update `user_docs/` and the Unreleased changelog for user-visible changes. [Contributing guide](CONTRIBUTING.md) · [PR template](.github/pull_request_template.md)
