use std::collections::HashSet;
use std::io;
use std::io::Read as _;
use std::path::Path;

use process::Environment;
use protocol::attachment::{AttachmentBytes, MediaType};
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{CommitId, FileContents, FilePath, FileVersion, MAX_TEXT_BYTES, WorktreeFiles};

use crate::git::files::{Tracked, entries};
use crate::worktree_file::relative;

/// Far more than a repository an agent works in usually has, and few enough that a client lays them out in a moment.
const MAX_FILES: usize = 50_000;
/// Far bigger than a screenshot or a photo, since an image can't be shown in part, and still a third of a frame once
/// it's base64, as [`protocol::frame::MAX_FRAME_BYTES`] caps it.
pub(super) const MAX_IMAGE_BYTES: u64 = 64 * 1024 * 1024;
/// How far into a file git looks for a NUL byte, which says it isn't text.
pub(super) const SNIFF_BYTES: usize = 8000;

/// A folder git ignores whole, or that's a nested repository, is listed as a folder rather than by its files, since
/// one such as `target` can hold hundreds of thousands.
pub(crate) async fn list(given: &Environment, worktree: &Path) -> Result<WorktreeFiles, ApiError> {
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
    let (paths, truncated) = bounded([tracked, untracked, ignored], MAX_FILES);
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
/// `folder` is the name in All files, even when `root` is the temporary folder itself.
pub(crate) fn read_folder(root: &Path, name: &str, folder: &str) -> Result<WorktreeFiles, ApiError> {
    relative(folder)?;
    if !name.is_empty() && name != folder {
        relative(name)?;
    }
    let found = crate::worktree_file::find_folder(root, name)?;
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
    let truncated = paths.len() + folders.len() > MAX_FILES;
    folders.truncate(MAX_FILES);
    let (paths, _) = bounded([paths], MAX_FILES - folders.len());
    Ok(WorktreeFiles { paths, folders, truncated })
}

/// Reads any kind of file, where [`crate::images::in_reply`] reads only an image or a video, since a person chose this
/// path, and the agent's text chose that one, as [`until_still`] does. A text or an image is versioned by the bytes
/// sent, which a client compares with the summary's version, so one read in the middle of a write is read again.
pub(crate) async fn read(worktree: &Path, path: impl Into<FilePath>) -> Result<FileContents, ApiError> {
    let (worktree, path) = (worktree.to_path_buf(), path.into());
    let (contents, _) = until_still(move || read_now(&worktree, &path, read_once)).await?;
    Ok(contents)
}

/// [`read`], once, reading the file opened with `read`, and whether it held still.
pub(super) fn read_now(
    worktree: &Path,
    path: &FilePath,
    read: impl Fn(&std::fs::File, &str) -> Result<Held, ApiError>,
) -> Result<(FileContents, bool), ApiError> {
    let (file, versioned) = crate::worktree_file::for_editor(worktree, path)?;
    let Taken { held, still } = take(&file, path.as_str(), read)?;
    if matches!(path, FilePath::Outside { .. }) && matches!(held, Held::Video(..)) {
        return Err(ApiError::new(ErrorCode::InvalidRequest, "Videos must be in the worktree"));
    }
    Ok((held.sent(versioned), still))
}

/// What a file held as it was read.
pub(super) struct Taken {
    pub(super) held: Held,
    /// The file had the same size and modified time after it was read as before, and was still the file at its path,
    /// so what was read isn't part of one write and part of another.
    pub(super) still: bool,
}

/// Enough for a write that was under way to end, without waiting on one that doesn't.
pub(super) const MOST_READS: usize = 3;

/// Runs `attempt`, which reads a file and says whether it held still, off the async threads, and again after
/// [`crate::settling::QUIET`] while it didn't, as long as the watcher gives a write to settle, up to [`MOST_READS`]
/// times. Gives what the last attempt gave.
pub(super) async fn until_still<T: Send + 'static>(
    attempt: impl Fn() -> Result<(T, bool), ApiError> + Send + Sync + 'static,
) -> Result<(T, bool), ApiError> {
    let attempt = std::sync::Arc::new(attempt);
    let mut attempts = 1;
    loop {
        let trying = std::sync::Arc::clone(&attempt);
        let tried = tokio::task::spawn_blocking(move || trying()).await;
        let (done, still) =
            tried.map_err(|e| ApiError::new(ErrorCode::Internal, format!("reading a file stopped: {e}")))??;
        if still || attempts == MOST_READS {
            return Ok((done, still));
        }
        attempts += 1;
        #[expect(
            clippy::disallowed_methods,
            reason = "a pause for a write under way to end before the file is read again"
        )]
        tokio::time::sleep(crate::settling::QUIET).await;
    }
}

