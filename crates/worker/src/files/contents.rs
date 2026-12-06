use crate::git::files::{Tracked, entries};
use crate::worktree_file::relative;
use process::Environment;
use protocol::attachment::{AttachmentBytes, MediaType};
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{CommitId, FileContents, WorktreeFiles};
use std::collections::HashSet;
use std::io;
use std::io::Read as _;
use std::path::Path;

/// Far more than a repository an agent works in usually has, and few enough that a client lays them out in a moment.
pub(super) const MAX_FILES: usize = 50_000;
/// About a hundred thousand lines, more than anyone reads in a viewer, and small enough to send at once.
pub(super) const MAX_TEXT_BYTES: u64 = 4 * 1024 * 1024;
/// Far bigger than a screenshot or a photo, since an image can't be shown in part, and still a third of a frame once
/// it's base64, as [`protocol::frame::MAX_FRAME_BYTES`] caps it.
pub(super) const MAX_IMAGE_BYTES: u64 = 64 * 1024 * 1024;
/// How far into a file git looks for a NUL byte, which says it isn't text.
pub(super) const SNIFF_BYTES: usize = 8000;

/// A folder git ignores whole, or that's a nested repository, is listed as a folder rather than by its files, since
/// one such as `target` can hold hundreds of thousands.
pub(crate) async fn list(given: &Environment, worktree: &Path) -> Result<WorktreeFiles, ApiError> {
    list_up_to(given, worktree, MAX_FILES).await
}

/// As [`list`], with at most `most` files.
pub(super) async fn list_up_to(given: &Environment, worktree: &Path, most: usize) -> Result<WorktreeFiles, ApiError> {
    let entries = entries(given, worktree).await?;
    let (mut tracked, mut folders) = (Vec::new(), Vec::new());
    for (path, kind) in entries.tracked.into_iter().filter(|(path, _)| !entries.deleted.contains(path)) {
        match kind {
            Tracked::Submodule => folders.push(path),
            Tracked::Link if worktree.join(&path).is_dir() => folders.push(path),
            Tracked::File | Tracked::Link => tracked.push(path),
        }
    }
    let (untracked, untracked_folders) = split_folders(entries.untracked);
    let untracked = links_to_folders(worktree, untracked, &mut folders);
    folders.extend(untracked_folders);
    let (ignored, ignored_folders) = split_folders(entries.ignored);
    let (ignored, mut ignored_folders) = outside(ignored, ignored_folders);
    let ignored = links_to_folders(worktree, ignored, &mut ignored_folders);
    let (paths, truncated) = bounded([tracked, untracked, ignored], most);
    folders.extend(ignored_folders);
    folders.sort_unstable();
    folders.dedup();
    Ok(WorktreeFiles { paths, folders, truncated })
}

/// Leaves out what's inside a folder listed whole, which git also lists when a pattern for files ignores a folder's
/// every file, as `*.log` does `logs/`.
fn outside(mut files: Vec<String>, mut folders: Vec<String>) -> (Vec<String>, Vec<String>) {
    let whole: HashSet<String> = folders.iter().cloned().collect();
    let outside = |path: &String| !path.match_indices('/').any(|(at, _)| whole.contains(&path[..at]));
    files.retain(outside);
    folders.retain(outside);
    (files, folders)
}

/// Git lists a link as a file whatever it leads to.
fn links_to_folders(worktree: &Path, files: Vec<String>, folders: &mut Vec<String>) -> Vec<String> {
    let (links, files): (Vec<String>, Vec<String>) = files.into_iter().partition(|path| worktree.join(path).is_dir());
    folders.extend(links);
    files
}

fn split_folders(entries: impl IntoIterator<Item = String>) -> (Vec<String>, Vec<String>) {
    let (mut files, mut folders) = (Vec::new(), Vec::new());
    for entry in entries {
        match entry.strip_suffix('/') {
            Some(folder) => folders.push(folder.to_string()),
            None => files.push(entry),
        }
    }
    (files, folders)
}

/// Each of `kinds` gives way to those before it, so no file git tracks goes missing to make room for build output.
pub(super) fn bounded<const N: usize>(kinds: [Vec<String>; N], max: usize) -> (Vec<String>, bool) {
    let (mut kept, mut truncated) = (Vec::new(), false);
    for mut paths in kinds {
        // A file with conflicts is listed once for each side.
        paths.sort_unstable();
        paths.dedup();
        let room = max.saturating_sub(kept.len());
        truncated |= paths.len() > room;
        paths.truncate(room);
        kept.extend(paths);
    }
    kept.sort_unstable();
    (kept, truncated)
}

/// A name that isn't UTF-8 is left out, since it couldn't be asked for again.
pub(crate) fn read_folder(worktree: &Path, folder: &str) -> Result<WorktreeFiles, ApiError> {
    read_folder_up_to(worktree, folder, MAX_FILES)
}

