use protocol::model::{ChangeSummary, WorkspaceId};

use crate::hub::Hub;
use crate::hub::observations::{WorkerWord, WorkspaceChanges, WorkspaceLines};

impl Hub {
    /// Every summary goes through here, so both observations are as of the same read. Kept only while `word`'s worker
    /// is still the workspace's and its worktree is there.
    pub(crate) async fn changes_read(
        &self,
        id: &WorkspaceId,
        word: &WorkerWord<'_>,
        summary: ChangeSummary,
        read_at_ms: i64,
    ) {
        word.read::<WorkspaceLines>(id.clone(), summary.lines, read_at_ms).await;
        word.read::<WorkspaceChanges>(id.clone(), summary, read_at_ms).await;
    }
}
