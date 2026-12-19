use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use process::Environment;
use protocol::client::ApiError;
use tokio::io::AsyncWriteExt as _;

use super::{command, git_error, git_failed, git_ok, git_ok_bytes, nul_separated};

/// Each topmost folder git ignores whole, ending in `/`, and each file it ignores in a folder it doesn't, from the top
/// of the worktree. A folder holding a file git tracks isn't ignored whole, so its ignored files are listed one by one.
pub(crate) async fn ignored(given: &Environment, worktree: &Path) -> Result<Vec<Vec<u8>>, ApiError> {
    let args = ["ls-files", "--others", "--ignored", "--exclude-standard", "--directory", "-z"];
    let listed = git_ok_bytes(given, worktree, &args).await?;
    Ok(nul_separated(&listed).map(<[u8]>::to_vec).collect())
}

/// Far longer than git takes to say, and short enough that one that hangs holds up nothing that waits on it for long.
pub(crate) const SAID_WITHIN: Duration = Duration::from_secs(2);

/// Whether git ignores the one `path`, from the top of the worktree, waited on no longer than [`SAID_WITHIN`].
pub(crate) async fn is_ignored(given: &Environment, worktree: &Path, path: &str) -> Result<bool, ApiError> {
    let paths = [path.as_bytes().to_vec()];
    match tokio::time::timeout(SAID_WITHIN, which_ignored(given, worktree, &paths)).await {
        Ok(ignored) => Ok(!ignored?.is_empty()),
        Err(_) => Err(git_error("git check-ignore took too long")),
    }
}

const HERE: &[u8] = b"./";

/// Which of `paths`, each from the top of the worktree, git ignores.
pub(crate) async fn which_ignored(
    given: &Environment,
    worktree: &Path,
    paths: &[Vec<u8>],
) -> Result<Vec<Vec<u8>>, ApiError> {
    if paths.is_empty() {
        return Ok(Vec::new());
    }
    let mut asking = command(given, worktree, &["check-ignore", "-z", "--stdin"]).await;
    asking.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = asking.spawn().map_err(|e| git_error(format!("could not run git check-ignore: {e}")))?;
    let mut stdin = child.stdin.take();
    // Each as a path under the worktree, since git reads one that starts with a colon as something else.
    let asked: Vec<u8> = paths.iter().flat_map(|path| HERE.iter().chain(path).copied().chain([0])).collect();
    // While git answers, since its output can fill before it has read everything asked.
    let writing = async move {
        if let Some(stdin) = &mut stdin {
            // One git stops reading early fails, which its exit then says.
            let _ = stdin.write_all(&asked).await;
        }
    };
    let ((), output) = tokio::join!(writing, child.wait_with_output());
    let output = output.map_err(|e| git_error(format!("git check-ignore didn't finish: {e}")))?;
    // 1 says none of them is ignored.
    match output.status.code() {
        Some(0 | 1) => {
            let said = nul_separated(&output.stdout);
            Ok(said.map(|path| path.strip_prefix(HERE).unwrap_or(path).to_vec()).collect())
        }
        _ => Err(git_failed("git check-ignore", output.status, &String::from_utf8_lossy(&output.stderr))),
    }
}

/// `.git` in a checkout, and one under the repository's `.git/worktrees/` for a workspace's worktree.
pub(crate) async fn git_dir(given: &Environment, worktree: &Path) -> Result<PathBuf, ApiError> {
    let dir = git_ok(given, worktree, &["rev-parse", "--absolute-git-dir"]).await?;
    Ok(PathBuf::from(dir.trim_end_matches(['\n', '\r'])))
}
