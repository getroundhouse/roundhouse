//! The hub's own tests, in its `hub/new_workspace`, have what it does with each thing a dialog can say.

#![cfg(test)]

use client_core::{ClientError, Connection, FileToSend};
use protocol::attachment::{Attachment, MediaType};
use protocol::capability::settings::Effort;
use protocol::client::ErrorCode;
use protocol::event::EventBody;
use protocol::model::{ChatId, ModelName, NewWorkspaceDraftToKeep};
use protocol::prompt::Prompt;

use crate::support::{TestDaemon, wait_until};

fn kept_in_the_dialog(daemon: &TestDaemon, client: &Connection) -> NewWorkspaceDraftToKeep {
    let repo = test_hub::add_checkout(client, &daemon.repo());
    let notes = FileToSend::checked("notes.txt", MediaType::Text, b"one\n".to_vec()).unwrap();
    client.new_workspace_draft_file_add(&notes.attachment.id, "notes.txt", MediaType::Text, notes.data).unwrap();
    let draft = NewWorkspaceDraftToKeep {
        repository_id: None,
        agent: None,
        level_id: None,
        speed: None,
        project_id: Some(repo.id),
        text: "fix the login".to_string(),
        files: vec![notes.attachment.id],
        model: Some(ModelName::named("sonnet")),
        effort: Some(Effort::Low),
        mode: Some(protocol::fixtures::plan_mode()),
        provider: None,
    };
    client.new_workspace_draft_keep(&draft).unwrap();
    draft
}

fn prompts(daemon: &TestDaemon, chat: &ChatId) -> Vec<Prompt<Attachment>> {
    let events = daemon.events(chat);
    let prompts = events.into_iter().filter_map(|event| match event.body {
        EventBody::UserPrompt { prompt, .. } => Some(prompt),
        _ => None,
    });
    prompts.collect()
}

#[test]
fn a_workspace_made_from_the_dialog_has_what_it_said_and_the_dialog_is_emptied() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let made_of = kept_in_the_dialog(&daemon, &client);

    let made = test_hub::create_from_draft(&client, made_of.clone()).unwrap();

    assert_eq!(made.unsent, None);
    let chat = test_hub::listed_chat(&client, &made.first_chat);
    assert_eq!(chat.workspace_id, made.workspace.id);
    assert_eq!(
        (&chat.agent.selection.model, chat.agent.selection.effort.clone(), chat.agent.mode),
        (&ModelName::named("sonnet"), Effort::Low, protocol::fixtures::plan_mode())
    );
    wait_until("the prompt", || !prompts(&daemon, &chat.id).is_empty());
    let [Prompt { text, files, .. }] = prompts(&daemon, &chat.id).try_into().unwrap();
    assert_eq!(text, "fix the login");
    assert_eq!(
        files.iter().map(|file| (&file.id, file.name.as_str())).collect::<Vec<_>>(),
        [(&made_of.files[0], "notes.txt")]
    );
    let kept = client.records().unwrap().new_workspace_draft.unwrap();
    assert_eq!((kept.text.as_str(), kept.files.as_slice(), kept.mode), ("", [].as_slice(), None));
    assert_eq!(
        (kept.project_id, kept.model, kept.effort),
        (made_of.project_id, None, None),
        "the next workspace starts from the current preferences"
    );
    assert!(client.new_workspace_draft_file_read(&made_of.files[0]).is_err(), "the dialog's copy is let go of");
}

#[test]
fn a_workspace_whose_projects_folder_has_gone_isnt_made_and_the_dialog_keeps_what_it_said() {
    let daemon = TestDaemon::start();
    let client = daemon.client();
    let made_of = kept_in_the_dialog(&daemon, &client);
    std::fs::remove_dir_all(daemon.repo()).unwrap();

    let refused = test_hub::create_from_draft(&client, made_of.clone());

    let Err(ClientError::Api(error)) = refused else { panic!("{refused:?}") };
    assert_eq!(error.code, ErrorCode::Worker, "the worker's git couldn't run there: {error:?}");
    assert_eq!(test_hub::listed_workspaces(&client).workspaces, [], "the workspace begun is gone");
    let kept = client.records().unwrap().new_workspace_draft.unwrap();
    let files = Vec::from_iter(kept.files.iter().map(|file| file.id.clone()));
    assert_eq!((kept.text, files, kept.mode), (made_of.text, made_of.files.clone(), made_of.mode));
    assert_eq!(client.new_workspace_draft_file_read(&made_of.files[0]).unwrap(), b"one\n");
}
