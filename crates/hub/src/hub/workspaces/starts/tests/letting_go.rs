//! A start that ends before its prompt is queued lets go of its files' bytes, whether or not the asking chat still
//! follows it. Which end lets go of what is the store's, and each caller hands it on as it hands on the news.

use protocol::model::ModelName;
use protocol::worker::StopFollow;

use super::files::{in_chats_folder, its_chat, left_ready_carrying, shot_and_log, start_folders};
use super::starting::{followed, left_ready, told};
use crate::attachment_files::FileFor;
use crate::hub::stand_in_workers::{a_chat, hub_with_stand_in_workers};
use crate::store::PendingStart;

/// Once the person stopped following it, which leaves the hub's to tell nothing.
#[tokio::test]
async fn archiving_a_started_workspace_before_its_prompt_is_queued_lets_go_of_its_files() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, _) = hub_with_stand_in_workers(dir.path());
    let (_, chat) = a_chat(&hub).await;
    let follow = left_ready_carrying(&hub, &chat, shot_and_log()).await;
    hub.stop_follow(&chat.id, StopFollow { follow: follow.id.clone() }).await.unwrap();

    hub.workspace_archive(followed(&follow), true).await.unwrap();

    assert_eq!(start_folders(dir.path()), [] as [String; 0]);
}

/// What the hub gave the chat goes with it.
#[tokio::test]
async fn closing_a_starts_chat_before_its_prompt_is_queued_lets_go_of_its_files() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, _) = hub_with_stand_in_workers(dir.path());
    let (_, chat) = a_chat(&hub).await;
    let follow = left_ready_carrying(&hub, &chat, shot_and_log()).await;
    let given = its_chat(&hub, &follow).await;
    let kept_for = FileFor::Chat(given.id.clone());
    hub.attachment_files.write(&kept_for, &"a-shot".into(), b"png".to_vec()).await.unwrap();

    hub.close_chat(given.id.clone(), false).await.unwrap();

    assert_eq!(start_folders(dir.path()), [] as [String; 0]);
    assert!(!in_chats_folder(dir.path(), &given, "a-shot"));
}

#[tokio::test]
async fn a_start_whose_workspace_couldnt_be_made_lets_go_of_its_files() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, _) = hub_with_stand_in_workers(dir.path());
    let (_, chat) = a_chat(&hub).await;
    let follow = left_ready_carrying(&hub, &chat, shot_and_log()).await;
    let workspace = hub.workspace(&followed(&follow)).await.unwrap();
    let (_, provider) = hub.providers().for_new_workspace().unwrap();

    hub.discard_workspace(&workspace, provider.as_ref(), "couldn't find origin/nope").await;

    assert_eq!(start_folders(dir.path()), [] as [String; 0]);
}

/// As when the agent stopped offering the model between the ask and its chat.
#[tokio::test]
async fn a_start_whose_chat_cant_be_given_what_it_asked_for_lets_go_of_its_files() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let (_, chat) = a_chat(&hub).await;
    let records = shot_and_log().into_iter().map(|file| file.attachment).collect();
    let gpt = |start: PendingStart| PendingStart { model: Some(ModelName::named("gpt-9")), files: records, ..start };
    let follow = left_ready(&hub, &chat, gpt).await;
    let kept_for = FileFor::Start(followed(&follow));
    hub.attachment_files.write(&kept_for, &"a-shot".into(), b"png".to_vec()).await.unwrap();

    hub.clone().carry_on_starts().await;
    told(&hub, &asked, &chat.id).await;

    assert_eq!(start_folders(dir.path()), [] as [String; 0]);
}
