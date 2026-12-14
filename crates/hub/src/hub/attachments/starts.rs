use std::collections::HashSet;

use protocol::attachment::{Attachment, NewAttachment, file_name};
use protocol::client::{ApiError, ErrorCode};
use protocol::paths;

use super::checked;
use crate::attachment_files::FileFor;
use crate::hub::Hub;

/// Refused for a file a prompt can't carry, or one whose ID can't name a file or is another's.
pub(in crate::hub) fn checked_files(files: &[NewAttachment]) -> Result<(), ApiError> {
    let mut ids = HashSet::new();
    for NewAttachment { attachment, data } in files {
        checked(attachment.media_type, data)?;
        paths::file_name_id("an attachment's", attachment.id.as_str())?;
        if !ids.insert(&attachment.id) {
            return Err(ApiError::new(ErrorCode::InvalidRequest, format!("two files have the ID {}", attachment.id)));
        }
    }
    Ok(())
}

impl Hub {
    /// Both starts write into a fresh folder. The caller removes it if writing or committing the record fails.
    pub(in crate::hub) async fn keep_start_files(
        &self,
        kept_for: &FileFor,
        files: Vec<NewAttachment>,
    ) -> Result<Vec<Attachment>, ApiError> {
        let mut kept = Vec::with_capacity(files.len());
        for NewAttachment { attachment: Attachment { id, name, media_type, .. }, data } in files {
            let size_bytes = u64::try_from(data.len()).unwrap_or(u64::MAX);
            self.attachment_files.write(kept_for, &id, data.into_vec()).await?;
            kept.push(Attachment { id, name: file_name(&name), media_type, size_bytes });
        }
        Ok(kept)
    }
}
