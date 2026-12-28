use protocol::client::HubNotice;
use protocol::model::{Observed, OtherBuild, Rev, RunId, WorkspaceId};

use super::super::keepers::Keeper;
use super::super::kept::Said;
use super::super::kinds::{Kind, SessionKey, SessionToolServers, WorkspaceLines};
use super::super::{ProviderDeclared, WorkspaceWorkerBuild};
use super::seen::{lines, told};
use crate::hub::Hub;
use crate::hub::stand_in_workers::hub_with_stand_in_workers;
use crate::hub::tests::{hub_in, hub_in_again};
use crate::store::tests::another_workspace;
use crate::store::{Schedule, now_ms};
use crate::worker_link::WorkerLinkId;

fn observed<K: Kind>(hub: &Hub, of: &K::Of) -> Option<Observed<K::Value>> {
    K::table(&mut hub.observations.tables.lock()).said(of).map(Said::observed)
}

/// What another keeps is left as it was.
#[tokio::test]
async fn whatever_keeps_observations_lets_go_of_every_kind_as_each_says_as_it_goes() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    another_workspace(&hub.store, "v");
    let (worker, another) = (Keeper::Worker(WorkerLinkId::next()), Keeper::Worker(WorkerLinkId::next()));
    let build = OtherBuild { said: Some("0.9.0".into()) };
    let declaration = super::seen::declaration();
    hub.observation_said_by_while::<WorkspaceLines>("w".into(), worker, lines(3, 1), 1_000, || true)
        .await
        .result()
        .unwrap();
    hub.observation_said_by_while::<WorkspaceWorkerBuild>("w".into(), worker, build, 1_000, || true)
        .await
        .result()
        .unwrap();
    hub.observation_said_by_while::<ProviderDeclared>("example".into(), worker, declaration.clone(), 1_000, || true)
        .await
        .result()
        .unwrap();
    hub.observation_said_by_while::<WorkspaceLines>("v".into(), another, lines(1, 0), 1_000, || true)
        .await
        .result()
        .unwrap();
    let (mut feed, before) = (hub.subscribe_feed(), now_ms());

    hub.keeper_went(worker).await;

    let Some(Observed::AsOf { value, as_of_ms }) = observed::<WorkspaceLines>(&hub, &"w".into()) else { panic!() };
    assert_eq!(value, lines(3, 1));
    assert!(as_of_ms >= before, "as of when it went, not of the read");
    assert_eq!(observed::<WorkspaceWorkerBuild>(&hub, &"w".into()), None);
    assert_eq!(
        observed::<ProviderDeclared>(&hub, &"example".into()),
        Some(Observed::AsOf { value: declaration, as_of_ms: 1_000 })
    );
    assert_eq!(observed::<WorkspaceLines>(&hub, &"v".into()), Some(Observed::Current { value: lines(1, 0) }));
    let told = told(&mut feed);
    assert_eq!(told.len(), 3, "{told:?}");
    let revs: Vec<_> = told.iter().filter_map(rev_of).collect();
    assert!(revs.windows(2).all(|pair| pair[0] == pair[1]), "one revision for each: {revs:?}");
}

fn rev_of(notice: &HubNotice) -> Option<Rev> {
    if let HubNotice::ObservationRemoved { rev, .. } = notice {
        return Some(*rev);
    }
    let HubNotice::Observation(observation) = notice else { return None };
    Some(observation.rev())
}

/// Nothing is kept of a word that's no longer wanted.
#[tokio::test]
async fn what_only_a_run_keeps_goes_as_another_keeps_it_and_its_late_word_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let of = SessionKey { workspace_id: "w".into(), session_id: "s".into() };
    let (first, next) = (Keeper::Run(RunId::new(1)), Keeper::Run(RunId::new(2)));
    let servers = |of: &SessionKey| observed::<SessionToolServers>(&hub, of);

    hub.observation_said_by_while::<SessionToolServers>(of.clone(), first, Vec::new(), 1_000, || true)
        .await
        .result()
        .unwrap();
    assert_eq!(servers(&of), Some(Observed::AsOf { value: Vec::new(), as_of_ms: 1_000 }), "never current");

    hub.observation_kept_by::<SessionToolServers>(of.clone(), next).await.result().unwrap();
    assert_eq!(servers(&of), None, "gone as the next run keeps them");

    hub.observation_said_by_while::<SessionToolServers>(of.clone(), next, Vec::new(), 2_000, || true)
        .await
        .result()
        .unwrap();
    hub.observation_said_by_while::<SessionToolServers>(of.clone(), first, Vec::new(), 3_000, || false)
        .await
        .result()
        .unwrap();
    hub.keeper_went(first).await;
    assert_eq!(servers(&of), Some(Observed::AsOf { value: Vec::new(), as_of_ms: 2_000 }), "the next run's, as it said");

    hub.keeper_went(next).await;
    assert_eq!(servers(&of), None);
}

#[tokio::test]
async fn on_restart_only_a_run_still_on_record_keeps_its_tool_servers() {
    for running in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_in(dir.path());
        let chat = SessionKey { workspace_id: "w".into(), session_id: "s".into() };
        if running {
            let mut session = hub.store.get_session(&chat.session_id).unwrap().session;
            session.status = protocol::model::SessionStatus::Running;
            hub.store.seed_session(&mut Schedule::new(chat.session_id.clone()), &session).unwrap();
        }
        hub.observation_read::<SessionToolServers>(chat.clone(), Vec::new(), 1_000).await.result().unwrap();
        hub.observations_written().await;
        drop(hub);

        let again = hub_in_again(dir.path());
        assert_eq!(again.observations.keeps::<SessionToolServers>(&chat), running);
        again.keeper_went(Keeper::Run(RunId::new(1))).await;
        assert!(!again.observations.keeps::<SessionToolServers>(&chat));
    }
}

#[tokio::test]
async fn a_workers_word_is_kept_only_while_it_is_the_workspaces_worker() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, _asked) = hub_with_stand_in_workers(dir.path());
    let w = WorkspaceId::from("w");
    let workspace = hub.store.get_workspace(&w).unwrap();
    let provider = hub.provider(&workspace.provider).unwrap();
    let first = hub.ensure_worker(&w).await.unwrap();
    let word = hub.worker_word(&w, &first).unwrap();

    hub.close_worker(&workspace, provider.as_ref()).await;
    let next = hub.ensure_worker(&w).await.unwrap();
    let before = observed::<WorkspaceWorkerBuild>(&hub, &w);
    word.keeps::<WorkspaceLines>(w.clone()).await.result().unwrap();
    word.read::<WorkspaceLines>(w.clone(), lines(3, 1), 1_000).await.result().unwrap();
    word.said::<WorkspaceWorkerBuild>(w.clone(), OtherBuild { said: None }, 1_000).await.result().unwrap();

    assert!(hub.worker_word(&w, &first).is_none(), "had for a worker that's been replaced");
    assert_eq!(observed::<WorkspaceLines>(&hub, &w), None);
    assert_eq!(observed::<WorkspaceWorkerBuild>(&hub, &w), before);
    assert!(!hub.observation_is_kept_current::<WorkspaceLines>(&w), "kept current by a worker that's been replaced");
    let next_word = hub.worker_word(&w, &next).unwrap();
    next_word.keeps::<WorkspaceLines>(w.clone()).await.result().unwrap();
    next_word.read::<WorkspaceLines>(w.clone(), lines(3, 1), 2_000).await.result().unwrap();
    assert_eq!(observed::<WorkspaceLines>(&hub, &w), Some(Observed::Current { value: lines(3, 1) }));
    hub.stop().await;
}
