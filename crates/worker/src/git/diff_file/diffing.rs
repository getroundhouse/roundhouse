use std::path::{Path, PathBuf};

use process::Environment;
use protocol::client::{ApiError, ErrorCode};
use protocol::comparison::ComparedFile;
use protocol::model::{CommitId, FileDiff, FileDiffBody, FileVersion, MOST_PATCH_PAGE_BYTES};
use protocol::worker::DiffFile;

use super::super::changes::version_now;
use super::super::{command, compared_base, off_thread};
use super::finding::{Entry, Found, NOTHING, Patch, found};
use super::pages::patch_page;
use crate::worktree_file::relative;

/// Whatever a person's config says, so no program of theirs runs and a path with `*` or `:` names only itself.
const DIFF: &[&str] = &["--literal-pathspecs", "diff", "--no-ext-diff", "--no-textconv", "--no-color", "--unified=3"];

pub(crate) async fn diff_file(given: &Environment, asked: &DiffFile) -> Result<FileDiff, ApiError> {
    let worktree = Path::new(&asked.path);
    let base = compared_base(given, worktree, asked.base_ref.as_deref(), asked.review.as_ref()).await?;
    let request = ComparedFile {
        base,
        tip: None,
        file: asked.file.clone(),
        from: asked.from.clone(),
        untracked: asked.untracked,
        first_line: asked.first_line,
    };
    compare(given, worktree, &request).await
}

pub(in crate::git) async fn compare(
    given: &Environment,
    worktree: &Path,
    asked: &ComparedFile,
) -> Result<FileDiff, ApiError> {
    relative(&asked.file)?;
    if let Some(from) = &asked.from {
        relative(from)?;
    }
    let reading = body(given, worktree, asked);
    let (version, (body, deleted)) = if asked.tip.is_some() {
        (None, reading.await?)
    } else {
        of_one_version(worktree, &asked.file, reading).await?
    };
    Ok(FileDiff { base_commit: asked.base.clone(), version: version.filter(|_| !deleted), body })
}

/// The file's version, read before and after `reading`, or `None` if the two differ.
pub(super) async fn of_one_version<T>(
    worktree: &Path,
    path: &str,
    reading: impl Future<Output = Result<T, ApiError>>,
) -> Result<(Option<FileVersion>, T), ApiError> {
    let before = version(worktree, path).await?;
    let read = reading.await?;
    let after = version(worktree, path).await?;
    Ok((before.filter(|before| after.as_ref() == Some(before)), read))
}

/// The page, and whether the entry is a deletion.
async fn body(given: &Environment, worktree: &Path, asked: &ComparedFile) -> Result<(FileDiffBody, bool), ApiError> {
    let Entry { found, deleted } = found(given, worktree, asked).await?;
    let patch = match found {
        Found::Patch(patch) => patch,
        Found::Binary => return Ok((FileDiffBody::Binary, deleted)),
        Found::Unchanged => return Ok((FileDiffBody::Unchanged, deleted)),
    };
    let (args, compared) = match &patch {
        Patch::Tracked(paths) => {
            let mut args = [DIFF, &["--find-renames", asked.base.as_str()]].concat();
            args.extend(asked.tip.as_ref().map(CommitId::as_str));
            args.push("--");
            args.extend(paths.iter().map(String::as_str));
            (args, false)
        }
        Patch::Untracked(file) => ([DIFF, &["--no-index", "--", NOTHING, file]].concat(), true),
    };
    let diff = command(given, worktree, &args).await;
    let page = patch_page(diff, asked.first_line, MOST_PATCH_PAGE_BYTES, compared).await?;
    Ok((FileDiffBody::Patch { patch: page.patch, next_line: page.next_line }, deleted))
}

/// Off the async threads, since [`version_now`] reads the whole file.
async fn version(worktree: &Path, path: &str) -> Result<Option<FileVersion>, ApiError> {
    let path = path.to_string();
    let read = off_thread(worktree.to_path_buf(), move |worktree: PathBuf| Ok(version_now(&worktree, &path))).await;
    read.map_err(|e| ApiError::new(ErrorCode::Internal, format!("reading a file's version stopped: {e}")))
}
