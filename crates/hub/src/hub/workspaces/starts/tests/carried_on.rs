//! A start the hub carries on with from where an earlier hub left it.

use protocol::event::{EventBody, NoticeLevel};
use protocol::model::{AgentDescription, AgentKind, FollowEnd, ModelName, SetupStatus};
use protocol::prompt::PromptFrom;

use super::starting::{followed, given_a_prompt, left_ready, log, prompts, told};
use crate::hub::stand_in_workers::{a_chat, hub_whose_stand_ins_answer_first, hub_with_stand_in_workers};
use crate::hub::tests::described;
use crate::store::PendingStart;

/// The next hub fails a setup that was running as the last went, and carries the start on once it serves. The prompt
/// still goes, with the notice any chat's first prompt after a failed setup has.
#[tokio::test]
async fn a_hub_carries_on_a_start_whose_workspace_was_ready_and_sends_its_prompt_after_a_failed_setup() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let (_, chat) = a_chat(&hub).await;
    let follow = left_ready(&hub, &chat, |start| start).await;
    let id = followed(&follow);
    hub.store.set_workspace_setup(&id, SetupStatus::Failed { code: None }).unwrap();

    hub.clone().carry_on_starts().await;
    let (started, _) = given_a_prompt(&hub, &asked, &id).await;

    let from_the_chat = PromptFrom::Session { session: chat.id.clone() };
    assert_eq!(prompts(&hub, &started.id), [("Make the build faster".to_string(), from_the_chat)]);
    let warned = log(&hub, &started.id).into_iter().any(|event| {
        matches!(event.body, EventBody::Notice { level: NoticeLevel::Warning, ref message, .. }
            if message.contains("setup didn't finish"))
    });
    assert!(warned, "{:?}", log(&hub, &started.id));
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

    let made = hub.store.list_sessions(&id).unwrap();
    let [made] = made.as_slice() else { panic!("one chat: {made:?}") };
    let said = format!(
        "Roundhouse started roundhouse://chat/{} in roundhouse://workspace/{id} but couldn't give it what you asked \
         for (claude doesn't offer gpt-9 in this project), so it didn't send your prompt, which ended \
         roundhouse://follow/f-lisbon.",
        made.id
    );
    assert_eq!(news, [said]);
    assert_eq!(hub.store.follow(&follow.id).unwrap().ended.map(|ended| ended.how), Some(FollowEnd::PromptNotTaken));
    assert!(made.queued.is_empty() && asked.prompts_given(&made.id).is_empty(), "nothing sent");
    assert_eq!(hub.store.pending_start(&id).unwrap(), None);
    assert!(hub.workspace(&id).await.is_ok(), "the workspace stays");
}

/// A client that shows the workspace before the hub makes its chat, as after a restart, which keeps nothing the hub
/// held of it in memory, makes the one the start asked for, whatever it asks.
#[tokio::test]
async fn a_client_that_opens_a_started_workspace_first_makes_its_chat_with_the_agent_the_start_asked_for() {
    let dir = tempfile::tempdir().unwrap();
    let codex = AgentDescription { kind: AgentKind::Codex, name: "Codex".into(), ..described() };
    let (hub, _) = hub_whose_stand_ins_answer_first(dir.path(), vec![described(), codex], |_| None);
    let (_, chat) = a_chat(&hub).await;
    let follow = left_ready(&hub, &chat, |start| PendingStart { agent: AgentKind::Codex, ..start }).await;

    let opened = hub.session_ensure(followed(&follow), AgentKind::Claude).await.unwrap();

    assert_eq!(opened.agent, AgentKind::Codex);
}
