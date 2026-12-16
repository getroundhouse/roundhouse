use protocol::client::ErrorCode;
use protocol::worker::{WorkerRequest, WorkerResponse};

use super::Ages;
use super::tests::{add_api, built, current, prepared, remote_url};
use crate::hub::stand_in_workers::{TIMEOUT, hub_keeping_base_images};

#[tokio::test]
async fn a_project_cannot_prefer_a_provider_dedicated_to_another_project() {
    use protocol::client::machines::{ChangeMachine, MachineChange};
    let dir = tempfile::tempdir().unwrap();
    let hub = crate::hub::tests::hub_in(dir.path());
    let file = r#"{
        "providers": [{"name": "private", "provider": "microsandbox"}],
        "settings": {"private": {"project": "other"}}
    }"#;
    *hub.providers.write() = std::sync::Arc::new(crate::provider_set::tests::loaded(dir.path(), Some(file.into())));
    let project = hub.store.get_project(&"r".into()).unwrap();
    let change = ChangeMachine {
        project: project.id,
        provider: "private".into(),
        expected: project.rev,
        change: MachineChange::Prefer { enabled: true },
    };
    assert_eq!(hub.change_machine(change).await.unwrap_err().code, ErrorCode::InvalidRequest);
}

#[tokio::test]
async fn a_changed_script_builds_once_for_all_repos_and_a_rollback_keeps_the_script() {
    use protocol::client::machines::{ChangeMachine, MachineChange};
    use protocol::model::{ImageState, MachineSettings};
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_keeping_base_images(dir.path(), Ages::DEFAULT, |_| None);
    hub.store.read_repo_url(&"repo-r".into(), "/repo", Some(&remote_url())).unwrap();
    add_api(&hub, true);
    let first = hub.workspace_create("r".into(), Some("birch".into()), None, None).await.unwrap();
    let name = &first.provider;
    let read = || hub.store.get_project(&first.project_id).unwrap();
    let change = |change| ChangeMachine {
        project: first.project_id.clone(),
        provider: name.clone(),
        expected: read().rev,
        change,
    };
    let original = current(&hub, name).unwrap();
    assert_eq!(read().images[0].state, ImageState::Current);
    let settings = MachineSettings {
        image: "ls repo api".into(),
        setup: "echo ready".into(),
        archive: "echo done".into(),
        size: None,
        ..Default::default()
    };
    let save = change(MachineChange::Save { settings: settings.clone() });
    hub.change_machine(save.clone()).await.unwrap();
    built(&hub, name).await;
    assert_eq!(read().machines[name], settings);
    assert_eq!(asked.requests(prepared).len(), 4);
    assert_eq!(
        asked.requests(|r| if let WorkerRequest::RunImageScript(s) = r { Some(s.script.clone()) } else { None }),
        ["ls repo api"]
    );
    assert_eq!(hub.change_machine(save).await.unwrap_err().code, ErrorCode::Conflict);
    assert_eq!(read().images[1].state, ImageState::Available);
    assert_ne!(current(&hub, name).unwrap(), original);
    hub.change_machine(change(MachineChange::RollBack { image: original.clone() })).await.unwrap();
    assert_eq!(current(&hub, name).unwrap(), original);
    assert_eq!(read().images[1].state, ImageState::Current);
    assert_eq!(read().machines[name], settings);
    let second = hub.workspace_create("r".into(), Some("rowan".into()), None, None).await.unwrap();
    assert!(asked.instances_made().contains(&(second.instance_id, Some(original.clone()))));
    hub.change_machine(change(MachineChange::Rebuild)).await.unwrap();
    built(&hub, name).await;
    assert_eq!(read().images[2].state, ImageState::Removed);
    assert_eq!(read().images[2].commits.len(), 2);
    assert_eq!(
        hub.change_machine(change(MachineChange::RollBack { image: original })).await.unwrap_err().code,
        ErrorCode::Conflict
    );
}

