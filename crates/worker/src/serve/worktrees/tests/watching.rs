use std::path::Path;
use std::sync::Arc;

use protocol::client::ErrorCode;
use protocol::comparison::UpdateBase;
use protocol::fixtures::aws_role;
use protocol::model::{BranchName, ChangeSummary, Head};
use protocol::worker::{AdvanceBase, SummarizeChanges, WatchBranches};
use rrpc::Error;

use super::super::watches::{Of, Watches};
use super::super::{remove, update_base, watch_branches, watch_changes};
use super::support::served;
use crate::git::tests::run;
use crate::latest::Following;

async fn next<T: Clone>(following: &mut Following<T>) -> Result<T, Error> {
    let next = waiting::task::for_signal("the watch's next reading", following.next()).await;
    next.map(|(value, _)| value)
}

fn changes(path: &str, base_ref: Option<&str>) -> SummarizeChanges {
    SummarizeChanges { path: path.into(), base_ref: base_ref.map(Into::into), review: None }
}

#[tokio::test]
async fn removing_a_worktree_ends_its_watches_even_where_it_s_refused() {
    let served = served().await;
    let state = &served.state;
    let child = served.child();
    let mut own = watch_branches(state, WatchBranches { path: served.own.clone() }).await;
    next(&mut own).await.unwrap();
    std::fs::write(Path::new(&child).join("uncommitted.txt"), "work\n").unwrap();

    for (force, refused) in [(false, Some(ErrorCode::NeedsForce)), (true, None)] {
        let mut branches = watch_branches(state, WatchBranches { path: child.clone() }).await;
        let mut summaries = watch_changes(state, changes(&child, None)).await;
        let on = next(&mut branches).await.unwrap().map(|branches| branches.head);
        assert_eq!(on, Some(Head::Branch { name: BranchName::from("alder/try") }));
        assert_eq!(next(&mut summaries).await.unwrap().unwrap().files.len(), 1);

        let removed = remove(state, served.removing(&child, force)).await;

        assert_eq!(removed.err().map(|e| e.code), refused);
        assert_eq!(next(&mut branches).await.map(drop), Err(Error::Unavailable));
        assert_eq!(next(&mut summaries).await.map(drop), Err(Error::Unavailable));
    }

    assert!(!Path::new(&child).exists());
    assert!(!state.changes.keeps(Path::new(&child)), "what was read of its changes is kept");
    run(Path::new(&served.own), &["switch", "-q", "-c", "header"]);
    let own = next(&mut own).await.unwrap().map(|branches| branches.head);
    assert_eq!(own, Some(Head::Branch { name: BranchName::from("header") }), "the workspace's watch goes on");
}

#[tokio::test]
async fn a_watch_is_replaced_by_the_next_of_its_kind_and_ends_once_nobody_follows_it() {
    let served = served().await;
    let (state, own) = (&served.state, Path::new(&served.own));
    run(own, &["commit", "-q", "--allow-empty", "-m", "work"]);
    let (head, main) = (run(own, &["rev-parse", "HEAD"]), run(own, &["rev-parse", "main"]));
    let base = |summary: Option<ChangeSummary>| summary.unwrap().base_commit.as_str().to_owned();

    let mut branches = watch_branches(state, WatchBranches { path: served.own.clone() }).await;
    let mut first = watch_changes(state, changes(&served.own, None)).await;
    let against_head = base(next(&mut first).await.unwrap());
    let mut second = watch_changes(state, changes(&served.own, Some("main"))).await;
    let against_main = base(next(&mut second).await.unwrap());

    assert_eq!((against_head, against_main), (head, main), "each against the base its watch was asked for");
    assert_eq!(next(&mut first).await, Err(Error::Unavailable));
    assert!(next(&mut branches).await.is_ok(), "a watch of another kind goes on");
    drop((branches, second));
    waiting::task::wait("the watches to end", || {
        state.watches.0.lock().values().all(tokio::task::JoinHandle::is_finished)
    })
    .await;
}

#[tokio::test]
async fn updating_the_base_refreshes_the_watch_without_editing_a_file() {
    let served = served().await;
    let own = Path::new(&served.own);
    run(own, &["branch", "stable"]);
    run(own, &["commit", "-q", "--allow-empty", "-m", "work"]);
    run(own, &["update-ref", "refs/remotes/origin/stable", "HEAD"]);
    run(own, &["symbolic-ref", "refs/remotes/origin/HEAD", "refs/remotes/origin/stable"]);
    let update = UpdateBase {
        branch: "stable".into(),
        head: run(own, &["rev-parse", "stable"]).into(),
        upstream: run(own, &["rev-parse", "HEAD"]).into(),
    };
    let mut summaries = watch_changes(&served.state, changes(&served.own, Some("stable"))).await;
    assert_eq!(next(&mut summaries).await.unwrap().unwrap().base_commit, update.head);
    let expected = update.upstream.clone();
    update_base(&served.state, AdvanceBase { path: served.own, update }).await.unwrap();
    assert_eq!(next(&mut summaries).await.unwrap().unwrap().base_commit, expected);
}

/// A repository can have git run its own code even to read.
#[tokio::test]
async fn what_git_runs_for_a_watch_has_the_projects_aws_role_from_when_its_set() {
    let served = served().await;
    let (state, own) = (&served.state, Path::new(&served.own));
    let ran = state.config.scratch_dir.join("ran");
    let hook = format!("echo \"${{AWS_CONFIG_FILE:-none}}\" > '{}'; false", ran.display());
    run(own, &["config", "core.fsmonitor", &hook]);
    let given = || std::fs::read_to_string(&ran).unwrap().trim().to_owned();

    let mut summaries = watch_changes(state, changes(&served.own, None)).await;
    next(&mut summaries).await.unwrap();
    assert_eq!(given(), "none");
    state.aws.set(Some(aws_role("Deploy"))).await.unwrap();
    std::fs::write(own.join("changed.txt"), "work\n").unwrap();
    next(&mut summaries).await.unwrap();

    assert_eq!(Path::new(&given()), state.config.state_dir.join("aws/config"));
}

#[tokio::test]
async fn a_watch_asked_for_during_a_removal_waits_for_it_to_end() {
    let served = served().await;
    let removal = served.state.moves.alone(Path::new(&served.own)).await;
    let mut watching = std::pin::pin!(watch_changes(&served.state, changes(&served.own, None)));

    let early = tokio::select! {
        biased;
        _ = &mut watching => true,
        () = std::future::ready(()) => false,
    };
    assert!(!early && served.state.watches.0.lock().is_empty(), "it opened the folder being removed");
    drop(removal);

    let mut following = waiting::task::for_signal("the watch to start", watching).await;
    assert!(next(&mut following).await.unwrap().is_some());
}

#[tokio::test]
async fn a_stopped_watch_has_let_go_of_what_it_held() {
    let watches = Watches::default();
    let held = Arc::new(());
    let holding = held.clone();
    let watch = tokio::spawn(async move {
        std::future::pending::<()>().await;
        drop(holding);
    });
    watches.0.lock().insert(("/w".into(), Of::Changes), watch);
    tokio::task::yield_now().await;

    watches.stop(Path::new("/w")).await;

    assert_eq!(Arc::strong_count(&held), 1, "the watch still holds what it held");
}
