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
    let refused = |why: &str| ApiError::new(ErrorCode::InvalidRequest, format!("{path} {why}"));
    let file = crate::worktree_file::find(worktree, path)?;
    let failed = |e: io::Error| ApiError::new(ErrorCode::Worker, format!("couldn't read {path}: {e}"));
    let opened = std::fs::File::open(&file).map_err(failed)?;
    let mut bytes = Vec::new();
    let first = MAX_IMAGE_BYTES.min(room) + 1;
    (&opened).take(first).read_to_end(&mut bytes).map_err(failed)?;
    let media_type = MediaType::sniff(&bytes);
    if !media_type.is_shown_in_transcript() {
        return Err(refused("isn't an image or a video the transcript shows"));
    }
    let most = if media_type.is_video() { MAX_FILE_BYTES } else { MAX_IMAGE_BYTES }.min(room);
    (&opened).take((most + 1).saturating_sub(first)).read_to_end(&mut bytes).map_err(failed)?;
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > most {
        return Err(refused(&format!("is bigger than {}", describe_size(most))));
    }
    Ok((media_type, bytes))
}

/// `None` unless it's an image or video inside the worktree that fits in what's `left`.
pub(crate) fn attachment(worktree: &Path, path: &str, left: &mut u64) -> Option<NewAttachment> {
    // A file bigger than what's left is read no further than that.
    let (media_type, bytes) = read(worktree, path, *left)
        .inspect_err(|e| debug!(name: "image.not_kept", path, error = %e, "Not keeping what an agent's text points to"))
        .ok()?;
    let size_bytes = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
    *left = left.saturating_sub(size_bytes);
    let id = AttachmentId::from(uuid::Uuid::new_v4().to_string());
    let name = Path::new(path).file_name().map_or_else(|| path.to_owned(), |name| name.to_string_lossy().into_owned());
    let attachment = Attachment { id, name, media_type, size_bytes };
    Some(NewAttachment { attachment, data: AttachmentBytes::new(bytes) })
}
