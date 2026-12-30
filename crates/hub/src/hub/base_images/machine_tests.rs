use protocol::client::ErrorCode;
use protocol::event::EventBody;
use protocol::prompt::Prompt;
use protocol::worker::{ImageScriptEnded, PrepareBaseImage, RunImageScript};

use super::Ages;
use super::tests::{add_api, built, current, remote_url};
use crate::hub::stand_in_workers::{a_chat, hub_keeping_base_images, sends, the_agent_says};
use crate::scheduling::RunCaller;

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
    let (hub, asked) = hub_keeping_base_images(dir.path(), Ages::DEFAULT);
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
    let settings = MachineSettings { image: "ls repo api".into(), size: None, ..Default::default() };
    let save = change(MachineChange::Save { settings: settings.clone() });
    hub.change_machine(save.clone()).await.unwrap();
    built(&hub, name).await;
    assert_eq!(read().machines[name], settings);
    assert_eq!(asked.requests::<PrepareBaseImage>().len(), 4);
    assert_eq!(asked.requests::<RunImageScript>(), [RunImageScript { script: "ls repo api".into() }]);
    assert_eq!(hub.change_machine(save).await.unwrap_err().code, ErrorCode::Conflict);
    assert_eq!(read().images[1].state, ImageState::Available);
    assert_ne!(current(&hub, name).unwrap(), original);
    hub.change_machine(change(MachineChange::RollBack { image: original.clone() })).await.unwrap();
    assert_eq!(current(&hub, name).unwrap(), original);
    assert_eq!(read().images[1].state, ImageState::Current);
    assert_eq!(read().machines[name], settings);
    let second = hub.workspace_create("r".into(), Some("rowan".into()), None, None).await.unwrap();
    assert!(asked.provider.instances_made().contains(&(second.instance_id, Some(original.clone()))));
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
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_keeping_base_images(dir.path(), Ages::DEFAULT);
    asked.registry.update_all_files(|files| files.setup_log = "missing tool".into());
    asked.on(|_: &RunImageScript| Some(Ok(ImageScriptEnded { code: Some(1) })));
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

/// The chat's own tests cover who may ask, and each way an answer can come.
#[tokio::test]
async fn both_tries_of_an_agents_script_change_share_one_approval_which_saves_it_once() {
    use protocol::fixtures::mcp;
    use protocol::worker::ForwardMcp;
    use serde_json::{Value, json};
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_keeping_base_images(dir.path(), Ages::DEFAULT);
    hub.store.read_repo_url(&"repo-r".into(), "/repo", Some(&remote_url())).unwrap();
    let (workspace, chat) = a_chat(&hub).await;
    let prompt = sends(&hub, &chat.id, Prompt::new("Speed up new workspaces")).await;
    the_agent_says(&hub, &asked, &chat.id, [EventBody::PromptTaken { prompt }]).await;
    let run = asked.launches(&chat.id).pop().unwrap().run;
    let from = RunCaller { observed: Some(1), link: hub.running_worker(&workspace.id).unwrap().id(), run };
    let project = || hub.store.get_project(&workspace.project_id).unwrap();
    let call = async |tool: &str, args: &Value| {
        let caller = crate::hub::ChatKey { workspace_id: workspace.id.clone(), chat_id: chat.id.clone() };
        let body = mcp::request("tools/call", &json!({ "name": tool, "arguments": args }));
        let ask = ForwardMcp {
            turn: None,
            question_run: None,
            key: "save".into(),
            headers: mcp::headers("tools/call", Some(tool)),
            body: String::from_utf8(body).unwrap(),
        };
        let answer = crate::hub::tools::answer(&hub, caller, from, ask).await;
        answer.body.unwrap()["result"].clone()
    };
    let read = call("get_project", &json!({})).await;
    let change = json!({
        "revision": read["structuredContent"]["images"][0]["revision"], "reason": "Prepare both.",
        "image": { "provider": workspace.provider, "script": "echo ready" },
    });
    let request = || call("configure_project", &change);
    let building = hub.no_image_builds(&workspace.project_id, &workspace.provider).unwrap();
    let too_soon = waiting::task::for_signal("an answer without anyone being asked", Box::pin(request())).await;
    drop(building);
    assert!(too_soon["content"][0]["text"].as_str().unwrap().contains("already building"), "{too_soon}");
    let open = || hub.store.open_approvals(&chat.id).unwrap();
    let approve = async {
        let both = || hub.settings_writes.has_waiting_retry() && open().len() == 1;
        waiting::task::wait("both tries to share the approval", both).await;
        assert!(project().machines.is_empty(), "saved before it was approved");
        let [approval] = &open()[..] else { panic!("one approval for both") };
        hub.scheduler(&chat.id)
            .await
            .unwrap()
            .decide(approval.clone(), protocol::fixtures::allow_once())
            .await
            .unwrap();
    };

    let (result, again, ()): (Value, Value, ()) = tokio::join!(request(), request(), approve);

    assert_eq!(result["isError"], false, "{result}");
    assert_eq!(result, again);
    assert_eq!(project().machines[&workspace.provider].image, "echo ready");
    built(&hub, &workspace.provider).await;
    let later = request().await;
    assert_eq!(later["structuredContent"]["images"][0]["script"], "echo ready", "{later}");
    assert_eq!(open(), []);
    assert_eq!(asked.requests::<RunImageScript>(), [RunImageScript { script: "echo ready".into() }]);
}

