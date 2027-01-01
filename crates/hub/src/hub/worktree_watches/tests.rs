use std::collections::HashSet;

use protocol::model::{ChangeSummary, LineCounts, WorkspaceId};

use super::watched::Watched;
use crate::hub::observations::{WorkspaceChanges, WorkspaceLines};
use crate::hub::stand_in_workers::hub_with_stand_in_workers;
use crate::hub::tests::{archived, changes, hub_with_worktree};
use crate::hub::{Followed, Hub};
use crate::store::now_ms;

fn w() -> WorkspaceId {
    "w".into()
}

async fn current(hub: &Hub, said: Option<&ChangeSummary>) {
    let kept = || {
        hub.observation_is_kept_current::<WorkspaceLines>(&w())
            && hub.observation_is_kept_current::<WorkspaceChanges>(&w())
            && hub.observation_value::<WorkspaceChanges>(&w()).as_ref() == said
            && hub.observation_value::<WorkspaceLines>(&w()) == said.map(|said| said.lines)
    };
    waiting::task::wait(format!("the changes to be {said:?}, kept current"), kept).await;
}

async fn let_go(hub: &Hub) {
    let kept = || {
        hub.observation_is_kept_current::<WorkspaceLines>(&w())
            || hub.observation_is_kept_current::<WorkspaceChanges>(&w())
    };
    waiting::task::wait("both to be let go", || !kept()).await;
    hub.observations.change_kept().await;
}

/// Its lines and its files, and when each was last so.
fn as_of(hub: &Hub) -> ((i64, LineCounts), (i64, ChangeSummary)) {
    let lines = hub.observations.timed_value::<WorkspaceLines>(&w()).unwrap();
    (lines, hub.observations.timed_value::<WorkspaceChanges>(&w()).unwrap())
}

#[tokio::test]
async fn the_changes_are_watched_only_while_followed_and_nothing_is_once_there_s_no_worktree() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_with_worktree(dir.path());
    let branches = Watched::Branches { path: "/w".into() };
    let changed = |base: &str| {
        Watched::Changes(protocol::worker::SummarizeChanges {
            path: "/w".into(),
            base_ref: Some(base.into()),
            review: None,
        })
    };

    let unfollowed = hub.watches_wanted(&w()).await.unwrap();
    let _following = hub.follow([Followed::Workspace(w())]);
    let followed = hub.watches_wanted(&w()).await.unwrap();
    hub.store.workspace_ready(&w(), "/w", &"alder".into(), "develop").unwrap();
    let from_another_base = hub.watches_wanted(&w()).await.unwrap();
    archived(&hub);
    let gone = hub.watches_wanted(&w()).await.unwrap();

    assert_eq!(unfollowed, HashSet::from([branches.clone()]));
    assert_eq!(followed, HashSet::from([branches.clone(), changed("main")]));
    assert_eq!(from_another_base, HashSet::from([branches, changed("develop")]));
    assert_eq!(gone, HashSet::new());
}

/// A turn's end then has nothing to read.
#[tokio::test]
async fn a_followed_workspace_s_changes_are_current_until_nothing_follows_it() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let link = hub.ensure_worker(&w()).await.unwrap();
    asked.worker(&w()).set_changes(changes(3, 1));

    let following = hub.follow([Followed::Workspace(w())]);
    current(&hub, Some(&changes(3, 1))).await;
    hub.read_lines(&w(), &link);
    let reading = hub.line_reads.busy().contains(&w());
    asked.worker(&w()).set_changes(changes(4, 1));
    current(&hub, Some(&changes(4, 1))).await;
    let before = now_ms();
    drop(following);
    let_go(&hub).await;

    assert!(!reading, "read while watched");
    let ((lines_at, lines), (changes_at, files)) = as_of(&hub);
    assert_eq!((lines, files), (LineCounts { added: 4, removed: 1 }, changes(4, 1)));
    assert_eq!(lines_at, changes_at, "let go together");
    assert!((before..=now_ms()).contains(&lines_at), "as of {lines_at}, let go after {before}");
}

#[tokio::test]
async fn a_watch_goes_with_its_worker_and_starts_again_with_the_next() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let _following = hub.follow([Followed::Workspace(w())]);
    hub.ensure_worker(&w()).await.unwrap();
    asked.worker(&w()).set_changes(changes(3, 1));
    current(&hub, Some(&changes(3, 1))).await;
    let workspace = hub.workspace(&w()).await.unwrap();
    let provider = hub.provider(&workspace.provider).unwrap();
    let before = now_ms();

    hub.close_worker(&workspace, provider.as_ref()).await;
    let_go(&hub).await;
    let ((went_at, _), (_, files)) = as_of(&hub);
    hub.ensure_worker(&w()).await.unwrap();
    current(&hub, Some(&changes(3, 1))).await;

    assert_eq!(files, changes(3, 1));
    assert!(went_at >= before, "as of when the worker went, not of the read");
}

#[tokio::test]
async fn changes_that_cant_be_read_are_cleared_until_they_can_be() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let _following = hub.follow([Followed::Workspace(w())]);
    hub.ensure_worker(&w()).await.unwrap();
    let worker = asked.worker(&w());
    worker.set_changes(changes(2, 1));
    current(&hub, Some(&changes(2, 1))).await;

    worker.set_changes(None);
    current(&hub, None).await;
    worker.set_changes(changes(2, 1));

    current(&hub, Some(&changes(2, 1))).await;
}

/// As its worker ends one before it removes the worktree, which can be refused.
#[tokio::test]
async fn a_watch_that_ends_while_it_s_still_wanted_is_opened_again() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let _following = hub.follow([Followed::Workspace(w())]);
    hub.ensure_worker(&w()).await.unwrap();
    let worker = asked.worker(&w());
    worker.set_changes(changes(3, 1));
    current(&hub, Some(&changes(3, 1))).await;

    worker.end_watches();
    let_go(&hub).await;
    worker.set_changes(changes(5, 0));

    current(&hub, Some(&changes(5, 0))).await;
}
