use std::io;
use std::io::Read as _;
use std::path::Path;

use protocol::attachment::{Attachment, AttachmentBytes, MAX_FILE_BYTES, MediaType, NewAttachment, describe_size};
use protocol::client::{ApiError, ErrorCode};
use protocol::model::AttachmentId;
use tracing::debug;

/// Far bigger than any screenshot, and small enough that one in a frame is nothing to the hub.
const MAX_IMAGE_BYTES: u64 = 32 * 1024 * 1024;

/// A video can be as big as any file a session keeps, since a recording of a few minutes can be tens of megabytes. No
/// more of a file is read than can be kept.
pub(super) fn read(worktree: &Path, path: &str, room: u64) -> Result<(MediaType, Vec<u8>), ApiError> {
    let file = crate::worktree_file::find(worktree, path)?;
    read_media(worktree, &file, path, room)
}

fn read_media(worktree: &Path, file: &Path, path: &str, room: u64) -> Result<(MediaType, Vec<u8>), ApiError> {
    let refused = |why: &str| ApiError::new(ErrorCode::InvalidRequest, format!("{path} {why}"));
    let failed = |e: io::Error| ApiError::new(ErrorCode::Worker, format!("couldn't read {path}: {e}"));
    let opened = std::fs::File::open(file).map_err(failed)?;
    let metadata = opened.metadata().map_err(failed)?;
    if !metadata.is_file() {
        return Err(refused("isn't a regular file"));
    }
    if metadata.len() > room {
        return Err(refused("exceeds the space left for media in this reply"));
    }
    let mut bytes = Vec::new();
    let first = MAX_IMAGE_BYTES.min(room) + 1;
    (&opened).take(first).read_to_end(&mut bytes).map_err(failed)?;
    let media_type = MediaType::sniff(&bytes);
    if !media_type.is_shown_in_transcript() {
        return Err(refused("isn't an image or a video the transcript shows"));
    }
    if media_type.is_video() {
        if !worktree.canonicalize().is_ok_and(|root| file.starts_with(root)) {
            return Err(refused("is a video outside the worktree"));
        }
        let most = MAX_FILE_BYTES.min(room);
        (&opened).take((most + 1).saturating_sub(first)).read_to_end(&mut bytes).map_err(failed)?;
        if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > MAX_FILE_BYTES {
            return Err(refused(&format!("is bigger than {}", describe_size(MAX_FILE_BYTES))));
        }
    } else if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > MAX_IMAGE_BYTES {
        return Err(refused("exceeds the 32 MiB limit"));
    }
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > room {
        return Err(refused("exceeds the space left for media in this reply"));
    }
    Ok((media_type, bytes))
}

/// `None` unless it's an image or video inside the worktree that fits in what's `left`.
pub(crate) fn attachment(worktree: &Path, path: &str, left: &mut u64) -> Option<NewAttachment> {
    // A file bigger than what's left is read no further than that.
    let (media_type, bytes) = read(worktree, path, *left)
        .inspect_err(|e| debug!(name: "image.not_kept", path, error = %e, "Not keeping what an agent's text points to"))
        .ok()?;
    Some(kept(path, left, media_type, bytes))
}

/// Files named by relative paths still go through the worktree check. Videos never get the wider scope.
pub(crate) fn in_reply(worktree: &Path, path: &str, left: &mut u64) -> Result<NewAttachment, String> {
    let name = Path::new(path).file_name().and_then(|name| name.to_str()).unwrap_or(path);
    let file = if Path::new(path).is_absolute() {
        crate::worktree_file::explicit(worktree, path)
    } else {
        crate::worktree_file::find(worktree, path)
    }
    .map_err(|error| {
        if error.code == ErrorCode::NotFound {
            format!("{name} wasn't found")
        } else if error.code == ErrorCode::InvalidRequest {
            format!("{name} isn't an allowed file path")
        } else {
            format!("{name} couldn't be read")
        }
    })?;
    let (kind, bytes) = read_media(worktree, &file, name, *left).map_err(|error| error.message)?;
    if !kind.is_video() {
        super::dimensions::check(kind, &bytes).map_err(|reason| format!("{name} {reason}"))?;
    }
    Ok(kept(path, left, kind, bytes))
}

fn kept(path: &str, left: &mut u64, media_type: MediaType, bytes: Vec<u8>) -> NewAttachment {
    let size_bytes = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
    *left = left.saturating_sub(size_bytes);
    let id = AttachmentId::from(uuid::Uuid::new_v4().to_string());
    let name = Path::new(path).file_name().map_or_else(|| path.to_owned(), |name| name.to_string_lossy().into_owned());
    let attachment = Attachment { id, name, media_type, size_bytes };
    NewAttachment { attachment, data: AttachmentBytes::new(bytes) }
}
