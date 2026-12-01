use std::collections::HashMap;
use std::sync::Arc;

use parking_lot::Mutex;

use protocol::client::{ApiError, ErrorCode};
use protocol::model::{ChangedFileAt, FileDiff};

/// With no `file_diffs`, it refuses as a worker from before the request does.
#[derive(Clone, Debug, Default)]
pub struct WorkerReads {
    /// The nth read of a page gets the nth diff, and the last from then on, so the file changes between reads.
    pub file_diffs: HashMap<(ChangedFileAt, u32), Vec<FileDiff>>,
    /// Each page asked for, in order, refused or not. Every clone shares it.
    pub diffs_read: Arc<Mutex<Vec<(ChangedFileAt, u32)>>>,
}

impl WorkerReads {
    /// An entry not said to be untracked is the tracked one, or the untracked one where there's none, as the worker has
    /// it.
    pub(super) fn file_diff(&self, asked: ChangedFileAt, first_line: u32) -> Result<FileDiff, ApiError> {
        let mut read = self.diffs_read.lock();
        let asked = (asked, first_line);
        let before = read.iter().filter(|read| **read == asked).count();
        read.push(asked.clone());
        if self.file_diffs.is_empty() {
            return Err(older("read one file's diff"));
        }
        let (at, line) = asked;
        let untracked = ChangedFileAt { untracked: true, ..at.clone() };
        let tracked_none = !self.file_diffs.keys().any(|(listed, _)| *listed == at);
        let at = if !at.untracked && tracked_none { untracked } else { at };
        let reads = self.file_diffs.get(&(at.clone(), line));
        let page = reads.and_then(|reads| reads.get(before).or(reads.last()));
        page.cloned().ok_or_else(|| ApiError::new(ErrorCode::NotFound, format!("no page of {} at {line}", at.path)))
    }
}

fn older(what: &str) -> ApiError {
    ApiError::new(ErrorCode::Unsupported, format!("the workspace's worker can't {what}"))
}
