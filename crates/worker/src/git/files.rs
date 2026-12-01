//! What `git ls-files` says is in a worktree, from which `crate::files` makes All files' list.

use process::Environment;
use std::collections::HashSet;
use std::path::Path;

use protocol::client::ApiError;

use super::{git_failed, run};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tracked {
    File,
    Submodule,
    Link,
}

pub(crate) struct Entries {
    /// Every entry git tracks, once each, even one with conflicts, which git lists once for each side.
    pub(crate) tracked: Vec<(String, Tracked)>,
    pub(crate) untracked: Vec<String>,
    /// Files git ignores, and folders it ignores whole, which end with a slash.
    pub(crate) ignored: Vec<String>,
    pub(crate) deleted: HashSet<String>,
}

/// Lists four ways at once, since each walks the worktree. Leaves out a path that isn't UTF-8, since a client couldn't
/// name it to ask for it.
pub(crate) async fn entries(given: &Environment, worktree: &Path) -> Result<Entries, ApiError> {
    let (tracked, untracked, ignored, deleted) = tokio::try_join!(
        listed(given, worktree, &["ls-files", "-z", "--stage"]),
        listed(given, worktree, &["ls-files", "-z", "--others", "--exclude-standard"]),
        listed(given, worktree, &["ls-files", "-z", "--others", "--ignored", "--exclude-standard", "--directory"]),
        listed(given, worktree, &["ls-files", "-z", "--deleted"]),
    )?;
    let mut seen = HashSet::new();
    let tracked =
        tracked.iter().filter_map(|line| staged(line)).filter(|(path, _)| seen.insert(path.clone())).collect();
    Ok(Entries { tracked, untracked, ignored, deleted: deleted.into_iter().collect() })
}

/// An entry of `ls-files --stage`: its mode, object and stage, a tab, then its path.
fn staged(line: &str) -> Option<(String, Tracked)> {
    let (about, path) = line.split_once('\t')?;
    let kind = match about.split(' ').next()? {
        "160000" => Tracked::Submodule,
        "120000" => Tracked::Link,
        _ => Tracked::File,
    };
    Some((path.to_string(), kind))
}

async fn listed(given: &Environment, worktree: &Path, args: &[&str]) -> Result<Vec<String>, ApiError> {
    let output = run(given, worktree, args).await?;
    if !output.status.success() {
        let said = String::from_utf8_lossy(&output.stderr);
        return Err(git_failed(&format!("git {}", args.join(" ")), output.status, &said));
    }
    let entries = output.stdout.split(|byte| *byte == 0).filter(|entry| !entry.is_empty());
    Ok(entries.filter_map(|entry| std::str::from_utf8(entry).ok()).map(str::to_string).collect())
}
