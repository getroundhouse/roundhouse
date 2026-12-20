use protocol::model::{ChangedFileAt, FileDiff, FileDiffBody, FileVersion, WorkspaceId};

use super::Hub;
use crate::Result;

/// After this many reads from the start again, a file is taken as changing as it's read, and is read again when the
/// summary next moves it.
const MOST_READS_AGAIN: usize = 3;

impl Hub {
    /// Every page as one, read from the start again when a later page isn't of the first's version. Pages that name no
    /// version are of one only where `listed`, the summary's version, is none too, as for a deleted file, since
    /// otherwise naming none says the file changed while that page was read. `None` when they never were of one.
    pub fn read_file_diff(
        &self,
        id: &WorkspaceId,
        at: &ChangedFileAt,
        from: Option<&str>,
        listed: Option<&FileVersion>,
    ) -> Result<Option<FileDiff>> {
        let connection = self.ready()?;
        'read: for _ in 0..=MOST_READS_AGAIN {
            let first = connection.workspace_file_diff(id, at, from, 0)?;
            let FileDiffBody::Patch { patch: mut whole, mut next_line } = first.body else { return Ok(Some(first)) };
            let known = first.version.is_some() || listed.is_none();
            while let Some(line) = next_line {
                let page = connection.workspace_file_diff(id, at, from, line)?;
                let FileDiffBody::Patch { patch, next_line: next } = page.body else { continue 'read };
                if !known || page.version != first.version {
                    continue 'read;
                }
                whole.push_str(&patch);
                next_line = next;
            }
            let body = FileDiffBody::Patch { patch: whole, next_line: None };
            return Ok(Some(FileDiff { body, ..first }));
        }
        Ok(None)
    }
}
