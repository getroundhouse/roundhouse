use protocol::capability::Control;
use protocol::capability::settings::{Effort, Settings};
use protocol::event::{EventBody, ExitReason, TurnOutcome};
use protocol::fixtures::{plan_mode, turn_ended};
use protocol::link::Link;
use protocol::model::{AgentKind, DraftToKeep, GitFile, GitStatus, Seq, TitleSource, WorkspaceStatus};
use protocol::prompt::Prompt;
use protocol::worker::{WorkerRequest, WorkerResponse};
use serde_json::json;

use super::support::{Working, problem};
use super::*;
use crate::hub::stand_in_workers::{TIMEOUT, a_chat, answering_first, the_agent_says};

#[tokio::test]
async fn immediate_changes_refuse_self_and_a_missing_target() {
    let server = Server::new();
    for (chat, workspace, reason) in [("s", "w", "choose another"), ("absent", "absent", "This hub has no such")] {
        let chat = format!("roundhouse://chat/{chat}");
        let workspace = format!("roundhouse://workspace/{workspace}");
        for (name, args) in [
            ("change_workspace", json!({"workspace":workspace,"title":"B"})),
            ("archive_workspace", json!({"workspace":workspace,"force":true})),
            ("restore_workspace", json!({"workspace":workspace})),
            ("change_chat", json!({"chat":chat,"title":"B"})),
            ("stop_chat", json!({"chat":chat})),
            ("close_chat", json!({"chat":chat})),
            ("reopen_chat", json!({"chat":chat})),
        ] {
            let ask = request("tools/call", &json!({"name":name,"arguments":args}));
            let answer = answered(&server, &headers("tools/call", Some(name)), &ask).await.to_json();
            let error = problem(&answer["result"]);
            assert_eq!(error["code"], "refused", "{name} {error}");
            assert!(error["message"].as_str().unwrap().starts_with(reason), "{name} {error}");
        }
    }
}

#[tokio::test]
async fn a_sibling_can_be_renamed_and_configured_together_and_a_retry_preserves_later_edits() {
    let w = Working::new().await;
    let hub = &w.server.hub;
    let mut source = hub.store.get_workspace(&"w".into()).unwrap();
    source.path = Some("/ws".into());
    hub.store.seed_update_workspace(&source).unwrap();
    let sibling = hub.session_create("w".into(), AgentKind::Claude, Settings::default(), None).await.unwrap();
    let id = &sibling.id;
    let chat = Link::Session(id.clone()).to_string();
    let current = || hub.store.get_session(id).unwrap().session;
    let args = json!({"chat":chat,"title":"Review","model":"sonnet","effort":"low","mode":"plan"});
    let result = w.success("edit", "change_chat", &args).await;
    assert_eq!(result, json!({"chat":chat}));
    let edited = current();
    assert_eq!(edited.title.as_deref(), Some("Review"));
    assert_eq!(edited.title_source, TitleSource::ByHand);
    assert_eq!(edited.model.as_str(), "sonnet");
    assert_eq!(edited.effort, Effort::Low);
    assert_eq!(edited.mode, plan_mode());

    let same = json!({"chat":chat,"title":"Review"});
    assert_eq!(w.success("same", "change_chat", &same).await, result);
    assert_eq!(current().rev, edited.rev);
    w.success("rename", "change_chat", &json!({"chat":chat,"title":"Inspect"})).await;
    w.success("effort", "change_chat", &json!({"chat":chat,"effort":"high"})).await;
    assert_eq!(w.success("same", "change_chat", &same).await, result);
    assert_eq!(w.success("edit", "change_chat", &args).await, result);
    let after = current();
    assert_eq!(after.title.as_deref(), Some("Inspect"));
    assert_eq!(after.effort, Effort::High);
    assert_eq!(after.mode, plan_mode());
    assert_eq!(after.model, edited.model);
    assert!(!hub.live_session(id).await.unwrap().agent_running());
}

