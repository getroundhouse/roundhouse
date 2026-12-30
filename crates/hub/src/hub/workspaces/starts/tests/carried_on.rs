//! A start the hub carries on with from where an earlier hub left it.

use protocol::client::chats::ChatRename;
use protocol::event::titles::Outcome;
use protocol::model::{AgentDescription, AgentKind, FollowEnd, ModelName, Title, TitleSource};
use protocol::prompt::PromptFrom;
use protocol::provider::WorkerEnvironment;
use protocol::worker::one_off::CheckTitle;

use super::starting::{asking, followed, given_a_prompt, left_ready, prompts, start, started_one, told};
use crate::hub::stand_in_workers::{TIMEOUT, a_chat, hub_with_environment, hub_with_stand_in_workers};
use crate::hub::tests::{chats, described};
use crate::store::{PendingStart, View};

#[tokio::test]
async fn the_supplied_title_names_the_workspace_and_its_first_chat_without_a_model() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let (_, caller) = a_chat(&hub).await;
    let mut request = asking("Check the old schema", "toolu_schema");
    request.initial_title = Some(Title::typed("Migration tests").unwrap());
    let id = started_one(&start(&hub, &caller, request).await.unwrap());
    let workspace = hub.workspace(&id).await.unwrap();
    let expected = (Some("Migration tests"), TitleSource::Generated);
    assert_eq!((workspace.title.as_deref(), workspace.title_source), expected);
    let (chat, _) = given_a_prompt(&hub, &asked, &id).await;
    assert_eq!((chat.title.as_deref(), chat.title_source), expected);
    let [(_, check)] = &hub.title_events(&chat.id)[..] else { panic!("one supplied title") };
    assert!(check.workspace_named);
    assert_eq!(check.check.outcome, Outcome::Supplied);
    assert!(check.context.is_none() && asked.requests::<CheckTitle>().is_empty());
}

#[tokio::test]
async fn resuming_a_start_keeps_each_title_renamed_during_setup() {
    for name_chat in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let (hub, asked) = hub_with_stand_in_workers(dir.path());
        let (_, caller) = a_chat(&hub).await;
        let follow =
            left_ready(&hub, &caller, |start| PendingStart { initial_title: Some("Migration tests".into()), ..start })
                .await;
        let id = followed(&follow);
        hub.workspace_rename(id.clone(), "Schema changes").await.unwrap();
        let client = chats(&hub);
        let opened = client.ensure_open(id.clone(), AgentKind::Claude).await.unwrap().unwrap();
        if name_chat {
            client.rename(ChatRename { id: opened.clone(), title: "Rollback".into() }).await.unwrap().unwrap();
        }
        let meta = hub.store.watch(View::Meta(opened.clone()));

        hub.clone().carry_on_starts().await;
        let (chat, _) = given_a_prompt(&hub, &asked, &id).await;
        assert_eq!(meta.has_changed().unwrap(), !name_chat, "only a title it was given");
        assert_eq!(chat.id, opened);
        assert_eq!(hub.workspace(&id).await.unwrap().title.as_deref(), Some("Schema changes"));
        let expected = if name_chat {
            (Some("Rollback"), TitleSource::ByHand)
        } else {
            (Some("Migration tests"), TitleSource::Generated)
        };
        assert_eq!((chat.title.as_deref(), chat.title_source), expected);
        assert_eq!(hub.title_events(&chat.id).len(), usize::from(!name_chat));
        assert!(asked.requests::<CheckTitle>().is_empty());
    }
}

#[tokio::test]
async fn a_hub_carries_on_a_start_whose_workspace_was_ready_and_sends_its_prompt() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let (_, chat) = a_chat(&hub).await;
    let id = followed(&left_ready(&hub, &chat, |start| start).await);
    crate::hub::stand_in_workers::titling(&asked, &id, |_| Ok("Faster builds".into()));

    hub.clone().carry_on_starts().await;
    let (started, _) = given_a_prompt(&hub, &asked, &id).await;

    waiting::task::until(TIMEOUT, "the prompt to title the chat and workspace", || {
        hub.store.chat(&started.id).unwrap().title.as_deref() == Some("Faster builds")
            && hub.store.get_workspace(&id).unwrap().title.as_deref() == Some("Faster builds")
    })
    .await;
    let from_the_chat = PromptFrom::Chat { chat: chat.id.clone() };
    assert_eq!(prompts(&hub, &started.id), [("Make the build faster".to_string(), from_the_chat)]);
    assert_eq!(hub.store.pending_start(&id).unwrap(), None);
}

