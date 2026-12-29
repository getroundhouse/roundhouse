//! The hub's own tests, in its `hub/titles`, have where each title comes from, and when it stays.

#![cfg(test)]

use client_core::Connection;
use client_endpoint::{ClientEndpoint, Offer, Selected};
use protocol::attachment::{Attachment, MediaType};
use protocol::client::projects::{ProjectsClient, Rename, RenameOutcome};
use protocol::client::sessions::SessionRename;
use protocol::client::titles::{self, ChatsClient};
use protocol::client::v7::ClientToHub;
use protocol::client::workspaces::{WorkspaceRename, WorkspacesClient};
use protocol::model::{AttachmentId, Session, TitleSource};
use protocol::prompt::Prompt;
use rrpc::Error;
use rrpc_runtime::{Channel, Limits};

use crate::support::{
    CloseBeforeReply, TIMEOUT, TestDaemon, is_alive, patient_with_workers, wait_for_setup, wait_until, workspace,
};

fn prompt_for_a_held_title(
    daemon: &TestDaemon,
    client: &Connection,
    chat: &Session,
    title: &str,
) -> std::path::PathBuf {
    let state = ready_to_title(daemon, title);
    std::fs::write(state.join("title-held"), "").unwrap();
    client.session_prompt(&chat.id, "say:fix the login\nit loops", None).unwrap();
    wait_until("the call for a title", || state.join("title-pids").exists());
    state
}

/// An image is enough of a PNG for anything that only looks at how it starts, which is all the hub and the fake agent
/// do.
fn add(client: &Connection, chat: &Session, name: &str, media_type: MediaType) -> Attachment {
    let data = if media_type == MediaType::Png {
        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        png.resize(300, 7);
        png
    } else {
        b"error at line 42".to_vec()
    };
    let id = AttachmentId::from(name.replace('.', "-"));
    client.attachment_add(&chat.id, &id, name, media_type, data).unwrap()
}

fn ready_to_title(daemon: &TestDaemon, title: &str) -> std::path::PathBuf {
    let state = daemon.agent_state();
    std::fs::create_dir_all(&state).unwrap();
    let reply = serde_json::json!({"chat": title, "goal": title, "focus": null, "transition": "same"});
    std::fs::write(state.join("title"), reply.to_string()).unwrap();
    state
}

/// A prompt such as "how do we fix this?" can be about a screenshot, so the model is given its images, and only them.
#[test]
fn a_prompts_images_go_with_it_for_its_title() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let (made, chat) = daemon.workspace(&client);
    let state = ready_to_title(&daemon, "Fix the queue error");
    let carried =
        vec![add(&client, &chat, "shot.png", MediaType::Png).id, add(&client, &chat, "build.log", MediaType::Text).id];

    client.session_prompt_with(&chat.id, None, Prompt::carrying("say:how do we fix this?", carried)).unwrap();

    wait_until("the chat's generated title", || {
        test_hub::listed_session(&client, &chat.id).title_source == TitleSource::Generated
    });
    assert_eq!(workspace(&client, &made.id).title.as_deref(), Some("Fix the queue error"));
    let images = std::fs::read_to_string(state.join("title-images")).unwrap();
    assert_eq!(images, "attached: image/png 300 bytes", "the image, and not the log");
    let context: serde_json::Value =
        serde_json::from_slice(&std::fs::read(state.join("title-prompt")).unwrap()).unwrap();
    assert_eq!(context["first_prompt"], "say:how do we fix this?");
}

