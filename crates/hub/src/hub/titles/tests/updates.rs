use protocol::client::HubNotice;
use protocol::client::switches::Switch;
use protocol::event::{EventBody, TurnOutcome};
use protocol::fixtures::turn_ended;
use protocol::model::{AgentKind, SessionId, Title, TitleSource};
use protocol::prompt::Prompt;
use protocol::worker::one_off::{CheckTitle, TitleReply};
use test_worker::WorkerAnswer;

use super::titling::{Named, answering, held};
use crate::hub::stand_in_workers::{TIMEOUT, sends, the_agent_says};

impl Named {
    async fn finish(&self, request: &str, response: &str) {
        let chat = &self.chat.id;
        let prompt = sends(&self.hub, chat, Prompt::new(request)).await;
        self.generated(chat).await;
        let mut ended = turn_ended(TurnOutcome::Success);
        if let EventBody::TurnEnded { result, .. } = &mut ended {
            *result = Some(response.into());
        }
        the_agent_says(&self.hub, &self.asked, chat, [EventBody::PromptTaken { prompt }, ended]).await;
    }
}

#[tokio::test]
async fn each_finished_turn_checks_the_chat_and_keeps_the_goal_even_when_the_title_stays() {
    let dir = tempfile::tempdir().unwrap();
    let named = Named::new(dir.path()).await;
    named.answers(answering("Fix sign-in"));
    named.asked.worker(&named.made.id).on(|_: &CheckTitle| {
        let title = r#"{"chat":"Sign-in link expiry","goal":"Repair sign-in","focus":"Email","transition":"same"}"#;
        Some(WorkerAnswer::Now(Ok(TitleReply { title: title.into() })))
    });
    named.hub.set_test_switch(Switch::KeepTitlesUpToDate, true).await;
    let id = &named.chat.id;
    for i in 1..=7 {
        named.finish(&format!("request {i}"), &format!("reply {i}")).await;
        let end = named.session(id).reply_seq;
        let done = || named.hub.store.chat_title_input(id, named.chat.agent, end).unwrap().is_none();
        waiting::task::until(TIMEOUT, "the hub to save the answer", done).await;
        let calls = named.asked.requests::<CheckTitle>();
        assert_eq!(calls.len(), i);
        let last = calls.last().unwrap();
        assert_eq!(last.instructions, super::super::answers::CHAT.trim());
        assert_eq!(last.selection.agent, AgentKind::Claude);
        let context: serde_json::Value = serde_json::from_str(&last.context).unwrap();
        assert_eq!(context["turns"].as_array().unwrap().len(), i.min(5));
        assert_eq!(context["turns"][0]["user"], format!("request {}", i.saturating_sub(4).max(1)));
        assert_eq!(context["turns"][i.min(5) - 1]["assistant"], format!("reply {i}"));
        if i > 1 {
            assert_eq!(context["responsibility"], "Repair sign-in");
            assert_eq!(context["current"], "Sign-in link expiry");
        }
    }
    assert_eq!(named.session(id).title.as_deref(), Some("Sign-in link expiry"));
    let workspace = &named.made.id;
    let store = &named.hub.store;
    let input = store.workspace_title_input(workspace, AgentKind::Claude).unwrap().unwrap();
    assert!(serde_json::to_string(&input).unwrap().contains("Repair sign-in"));
    let other = store.workspace_title_input(workspace, AgentKind::Codex).unwrap().unwrap();
    let json = serde_json::to_string(&other).unwrap();
    assert!(json.contains("Sign-in link expiry"));
    assert!(!json.contains("Repair sign-in"));
    assert!(!json.contains("reply"));
    named.rename_workspace("Fix sign-in").await;
    let proposed = Title::typed("A different title").unwrap();
    assert!(store.apply_workspace_title(workspace, AgentKind::Claude, &input, &proposed).unwrap().is_none());
    assert_eq!(named.workspace().title_source, TitleSource::ByHand);
}

#[tokio::test]
async fn a_new_turn_can_get_a_title_while_the_previous_check_is_unanswered() {
    let dir = tempfile::tempdir().unwrap();
    let named = Named::new(dir.path()).await;
    named.answers(answering("Fix sign-in"));
    named.hub.set_test_switch(Switch::KeepTitlesUpToDate, true).await;
    let worker = named.asked.worker(&named.made.id);
    worker.on(|_: &CheckTitle| Some(WorkerAnswer::Later(tokio::sync::oneshot::channel().1)));
    named.finish("Fix sign-in", "The links expire too early").await;
    waiting::task::until(TIMEOUT, "the first check", || !named.asked.requests::<CheckTitle>().is_empty()).await;
    worker.on(|_: &CheckTitle| {
        let title = r#"{"chat":"Export CSV","goal":"Export CSV","focus":null,"transition":"new"}"#.into();
        Some(WorkerAnswer::Now(Ok(TitleReply { title })))
    });
    named.finish("Now export CSV", "Done").await;
    waiting::task::until(TIMEOUT, "the newer title", || {
        named.session(&named.chat.id).title.as_deref() == Some("Export CSV")
    })
    .await;
}

