use std::path::Path;
use std::process::Command;

use anyhow::{Context as _, ensure};

/// The desktop and phone use the same version for a commit. A shallow clone would give the wrong count.
pub fn version(root: &Path) -> anyhow::Result<String> {
    let git = |args: &[&str]| -> anyhow::Result<String> {
        let output = Command::new("git").args(args).current_dir(root).output().context("running git")?;
        ensure!(output.status.success(), "git {args:?} failed. {}", String::from_utf8_lossy(&output.stderr));
        Ok(String::from_utf8(output.stdout)?.trim().to_owned())
    };
    ensure!(git(&["rev-parse", "--is-shallow-repository"])? == "false", "fetch the whole history for the version");
    let count = git(&["rev-list", "--count", "HEAD"])?.parse::<u64>()?;
    Ok(format!("0.1.{count}"))
}
