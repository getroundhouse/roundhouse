use protocol::client::HubNotice;
use protocol::model::TitleSource;
use protocol::prompt::Prompt;

use super::titling::Named;
use crate::store::View;
use crate::store::tests::chat_meta;

/// Here the agent gives no title, so each keeps its first line.
#[tokio::test]
async fn the_first_prompt_titles_the_workspace_and_each_chat() {
    let dir = tempfile::tempdir().unwrap();
    let named = Named::new(dir.path()).await;
    named.refuses();
    let (made, first) = (named.made.clone(), named.chat.id.clone());
    assert_eq!((made.title.as_deref(), made.label()), (None, made.name.as_str()), "the name until a prompt");

    named.prompt(&first, Prompt::new("fix the login\nand then the rest")).await;
    let second = named.another_chat().await;
    named.prompt(&second.id, Prompt::new("write the docs")).await;

    named.asked_for(2).await;
    let titled = named.workspace();
    assert_eq!((titled.title.as_deref(), titled.title_source), (Some("fix the login"), TitleSource::FirstLine));
    assert_eq!((titled.name, titled.branch), (made.name, made.branch), "a title leaves the name alone");
    assert_eq!(named.chat(&first).title.as_deref(), Some("fix the login"));
    assert_eq!(named.chat(&second.id).title.as_deref(), Some("write the docs"));
}

/// Here too the agent gives no title.
#[tokio::test]
async fn the_first_prompts_title_is_told_by_the_time_the_prompt_is_answered() {
    let dir = tempfile::tempdir().unwrap();
    let named = Named::new(dir.path()).await;
    named.refuses();
    let mut feed = named.hub.subscribe_feed();
    let store = &named.hub.store;
    let changed = store.watch(View::Meta(named.chat.id.clone()));

    named.prompt(&named.chat.id, Prompt::new("fix the login")).await;

    let told: Vec<_> = std::iter::from_fn(|| feed.try_recv().ok()).collect();
    let titled = |title: Option<&str>| title == Some("fix the login");
    let workspace =
        told.iter().any(|notice| matches!(&**notice, HubNotice::Workspace(it) if titled(it.title.as_deref())));
    let chat = changed.has_changed().unwrap() && titled(chat_meta(store, &named.chat.id).title.as_deref());
    assert_eq!((workspace, chat), (true, true), "the workspace's and the chat's: {told:?}");
}

#[tokio::test]
async fn a_title_typed_by_hand_stays_through_the_first_prompt() {
    let dir = tempfile::tempdir().unwrap();
    let named = Named::new(dir.path()).await;
    named.refuses();
    let (made, chat) = (named.made.clone(), named.chat.id.clone());

    let renamed = named.hub.workspace_rename(made.id.clone(), "  Login\n bug ").await.unwrap();
    assert_eq!((renamed.title.as_deref(), renamed.title_source), (Some("Login bug"), TitleSource::ByHand));
    named.rename_chat("First try").await;
    let renamed = named.chat(&chat);
    assert_eq!((renamed.title.as_deref(), renamed.title_source), (Some("First try"), TitleSource::ByHand));
    named.prompt(&chat, Prompt::new("fix the login")).await;

    assert_eq!(named.workspace().title.as_deref(), Some("Login bug"));
    assert_eq!(named.chat(&chat).title.as_deref(), Some("First try"));
    assert!(named.workspace().rev > made.rev);
}
