use parking_lot::Mutex;
use protocol::client::ObservationNotice;
use protocol::model::{Branches, ChangeSummary, Head, LineCounts, Observation, ObservationKey, Observed, WorkspaceId};
use protocol::prompt::Prompt;
use protocol::worker::SummarizeChanges;
use test_worker::WorkerAnswer;
use tokio::sync::oneshot;

use crate::hub::Hub;
use crate::hub::observations::WorkspaceLines;
use crate::hub::stand_in_workers::{Asked, TIMEOUT, a_chat, a_turn, hub_with_stand_in_workers};
use crate::hub::tests::{archived, changes};
use crate::store::now_ms;

async fn at_workspace_level(hub: &Hub, id: &WorkspaceId) -> Vec<Observation> {
    hub.observations_at(&protocol::model::Level::Workspace { id: id.clone() }).await.unwrap().0
}

fn summing_up(asked: &Asked, summary: ChangeSummary) {
    asked.on(move |_: &SummarizeChanges| Some(Ok(summary.clone())));
}

async fn next_observation(feed: &mut crate::hub::Notices) -> ObservationNotice {
    let next = async {
        loop {
            if let Ok(notice) = ObservationNotice::try_from(std::sync::Arc::unwrap_or_clone(feed.recv().await.unwrap()))
            {
                return notice;
            }
        }
    };
    tokio::time::timeout(TIMEOUT, next).await.expect("the feed told of an observation")
}

pub(in crate::hub) async fn read(hub: &Hub, id: &WorkspaceId) {
    waiting::task::until(TIMEOUT, "the hub to finish reading the lines", || !hub.line_reads.busy().contains(id)).await;
}

#[tokio::test]
async fn a_turn_that_ends_keeps_its_workspace_s_lines_for_every_client_and_its_files_at_its_own_level() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let (workspace, chat) = a_chat(&hub).await;
    summing_up(&asked, changes(3, 1));
    let mut feed = hub.subscribe_feed();
    let before = now_ms();

    a_turn(&hub, &asked, &chat.id, Prompt::new("Change a.rs"), None).await;

    let ObservationNotice::Copy(told) = next_observation(&mut feed).await else { panic!("not a copy") };
    let Observation::WorkspaceLines { workspace_id, lines: Observed::AsOf { value, as_of_ms }, .. } = &told else {
        panic!("not the lines as of a read: {told:?}")
    };
    assert_eq!((workspace_id, *value), (&workspace.id, LineCounts { added: 3, removed: 1 }));
    assert!((before..=now_ms()).contains(as_of_ms), "read at {as_of_ms}, after {before}");
    let ObservationNotice::Copy(files) = next_observation(&mut feed).await else { panic!("not a copy") };
    let read_then = Observed::AsOf { value: changes(3, 1), as_of_ms: *as_of_ms };
    let kept =
        Observation::WorkspaceChanges { workspace_id: workspace.id.clone(), changes: read_then, rev: files.rev() };
    assert_eq!(files, kept, "as of the same read");
    assert_eq!(hub.records_list().await.unwrap().observations, [told]);
    assert_eq!(at_workspace_level(&hub, &workspace.id).await, [files]);
    let path = workspace.path.clone().unwrap();
    let wanted = SummarizeChanges { path, base_ref: workspace.base_ref.clone() };
    assert_eq!(asked.requests::<SummarizeChanges>(), [wanted]);
}

