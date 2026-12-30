use std::sync::Arc;

use parking_lot::Mutex;
use protocol::client::new_workspace::NewWorkspaceCreate;
use protocol::client::{ApiError, ErrorCode, HubNotice};
use protocol::event::TurnOutcome;
use protocol::fixtures::turn_ended;
use protocol::model::{
    AgentKind, InstanceId, NewWorkspaceDraftToKeep, RepoUrl, Workspace, WorkspaceId, WorkspaceStatus,
};
use protocol::provider::{ClonePersistence, WorkerEnvironment, WorkerFilesystem, WorkerMachines};
use protocol::worker::PrepareWorkspace;
use protocol::worker::setup::SetupWorkspace;

use super::tests::{creation, in_the_dialog, in_the_repo, kept_in_the_dialog, prompts};
use crate::hub::Hub;
use crate::hub::stand_in_workers::{Asked, hub_with_environment, hub_with_stand_in_workers, the_agent_says};
use crate::hub::tests::described;

const CHOSEN: &str = "8f14e45f-ceea-4e7a-9d2b-6c1f0a3b5d70";
const OTHER: &str = "c9f0f895-fb98-4b91-a1f3-2d7e6b8c4a15";

fn for_claude() -> NewWorkspaceDraftToKeep {
    NewWorkspaceDraftToKeep { agent: Some(AgentKind::Claude), ..in_the_repo(&[]) }
}

fn choosing(id: &str, made_of: NewWorkspaceDraftToKeep, request: &str) -> NewWorkspaceCreate {
    NewWorkspaceCreate { workspace_id: id.into(), ..creation(made_of, request) }
}

/// Each workspace has a separate machine, which goes as it's archived.
fn hub_with_a_machine_each(dir: &std::path::Path) -> (Arc<Hub>, Arc<Asked>) {
    let environment = WorkerEnvironment {
        filesystem: WorkerFilesystem::Separate,
        clones: ClonePersistence::Ephemeral,
        machines: WorkerMachines::PerWorkspace,
    };
    let (hub, asked) = hub_with_environment(dir, environment, vec![described()]);
    let address = RepoUrl::try_from("https://example.invalid/org/repo.git".to_owned()).unwrap();
    hub.store.read_repo_url(&"repo-r".into(), "/repo", Some(&address)).unwrap();
    (hub, asked)
}

#[tokio::test]
async fn every_record_of_a_workspace_has_the_id_chosen_for_it_and_its_instance_has_another() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let request = choosing(CHOSEN, kept_in_the_dialog(&hub).await, "make it");
    let mut feed = hub.subscribe_feed();

    let made = hub.new_workspace_create("desktop".into(), request.clone()).await.unwrap();

    let told: Vec<Workspace> = std::iter::from_fn(|| feed.try_recv().ok().map(Arc::unwrap_or_clone))
        .filter_map(|notice| if let HubNotice::Workspace(it) = notice { Some(it) } else { None })
        .collect();
    assert_eq!(told[0].status, WorkspaceStatus::Creating);
    assert!(told.iter().all(|it| it.id.as_str() == CHOSEN), "{told:?}");
    assert_eq!(
        (made.workspace.id.as_str(), hub.store.chat(&made.first_chat).unwrap().workspace_id.as_str()),
        (CHOSEN, CHOSEN)
    );
    let instance = &made.workspace.instance_id;
    assert_ne!(instance.as_str(), CHOSEN);
    assert!(told.iter().all(|it| it.instance_id == *instance), "{told:?}");
    assert_eq!(asked.registry.worker(instance).asked::<PrepareWorkspace>().len(), 1);

    let again = hub.new_workspace_create("desktop".into(), request).await.unwrap();
    assert_eq!((&again.workspace.id, &again.first_chat), (&made.workspace.id, &made.first_chat));
    assert_eq!(prompts(&hub, &made.first_chat).len(), 1);
    assert_eq!(asked.requests::<PrepareWorkspace>().len(), 1);
}

#[tokio::test]
async fn another_request_for_a_workspaces_id_is_refused_and_changes_nothing() {
    for archived in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let (hub, asked) = hub_with_stand_in_workers(dir.path());
        let made = hub.new_workspace_create("desktop".into(), choosing(CHOSEN, for_claude(), "first")).await.unwrap();
        hub.setups_finished().await;
        // Its own agent changes the chat's record until its turn ends.
        the_agent_says(&hub, &asked, &made.first_chat, [turn_ended(TurnOutcome::Success)]).await;
        if archived {
            hub.workspace_archive(made.workspace.id.clone(), true).await.unwrap();
        }
        let typed = kept_in_the_dialog(&hub).await;
        let before = (hub.workspace_list(true).await.unwrap(), hub.store.chats(&CHOSEN.into()).unwrap());

        let another = hub.new_workspace_create("desktop".into(), choosing(CHOSEN, typed.clone(), "second")).await;
        let renamed = hub.new_workspace_create("desktop".into(), choosing(OTHER, for_claude(), "first")).await;

        assert_eq!(another.unwrap_err().code, ErrorCode::Conflict, "archived: {archived}");
        assert_eq!(renamed.unwrap_err().code, ErrorCode::Conflict, "the same request under another ID");
        assert_eq!((hub.workspace_list(true).await.unwrap(), hub.store.chats(&CHOSEN.into()).unwrap()), before);
        assert_eq!(prompts(&hub, &made.first_chat).len(), 1);
        assert_eq!(in_the_dialog(&hub).await.text, typed.text);
        assert_eq!(asked.requests::<PrepareWorkspace>().len(), 1);
    }
}