/// A call stuck on a title would otherwise keep the worker running.
#[test]
fn archiving_stops_a_title_call_under_way_and_what_it_started() {
    let daemon = TestDaemon::start_with(vec![patient_with_workers().env()]);
    let client = daemon.client();
    let (made, chat) = daemon.workspace(&client);
    let state = prompt_for_a_held_title(&daemon, &client, &chat, "Fix the login redirect");
    let pids: Vec<u32> =
        std::fs::read_to_string(state.join("title-pids")).unwrap().split(' ').map(|pid| pid.parse().unwrap()).collect();

    let (paths, id, runtime, (archived, archiving)) =
        (daemon.paths(), made.id.clone(), daemon.runtime().clone(), std::sync::mpsc::channel());
    std::thread::spawn(move || {
        let answer = local_hub::connect_local(&runtime, &paths, "test").unwrap().workspace_archive(&id, true);
        archived.send(answer.map(drop).map_err(|e| e.to_string()))
    });

    // Long before the hub would end a worker that a call kept running, which it gives ten minutes here.
    archiving.recv_timeout(TIMEOUT).expect("the archive to be answered").unwrap();
    for pid in pids {
        wait_until("the call to stop", || !is_alive(pid));
    }
    assert_eq!(workspace(&client, &made.id).title_source, TitleSource::FirstLine, "and its title stays");
}

#[tokio::test(flavor = "multi_thread")]
async fn renames_that_disconnect_do_not_overwrite_later_edits_on_restart() {
    let mut daemon = TestDaemon::start();
    let client = daemon.client();
    let (made, session) = daemon.workspace(&client);
    wait_for_setup(&client, &made.id);
    let address = daemon.paths().data_dir.join(protocol::paths::LOOPBACK_WORKER_ADDRESS_FILE);
    let endpoint = ClientEndpoint::bind(&local_hub::paired_key().unwrap()).await.unwrap();
    let (Selected::Application { connection, .. }, _) =
        endpoint.negotiate(&address, Offer::Application).await.unwrap().into_parts()
    else {
        panic!("expected Client 7")
    };
    let (heard, mut held) = tokio::sync::mpsc::channel(3);
    let channel = Channel::new(CloseBeforeReply(connection, heard), Limits::default());
    let mut rpc = rrpc_runtime::Session::new(ClientToHub::spec());
    rpc.authenticated(&channel).unwrap();
    let closing = rpc.client();
    let chats = ChatsClient::new(closing.clone());
    let workspaces = WorkspacesClient::new(closing.clone());
    let projects = ProjectsClient::new(closing);
    let chat = SessionRename { id: session.id.clone(), title: " Alpha\n one ".into() };
    let title = WorkspaceRename { id: made.id.clone(), title: "  Alpha\t two".into() };
    let project = |name: &str| Rename { project: made.project_id.clone(), name: name.into() };

    let first_project = project(" Alpha three ");
    let pending = tokio::spawn(async move {
        tokio::join!(chats.rename(chat), workspaces.rename(title), projects.rename(first_project))
    });
    let replies = tokio::time::timeout(TIMEOUT, async {
        [held.recv().await.unwrap(), held.recv().await.unwrap(), held.recv().await.unwrap()]
    })
    .await
    .unwrap();

    assert_eq!(test_hub::listed_session(&client, &session.id).title.as_deref(), Some("Alpha one"));
    assert_eq!(workspace(&client, &made.id).title.as_deref(), Some("Alpha two"));
    assert_eq!(client.records().unwrap().projects[0].name, "Alpha three");
    assert_eq!(client.send(test_hub::rename_chat(&session.id, "Beta one")).wait(), Ok(titles::RenameOutcome::Renamed));
    assert_eq!(
        client.send(test_hub::rename_workspace(&made.id, "Beta two")).wait(),
        Ok(titles::RenameOutcome::Renamed)
    );
    assert_eq!(client.send(|api: ProjectsClient| api.rename(project("Beta three"))).wait(), Ok(RenameOutcome::Renamed));
    for reply in replies {
        reply.send(()).unwrap();
    }
    assert_eq!(pending.await.unwrap(), (Err(Error::Disconnected), Err(Error::Disconnected), Err(Error::Disconnected)));
    assert!(held.is_empty());
    daemon.restart_hub();

    let fresh = daemon.client();
    let current = workspace(&fresh, &made.id);
    assert_eq!((current.name, current.branch), (made.name, made.branch));
    assert_eq!(current.title.as_deref(), Some("Beta two"));
    assert_eq!(test_hub::listed_session(&fresh, &session.id).title.as_deref(), Some("Beta one"));
    assert_eq!(fresh.records().unwrap().projects[0].name, "Beta three");
}