/// What a read that lands once the workspace is archived brings is forgotten too.
#[tokio::test]
async fn an_archived_workspace_forgets_its_lines_its_files_and_its_branches() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let (workspace, chat) = a_chat(&hub).await;
    summing_up(&asked, changes(3, 1));
    a_turn(&hub, &asked, &chat.id, Prompt::new("Change a.rs"), None).await;
    waiting::task::until(TIMEOUT, "the worker to be asked", || !asked.requests::<SummarizeChanges>().is_empty()).await;
    read(&hub, &workspace.id).await;
    assert_eq!(hub.records_list().await.unwrap().observations.len(), 1, "its lines");
    let branches = Branches { head: Head::Detached { commit: "c1".into() }, had: Vec::new() };
    hub.branches_known(&workspace.id, branches).await;
    let link = hub.running_worker(&workspace.id).unwrap();
    let word = hub.worker_word(&workspace.id, &link).unwrap();

    hub.workspace_archive(workspace.id.clone(), true).await.unwrap();

    assert_eq!(at_workspace_level(&hub, &workspace.id).await, []);
    assert_eq!(hub.records_list().await.unwrap().observations, []);
    hub.changes_read(&workspace.id, &word, changes(4, 0), now_ms()).await;
    assert_eq!(at_workspace_level(&hub, &workspace.id).await, [], "a read that lands after");
    assert_eq!(hub.records_list().await.unwrap().observations, [], "a read that lands after");
}

#[tokio::test]
async fn a_workspace_removed_has_its_lines_and_files_gone() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let workspace = hub.workspace_create("r".into(), None, None, None).await.unwrap();
    summing_up(&asked, changes(3, 1));
    let mut feed = hub.subscribe_feed();
    hub.read_lines(&workspace.id, &hub.running_worker(&workspace.id).unwrap());
    let _lines = next_observation(&mut feed).await;
    let ObservationNotice::Copy(files) = next_observation(&mut feed).await else { panic!("not a copy") };

    let provider = hub.provider(&workspace.provider).unwrap();
    hub.discard_workspace(&workspace, provider.as_ref(), "couldn't fetch").await;

    let removed = [next_observation(&mut feed).await, next_observation(&mut feed).await];
    let [
        ObservationNotice::Removed { observation: lines, rev },
        ObservationNotice::Removed { observation: changes, .. },
    ] = removed
    else {
        panic!("not two removals: {removed:?}")
    };
    let id = workspace.id;
    assert_eq!(lines, ObservationKey::WorkspaceLines { workspace_id: id.clone() });
    assert_eq!(changes, ObservationKey::WorkspaceChanges { workspace_id: id.clone() });
    assert!(rev > files.rev());
    assert_eq!(hub.records_list().await.unwrap().observations, []);
    assert_eq!(at_workspace_level(&hub, &id).await, []);
}

#[tokio::test]
async fn the_worker_s_word_of_its_branches_has_the_lines_read_while_the_workspace_is_ready() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    summing_up(&asked, changes(2, 0));
    let id = WorkspaceId::from("w");
    let link = hub.ensure_worker(&id).await.unwrap();
    let lines = || hub.observation_value::<WorkspaceLines>(&id);

    asked.worker(&id).set_branches(Branches { head: Head::Detached { commit: "c1".into() }, had: Vec::new() });
    waiting::task::wait("the lines to be read", || lines().is_some()).await;
    let read_first = lines();
    archived(&hub);
    hub.read_lines(&id, &link);
    read(&hub, &id).await;

    assert_eq!(read_first, Some(LineCounts { added: 2, removed: 0 }));
    assert_eq!(asked.requests::<SummarizeChanges>().len(), 1, "an archived one's worktree is gone");
}

#[tokio::test]
async fn what_says_the_lines_changed_during_a_read_has_them_read_once_more_after_it() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let (first, held) = oneshot::channel();
    let held = Mutex::new(Some(held));
    asked.registry.on(move |_: &SummarizeChanges| {
        Some(held.lock().take().map_or_else(|| WorkerAnswer::Now(Ok(changes(5, 2))), WorkerAnswer::Later))
    });
    let id = WorkspaceId::from("w");
    let link = hub.ensure_worker(&id).await.unwrap();
    let reads = || asked.requests::<SummarizeChanges>().len();
    hub.read_lines(&id, &link);
    waiting::task::wait("the first read to be asked", || reads() == 1).await;

    hub.read_lines(&id, &link);
    hub.read_lines(&id, &link);
    first.send(Ok(changes(1, 1))).unwrap();
    read(&hub, &id).await;

    assert_eq!(reads(), 2);
    assert_eq!(hub.observation_value::<WorkspaceLines>(&id), Some(LineCounts { added: 5, removed: 2 }));
}