#[tokio::test]
async fn an_approved_script_replaces_only_the_one_it_was_based_on_and_leaves_the_size_alone() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_keeping_base_images(dir.path(), Ages::DEFAULT);
    hub.store.read_repo_url(&"repo-r".into(), "/repo", Some(&remote_url())).unwrap();
    let work = hub.workspace_create("r".into(), Some("birch".into()), None, None).await.unwrap();
    let size = protocol::provider::Size { cpus: 6, memory_mib: 10240 };
    let settings = protocol::model::MachineSettings { size: Some(size), ..Default::default() };
    hub.change_machine(protocol::client::machines::ChangeMachine {
        project: work.project_id.clone(),
        provider: work.provider.clone(),
        expected: hub.store.get_project(&work.project_id).unwrap().rev,
        change: protocol::client::machines::MachineChange::Save { settings: settings.clone() },
    })
    .await
    .unwrap();
    let save = |before: &str, after: &str| {
        let scripts = (before.to_owned(), after.to_owned());
        hub.save_approved_image_script(work.project_id.clone(), work.provider.clone(), scripts)
    };

    let stale = save("echo other", "echo ready").await.unwrap();
    let left = hub.machine_settings(&work.project_id, &work.provider).await.unwrap();
    let saved = save("", "echo ready").await.unwrap();
    built(&hub, &work.provider).await;

    assert_eq!((stale, saved), (false, true));
    assert_eq!(left, settings);
    let image = "echo ready".to_owned();
    let now = hub.machine_settings(&work.project_id, &work.provider).await.unwrap();
    assert_eq!(now, protocol::model::MachineSettings { image: image.clone(), ..settings });
    assert_eq!(asked.requests::<RunImageScript>(), [RunImageScript { script: image }]);
}

#[tokio::test]
async fn deleting_an_image_checks_ownership_preserves_history_and_leaves_the_workspace_alone() {
    use protocol::client::machines::{ChangeMachine, MachineChange};
    use protocol::model::ImageState;
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_keeping_base_images(dir.path(), Ages::DEFAULT);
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
    assert_eq!(asked.provider.instances_destroyed(), 0);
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
    assert_eq!(asked.provider.instances_destroyed(), 2);
    assert!(hub.store.recorded_instance(&work.instance_id).unwrap().is_some());
}

#[tokio::test]
async fn changing_the_workspace_size_keeps_the_image_and_sizes_only_the_next_copy() {
    use protocol::client::machines::{ChangeMachine, MachineChange};
    use protocol::model::MachineSettings;
    use protocol::provider::Size;
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_keeping_base_images(dir.path(), Ages::DEFAULT);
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
    assert_eq!(asked.provider.base_images_made(), std::slice::from_ref(&image));
    assert_eq!(asked.provider.sizes(), [None, None, Some(size)]);
    assert_eq!(asked.provider.instances_made().last(), Some(&(second.instance_id, Some(image))));
}