#[tokio::test]
async fn a_pending_check_cannot_replace_a_generated_title_saved_by_hand() {
    let dir = tempfile::tempdir().unwrap();
    let named = Named::new(dir.path()).await;
    named.answers(answering("Fix sign-in"));
    named.finish("Fix sign-in", "The links expire too early").await;
    let id = &named.chat.id;
    let store = &named.hub.store;
    let end = named.session(id).reply_seq;
    let agent = named.chat.agent;
    assert!(store.chat_title_input(id, agent, end).unwrap().is_none());
    assert!(named.asked.requests::<CheckTitle>().is_empty());
    named.hub.set_test_switch(Switch::KeepTitlesUpToDate, true).await;
    let input = store.chat_title_input(id, agent, end).unwrap().unwrap();
    let proposed = Title::typed("Sign-in link expiry").unwrap();
    let apply = || store.apply_chat_title(id, agent, end, &input.before, Some(&proposed), &input.task).unwrap();
    named.hub.set_test_switch(Switch::KeepTitlesUpToDate, false).await;
    assert!(apply().is_none());
    named.hub.set_test_switch(Switch::KeepTitlesUpToDate, true).await;
    named.rename_chat("Fix sign-in").await;
    assert!(apply().is_none());
    assert_eq!(named.session(id).title_source, TitleSource::ByHand);
    assert!(store.workspace_title_input(&named.made.id, agent).unwrap().is_none());
}

#[tokio::test]
async fn a_second_generated_tab_schedules_one_workspace_check_using_both_chats() {
    let dir = tempfile::tempdir().unwrap();
    let named = Named::new(dir.path()).await;
    named.hub.set_test_switch(Switch::KeepTitlesUpToDate, true).await;
    named.answers(|call| Ok(call.prompt.clone()));
    named.asked.worker(&named.made.id).on(|_: &CheckTitle| {
        let title = r#"{"workspace":"Import and export CSV"}"#.into();
        Some(WorkerAnswer::Now(Ok(TitleReply { title })))
    });
    // Advancing the clock during either delivery can time out the command and disconnect the worker.
    let start = async |chat: &SessionId, text: &str| {
        let prompt = sends(&named.hub, chat, Prompt::new(text)).await;
        the_agent_says(&named.hub, &named.asked, chat, [EventBody::PromptTaken { prompt }]).await;
    };
    start(&named.chat.id, "Export CSV").await;
    named.generated(&named.chat.id).await;
    let second = named.another_chat().await;
    let mut feed = named.hub.subscribe_feed();
    start(&second.id, "Import CSV").await;
    // The database can already show the title while the hub is still scheduling its timer.
    waiting::task::for_signal("the hub to announce the second title", async {
        loop {
            if let HubNotice::Session(chat) = feed.recv().await.unwrap().as_ref()
                && chat.id == second.id
                && chat.title_source == TitleSource::Generated
            {
                break;
            }
        }
    })
    .await;
    assert!(named.asked.requests::<CheckTitle>().is_empty());
    tokio::time::pause();
    tokio::time::advance(std::time::Duration::from_secs(16)).await;
    tokio::time::resume();
    let changed = || named.workspace().title.as_deref() == Some("Import and export CSV");
    waiting::task::until(TIMEOUT, "a single workspace check", changed).await;
    let calls = named.asked.requests::<CheckTitle>();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].instructions, super::super::answers::WORKSPACE.trim());
    let data: serde_json::Value = serde_json::from_str(&calls[0].context).unwrap();
    assert_eq!(data["current"], "Export CSV");
    assert_eq!(data["chats"][0]["title"], "Export CSV");
    assert_eq!(data["chats"][1]["title"], "Import CSV");
}

#[tokio::test]
async fn the_next_prompt_invalidates_an_answer_even_before_the_next_turn_finishes() {
    let dir = tempfile::tempdir().unwrap();
    let named = Named::new(dir.path()).await;
    named.answers(answering("Fix sign-in"));
    named.finish("Fix sign-in", "The links expire too early").await;
    named.hub.set_test_switch(Switch::KeepTitlesUpToDate, true).await;
    let id = &named.chat.id;
    let store = &named.hub.store;
    let end = named.session(id).reply_seq;
    let agent = named.chat.agent;
    let input = store.chat_title_input(id, agent, end).unwrap().unwrap();
    named.prompt(id, Prompt::new("Move on to CSV export")).await;
    let stale = Title::typed("Sign-in link expiry").unwrap();
    let changed = store.apply_chat_title(id, agent, end, &input.before, Some(&stale), &input.task).unwrap();
    assert!(changed.is_none());
    assert_eq!(named.session(id).title.as_deref(), Some("Fix sign-in"));
    assert!(named.asked.requests::<CheckTitle>().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_check_that_saw_only_a_first_line_leaves_a_generated_title_with_the_same_words() {
    let dir = tempfile::tempdir().unwrap();
    let named = Named::new(dir.path()).await;
    let (let_go, answer) = held("Fix sign-in");
    named.answers(answer);
    let id = &named.chat.id;
    let prompt = sends(&named.hub, id, Prompt::new("Fix sign-in")).await;
    named.asked_for(1).await;
    let mut ended = turn_ended(TurnOutcome::Success);
    if let EventBody::TurnEnded { result, .. } = &mut ended {
        *result = Some("The links expire too early".into());
    }
    the_agent_says(&named.hub, &named.asked, id, [EventBody::PromptTaken { prompt }, ended]).await;
    named.hub.set_test_switch(Switch::KeepTitlesUpToDate, true).await;
    let store = &named.hub.store;
    let end = named.session(id).reply_seq;
    let agent = named.chat.agent;
    let input = store.chat_title_input(id, agent, end).unwrap().unwrap();
    assert_eq!(named.session(id).title_source, TitleSource::FirstLine);
    let_go.now();
    named.generated(id).await;
    let stale = Title::typed("Sign-in link expiry").unwrap();
    let changed = store.apply_chat_title(id, agent, end, &input.before, Some(&stale), &input.task).unwrap();
    assert!(changed.is_none());
    assert_eq!(named.session(id).title.as_deref(), Some("Fix sign-in"));
    assert!(store.chat_title_input(id, agent, end).unwrap().is_some());
}