/// As when the agent stopped offering the model between the ask and its chat, across a restart. The workspace and the
/// chat stay, and nothing is queued for it.
#[tokio::test]
async fn a_start_whose_chat_cant_be_given_what_it_asked_for_sends_nothing_and_ends_its_follow_saying_why() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let (_, chat) = a_chat(&hub).await;
    let follow =
        left_ready(&hub, &chat, |start| PendingStart { model: Some(ModelName::named("gpt-9")), ..start }).await;
    let id = followed(&follow);

    hub.clone().carry_on_starts().await;
    let news = told(&hub, &asked, &chat.id).await;

    let made = hub.store.chats(&id).unwrap();
    let [made] = made.as_slice() else { panic!("one chat: {made:?}") };
    let said = format!(
        "Roundhouse started roundhouse://chat/{} in roundhouse://workspace/{id} but couldn't give it what you asked \
         for (claude doesn't offer gpt-9 in this project), so it didn't send your prompt, which ended \
         follow f-lisbon.",
        made.id
    );
    assert_eq!(news, [said]);
    assert_eq!(hub.store.follow(&follow.id).unwrap().ended.map(|ended| ended.how), Some(FollowEnd::PromptNotTaken));
    assert!(hub.store.queued(&made.id).unwrap().is_empty() && asked.prompts_given(&made.id).is_empty(), "nothing sent");
    assert_eq!(hub.store.pending_start(&id).unwrap(), None);
    assert!(hub.workspace(&id).await.is_ok(), "the workspace stays");
}

#[tokio::test]
async fn two_clients_opening_a_workspace_as_its_start_resumes_share_the_first_chat() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let (_, chat) = a_chat(&hub).await;
    let id = followed(&left_ready(&hub, &chat, |start| start).await);
    let open = async || chats(&hub).ensure_open(id.clone(), AgentKind::Claude).await;

    let (one, other, ()) = tokio::join!(open(), open(), hub.clone().carry_on_starts());
    let (started, prompts) = given_a_prompt(&hub, &asked, &id).await;

    assert_eq!(one.unwrap().unwrap(), started.id);
    assert_eq!(other.unwrap().unwrap(), started.id);
    assert_eq!(hub.store.chats(&id).unwrap().len(), 1);
    assert_eq!(prompts.len(), 1);
}

/// A client that shows the workspace before the hub makes its chat, as after a restart, which keeps nothing the hub
/// held of it in memory, makes the one the start asked for, whatever it asks.
#[tokio::test]
async fn a_client_that_opens_a_started_workspace_first_makes_its_chat_with_the_agent_the_start_asked_for() {
    let dir = tempfile::tempdir().unwrap();
    let codex = AgentDescription { kind: AgentKind::Codex, name: "Codex".into(), ..described() };
    let (hub, _) = hub_with_environment(dir.path(), WorkerEnvironment::HUB_MACHINE, vec![described(), codex]);
    let (_, chat) = a_chat(&hub).await;
    let follow = left_ready(&hub, &chat, |start| PendingStart { agent: AgentKind::Codex, ..start }).await;

    let opened = chats(&hub).ensure_open(followed(&follow), AgentKind::Claude).await.unwrap().unwrap();

    assert_eq!(hub.store.chat_selection(&opened).unwrap().agent, AgentKind::Codex);
}

/// The workspace is ready but its first prompt is still pending. An independent chat can be there already.
#[tokio::test]
async fn a_workspace_start_does_not_claim_a_chat_started_by_another_call() {
    use protocol::fixtures::mcp::{body, said};
    use protocol::worker::ForwardMcp;
    use serde_json::json;

    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let (_, chat) = a_chat(&hub).await;
    let follow = left_ready(&hub, &chat, |start| start).await;
    let id = followed(&follow);
    let args =
        json!({"workspace":format!("roundhouse://workspace/{id}"),"prompt":"Review the parser","model_scale_level":1});
    let call = body("tools/call", &json!({"name":"start_chat","arguments":args}));
    let ask = ForwardMcp {
        turn: None,
        question_run: None,
        key: "review".into(),
        headers: said(),
        body: String::from_utf8(call).unwrap(),
    };
    hub.answer_forwarded(&chat.id, ask).await;
    let review = hub.store.chats(&id).unwrap().pop().unwrap();

    hub.clone().carry_on_starts().await;
    waiting::task::until(TIMEOUT, "the workspace prompt to be queued", || {
        hub.store.pending_start(&id).unwrap().is_none()
    })
    .await;

    let chats = hub.store.chats(&id).unwrap();
    assert_eq!(chats.len(), 2);
    let first = chats.iter().find(|other| other.id != review.id).unwrap();
    waiting::task::until(TIMEOUT, "both chats to get their own prompts", || {
        chats.iter().all(|s| !asked.prompts_given(&s.id).is_empty())
    })
    .await;
    let from = PromptFrom::Chat { chat: chat.id };
    assert_eq!(prompts(&hub, &first.id), [("Make the build faster".into(), from.clone())]);
    assert_eq!(prompts(&hub, &review.id), [("Review the parser".into(), from)]);
}