#[tokio::test]
async fn an_invalid_change_leaves_the_whole_chat_alone() {
    let w = Working::new().await;
    let read = || w.server.hub.store.get_session(&w.id).unwrap().session;
    let before = read();
    for change in [
        json!({}),
        json!({"agent":"codex"}),
        json!({"account":"test"}),
        json!({"title":null}),
        json!({"effort":"low","title":"  "}),
        json!({"title":"Ignored","mode":"made_up"}),
        json!({"title":"Ignored","effort":"made_up"}),
        json!({"title":"Ignored","model":"made_up"}),
    ] {
        let mut args = change;
        args["chat"] = json!(w.chat);
        let result = w.call(&crate::hub::new_id(), "change_chat", &args).await;
        assert_eq!(result["isError"], true, "{args} {result}");
        let refusal = problem(&result);
        assert_eq!(refusal["code"], "invalid_input", "{args}: {refusal}");
    }
    assert_eq!(read().title, before.title);
    assert_eq!(read().effort, before.effort);
    assert_eq!(read().mode, before.mode);
    assert_eq!(read().model, before.model);
}

#[tokio::test]
async fn closing_clears_drafts_and_returns_only_the_chat_even_when_it_was_deleted() {
    let w = Working::new().await;
    let hub = &w.server.hub;
    let (_, unused) = a_chat(hub).await;
    for id in [&unused.id, &w.id] {
        hub.session_draft(id.clone(), DraftToKeep::new("unsent"), None).await.unwrap();
        let args = json!({"chat":Link::Session(id.clone()).to_string()});
        let close = || w.success(id.as_str(), "close_chat", &args);
        assert_eq!(close().await, args);
        let stored = hub.store.get_session(id);
        if id == &unused.id {
            assert!(stored.is_err());
            assert_eq!(close().await, args);
            continue;
        }
        let closed = stored.unwrap().session;
        assert!(!closed.is_open());
        assert!(closed.draft.is_empty());
        let stopped = w.asked.requests(|request| {
            let WorkerRequest::AgentStop(stop) = request else { return None };
            Some(stop.session_id.clone())
        });
        assert_eq!(stopped, std::slice::from_ref(id));
        // As a worker says of an agent it stopped, which the stand-in leaves to the test.
        let gone =
            EventBody::AgentExited { reason: ExitReason::Requested, code: None, signal: Some(15), stderr_tail: vec![] };
        the_agent_says(hub, &w.asked, id, [gone]).await;
        assert_eq!(problem(&w.call("closed", "stop_chat", &args).await)["code"], "refused");
        assert_eq!(w.success("open", "reopen_chat", &args).await, args);
        assert_eq!(close().await, args);
        let open = hub.session_get(id.clone()).await.unwrap();
        assert!(open.is_open());
        assert!(open.draft.is_empty());
        assert_eq!(w.asked.launches(id).len(), 1);
        hub.session_close(id.clone()).await.unwrap();
        assert_eq!(w.success("open", "reopen_chat", &args).await, args);
        assert!(!hub.session_get(id.clone()).await.unwrap().is_open());
    }
}

#[tokio::test]
async fn a_stop_names_the_calling_chat_in_news_and_its_retry_cannot_stop_a_later_turn() {
    let w = Working::new().await;
    let hub = &w.server.hub;
    let args = json!({"chat":w.chat});
    w.success("watch", "follow_chat", &args).await;
    let stop = || w.success("stop", "stop_chat", &args);
    let (one, two) = tokio::join!(stop(), stop());
    assert_eq!(one, args);
    assert_eq!(two, args);
    the_agent_says(hub, &w.asked, &w.id, [turn_ended(TurnOutcome::Cancelled)]).await;
    let from = "s".into();
    let queued = hub.store.get_session(&from).unwrap().session.queued;
    let notice = queued
        .iter()
        .find_map(|q| protocol::worker::reads::follow_prompt(&q.from))
        .or_else(|| {
            hub.store.read_events(&from, Seq::FIRST, 100, u64::MAX, false).unwrap().iter().find_map(|e| {
                let EventBody::UserPrompt { from, .. } = &e.body else { return None };
                protocol::worker::reads::follow_prompt(from)
            })
        })
        .expect("the follower heard about the stop");
    assert_eq!(notice["stopped_by"], "roundhouse://chat/s");
    hub.session_prompt(w.id.clone(), None, Prompt::new("next"), None).await.unwrap();
    waiting::task::until(TIMEOUT, "another turn", || w.asked.prompts_given(&w.id).len() == 2).await;
    assert_eq!(stop().await, args);
    let cancels = w.asked.requests(|r| {
        let WorkerRequest::AgentControl(a) = r else { return None };
        matches!(a.control, Control::Cancel).then_some(a.session_id.clone())
    });
    assert_eq!(cancels, [w.id]);
}