/// As [`read_folder`], with at most `most` files and folders.
pub(super) fn read_folder_up_to(worktree: &Path, folder: &str, most: usize) -> Result<WorktreeFiles, ApiError> {
    relative(folder)?;
    let found = crate::worktree_file::find_folder(worktree, folder)?;
    let failed = |e: io::Error| ApiError::new(ErrorCode::Worker, format!("couldn't read {folder}: {e}"));
    let prefix = folder.trim_end_matches('/');
    let (mut paths, mut folders) = (Vec::new(), Vec::new());
    for entry in std::fs::read_dir(&found).map_err(failed)? {
        let entry = entry.map_err(failed)?;
        let Some(name) = entry.file_name().to_str().map(str::to_string) else { continue };
        if name == ".git" {
            continue;
        }
        let path = if prefix.is_empty() { name } else { format!("{prefix}/{name}") };
        // A link to a folder opens as one, and reading it is refused if it leads out of the worktree.
        if std::fs::metadata(entry.path()).is_ok_and(|metadata| metadata.is_dir()) {
            folders.push(path);
        } else {
            paths.push(path);
        }
    }
    folders.sort_unstable();
    let truncated = paths.len() + folders.len() > most;
    folders.truncate(most);
    let (paths, _) = bounded([paths], most - folders.len());
    Ok(WorktreeFiles { paths, folders, truncated })
}

/// Reads any kind of file, where [`crate::images::read`] reads only an image or a video, since a person chose this
/// path, and the agent's text chose that one.
pub(crate) fn read(worktree: &Path, path: &str) -> Result<FileContents, ApiError> {
    relative(path)?;
    let file = crate::worktree_file::find(worktree, path)?;
    Ok(read_found(&file, path)?.sent())
}

/// What a file holds, as [`read`] sends it, but for a text's bytes, which are as they are.
pub(super) enum Held {
    Text(Vec<u8>),
    /// Sent in place of a text: an image, a video, a file that isn't text, or one too big to send.
    Instead(FileContents),
}

impl Held {
    fn sent(self) -> FileContents {
        match self {
            Held::Text(data) => FileContents::Text { text: String::from_utf8_lossy_owned(data) },
            Held::Instead(contents) => contents,
        }
    }
}

/// `file` is where [`crate::worktree_file::find`] found `path`.
pub(super) fn read_found(file: &Path, path: &str) -> Result<Held, ApiError> {
    let failed = |e: io::Error| ApiError::new(ErrorCode::Worker, format!("couldn't read {path}: {e}"));
    let opened = std::fs::File::open(file).map_err(failed)?;
    let size = |opened: &std::fs::File| opened.metadata().map(|metadata| metadata.len()).map_err(failed);
    let mut data = Vec::new();
    (&opened).take(length(SNIFF_BYTES)).read_to_end(&mut data).map_err(failed)?;
    let bytes = size(&opened)?;
    let media_type = MediaType::sniff(&data);
    if media_type.is_video() {
        return Ok(Held::Instead(FileContents::Video { media_type, bytes }));
    }
    let most = most_sent(&data);
    if bytes > most {
        return Ok(Held::Instead(FileContents::TooBig { bytes }));
    }
    // A byte past the limit, so a file that has grown since it was measured is caught rather than cut short.
    (&opened).take((most + 1).saturating_sub(length(data.len()))).read_to_end(&mut data).map_err(failed)?;
    if length(data.len()) > most {
        return Ok(Held::Instead(FileContents::TooBig { bytes: size(&opened)? }));
    }
    Ok(held(data))
}

/// A link isn't followed, so it holds the path it leads to.
pub(crate) async fn read_at(
    given: &Environment,
    worktree: &Path,
    commit: &CommitId,
    path: &str,
) -> Result<FileContents, ApiError> {
    relative(path)?;
    let blob = crate::git::blob::find(given, worktree, commit, path).await?;
    // Only an image is sent past text's limit, and its start says whether it is one, so a big file that isn't is
    // refused without reading the rest.
    if blob.bytes > MAX_TEXT_BYTES && blob.bytes > most_sent(&blob.start(worktree, SNIFF_BYTES).await?) {
        return Ok(FileContents::TooBig { bytes: blob.bytes });
    }
    Ok(held(blob.read(worktree).await?).sent())
}

fn most_sent(start: &[u8]) -> u64 {
    if MediaType::sniff(&start[..start.len().min(SNIFF_BYTES)]).is_bitmap() { MAX_IMAGE_BYTES } else { MAX_TEXT_BYTES }
}

fn held(data: Vec<u8>) -> Held {
    let start = &data[..data.len().min(SNIFF_BYTES)];
    let media_type = MediaType::sniff(start);
    if media_type.is_bitmap() {
        return Held::Instead(FileContents::Image { media_type, data: AttachmentBytes::new(data) });
    }
    if length(data.len()) > MAX_TEXT_BYTES {
        return Held::Instead(FileContents::TooBig { bytes: length(data.len()) });
    }
    if start.contains(&0) {
        return Held::Instead(FileContents::Binary);
    }
    Held::Text(data)
}

fn length(bytes: usize) -> u64 {
    u64::try_from(bytes).unwrap_or(u64::MAX)
}
