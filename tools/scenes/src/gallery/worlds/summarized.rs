use desktop::patch::FileStatus;
use protocol::model::{ChangeStatus, ChangeSummary, ChangedFile, CommitId, LineCounts, Observation, Observed, Rev};
use test_hub::TestHub;

use super::super::patch;
use super::scenarios::diff;

/// Leaves out 1,204 more files, as an unignored folder of generated files would, with its totals over all of them.
#[expect(clippy::unwrap_used, reason = "the scene depends on this test data")]
pub(in super::super) fn summarized() -> TestHub {
    let hub = diff();
    let focus = hub.find_workspace(super::super::screens::FOCUS).unwrap();
    let files = desktop::patch::parse(&patch::patch()).unwrap().iter().map(changed).collect();
    let summary = ChangeSummary::new(CommitId::from(patch::BASE_COMMIT), files);
    let lines = LineCounts { added: summary.lines.added + 48_160, removed: summary.lines.removed };
    let changes = Observed::Current { value: ChangeSummary { lines, left_out: 1_204, ..summary } };
    hub.observe(Observation::WorkspaceChanges { workspace_id: focus, changes, rev: Rev::default() });
    hub
}

#[expect(clippy::unwrap_used, reason = "the scene depends on this test data")]
fn changed(file: &desktop::patch::FilePatch) -> ChangedFile {
    let status = match file.status() {
        FileStatus::Added => ChangeStatus::Added,
        FileStatus::Removed => ChangeStatus::Deleted,
        FileStatus::Modified => ChangeStatus::Modified,
        FileStatus::Renamed | FileStatus::Copied => ChangeStatus::Renamed,
    };
    let count = |lines: usize| u64::try_from(lines).unwrap();
    ChangedFile {
        path: file.path().to_string(),
        from: file.old_path().filter(|old| *old != file.path()).map(ToString::to_string),
        status,
        lines: Some(LineCounts { added: count(file.added()), removed: count(file.removed()) }),
        version: None,
        name_not_utf8: false,
    }
}
