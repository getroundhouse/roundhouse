use std::path::Path;

use process::Environment;
use protocol::client::ApiError;
use protocol::model::RepoUrl;
use protocol::worker::RepoUrlReply;

use crate::git::{git, git_error};

const NO_SUCH_REMOTE: i32 = 2;

/// `origin`'s first URL under the machine's own config, with any credential cut out, or none without an `origin`.
pub async fn repo_url(machine: &Environment, repo: &Path) -> Result<RepoUrlReply, ApiError> {
    let read = git(machine, repo, &["remote", "get-url", "origin"]).await?;
    let url = match read.status.code() {
        Some(0) => RepoUrl::without_credential(read.stdout.trim()),
        Some(NO_SUCH_REMOTE) => return Ok(RepoUrlReply { url: None }),
        // Not git's message, which can name the address and with it a token. An error, so a checkout that's gone isn't
        // taken for one with no `origin`.
        _ => return Err(git_error(format!("{} failed in {}", read.command, repo.display()))),
    };
    Ok(RepoUrlReply { url })
}
