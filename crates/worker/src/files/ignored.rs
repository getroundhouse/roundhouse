use std::path::Path;

use process::Environment;
use protocol::client::ApiError;
use protocol::model::WorktreeFile;
use tracing::debug;

use crate::git::ignored::is_ignored;
use crate::worktree_file::relative;

/// What the worktree holds at `file`, read from `root` at `name`, which is where a link the worker made leads, with
/// whether git ignores it, asked meanwhile.
pub(crate) async fn worktree_file(
    given: &Environment,
    worktree: &Path,
    file: &str,
    (root, name): (&Path, &str),
) -> Result<WorktreeFile, ApiError> {
    let ignored = async { Ok(ignored(given, worktree, file).await) };
    let (contents, ignored) = tokio::try_join!(super::read(root, name), ignored)?;
    Ok(WorktreeFile { contents, ignored })
}

/// Whether git ignores `file`, as [`super::list`] has it, so a file git tracks isn't ignored, whatever pattern its
/// name matches. A file reached through a link is ignored where the link is. `false` where git doesn't say, or takes
/// too long to, since it's only said beside a file's contents, which are read whether or not git answers.
pub(super) async fn ignored(given: &Environment, worktree: &Path, file: &str) -> bool {
    if relative(file).is_err() {
        return false;
    }
    let (at, path) = (worktree.to_path_buf(), file.to_string());
    let Ok(asked) = tokio::task::spawn_blocking(move || up_to_a_link(&at, &path)).await else { return false };
    is_ignored(given, worktree, &asked).await.unwrap_or_else(|e| {
        debug!(name: "files.ignored_unknown", file, error = %e.message, "Git didn't say whether it ignores a file");
        false
    })
}

/// The first link on the way to `file`, or `file` itself, since git refuses to look past a link.
fn up_to_a_link(worktree: &Path, file: &str) -> String {
    let mut folders = file.match_indices('/').map(|(at, _)| &file[..at]);
    folders.find(|folder| worktree.join(folder).is_symlink()).unwrap_or(file).to_string()
}
