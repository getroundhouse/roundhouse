use std::path::Path;
use std::process::Stdio;

use process::Environment;
use protocol::client::{ApiError, ErrorCode};
use protocol::comparison::{LocalBase, UpdateBase};
use tokio::io::AsyncWriteExt as _;

use super::picker::{WITHIN, offline, read};
use crate::git::{Worktrees, command, git_error, git_failed};

pub(crate) async fn update(given: &Environment, worktree: &Path, request: &UpdateBase) -> Result<(), ApiError> {
    let given = offline(given);
    tokio::time::timeout(WITHIN, async {
        let _reading = Worktrees::of(&given, worktree).await?.reading().await?;
        let Some(local) = read(&given, worktree, None).await?.local else {
            return Err(changed());
        };
        if local.branch != request.branch || local.head != request.head || local.upstream != request.upstream {
            return Err(changed());
        }
        if local.in_use || local.ahead != 0 || local.behind == 0 {
            return Err(ApiError::new(ErrorCode::Conflict, "The local branch can't be fast-forwarded."));
        }
        advance(&given, worktree, &local).await
    })
    .await
    .map_err(|_| git_error("Updating the local branch timed out. Check its current commit."))?
}

fn changed() -> ApiError {
    ApiError::new(ErrorCode::Conflict, "The default branch or one of its tips changed. Choose the base again.")
}

/// Git locks and verifies both refs in one transaction. Only names and IDs read back from Git enter the command.
pub(super) async fn advance(given: &Environment, worktree: &Path, local: &LocalBase) -> Result<(), ApiError> {
    let LocalBase { branch, head, upstream, .. } = local;
    let transaction =
        format!("verify refs/remotes/origin/{branch}\0{upstream}\0update refs/heads/{branch}\0{upstream}\0{head}\0");
    let mut git = command(given, worktree, &["update-ref", "--stdin", "-z", "--no-deref"]).await;
    let mut child = git
        .stdin(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| git_error(format!("Couldn't run git update-ref: {e}")))?;
    let mut stdin = child.stdin.take().ok_or_else(|| git_error("Couldn't open git update-ref's input."))?;
    stdin.write_all(transaction.as_bytes()).await.map_err(|e| git_error(format!("Writing to git update-ref: {e}")))?;
    drop(stdin);
    let output = child.wait_with_output().await.map_err(|e| git_error(format!("Waiting for git update-ref: {e}")))?;
    if !output.status.success() {
        return Err(git_failed("git update-ref", output.status, &String::from_utf8_lossy(&output.stderr)));
    }
    Ok(())
}