#[tokio::test]
async fn failed_script_output_stays_after_cleanup_and_the_previous_image_is_still_current() {
    use protocol::client::machines::{ChangeMachine, MachineChange};
    use protocol::model::{ImageState, MachineSettings};
    use protocol::worker::{SetupDone, SetupLogReply};
    let dir = tempfile::tempdir().unwrap();
    let (hub, _) = hub_keeping_base_images(dir.path(), Ages::DEFAULT, |r| {
        if let WorkerRequest::RunImageScript(_) = r {
            return Some(Ok(WorkerResponse::SetupDone(SetupDone { code: Some(1) })));
        }
        let WorkerRequest::SetupLog(_) = r else { return None };
        Some(Ok(WorkerResponse::SetupLog(SetupLogReply { text: "missing tool".into() })))
    });
    hub.store.read_repo_url(&"repo-r".into(), "/repo", Some(&remote_url())).unwrap();
    let first = hub.workspace_create("r".into(), Some("birch".into()), None, None).await.unwrap();
    let read = || hub.store.get_project(&first.project_id).unwrap();
    let name = &first.provider;
    let original = current(&hub, name).unwrap();
    let settings = MachineSettings { image: "exit 1".into(), ..Default::default() };
    hub.change_machine(ChangeMachine {
        project: first.project_id.clone(),
        provider: name.clone(),
        expected: read().rev,
        change: MachineChange::Save { settings },
    })
    .await
    .unwrap();
    built(&hub, name).await;
    assert_eq!(current(&hub, name).unwrap(), original);
    let failed = &read().images[0];
    assert_eq!(failed.state, ImageState::Failed);
    assert!(hub.store.image_log(&first.project_id, &failed.id).unwrap().contains("missing tool"));
    assert!(hub.store.image_log(&"other".into(), &failed.id).is_err());
}