#[tokio::test]
async fn of_two_requests_at_once_for_one_id_only_one_makes_a_workspace() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());

    let (first, second) = tokio::join!(
        hub.new_workspace_create("desktop".into(), choosing(CHOSEN, for_claude(), "first")),
        hub.new_workspace_create("desktop".into(), choosing(CHOSEN, for_claude(), "second")),
    );

    let (made, refused) = if first.is_ok() { (first, second) } else { (second, first) };
    let made = made.unwrap();
    assert_eq!(refused.unwrap_err().code, ErrorCode::Conflict);
    assert_eq!(hub.workspace(&made.workspace.id).await.unwrap().status, WorkspaceStatus::Ready);
    assert_eq!(prompts(&hub, &made.first_chat).len(), 1);
    assert_eq!(asked.requests::<PrepareWorkspace>().len(), 1);
}

/// It names files, so it can be only what the hub would have written itself.
#[tokio::test]
async fn an_id_that_isnt_a_uuid_as_the_hub_writes_one_is_refused_before_anything_is_made() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, _asked) = hub_with_stand_in_workers(dir.path());
    let before = hub.workspace_list(true).await.unwrap();

    for id in ["", "birch", "../../birch", &CHOSEN.to_uppercase(), &CHOSEN.replace('-', ""), &format!("{{{CHOSEN}}}")] {
        let refused = hub.new_workspace_create("desktop".into(), choosing(id, for_claude(), "make it")).await;

        assert_eq!(refused.map_err(|e| e.code).err(), Some(ErrorCode::InvalidRequest), "{id:?}");
    }
    assert_eq!(hub.workspace_list(true).await.unwrap(), before);
}

#[tokio::test]
async fn a_failed_creation_removes_its_own_machine_and_the_same_request_can_be_sent_again() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_a_machine_each(dir.path());
    let removed: Arc<Mutex<Vec<InstanceId>>> = Arc::default();
    let removing = removed.clone();
    asked.provider.on_destroy(move |id| removing.lock().push(id.clone()));
    asked.on(|_: &PrepareWorkspace| Some(Err(ApiError::new(ErrorCode::Worker, "the repository has gone"))));
    let request = choosing(CHOSEN, for_claude(), "make it");

    let refused = hub.new_workspace_create("desktop".into(), request.clone()).await;

    assert_eq!(refused.unwrap_err().code, ErrorCode::Worker);
    assert_eq!(hub.workspace(&CHOSEN.into()).await.unwrap_err().code, ErrorCode::NotFound);
    let [(failed, _)] = asked.provider.instances_made().try_into().unwrap();
    assert_ne!(failed.as_str(), CHOSEN);
    assert_eq!(removed.lock().as_slice(), std::slice::from_ref(&failed));
    assert!(hub.store.recorded_instance(&failed).unwrap().is_none());

    asked.on(|_: &PrepareWorkspace| None);
    let made = hub.new_workspace_create("desktop".into(), request).await.unwrap();

    assert_eq!((made.workspace.id.as_str(), made.workspace.status), (CHOSEN, WorkspaceStatus::Ready));
    assert_ne!(made.workspace.instance_id, failed);
    assert_eq!(prompts(&hub, &made.first_chat).len(), 1);
}

#[tokio::test]
async fn a_workspaces_agent_setup_archive_and_restore_use_the_machine_made_for_it() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_a_machine_each(dir.path());
    let made = hub.new_workspace_create("desktop".into(), choosing(CHOSEN, for_claude(), "make it")).await.unwrap();
    let (id, instance) = (WorkspaceId::from(CHOSEN), made.workspace.instance_id);
    waiting::task::wait("its agent to start", || asked.launches(&made.first_chat).len() == 1).await;
    hub.setups_finished().await;

    let archived = hub.workspace_archive(id.clone(), true).await.unwrap();
    let restored = hub.workspace_restore(id.clone()).await.unwrap();
    hub.setups_finished().await;

    assert_eq!((archived.status, restored.status), (WorkspaceStatus::Archived, WorkspaceStatus::Ready));
    assert_eq!((&restored.id, &restored.instance_id), (&id, &instance));
    let machines: Vec<_> = asked.provider.instances_made().into_iter().map(|(made, _)| made).collect();
    assert_eq!(machines, [instance.clone(), instance.clone()], "made again to restore it");
    assert_eq!(asked.provider.instances_destroyed(), 1);
    let its_worker = asked.registry.worker(&instance);
    assert_eq!(its_worker.asked::<SetupWorkspace>().len(), 2);
    assert_eq!(its_worker.unpacked().len(), 1, "its branches came back there");
}

#[tokio::test]
async fn image_setup_keeps_its_hub_chosen_workspace_on_replay_and_leaves_the_dialog_alone() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    asked.offer_second(&hub);
    let address = RepoUrl::try_from("https://example.invalid/org/repo.git".to_owned()).unwrap();
    hub.store.read_repo_url(&"repo-r".into(), "/repo", Some(&address)).unwrap();
    let draft = kept_in_the_dialog(&hub).await;
    let request = protocol::client::machines::StartImageSetup {
        project: "r".into(),
        provider: "second".into(),
        client_request_id: "set up".into(),
    };

    let made = hub.start_image_setup(request.clone()).await.unwrap();
    let again = hub.start_image_setup(request).await.unwrap();

    assert_eq!(made.workspace.provider.as_str(), "second");
    assert_ne!(made.workspace.id.as_str(), made.workspace.instance_id.as_str());
    assert_eq!((again.workspace.id, again.first_chat), (made.workspace.id, made.first_chat.clone()));
    assert_eq!(prompts(&hub, &made.first_chat).len(), 1);
    assert_eq!(asked.requests::<PrepareWorkspace>().len(), 1);
    assert_eq!(hub.store.scheduled_prompt(&made.first_chat, &"set up".into()).unwrap().device, None);
    assert_eq!(in_the_dialog(&hub).await.text, draft.text);
}
