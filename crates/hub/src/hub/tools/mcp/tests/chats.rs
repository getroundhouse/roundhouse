use protocol::client::switches::Switch;
use protocol::event::EventBody;
use protocol::event::titles::Outcome;
use protocol::fixtures::events::replied;
use protocol::link::Link;
use protocol::model::{AgentKind, FollowOf, Seq, StartedBy, TitleSource};
use protocol::prompt::PromptFrom;
use protocol::worker::one_off::CheckTitle;
use protocol::worker::{AttachmentWrite, TitleReply};
use serde_json::json;

use super::*;
use crate::hub::stand_in_workers::{TIMEOUT, the_agent_says};

fn in_worktree() -> Server {
    let server = Server::new();
    let mut workspace = server.hub.store.get_workspace(&"w".into()).unwrap();
    workspace.path = Some("/ws".into());
    server.hub.store.seed_update_workspace(&workspace).unwrap();
    server
}

#[tokio::test]
async fn two_requests_naming_the_same_call_start_one_chat_with_its_settings_and_files() {
    let (server, asked) = Server::with_log().await;
    let hub = &server.hub;
    hub.store.add_project(&"site".into(), &"repo-site".into(), "site", "/site", 0).unwrap();
    let target = hub.workspace_create("site".into(), None, None, None).await.unwrap();
    let args = json!({
        "prompt": "Review the parser",
        "workspace": Link::Workspace(target.id.clone()).to_string(),
        "selection_id": "claude/sonnet/low/standard", "mode": "plan", "files": ["parser.log"],
    });
    let call =
        body("tools/call", &json!({"name":"start_chat","arguments":args,"_meta":{"claudecode/toolUseId":"call"}}));
    let (one, two) = tokio::join!(server.forward("first", said(), &call), server.forward("second", said(), &call));
    assert_eq!(one, two);
    let result = &one["result"];
    assert_eq!(result["isError"], false, "{result}");
    let store = &hub.store;
    let chats = store.list_sessions(&target.id).unwrap();
    let [chat] = chats.as_slice() else { panic!("expected one chat") };
    assert_eq!(chat.title.as_deref(), Some("Review the parser"));
    assert_eq!(store.get_workspace(&target.id).unwrap().title.as_deref(), Some("Review the parser"));
    waiting::task::until(TIMEOUT, "the worker to be asked for a title", || !asked.requests::<CheckTitle>().is_empty())
        .await;
    let titles = asked.requests::<CheckTitle>();
    assert_eq!(titles.len(), 1);
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&titles[0].context).unwrap()["first_prompt"],
        "Review the parser"
    );
    let record = json!({"chat": Link::Session(chat.id.clone()).to_string(),"following":false});
    assert_eq!(result["structuredContent"], record);
    assert_eq!(result["content"][0]["text"], record.to_string());
    assert_eq!(chat.agent, AgentKind::Claude);
    assert_eq!(chat.mode, protocol::fixtures::plan_mode());
    assert_eq!(chat.effort, protocol::capability::settings::Effort::Low);
    assert_eq!(chat.started_by, StartedBy::Session { session_id: "s".into(), call: Some("call".into()) });
    assert_eq!(store.get_workspace(&target.id).unwrap().user_active_at_ms, target.user_active_at_ms);
    waiting::task::until(TIMEOUT, "the agent to get the prompt", || !asked.prompts_given(&chat.id).is_empty()).await;
    assert_eq!(asked.prompts_given(&chat.id).len(), 1);
    let events = store.read_events(&chat.id, Seq::FIRST, 100, u64::MAX, false).unwrap();
    let (prompt, from) = events
        .into_iter()
        .find_map(|event| {
            let EventBody::UserPrompt { prompt, from, .. } = event.body else { return None };
            Some((prompt, from))
        })
        .unwrap();
    assert_eq!(prompt.text, "Review the parser");
    assert_eq!(from, PromptFrom::Session { session: "s".into() });
    assert_eq!(prompt.files[0].name, "parser.log");
    assert_eq!(asked.requests::<AttachmentWrite>().len(), 1, "the agent's worker was given it");
}

