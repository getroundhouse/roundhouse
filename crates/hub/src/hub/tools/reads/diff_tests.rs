use protocol::model::{ChangeStatus, ChangeSummary, ChangedFile, ChangedFilesPage, FileDiff, FileDiffBody};
use protocol::worker::reads::{DiffPosition, FilePosition, PatchRead, ReadWorkspaceDiff, WorkspaceDiffRead};
use protocol::worker::{WorkerRequest, WorkerResponse};

use crate::hub::observations::WorkspaceChanges;
use crate::hub::tests::{hub_with_worktree, serving};
use crate::worker_link::WorkerLink;

fn file(name: &str) -> ChangedFile {
    ChangedFile {
        path: name.into(),
        from: None,
        status: ChangeStatus::Modified,
        lines: None,
        version: None,
        name_not_utf8: false,
    }
}

fn read() -> ReadWorkspaceDiff {
    ReadWorkspaceDiff { workspace: "w".into(), paths: vec![], after: None }
}

fn summary() -> ChangeSummary {
    ChangeSummary::listing_at_most("base".into(), vec![file("a"), file("b")], 1)
}

#[tokio::test]
async fn a_selected_path_past_the_summary_is_looked_up_before_reporting_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_with_worktree(dir.path());
    let caller = hub.session_get("s".into()).await.unwrap();
    let worker = WorkerLink::answering(|request| {
        #[expect(
            clippy::wildcard_enum_match_arm,
            reason = "the stand-in uses its normal answer for all unrelated calls"
        )]
        let answer = match request {
            WorkerRequest::SummarizeChanges(_) => WorkerResponse::ChangeSummary(summary()),
            WorkerRequest::ListChangedFiles(list) => {
                assert_eq!(list.after.path, "a");
                let mut renamed = file("b");
                renamed.status = ChangeStatus::Renamed;
                renamed.from = Some("old".into());
                WorkerResponse::ChangedFilesPage(ChangedFilesPage {
                    base_commit: "base".into(),
                    files: vec![renamed],
                    left_out: 0,
                })
            }
            WorkerRequest::DiffFile(diff) => {
                assert_eq!(diff.file, "b");
                assert_eq!(diff.from.as_deref(), Some("old"));
                WorkerResponse::FileDiff(FileDiff {
                    base_commit: "base".into(),
                    version: None,
                    body: FileDiffBody::Binary,
                })
            }
            other => crate::hub::tests::taken(&other),
        };
        Some(Ok(answer))
    });
    serving(&hub, &worker);
    let ask = ReadWorkspaceDiff { paths: vec!["same".into(), "old".into()], ..read() };
    let result = hub.agent_diff(&caller, ask).await.unwrap();
    let WorkspaceDiffRead::Read { diff } = result else { panic!("{result:?}") };
    let page = diff.page.unwrap();
    assert_eq!(page.total_files, 2);
    assert_eq!(page.files[0].patch, PatchRead::Unchanged);
    assert_eq!(page.files[1].file.path, "b");
    assert_eq!(page.files[1].patch, PatchRead::Binary);
}

#[tokio::test]
async fn a_different_merge_base_on_a_patch_or_a_later_page_invalidates_the_whole_read() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_with_worktree(dir.path());
    let caller = hub.session_get("s".into()).await.unwrap();
    let worker = WorkerLink::answering(|request| {
        #[expect(
            clippy::wildcard_enum_match_arm,
            reason = "the stand-in uses its normal answer for all unrelated calls"
        )]
        let answer = match request {
            WorkerRequest::SummarizeChanges(_) => {
                WorkerResponse::ChangeSummary(ChangeSummary::new("base".into(), vec![file("a")]))
            }
            WorkerRequest::ListChangedFiles(_) => WorkerResponse::ChangedFilesPage(ChangedFilesPage {
                base_commit: "moved".into(),
                files: vec![],
                left_out: 0,
            }),
            WorkerRequest::DiffFile(_) => WorkerResponse::FileDiff(FileDiff {
                base_commit: "moved".into(),
                version: None,
                body: FileDiffBody::Unchanged,
            }),
            other => crate::hub::tests::taken(&other),
        };
        Some(Ok(answer))
    });
    serving(&hub, &worker);
    let position = FilePosition::Listed { path: "a".into(), untracked: false, occurrence: 1 };
    let next = DiffPosition { base_commit: "base".into(), position };
    for after in [None, Some(next)] {
        let asked = ReadWorkspaceDiff { after, ..read() };
        assert_eq!(hub.agent_diff(&caller, asked).await.unwrap(), WorkspaceDiffRead::BaseChanged);
    }
}

#[tokio::test(start_paused = true)]
async fn a_worker_that_never_answers_gives_the_dated_cache_but_cannot_invent_a_page() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_with_worktree(dir.path());
    let caller = hub.session_get("s".into()).await.unwrap();
    let worker = WorkerLink::answering(|_| None);
    serving(&hub, &worker);
    hub.observations.keep_as_read::<WorkspaceChanges>("w".into(), summary(), 123);
    let result = hub.agent_diff(&caller, read()).await.unwrap();
    let WorkspaceDiffRead::Read { diff } = result else { panic!("{result:?}") };
    assert!(diff.machine.is_some());
    assert_eq!(diff.page.unwrap().observed_at_ms, 123);
    let position = FilePosition::Listed { path: "a".into(), untracked: false, occurrence: 1 };
    let next = DiffPosition { base_commit: "base".into(), position };
    let result = hub.agent_diff(&caller, ReadWorkspaceDiff { after: Some(next), ..read() }).await.unwrap();
    let WorkspaceDiffRead::Read { diff } = result else { panic!("{result:?}") };
    assert!(diff.page.is_none());
}
