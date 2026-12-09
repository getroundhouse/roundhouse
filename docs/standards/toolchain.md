# The Rust toolchain

Which Rust builds the code, the unstable build settings it turns on, and how it moves to a new nightly. `docs/decisions/rust-nightly.md` says why it's a nightly.

`rust-toolchain.toml` pins a nightly by its date, such as `nightly-2026-12-05`, with Clippy and rustfmt. rustup installs it on first use, in a checkout, in CI and in the release workflows, so the app ships from it. *Unconfirmed*

The nightly is for the settings of Cargo, rustc and rustfmt, and the code stays stable Rust. The `unstable_features` lint refuses `#![feature]` in every crate, so going back to stable changes only `rust-toolchain.toml`, `.cargo/config.toml` and `rustfmt.toml`. The lint doesn't catch a library function stabilized after the newest stable release, which going back would wait for. *Unconfirmed*

## Unstable settings

Each goes on in `.cargo/config.toml`, in its own PR, with a measurement of what it saves and what it costs. A bump that finds one changed or broken takes it out, and its PR says what that costs. *Unconfirmed*

rustfmt's unstable options, in `rustfmt.toml`, change how the code reads rather than how fast it builds, so each goes on when it makes the code cleaner.

A setting that changes how features resolve, such as workspace feature unification, also changes what a release ships, and what each CI job builds. Its PR compares the packages each of them builds, with it and without.

## Moving to a new nightly

Renovate opens a PR each Monday, moving `rust-toolchain.toml` to a new nightly. The nightly is at least three days old. *Unconfirmed* Someone can make the same change by hand to take a fix sooner. It needs the owner, as a standard, and merges only once all of these pass:

1. **rustup installs the date.** It refuses one that lacks a component on a target CI builds for, and the PR then takes the day before.
2. **CI's checks,** with the `kit` job, which runs Clippy on our copy of gpui-kit. A new lint in our code is fixed here, and code that rustfmt now writes differently is formatted again. One in the kit is fixed as upstream would fix it, as `third_party/README.md` says.
3. **The release and Windows workflows,** which a change to `rust-toolchain.toml` starts on the PR. Every merge publishes, so a build that only a release makes has to pass before the PR merges.
4. **On a Mac, the iPhone app's release build,** `cargo run --locked -p iphone -- compile OUT`, which TestFlight builds only from `main`.
5. **On a Mac, the gallery,** `cargo test -p desktop --test ui gallery`, since a compiler can move a screen's pixels.
6. **Cargo's changelog,** at `https://doc.rust-lang.org/nightly/cargo/CHANGELOG.html`, read for the settings above. One that changed is fixed in the same PR, or taken out.

A compiler crash, or a fix the PR can't make, means trying an earlier date, or skipping the week. Before skipping, search `rust-lang/rust`'s issues for the crash, and file it if it isn't there. To go back to stable, pin a stable version, and take the unstable settings out of `.cargo/config.toml` and `rustfmt.toml`.
