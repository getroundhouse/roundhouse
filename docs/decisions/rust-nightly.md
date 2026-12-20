# Rust is a dated nightly, using nightly features where they provide a clear, significant benefit

**Status:** Decided, with weekly bumps. Shipping from the nightly is *Unconfirmed*.
**First recorded:** 2026-12-08.

`rust-toolchain.toml` pins a nightly by its date, such as `nightly-2026-12-05`, and every build uses it, releases among them. Nightly features are adopted when they provide a clear and significant benefit, rather than for minor convenience. Each Cargo or rustc setting goes into `.cargo/config.toml` with a measurement, as `docs/standards/toolchain.md` says.

The `unstable_features` lint still denies `#![feature]` by default, so language or library features stay an explicit choice rather than creeping in. Returning to stable removes the unstable settings from `.cargo/config.toml` and `rustfmt.toml` and replaces any manifest or code features that relied on nightly.

What the nightly makes possible here, from earlier measurements:

- **Feature unification.** `cargo test -p agents`, `cargo test` and `cargo test --workspace` otherwise build 22 crates with different features, such as `serde` and `syn`. `.cargo/config.toml` unifies them so a checkout shares one build of each crate, cutting Windows CI from 2,094 to 1,757 library units. Releases override it to `selected`, enforced by `crates/release-guard`.
- **The parallel frontend,** which runs rustc's analysis on several threads: 2 unless told, and 8 as `.cargo/config.toml` tells it. On an M4 Max, 8 threads against stable's one checked the workspace's own crates 1.6 times as fast, and built the backend's tests cold 1.23 times as fast. A one-file change rebuilt no faster incrementally, but without incremental builds, as on CI's Linux runners, the desktop app's UI tests rebuilt 1.3 times as fast.
- **Checksum freshness,** which tells what changed from file contents, so a fresh checkout over a restored `target/` rebuilds only what changed.
- **Artifact dependencies (`bindeps`),** which let test `[dev-dependencies]` declare stand-in binaries (`artifact = "bin"`) directly in `Cargo.toml`. Cargo builds every needed stand-in before tests start, eliminating runtime `cargo build` calls inside tests that stalled parallel test runs.

## Chosen over

- **Stable, waiting for each feature to stabilize,** as issue #1285 planned. Each waits for Rust's own schedule, which says nothing about when.
- **A nightly for checks and checkouts, and stable for releases.** A release would come from a compiler no check ran, and two toolchains would need bumping.
- **`RUSTC_BOOTSTRAP=1` on stable.** Cargo reads it only from its environment, which no config file sets. It also reaches build scripts, so crates that probe the compiler compile their nightly code anyway.
- **`cargo-hakari` for unification,** which generates a crate every member depends on. It's regenerated whenever a dependency changes, Renovate's PRs among them, and doesn't cover our crates' `testing` features.

## What it costs

- **The app ships from a compiler that skipped beta's six weeks.** A bump runs every release build before it merges, which finds a crash, but not wrong code generated.
- **A compiler can crash on our dependencies.** The nightly of 2026-11-13 crashed compiling `pathfinder_geometry`, which GPUI uses. A bump then waits for a later date.
- **Some crates compile different code on a nightly.** `anyhow`'s build script, for one, turns on unstable features when it finds a nightly compiler.
- **A bump is weekly work.** Clippy's new lints reach us six weeks early, and the move to this nightly needed 17 changes for four of them.
- **Cargo's build directory has a new layout,** so a test's program is no longer in `target/debug/deps`. Code that found it there had to change.
- **An unstable setting can change or go between dates,** so a bump reads Cargo's changelog.
