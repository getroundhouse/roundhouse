use protocol::client::ApiError;
use protocol::model::{ChangeStatus, CommitId, FileDiffBody};
use protocol::worker::reads::{DiffPage, FileRead, PatchRead, TARGET_ANSWER_BYTES};
use protocol::worker::{DiffFile, SummarizeChanges};
use tokio::time::{Instant, timeout_at};

use crate::hub::ready::ReadyWorktree;

/// Bound how much the hub fetches. The calling worker fits the JSON and sets the cursor.
/// Leave unvisited selections off the page entirely, even if a long line made the prefix short.
pub(super) async fn load(ready: &ReadyWorktree, page: &mut DiffPage, until: Instant) -> Result<bool, ApiError> {
    let mut left = TARGET_ANSWER_BYTES;
    let mut timed_out = false;
    let mut read = 0;
    for group in page.files.chunk_by_mut(|a, b| a.selected == b.selected) {
        if left == 0 {
            break;
        }
        read += group.len();
        for entry in group {
            if matches!(entry.patch, PatchRead::Unchanged | PatchRead::InvalidPathEncoding) {
                continue;
            }
            // For a listing, keep the remaining file names. For a selection, finish the current path.
            if timed_out {
                entry.patch = PatchRead::OutOfTime;
                continue;
            }
            if left == 0 && entry.selected.is_none() {
                return Ok(true);
            }
            let result = timeout_at(until, patch(ready, &page.base_commit, entry)).await;
            entry.patch = match result {
                Err(_) => {
                    timed_out = true;
                    PatchRead::OutOfTime
                }
                Ok(answer) => {
                    let Some(body) = answer? else { return Ok(false) };
                    body
                }
            };
            match &entry.patch {
                PatchRead::Text { patch, omitted_lines: 0 } => left = left.saturating_sub(patch.len()),
                PatchRead::Text { .. } | PatchRead::TooLarge | PatchRead::OutOfTime => left = 0,
                PatchRead::Binary | PatchRead::Unchanged | PatchRead::InvalidPathEncoding | PatchRead::Unknown => {}
            }
        }
    }
    page.files.truncate(read);
    Ok(true)
}

/// Count omitted lines only for a requested patch. A different base invalidates the whole page.
async fn patch(ready: &ReadyWorktree, base: &CommitId, entry: &FileRead) -> Result<Option<PatchRead>, ApiError> {
    let SummarizeChanges { path, base_ref, review } = ready.changes();
    let mut ask = DiffFile {
        path,
        base_ref,
        review,
        file: entry.file.path.clone(),
        untracked: entry.file.status == ChangeStatus::Untracked,
        from: entry.file.from.clone(),
        first_line: 0,
    };
    let mut prefix = String::new();
    let mut omitted_lines = 0;
    loop {
        let diff = ready.link().call(ask.clone()).await?;
        if &diff.base_commit != base {
            return Ok(None);
        }
        let (patch, next_line) = match diff.body {
            FileDiffBody::Patch { patch, next_line } => (patch, next_line),
            FileDiffBody::Binary => return Ok(Some(PatchRead::Binary)),
            FileDiffBody::Unchanged => return Ok(Some(PatchRead::Unchanged)),
            FileDiffBody::Unknown => return Ok(Some(PatchRead::Unknown)),
        };
        if entry.selected.is_none() && (next_line.is_some() || patch.len() > TARGET_ANSWER_BYTES) {
            return Ok(Some(PatchRead::TooLarge));
        }
        for line in patch.split_inclusive('\n') {
            if omitted_lines == 0 && prefix.len() + line.len() <= TARGET_ANSWER_BYTES {
                prefix.push_str(line);
            } else {
                omitted_lines += 1;
            }
        }
        let Some(next) = next_line else { break };
        if next <= ask.first_line {
            return Ok(None);
        }
        ask.first_line = next;
    }
    Ok(Some(PatchRead::Text { patch: prefix, omitted_lines }))
}
