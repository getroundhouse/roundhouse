use protocol::model::{
    ChangeStatus, ChangeSummary, ChangedFile, ChangedFilesPage, FileDiff, FileDiffBody, GithubRepositoryName,
    IssueNumber, PullRequestLink, PullRequestLinked, ReviewCommits,
};
use protocol::worker::reads::{DiffPosition, FilePosition, PatchRead, ReadWorkspaceDiff, WorkspaceDiffRead};
use protocol::worker::{DiffFile, ListChangedFiles, ReviewBase, SummarizeChanges};
use test_worker::WorkerAnswer;

use crate::hub::observations::WorkspaceChanges;
use crate::hub::stand_in_workers::hub_with_stand_in_workers;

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
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let review = ReviewBase {
        branch: "feature".into(),
        commits: ReviewCommits { base: "destination".into(), head: "submitted".into() },
    };
    let link = PullRequestLink {
        repository: GithubRepositoryName::named("example/project"),
        number: IssueNumber::try_from(7).unwrap(),
        url: "https://github.com/example/project/pull/7".into(),
        review: Some(review.commits.clone()),
    };
    let linked = PullRequestLinked { link: Some(link) };
    hub.store.set_workspace_pull_request(&"w".into(), Some(&linked), Some(&review.branch)).unwrap();
    asked.on(|_: &SummarizeChanges| Some(Ok(summary())));
    asked.on(|_: &ListChangedFiles| {
        let renamed = ChangedFile { status: ChangeStatus::Renamed, from: Some("old".into()), ..file("b") };
        Some(Ok(ChangedFilesPage { base_commit: "base".into(), files: vec![renamed], left_out: 0 }))
    });
    asked.on(|_: &DiffFile| {
        Some(Ok(FileDiff { base_commit: "base".into(), version: None, body: FileDiffBody::Binary }))
    });

    let ask = ReadWorkspaceDiff { paths: vec!["same".into(), "old".into()], ..read() };
    let result = hub.agent_diff(ask).await.unwrap();

    let WorkspaceDiffRead::Read { diff } = result else { panic!("{result:?}") };
    let page = diff.page.unwrap();
    assert_eq!(page.total_files, 2);
    assert_eq!(page.files[0].patch, PatchRead::Unchanged);
    assert_eq!(page.files[1].file.path, "b");
    assert_eq!(page.files[1].patch, PatchRead::Binary);
    assert!(asked.requests::<SummarizeChanges>().iter().any(|ask| ask.review.as_ref() == Some(&review)));
    assert_eq!(asked.requests::<ListChangedFiles>()[0].review.as_ref(), Some(&review));
    assert_eq!(asked.requests::<DiffFile>()[0].review.as_ref(), Some(&review));
    let listed: Vec<_> = asked.requests::<ListChangedFiles>().into_iter().map(|list| list.after.path).collect();
    assert_eq!(listed, ["a"]);
    let diffed: Vec<_> = asked.requests::<DiffFile>().into_iter().map(|diff| (diff.file, diff.from)).collect();
    assert_eq!(diffed, [("b".into(), Some("old".into()))]);
}

#[tokio::test]
async fn a_different_merge_base_on_a_patch_or_a_later_page_invalidates_the_whole_read() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    asked.on(|_: &SummarizeChanges| Some(Ok(ChangeSummary::new("base".into(), vec![file("a")]))));
    asked.on(|_: &ListChangedFiles| {
        Some(Ok(ChangedFilesPage { base_commit: "moved".into(), files: vec![], left_out: 0 }))
    });
    asked.on(|_: &DiffFile| {
        Some(Ok(FileDiff { base_commit: "moved".into(), version: None, body: FileDiffBody::Unchanged }))
    });
    let position = FilePosition::Listed { path: "a".into(), untracked: false, occurrence: 1 };
    let next = DiffPosition { base_commit: "base".into(), position };

    for after in [None, Some(next)] {
        let asked = ReadWorkspaceDiff { after, ..read() };
        assert_eq!(hub.agent_diff(asked).await.unwrap(), WorkspaceDiffRead::BaseChanged);
    }
}

#[tokio::test]
async fn a_worker_that_never_answers_gives_the_dated_cache_but_cannot_invent_a_page() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    hub.ensure_worker(&"w".into()).await.unwrap();
    asked.registry.on(|_: &SummarizeChanges| Some(WorkerAnswer::Later(tokio::sync::oneshot::channel().1)));
    hub.observations.keep_as_read::<WorkspaceChanges>("w".into(), summary(), 123);
    tokio::time::pause();

    let result = hub.agent_diff(read()).await.unwrap();
    let WorkspaceDiffRead::Read { diff } = result else { panic!("{result:?}") };
    assert!(diff.machine.is_some());
    assert_eq!(diff.page.unwrap().observed_at_ms, 123);
    let position = FilePosition::Listed { path: "a".into(), untracked: false, occurrence: 1 };
    let next = DiffPosition { base_commit: "base".into(), position };
    let result = hub.agent_diff(ReadWorkspaceDiff { after: Some(next), ..read() }).await.unwrap();
    let WorkspaceDiffRead::Read { diff } = result else { panic!("{result:?}") };
    assert!(diff.page.is_none());
}