/// What a file holds, as [`read`] sends it, but for a text's bytes, which are as they are.
pub(super) enum Held {
    Text(Vec<u8>),
    Image(MediaType, Vec<u8>),
    /// None of a video's bytes are sent with it.
    Video(MediaType, u64),
    /// Bytes that aren't text.
    Binary,
    /// Too big to send.
    TooBig(u64),
}

impl Held {
    /// `versioned` where the version a summary gives the path is of these bytes.
    pub(super) fn sent(self, versioned: bool) -> FileContents {
        let version = |data: &[u8]| versioned.then(|| FileVersion::of(data));
        match self {
            Held::Text(data) => {
                FileContents::Text { version: version(&data), text: String::from_utf8_lossy_owned(data) }
            }
            Held::Image(media_type, data) => {
                FileContents::Image { version: version(&data), media_type, data: AttachmentBytes::new(data) }
            }
            Held::Video(media_type, bytes) => FileContents::Video { media_type, bytes },
            Held::Binary => FileContents::Binary,
            Held::TooBig(bytes) => FileContents::TooBig { bytes },
        }
    }
}

/// Reads `file`, where [`crate::worktree_file::find`] found `path`, once, with `read`, and looks at its size and
/// modified time before and after, and at whether the path still names the file read, as after a rename over it or a
/// checkout.
pub(super) fn take(
    file: &Path,
    path: &str,
    read: impl Fn(&std::fs::File, &str) -> Result<Held, ApiError>,
) -> Result<Taken, ApiError> {
    let failed = |e: io::Error| ApiError::new(ErrorCode::Worker, format!("{path} can't be read: {e}"));
    let looked = |opened: &std::fs::File| {
        let metadata = opened.metadata().map_err(failed)?;
        Ok::<_, ApiError>((metadata.len(), metadata.modified().ok()))
    };
    let opened = std::fs::File::open(file).map_err(failed)?;
    let before = looked(&opened)?;
    let held = read(&opened, path)?;
    let unchanged = looked(&opened)? == before;
    // Held open as it's compared, so no other file can be given its identity meanwhile.
    let read_from = same_file::Handle::from_file(opened).map_err(failed)?;
    let there = same_file::Handle::from_path(file).is_ok_and(|there| there == read_from);
    Ok(Taken { held, still: unchanged && there })
}

/// What `opened` holds, read once.
pub(super) fn read_once(opened: &std::fs::File, path: &str) -> Result<Held, ApiError> {
    let failed = |e: io::Error| ApiError::new(ErrorCode::Worker, format!("{path} can't be read: {e}"));
    let size = |opened: &std::fs::File| opened.metadata().map(|metadata| metadata.len()).map_err(failed);
    let mut data = Vec::new();
    opened.take(length(SNIFF_BYTES)).read_to_end(&mut data).map_err(failed)?;
    let bytes = size(opened)?;
    let media_type = MediaType::sniff(&data);
    if media_type.is_video() {
        return Ok(Held::Video(media_type, bytes));
    }
    let most = most_sent(&data);
    if bytes > most {
        return Ok(Held::TooBig(bytes));
    }
    // A byte past the limit, so a file that has grown since it was measured is caught rather than cut short.
    opened.take((most + 1).saturating_sub(length(data.len()))).read_to_end(&mut data).map_err(failed)?;
    if length(data.len()) > most {
        return Ok(Held::TooBig(size(opened)?));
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
    Ok(held(blob.read(worktree).await?).sent(false))
}

fn most_sent(start: &[u8]) -> u64 {
    if MediaType::sniff(&start[..start.len().min(SNIFF_BYTES)]).is_bitmap() { MAX_IMAGE_BYTES } else { MAX_TEXT_BYTES }
}

fn held(data: Vec<u8>) -> Held {
    let start = &data[..data.len().min(SNIFF_BYTES)];
    let media_type = MediaType::sniff(start);
    if media_type.is_bitmap() {
        return Held::Image(media_type, data);
    }
    if length(data.len()) > MAX_TEXT_BYTES {
        return Held::TooBig(length(data.len()));
    }
    if start.contains(&0) {
        return Held::Binary;
    }
    Held::Text(data)
}

fn length(bytes: usize) -> u64 {
    u64::try_from(bytes).unwrap_or(u64::MAX)
}
