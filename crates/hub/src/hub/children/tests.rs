use std::path::Path;
use std::sync::Arc;

use protocol::client::{ApiError, ErrorCode};
use protocol::fixtures;
use protocol::model::{ChildStatus, ChildWorktree, GitFile, GitStatus, WorkspaceStatus};
use protocol::worker::{self, RemoveWorkspace, WorktreeThere};

use crate::hub::Hub;
use crate::hub::stand_in_workers::{Asked, hub_with_stand_in_workers};

const OWN: &str = "/w";
const TRY: &str = "/ws/.children/w/try";

fn with_another(dir: &Path) -> (Arc<Hub>, Arc<Asked>) {
    with_one_recorded_as(ChildStatus::Ready, dir)
}

/// `w`, with another worktree on record at [`TRY`].
fn with_one_recorded_as(status: ChildStatus, dir: &Path) -> (Arc<Hub>, Arc<Asked>) {
    let (hub, asked) = hub_with_stand_in_workers(dir);
    hub.store.insert_child(&ChildWorktree { status, ..fixtures::child_worktree("try") });
    (hub, asked)
}

fn on_record(hub: &Hub) -> Vec<(String, ChildStatus)> {
    let children = hub.store.children_of(&"w".into()).unwrap();
    children.into_iter().map(|child| (child.id.to_string(), child.status)).collect()
}

/// Every removal the worker was asked for, whether it did it or not.
fn removals(asked: &Asked) -> Vec<String> {
    asked.requests::<RemoveWorkspace>().into_iter().map(|removal| removal.path).collect()
}

fn refusing_to_remove_the_other(asked: &Asked, code: ErrorCode, message: &'static str) {
    asked.on(move |removal: &RemoveWorkspace| (removal.path == TRY).then(|| Err(ApiError::new(code, message))));
}

#[tokio::test]
async fn one_that_has_gone_doesnt_keep_the_workspace_from_being_archived() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    for (id, status) in [("here", ChildStatus::Ready), ("lost", ChildStatus::Ready), ("never", ChildStatus::Creating)] {
        let path = format!("/{id}");
        hub.store.insert_child(&ChildWorktree { status, path, ..fixtures::child_worktree(id) });
    }
    let there = |path: &str| path == OWN || path == "/here";
    asked.on(move |asked: &WorktreeThere| Some(Ok(there(&asked.path))));
    let unreadable = || Err(ApiError::new(ErrorCode::Worker, "not a git repository"));
    asked.on(move |asked: &worker::GitStatus| (!there(&asked.path)).then(unreadable));

    let archived = hub.workspace_archive("w".into(), false).await.unwrap();

    assert_eq!(archived.status, WorkspaceStatus::Archived);
    assert_eq!(removals(&asked), ["/here", OWN]);
    assert_eq!(on_record(&hub), []);
}

/// Taking that for its being gone would archive the workspace without a word of it.
#[tokio::test]
async fn one_the_worker_cant_say_is_there_is_named_before_its_lost() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = with_another(dir.path());
    let unanswered = || ApiError::new(ErrorCode::Worker, "git didn't run");
    asked.on(move |_: &WorktreeThere| Some(Err(unanswered())));
    asked.on(move |asked: &worker::GitStatus| (asked.path == TRY).then(|| Err(unanswered())));

    let refused = hub.workspace_archive("w".into(), false).await.unwrap_err();

    assert_eq!(refused.code, ErrorCode::NeedsForce);
    assert!(refused.message.starts_with(&format!("In {TRY}: ")), "{}", refused.message);
    assert_eq!(on_record(&hub), [("try".to_owned(), ChildStatus::Ready)]);
}

/// One that was still being made can hold work too.
#[tokio::test]
async fn archiving_names_every_worktree_s_work_it_would_lose_and_forced_removes_them_all() {
    for status in [ChildStatus::Ready, ChildStatus::Creating] {
        let dir = tempfile::tempdir().unwrap();
        let (hub, asked) = with_one_recorded_as(status.clone(), dir.path());
        asked.on(|asked: &worker::GitStatus| {
            let uncommitted = GitFile { path: "a.txt".into(), orig_path: None, status: ".M".into() };
            let files = if asked.path == OWN { vec![uncommitted] } else { vec![] };
            Some(Ok(GitStatus { files, unreferenced_commits: asked.path == TRY, ..GitStatus::default() }))
        });

        let refused = hub.workspace_archive("w".into(), false).await.unwrap_err();
        let removed_then = removals(&asked);
        let archived = hub.workspace_archive("w".into(), true).await;

        assert_eq!(refused.code, ErrorCode::NeedsForce, "{status:?}");
        assert!(refused.message.contains("uncommitted"), "{status:?}: {}", refused.message);
        assert!(refused.message.contains(&format!("In {TRY}: ")), "{status:?}: {}", refused.message);
        assert!(removed_then.is_empty(), "{status:?}: refusing changed nothing");
        assert_eq!(archived.unwrap().status, WorkspaceStatus::Archived, "{status:?}");
        assert_eq!(removals(&asked), [TRY, OWN], "{status:?}");
        assert_eq!(on_record(&hub), [], "{status:?}");
    }
}

#[tokio::test]
async fn one_that_refuses_its_removal_leaves_the_workspace_s_worktree_and_the_workspace_ready() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = with_another(dir.path());
    refusing_to_remove_the_other(&asked, ErrorCode::NeedsForce, "1 uncommitted change(s) would be lost");

    let refused = hub.workspace_archive("w".into(), false).await.unwrap_err();

    assert_eq!(refused.code, ErrorCode::NeedsForce);
    assert!(refused.message.starts_with(&format!("In {TRY}: ")), "{}", refused.message);
    assert_eq!(removals(&asked), [TRY], "the workspace's worktree stays");
    assert_eq!(hub.store.get_workspace(&"w".into()).unwrap().status, WorkspaceStatus::Ready);
    assert_eq!(on_record(&hub), [("try".to_owned(), ChildStatus::Ready)]);
}

/// The worktree stays recorded as there, which it is.
#[tokio::test]
async fn a_forced_archive_goes_on_past_one_that_cant_be_removed() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = with_another(dir.path());
    refusing_to_remove_the_other(&asked, ErrorCode::Worker, "not a git repository");

    let unforced = hub.workspace_archive("w".into(), false).await.unwrap_err();
    let forced = hub.workspace_archive("w".into(), true).await.unwrap();

    assert_eq!(unforced.code, ErrorCode::NeedsForce, "so whoever asked is offered a forced archive");
    assert!(unforced.message.starts_with(&format!("In {TRY}: ")), "{}", unforced.message);
    assert_eq!(forced.status, WorkspaceStatus::Archived);
    assert_eq!(removals(&asked).last().map(String::as_str), Some(OWN));
    assert_eq!(on_record(&hub), [("try".to_owned(), ChildStatus::Ready)]);
}
