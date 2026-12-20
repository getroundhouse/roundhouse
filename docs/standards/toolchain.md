# The Rust toolchain

Which Rust builds the code, the unstable build settings it turns on, and how it moves to a new nightly. `docs/decisions/rust-nightly.md` says why it's a nightly.

`rust-toolchain.toml` pins a nightly by its date, such as `nightly-2026-12-05`, with Clippy and rustfmt. rustup installs it on first use, in a checkout, in CI and in the release workflows, so the app ships from it. *Unconfirmed*

Use a nightly feature when it provides a clear and significant benefit, not for minor convenience. The `unstable_features` lint denies `#![feature]` by default, so language or library features require an explicit opt-in and a measured reason. Cargo's unstable settings, such as `checksum-freshness` and `bindeps`, go in `.cargo/config.toml`. *Unconfirmed*

## Unstable settings

Each unstable Cargo or rustc setting goes on in `.cargo/config.toml`, in a PR with a measurement of what it saves and what it costs. A bump that finds a setting changed or broken updates our use of it, or removes it and says what that costs. *Unconfirmed*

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
7. **Look for new features Roundhouse could use.** Compare the Rust and Cargo revisions that `rustc -Vv` and `cargo -Vv` report for the two nightlies. Check what's new or newly stable in the language, standard library and build tools. Try promising features on Roundhouse and measure the benefits and costs where practical. Report in the PR where each would help, what you verified and whether you recommend it. If nothing looks useful, say so. Adopting a feature can wait for a separate PR.

A compiler crash, or a fix the PR can't make, means trying an earlier date, or skipping the week. Before skipping, search `rust-lang/rust`'s issues for the crash, and file it if it isn't there. Going back to stable requires pinning a stable version, removing unstable settings from `.cargo/config.toml` and `rustfmt.toml`, and replacing any manifest or code feature that depended on nightly (such as `artifact = "bin"` under `bindeps`).
