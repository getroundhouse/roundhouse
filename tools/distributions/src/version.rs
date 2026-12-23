use std::path::Path;
use std::process::Command;

use anyhow::{Context as _, ensure};

/// The desktop and phone use the same version for a commit. A shallow clone would give the wrong count.
pub fn version(root: &Path) -> anyhow::Result<String> {
    version_at(root, "HEAD")
}

fn git(root: &Path, args: &[&str]) -> anyhow::Result<String> {
    let output = Command::new("git").args(args).current_dir(root).output().context("running git")?;
    ensure!(output.status.success(), "git {args:?} failed. {}", String::from_utf8_lossy(&output.stderr));
    Ok(String::from_utf8(output.stdout)?.trim().to_owned())
}

fn version_at(root: &Path, commit: &str) -> anyhow::Result<String> {
    ensure!(
        git(root, &["rev-parse", "--is-shallow-repository"])? == "false",
        "fetch the whole history for the version"
    );
    let count = git(root, &["rev-list", "--count", commit])?.parse::<u64>()?;
    Ok(format!("0.1.{count}"))
}

/// Main squash-merges each change. Verify the count again at the selected ancestor
/// so a merge commit or a different version scheme can never qualify a neighbour.
pub fn release_commit(root: &Path, version: &str) -> anyhow::Result<String> {
    let count: u64 = version.strip_prefix("0.1.").context("expected a 0.1 release")?.parse()?;
    let head = git(root, &["rev-list", "--count", "HEAD"])?.parse::<u64>()?;
    let distance = head.checked_sub(count).context("release is ahead of this checkout")?;
    let commit = git(root, &["rev-parse", "--verify", &format!("HEAD~{distance}")])?;
    ensure!(version_at(root, &commit)? == version, "could not match {version} to a commit on main");
    Ok(commit)
}
