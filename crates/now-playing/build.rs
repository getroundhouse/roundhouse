//! Compiles this crate, on a Mac, into the library `/usr/bin/perl` loads, with `rustc` alone, since Cargo would build
//! it in a folder whose name changes with the build, which the app couldn't find.

use std::env;
use std::error::Error;
use std::path::PathBuf;
use std::process::Command;

/// `cargo rh build` looks for it by this name.
const LIBRARY: &str = "libroundhouse_now_playing.dylib";

/// Set only as the library is compiled, so it takes only the part perl runs.
const PERL_LIBRARY: &str = "perl_library";

fn main() -> Result<(), Box<dyn Error>> {
    println!("cargo::rustc-check-cfg=cfg({PERL_LIBRARY})");
    if env::var("CARGO_CFG_TARGET_OS")? != "macos" {
        return Ok(());
    }
    println!("cargo::rerun-if-changed=src");
    let source = PathBuf::from(env::var("CARGO_MANIFEST_DIR")?).join("src/lib.rs");
    let library = PathBuf::from(env::var("OUT_DIR")?).join(LIBRARY);
    let status = Command::new(env::var("RUSTC")?)
        // The workspace's edition, which this crate is written in, as `[workspace.package]` in Cargo.toml says.
        .args(["--edition", "2024", "--crate-type", "cdylib", "--crate-name", "roundhouse_now_playing"])
        .args(["--target", &env::var("TARGET")?])
        .args(["--cfg", PERL_LIBRARY])
        // Small, since it's loaded on each dictation, and nothing it does is slow.
        .args(["-C", "opt-level=s", "-C", "panic=abort"])
        // Cargo compiles the same code into this crate's tests, where its lints are checked.
        .args(["--cap-lints", "allow"])
        .arg("-o")
        .arg(&library)
        .arg(&source)
        .status()?;
    if !status.success() {
        return Err(format!("rustc couldn't compile {}: {status}", source.display()).into());
    }
    // A cached crate can run in another checkout. Keep Cargo's exact build folder, relative to the profile.
    let profile = library
        .ancestors()
        .find(|dir| dir.ends_with("build"))
        .and_then(std::path::Path::parent)
        .ok_or("expected OUT_DIR under Cargo's build folder")?;
    let relative = library.strip_prefix(profile)?;
    println!("cargo::rustc-env=ROUNDHOUSE_NOW_PLAYING={}", relative.display());
    Ok(())
}
