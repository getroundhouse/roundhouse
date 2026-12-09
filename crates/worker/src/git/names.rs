//! The names git has taken in a repository: the branches a new one can't be made beside, and the names a new
//! workspace can't have, since its branches go in a folder of its name.

use std::collections::BTreeSet;
use std::path::Path;

use process::Environment;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::BranchName;
use protocol::worker::WorktreeFolder;

use super::git_ok;
use super::place::beside;

const BRANCHES: &str = "refs/heads/";
const ORIGIN_BRANCHES: &str = "refs/remotes/origin/";

/// Lists the names git has taken, as [`NamesGitHas`](protocol::worker::NamesGitHas) says, each once and as git
/// spells it.
pub async fn names_git_has(
    given: &Environment,
    root: &Path,
    repo_name: &str,
    folder: WorktreeFolder,
    repo: &Path,
) -> Result<Vec<String>, ApiError> {
    // Side by side, since neither changes anything.
    let (listed, remotes) =
        tokio::join!(refs(given, repo, &[BRANCHES, ORIGIN_BRANCHES]), git_ok(given, repo, &["remote"]));
    let listed = listed?;
    let branches =
        listed.iter().filter_map(|name| name.strip_prefix(BRANCHES).or_else(|| name.strip_prefix(ORIGIN_BRANCHES)));
    let mut names: BTreeSet<String> = branches.filter_map(|name| name.split('/').next()).map(str::to_string).collect();
    let remotes = remotes?;
    names.extend(remotes.lines().map(str::to_string));
    if !remotes.trim().is_empty() {
        // Each remote has a `HEAD`, or gets one at a later fetch: where case isn't told apart, a branch `head/start`
        // pushed there would need a folder where that file is, and every fetch after would fail.
        names.insert("HEAD".to_string());
    }
    if let Some(workspaces) = beside(root, repo_name, folder) {
        // Nothing is there until the repository's first workspace is, and a directory that can't be listed takes no
        // name here: making the worktree still refuses one that exists.
        let directories = tokio::task::spawn_blocking(move || {
            let entries = std::fs::read_dir(workspaces).into_iter().flatten().flatten();
            entries.filter_map(|entry| entry.file_name().into_string().ok()).collect::<Vec<_>>()
        });
        names.extend(directories.await.unwrap_or_default());
    }
    Ok(names.into_iter().collect())
}

/// One it would be a folder of or in clashes too, as `euston` does with `euston/start`, in any case, since git keeps a
/// branch as a file, and a file system that doesn't tell case apart takes `Euston/start` for `euston/start`.
pub(super) async fn no_branch_in_the_way(
    given: &Environment,
    repo: &Path,
    branch: &BranchName,
) -> Result<(), ApiError> {
    let wanted = branch.as_str().to_ascii_lowercase();
    let clashes = |had: &&str| {
        let had = had.to_ascii_lowercase();
        had == wanted || wanted.starts_with(&format!("{had}/")) || had.starts_with(&format!("{wanted}/"))
    };
    let listed = refs(given, repo, &[BRANCHES]).await?;
    match listed.iter().filter_map(|name| name.strip_prefix(BRANCHES)).find(clashes) {
        Some(taken) => Err(ApiError::new(ErrorCode::NameTaken, format!("branch {taken} already exists"))),
        None => Ok(()),
    }
}

async fn refs(given: &Environment, repo: &Path, under: &[&str]) -> Result<Vec<String>, ApiError> {
    let mut args = vec!["for-each-ref", "--format=%(refname)"];
    args.extend_from_slice(under);
    Ok(git_ok(given, repo, &args).await?.lines().map(str::to_string).collect())
}
