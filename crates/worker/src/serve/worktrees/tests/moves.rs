use std::future::ready;

use protocol::worker::{RestoreWorkspace, WorktreeThere};

use super::super::{remove, restore, there};
use super::support::served;

#[tokio::test]
async fn whether_a_worktree_is_there_is_answered_once_its_removal_has_ended() {
    let served = served().await;
    let state = &served.state;
    let own = served.own.clone();

    // Joined, so the removal is polled first and has the worktree to itself before the question is asked.
    let (removed, there) =
        tokio::join!(remove(state, served.removing(&own, false)), there(state, WorktreeThere { path: own.clone() }));

    assert!(matches!(removed, Ok(())), "{removed:?}");
    assert!(!there.unwrap());
}

#[tokio::test]
async fn whether_a_worktree_is_there_is_answered_once_it_s_been_put_back() {
    let served = served().await;
    let state = &served.state;
    let own = served.own.clone();
    remove(state, served.removing(&own, false)).await.unwrap();
    let restoring = RestoreWorkspace {
        source: served.source.clone(),
        path: own.clone(),
        branch: "alder/start".into(),
        archived: None,
    };

    let (restored, there) =
        tokio::join!(restore(state, restoring, ready(Ok(None))), there(state, WorktreeThere { path: own }));

    assert!(matches!(restored, Ok(())), "{restored:?}");
    assert!(there.unwrap());
}