async fn pending_change(hub: &crate::hub::Hub) -> protocol::model::ApprovalId {
    tokio::time::timeout(TIMEOUT, async {
        loop {
            let session = hub.session_get("s".into()).await.unwrap();
            if let Some(open) = session.open_approvals.first() {
                assert_eq!(session.open_approvals.len(), 1);
                break open.approval_id.clone();
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap()
}

#[tokio::test]
async fn a_project_tool_change_waits_for_one_personal_approval_and_cannot_be_replayed() {
    use protocol::capability::approvals::{Decision, Remember};
    use protocol::event::{AgentRunState, EventBody};
    use protocol::fixtures::mcp;
    use protocol::model::{ProviderName, RunId};
    use protocol::worker::{AskReply, ForwardMcp, WorkerAsk};
    use serde_json::json;

    use crate::hub::tests::{carried_on, taking_worker};
    use crate::session::Origin;
    let dir = tempfile::tempdir().unwrap();
    let (hub, _) = hub_keeping_base_images(dir.path(), Ages::DEFAULT, |_| None);
    hub.store.read_repo_url(&"repo-r".into(), "/repo", Some(&remote_url())).unwrap();
    let (link, sent) = taking_worker(&hub);
    let live = carried_on(&hub, &link, RunId::new(1));
    live.record(Origin::Hub, EventBody::AgentState { state: AgentRunState::Running }, None).await.unwrap();
    let project = || hub.store.get_project(&"r".into()).unwrap();
    let forward = async |key: &str, name: &str, args, legacy| {
        let params = json!({"name":name, "arguments":args});
        let (headers, bytes) = if legacy {
            (mcp::said(), mcp::body("tools/call", &params))
        } else {
            (mcp::headers("tools/call", Some(name)), mcp::request("tools/call", &params))
        };
        let ask = ForwardMcp { question_run: None, key: key.into(), headers, body: String::from_utf8(bytes).unwrap() };
        let answer = hub.answer_ask(&"w".into(), &link, "s".into(), WorkerAsk::ForwardMcp(ask)).await.unwrap();
        let AskReply::Mcp(reply) = answer else { panic!("expected MCP") };
        reply.body.unwrap()["result"].clone()
    };
    let read = forward("read", "get_project", json!({}), false).await;
    let image = &read["structuredContent"]["images"][0];
    assert_eq!(image["provider"], "local");
    let change =
        json!({"provider":"local","revision":image["revision"],"script":"echo ready","reason":"Prepare both repos."});
    let request = |key, legacy| forward(key, "update_project", change.clone(), legacy);
    let deny = async {
        let id = pending_change(&hub).await;
        hub.session_decide("s".into(), id, protocol::fixtures::deny(None)).await.unwrap();
    };
    let (denied, ()) = tokio::join!(request("first", true), deny);
    assert_eq!(denied["isError"], true);
    assert!(project().machines.is_empty());
    let decide = async {
        let approval = pending_change(&hub).await;
        let always = Decision::Allow { remember: Remember::Conversation };
        assert!(hub.session_decide("s".into(), approval.clone(), always).await.is_err());
        waiting::task::until(TIMEOUT, "both saves to share the approval", || hub.worker_attempts.has_waiting_retry())
            .await;
        let allow = protocol::fixtures::allow_once();
        hub.session_decide("s".into(), approval.clone(), allow.clone()).await.unwrap();
        assert!(hub.session_decide("s".into(), approval, allow).await.is_err());
    };
    let (result, again, ()) = tokio::join!(request("save", false), request("save", false), decide);
    assert_eq!(result["isError"], false, "{result}");
    assert_eq!(result, again);
    let provider = ProviderName::from("local");
    assert_eq!(project().machines[&provider].image, "echo ready");
    assert!(!sent.lock().iter().any(|message| message.contains("decide")));
    built(&hub, &provider).await;
    assert_eq!(request("save", false).await["isError"], true);
}

#[tokio::test]
async fn deleting_an_image_checks_ownership_preserves_history_and_leaves_the_workspace_alone() {
    use protocol::client::machines::{ChangeMachine, MachineChange};
    use protocol::model::ImageState;
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_keeping_base_images(dir.path(), Ages::DEFAULT, |_| None);
    hub.store.read_repo_url(&"repo-r".into(), "/repo", Some(&remote_url())).unwrap();
    let work = hub.workspace_create("r".into(), Some("birch".into()), None, None).await.unwrap();
    let read = || hub.store.get_project(&work.project_id).unwrap();
    let request = |change| ChangeMachine {
        project: work.project_id.clone(),
        provider: work.provider.clone(),
        expected: read().rev,
        change,
    };
    let first = read().images[0].clone();
    let delete = |image| request(MachineChange::DeleteImage { image });
    let stale = delete(first.id.clone());
    let wrong = delete(work.instance_id.clone());
    assert_eq!(hub.change_machine(wrong).await.unwrap_err().code, ErrorCode::Conflict);
    hub.change_machine(request(MachineChange::Rebuild)).await.unwrap();
    built(&hub, &work.provider).await;
    assert_eq!(hub.change_machine(stale).await.unwrap_err().code, ErrorCode::Conflict);
    assert_eq!(asked.instances_destroyed(), 0);
    let second = read().images[0].clone();
    hub.change_machine(delete(second.id.clone())).await.unwrap();
    assert_eq!(current(&hub, &work.provider), Some(first.id.clone()));
    let removed = &read().images[0];
    assert_eq!(removed.state, ImageState::Removed);
    assert_eq!(removed.commits, second.commits);
    assert_eq!(removed.allocated_bytes, Some(1536 * 1024 * 1024));
    assert_eq!(hub.change_machine(delete(second.id)).await.unwrap_err().code, ErrorCode::Conflict);
    hub.change_machine(delete(first.id)).await.unwrap();
    assert_eq!(current(&hub, &work.provider), None);
    assert_eq!(asked.instances_destroyed(), 2);
    assert!(hub.store.recorded_instance(&work.instance_id).unwrap().is_some());
}

#[tokio::test]
async fn changing_the_workspace_size_keeps_the_image_and_sizes_only_the_next_copy() {
    use protocol::client::machines::{ChangeMachine, MachineChange};
    use protocol::model::MachineSettings;
    use protocol::provider::Size;
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_keeping_base_images(dir.path(), Ages::DEFAULT, |_| None);
    hub.store.read_repo_url(&"repo-r".into(), "/repo", Some(&remote_url())).unwrap();
    let first = hub.workspace_create("r".into(), Some("birch".into()), None, None).await.unwrap();
    let image = current(&hub, &first.provider).unwrap();
    let size = Size { cpus: 6, memory_mib: 10240 };
    hub.change_machine(ChangeMachine {
        project: first.project_id.clone(),
        provider: first.provider.clone(),
        expected: hub.store.get_project(&first.project_id).unwrap().rev,
        change: MachineChange::Save { settings: MachineSettings { size: Some(size), ..Default::default() } },
    })
    .await
    .unwrap();
    let second = hub.workspace_create("r".into(), Some("rowan".into()), None, None).await.unwrap();
    assert_eq!(asked.base_images_made(), std::slice::from_ref(&image));
    assert_eq!(asked.sizes(), [None, None, Some(size)]);
    assert_eq!(asked.instances_made().last(), Some(&(second.instance_id, Some(image))));
}