#[tokio::test]
async fn the_archive_names_the_loss_and_retries_cannot_undo_a_later_move() {
    let w = Working::new().await;
    let hub = &w.server.hub;
    let other = hub.workspace_create("second".into(), None, None, None).await.unwrap();
    let id = &other.id;
    let workspace = Link::Workspace(id.clone()).to_string();
    let args = json!({"workspace":workspace});
    let rename = json!({"workspace":workspace,"title":"Parser errors"});
    let read = || hub.store.get_workspace(id).unwrap();
    let params = json!({"name":"change_workspace","arguments":rename});
    let answer = w
        .server
        .forward("rename", headers("tools/call", Some("change_workspace")), &request("tools/call", &params))
        .await;
    assert_eq!(answer["result"]["structuredContent"], args, "{answer}");
    assert_eq!(read().title.as_deref(), Some("Parser errors"));
    hub.workspace_rename(id.clone(), "Later").await.unwrap();
    assert_eq!(w.success("rename", "change_workspace", &rename).await, args);
    assert_eq!(read().title.as_deref(), Some("Later"));

    waiting::task::until(TIMEOUT, "setup", || hub.setup_gates.lock().is_empty()).await;
    answering_first(hub, id, &w.asked, |request| {
        let WorkerRequest::GitStatus(_) = request else { return None };
        let file = GitFile { path: "modified".into(), orig_path: None, status: ".M".into() };
        Some(Ok(WorkerResponse::GitStatus(GitStatus { files: vec![file], ..GitStatus::default() })))
    });
    let refusal = problem(&w.call("check", "archive_workspace", &args).await);
    assert_eq!(refusal["code"], "needs_force", "{refusal}");
    assert!(refusal["message"].as_str().unwrap().contains("1 uncommitted change"));
    assert_eq!(read().status, WorkspaceStatus::Ready);
    let force = json!({"workspace":workspace,"force":true});
    assert_eq!(problem(&w.call("check", "archive_workspace", &force).await)["code"], "refused");
    let archive = || w.success("force", "archive_workspace", &force);
    let restore = || w.success("restore", "restore_workspace", &args);
    assert_eq!(archive().await, args);
    assert_eq!(read().status, WorkspaceStatus::Archived);
    assert_eq!(restore().await, args);
    assert_eq!(archive().await, args);
    assert_eq!(read().status, WorkspaceStatus::Ready);
    assert_eq!(problem(&w.call("check", "archive_workspace", &args).await), refusal);
    hub.workspace_archive(id.clone(), true).await.unwrap();
    assert_eq!(restore().await, args);
    assert_eq!(read().status, WorkspaceStatus::Archived);
}

#[tokio::test]
async fn a_running_agent_can_decline_the_whole_change() {
    use protocol::client::{ApiError, ErrorCode};

    let w = Working::new().await;
    let hub = &w.server.hub;
    let before = hub.session_get(w.id.clone()).await.unwrap();
    answering_first(hub, &before.workspace_id, &w.asked, |request| {
        let WorkerRequest::AgentControl(control) = request else { return None };
        matches!(control.control, Control::Change(_)).then(|| Err(ApiError::new(ErrorCode::Worker, "busy")))
    });
    let args = json!({"chat":w.chat, "effort":"low", "title":"Should not stick"});
    let error = problem(&w.call("declined", "change_chat", &args).await);
    assert_eq!(error["message"], "busy", "{error}");
    let current = hub.session_get(w.id.clone()).await.unwrap();
    assert_eq!(current.effort, before.effort);
    assert_eq!(current.title, before.title);
}
