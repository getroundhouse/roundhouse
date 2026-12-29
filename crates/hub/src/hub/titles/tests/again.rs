use protocol::attachment::MediaType;
use protocol::client::ErrorCode;
use protocol::model::{TitleSource, WorkspaceId};
use protocol::prompt::Prompt;

use super::titling::{Named, png};
use crate::hub::stand_in_workers::workspace_reply;

/// Its first chat's prompt carried an image, and both chats are titled `Fix the login redirect`.
async fn worked_in(named: &Named) {
    named.answers("Fix the login redirect");
    let shot = named.add("shot.png", MediaType::Png).await;
    named.prompt(&named.chat.id, Prompt::carrying("fix the login\nit loops", vec![shot.id])).await;
    named.generated(&named.chat.id).await;
    let second = named.another_chat().await;
    named.prompt(&second.id, Prompt::new("now add a test")).await;
    named.generated(&second.id).await;
}

#[tokio::test]
async fn asking_for_a_new_title_names_the_workspace_from_all_its_prompts_and_images_even_over_one_typed_by_hand() {
    let dir = tempfile::tempdir().unwrap();
    let named = Named::new(dir.path()).await;
    worked_in(&named).await;
    let made = named.workspace();
    named.hub.workspace_rename(made.id.clone(), "Login bug").await.unwrap();
    named.answers("Fix and test the login");

    let retitled = named.hub.workspace_regenerate_title(made.id.clone()).await.unwrap();

    let now = (retitled.title.as_deref(), retitled.title_source);
    assert_eq!(now, (Some("Fix and test the login"), TitleSource::Generated));
    assert_eq!(named.workspace(), retitled, "what it answers is what's kept");
    assert_eq!((retitled.name, retitled.branch), (made.name, made.branch), "a title leaves the name alone");
    let asked = named.calls().pop().unwrap();
    let prompts = "\n\n1. fix the login it loops\n2. now add a test";
    assert!(asked.context.ends_with(prompts), "every chat's prompts, oldest first: {}", asked.context);
    let images = named.images().pop().unwrap();
    assert_eq!(images.into_iter().map(|(_, data)| data).collect::<Vec<_>>(), [png()], "and their images");
    let chat = named.session(&named.chat.id);
    assert_eq!(chat.title.as_deref(), Some("Fix the login redirect"), "not its chats");
}

#[tokio::test]
async fn a_title_typed_while_a_new_one_is_asked_for_stays() {
    let dir = tempfile::tempdir().unwrap();
    let named = Named::new(dir.path()).await;
    worked_in(&named).await;
    let answer = named.hold();
    let (hub, made) = (named.hub.clone(), named.made.id.clone());
    let asking = tokio::spawn(async move { hub.workspace_regenerate_title(made).await });
    named.asked_for(3).await;

    let before = named.workspace();
    let typed = before.title.as_deref().unwrap();
    named.rename_workspace(typed).await;
    let renamed = named.workspace();
    answer(workspace_reply("Fix and test the login"));

    assert_eq!(before.title_source, TitleSource::Generated);
    assert!(renamed.rev > before.rev);
    assert_eq!((renamed.title.as_deref(), renamed.title_source), (Some(typed), TitleSource::ByHand));
    let answered = asking.await.unwrap().unwrap();
    assert_eq!((answered.title.as_deref(), answered.title_source), (Some(typed), TitleSource::ByHand));
    assert_eq!(named.workspace().title.as_deref(), Some(typed));
}

#[tokio::test]
async fn asking_for_a_new_title_is_refused_with_nothing_to_go_on_and_says_when_none_comes() {
    let dir = tempfile::tempdir().unwrap();
    let named = Named::new(dir.path()).await;
    named.refuses();
    let made = named.made.id.clone();

    let unprompted = named.hub.workspace_regenerate_title(made.clone()).await.map_err(|e| e.code);
    let missing = named.hub.workspace_regenerate_title(WorkspaceId::from("missing")).await.map_err(|e| e.code);
    named.prompt(&named.chat.id, Prompt::new("fix the login")).await;
    named.asked_for(1).await;
    let failed = named.hub.workspace_regenerate_title(made.clone()).await.map_err(|e| e.code);
    named.hub.workspace_archive(made.clone(), true).await.unwrap();
    let before = named.calls().len();
    let archived = named.hub.workspace_regenerate_title(made.clone()).await.map_err(|e| e.code);

    // Refused as it's archived, rather than as its worker couldn't be started, which this hub's provider refuses once
    // archiving has stopped the stand-in.
    assert_eq!(archived.err(), Some(ErrorCode::Conflict));
    assert!(named.hub.running_worker(&made).is_none(), "and starts no worker for it");
    assert_eq!(named.calls().len(), before, "nor asks one");
    assert_eq!(unprompted.err(), Some(ErrorCode::Conflict));
    assert_eq!(missing.err(), Some(ErrorCode::NotFound));
    assert_eq!(failed.err(), Some(ErrorCode::Worker));
    let kept = named.workspace();
    assert_eq!((kept.title.as_deref(), kept.title_source), (Some("fix the login"), TitleSource::FirstLine));
}