#[tokio::test]
async fn a_supplied_chat_title_skips_the_first_call_and_the_next_check_can_change_it() {
    let (server, asked) = Server::with_log().await;
    let hub = &server.hub;
    let store = &hub.store;
    let workspace = store.get_workspace(&"w".into()).unwrap();
    hub.set_test_switch(Switch::KeepTitlesUpToDate, true).await;
    let args = json!({"prompt":"Review the migration", "initial_title":" Migration  tests ", "model_scale_level":1});
    let started = server.success("review", "start_chat", &args).await;
    assert_eq!(server.success("review", "start_chat", &args).await, started);
    let Link::Session(id) = started["chat"].as_str().unwrap().parse().unwrap() else { panic!("chat link") };
    let chat = store.get_session(&id).unwrap().session;
    assert_eq!((chat.title.as_deref(), chat.title_source), (Some("Migration tests"), TitleSource::Generated));
    assert_eq!(store.get_workspace(&workspace.id).unwrap().title, workspace.title);
    let [(_, initial)] = &hub.title_events(&id)[..] else { panic!("one title for the retried start") };
    assert_eq!(initial.check.outcome, Outcome::Supplied);
    assert!(initial.context.is_none() && initial.check.selection.is_none() && !initial.workspace_named);
    assert!(asked.requests::<CheckTitle>().is_empty());

    asked.worker(&workspace.id).on(|_: &CheckTitle| {
        let title = r#"{"chat":"Schema rollback","goal":"Verify rollback","focus":null,"transition":"same"}"#.into();
        Some(test_worker::WorkerAnswer::Now(Ok(TitleReply { title })))
    });
    waiting::task::until(TIMEOUT, "the agent to get the prompt", || !asked.prompts_given(&id).is_empty()).await;
    let prompt = asked.prompts_given(&id)[0];
    let events = [EventBody::PromptTaken { prompt }, replied("Testing rollback", 1, 0.0)];
    the_agent_says(hub, &asked, &id, events).await;
    waiting::task::until(TIMEOUT, "the first turn to establish a summary", || hub.title_events(&id).len() == 2).await;
    let [call] = &asked.requests::<CheckTitle>()[..] else { panic!("one call after the first turn") };
    let input: serde_json::Value = serde_json::from_str(&call.context).unwrap();
    assert_eq!(input["current"], "Migration tests");
    assert!(input.get("first_prompt").is_none());
    let (_, turn) = hub.title_events(&id).pop().unwrap();
    assert!(turn.prior_summary_seq.is_none());
    assert_eq!(turn.context.unwrap().responsibility.as_deref(), Some("Verify rollback"));
    assert_eq!(store.get_session(&id).unwrap().session.title.as_deref(), Some("Schema rollback"));

    server.success("manual", "change_chat", &json!({"chat":started["chat"], "title":"Schema rollback"})).await;
    assert_eq!(store.get_session(&id).unwrap().session.title_source, TitleSource::ByHand);
}

#[tokio::test]
async fn a_retry_in_this_workspace_finds_the_chat_before_reading_its_files_again() {
    let (server, _asked) = Server::with_log().await;
    let call = |text| {
        body(
            "tools/call",
            &json!({"name":"start_chat","arguments":{"prompt":text,"model_scale_level":1,"files":["parser.log"],"follow":true}}),
        )
    };
    let one = server.forward("key", said(), &call("Review")).await;
    assert_eq!(one["result"]["isError"], false, "{one}");
    let started = &one["result"]["structuredContent"];
    assert_eq!(started["following"], true);
    let follows = server.hub.store.get_session(&"s".into()).unwrap().session.follows;
    assert_eq!(follows.len(), 1);
    assert_eq!(started["follow_id"], follows[0].id.as_str());
    let FollowOf::Chat { session } = &follows[0].of else { panic!("expected a chat follow") };
    let reviewer = server.hub.store.get_session(session).unwrap().session;
    assert_eq!(reviewer.workspace_id.as_str(), "w");
    assert!(reviewer.mode.is_full_access());
    server.success("stop", "stop_following", &json!({"follow_id":follows[0].id})).await;
    let server = server.restarted().await;
    assert_eq!(server.forward("key", said(), &call("Review")).await, one);
    assert_eq!(server.forward("key", said(), &call("Different")).await["result"]["isError"], true);
    assert_eq!(server.hub.store.list_sessions(&"w".into()).unwrap().len(), 2);
    assert!(server.hub.store.get_session(&"s".into()).unwrap().session.follows.is_empty());
}

#[tokio::test]
async fn an_unavailable_model_or_file_leaves_no_chat() {
    let server = in_worktree();
    for args in [
        json!({"prompt":" ","model_scale_level":1}),
        json!({"prompt":"Go","model":"missing"}),
        json!({"prompt":"Go","model_scale_level":1,"files":["missing"]}),
        json!({"prompt":"Go","follow":"true"}),
        json!({"prompt":"Go","initial_title":"  "}),
        json!({"prompt":"Go","initial_title":"x".repeat(121)}),
    ] {
        let call = body("tools/call", &json!({"name":"start_chat","arguments":args}));
        let answer = server.forward(&crate::hub::new_id(), said(), &call).await;
        assert_eq!(answer["result"]["isError"], true, "{answer}");
    }
    assert_eq!(server.hub.store.list_sessions(&"w".into()).unwrap().len(), 1);
}
