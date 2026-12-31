use std::path::Path;

use process::Environment;
use protocol::client::{ApiError, ErrorCode};
use protocol::comparison::{Compared, ComparedFile, DiffRange};
use protocol::model::{CommitId, FileDiff};

use super::endpoints::{ensure, merge_base};
use crate::git::making::FETCH_TIMEOUT;
use crate::git::{bases, changes, diff_file, git_error};

pub(crate) async fn summarize(
    given: &Environment,
    worktree: &Path,
    range: &DiffRange,
    fetch: &[CommitId],
) -> Result<Compared, ApiError> {
    let given = bases::offline(given);
    tokio::time::timeout(FETCH_TIMEOUT, async {
        let base = merge_base(&given, worktree, range, fetch).await?;
        let given = attributes(given, range.tip.as_ref());
        let summary = changes::compare(&given, worktree, base, range.tip.as_ref()).await?;
        Ok(Compared { summary, tip: range.tip.clone() })
    })
    .await
    .map_err(|_| git_error("Comparing changes timed out."))?
}

pub(crate) async fn file(given: &Environment, worktree: &Path, request: &ComparedFile) -> Result<FileDiff, ApiError> {
    if request.untracked && request.tip.is_some() {
        return Err(ApiError::new(ErrorCode::InvalidRequest, "A commit has no untracked files."));
    }
    let given = bases::offline(given);
    tokio::time::timeout(FETCH_TIMEOUT, async {
        ensure(&given, worktree, Some(&request.base), request.tip.as_ref(), &[]).await?;
        let given = attributes(given, request.tip.as_ref());
        diff_file::compare(&given, worktree, request).await
    })
    .await
    .map_err(|_| git_error("Reading the file's changes timed out."))?
}

fn attributes(given: Environment, tip: Option<&CommitId>) -> Environment {
    // Otherwise the worktree's .gitattributes can make a committed text file appear binary.
    match tip {
        Some(tip) => given.with("GIT_ATTR_SOURCE", tip.as_str()),
        None => given,
    }
}
