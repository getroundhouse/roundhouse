use protocol::capability::settings::Effort;
use protocol::fixtures::plan_mode;
use protocol::link::Link;
use protocol::model::{ChatId, GitFile, GitStatus, WorkspaceStatus};
use protocol::prompt::Prompt;
use serde_json::json;
use test_worker::WorkerAnswer;

use super::support::{Server, problem};
use super::*;
use crate::scheduling::{ScheduleControl, Timing};
use crate::store::tests::{chat_meta, control_state};

fn another_chat() -> (Server, ChatId, String) {
    let server = Server::new();
    let id = server.foreign_chat().id;
    let link = Link::Chat(id.clone()).to_string();
    (server, id, link)
}

async fn send(server: &Server, id: &ChatId, timing: Timing) {
    let prompt = Prompt::new("work").with_selection(server.hub.store.chat_selection(id).unwrap());
    server.hub.submit_prompt(id.clone(), crate::hub::new_id().into(), prompt, timing, None).await.unwrap();
}

#[tokio::test]
async fn immediate_changes_refuse_self_and_a_missing_target() {
    let server = Server::new();
    for (chat, workspace, reason) in [("s", "w", "choose another"), ("absent", "absent", "This hub has no such")] {
        let chat = format!("roundhouse://chat/{chat}");
        let workspace = format!("roundhouse://workspace/{workspace}");
        for (name, args) in [
            ("change_workspace", json!({"workspace":workspace,"title":"B"})),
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
async fn an_agent_archives_its_own_workspace_only_after_its_turn() {
    let server = Server::new();
    for force in [false, true] {
        let own = json!({"workspace":"roundhouse://workspace/w","force":force});
        let error = problem(&server.call("own", "archive_workspace", &own).await);
        assert!(error["message"].as_str().unwrap().contains("archive_self_after_turn"), "{error}");
    }
}

#[tokio::test]
async fn work_in_another_workspace_needs_force_and_no_retry_archives_it_after_a_restore() {
    let (server, asked) = Server::with_log().await;
    let hub = &server.hub;
    let id = hub.workspace_create("r".into(), None, None, None).await.unwrap().id;
    asked.worker(&id).on(|_: &protocol::worker::GitStatus| {
        let file = GitFile { path: "modified".into(), orig_path: None, status: ".M".into() };
        Some(WorkerAnswer::Now(Ok(GitStatus { files: vec![file], ..GitStatus::default() })))
    });
    let status = || hub.store.get_workspace(&id).unwrap().status;
    let link = Link::Workspace(id.clone()).to_string();
    let archive = |force: bool| json!({"workspace":link,"force":force});

    let refused = problem(&server.call("ask", "archive_workspace", &archive(false)).await);
    assert_eq!(refused["code"], "needs_force", "{refused}");
    assert_eq!(status(), WorkspaceStatus::Ready);
    let archived = server.success("force", "archive_workspace", &archive(true)).await;
    assert_eq!(status(), WorkspaceStatus::Archived);

    hub.workspace_restore(id.clone()).await.unwrap();
    assert_eq!(server.success("force", "archive_workspace", &archive(true)).await, archived);
    assert_eq!(status(), WorkspaceStatus::Ready);
}

#[tokio::test]
async fn a_change_is_made_once_and_its_retry_preserves_later_edits() {
    let (server, id, chat) = another_chat();
    let store = &server.hub.store;
    let current = || (chat_meta(store, &id), control_state(store, &id));
    let args = json!({"chat":chat,"title":"Review","model":"sonnet","effort":"low","mode":"plan"});
    let result = server.success("edit", "change_chat", &args).await;
    assert_eq!(result, json!({"chat":chat}));
    let (meta, edited) = current();
    assert_eq!((meta.title.as_deref(), edited.agent.selection.model.as_str()), (Some("Review"), "sonnet"));
    assert_eq!((&edited.agent.selection.effort, edited.agent.mode), (&Effort::Low, plan_mode()));

    server.success("rename", "change_chat", &json!({"chat":chat,"title":"Inspect"})).await;
    server.success("effort", "change_chat", &json!({"chat":chat,"effort":"high"})).await;
    assert_eq!(server.success("edit", "change_chat", &args).await, result);
    let (meta, after) = current();
    assert_eq!((meta.title.as_deref(), after.agent.selection.effort), (Some("Inspect"), Effort::High));
}

#[tokio::test]
async fn an_invalid_change_leaves_the_whole_chat_alone() {
    let (server, id, chat) = another_chat();
    let store = &server.hub.store;
    let read = || (chat_meta(store, &id), control_state(store, &id));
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
        args["chat"] = json!(chat);
        let result = server.call(&crate::hub::new_id(), "change_chat", &args).await;
        assert_eq!(result["isError"], true, "{args} {result}");
        let refusal = problem(&result);
        assert_eq!(refusal["code"], "invalid_input", "{args}: {refusal}");
    }
    assert_eq!(read(), before);
}

#[tokio::test]
async fn a_chat_with_work_closes_only_with_force_and_reopens_once_for_each_call() {
    let (server, id, chat) = another_chat();
    let args = json!({"chat":chat});
    let force = |force| json!({"chat":chat,"force":force});
    server.hub.store.follow_chat(&id, &"s".into()).unwrap();
    let open = || server.hub.store.chat(&id).unwrap().is_open();

    for (input, code) in [
        (args.clone(), "needs_force"),
        (force(json!(false)), "needs_force"),
        (force(json!("yes")), "invalid_input"),
        (force(json!(null)), "invalid_input"),
    ] {
        let refused = problem(&server.call("ask", "close_chat", &input).await);
        assert_eq!(refused["code"], code, "{input} {refused}");
        assert!(open(), "{input}");
    }
    assert_eq!(server.success("close", "close_chat", &force(json!(true))).await, args);
    assert!(!open());
    assert_eq!(problem(&server.call("closed", "stop_chat", &args).await)["code"], "refused");
    assert_eq!(server.success("open", "reopen_chat", &args).await, args);
    assert_eq!(server.success("close", "close_chat", &force(json!(true))).await, args);
    assert!(open(), "a retried close closes nothing");
}

#[tokio::test]
async fn closing_an_unused_chat_deletes_it_and_a_retry_says_the_same() {
    let (server, id, chat) = another_chat();
    let args = json!({"chat":chat});
    assert_eq!(server.success("close", "close_chat", &args).await, args);
    assert!(matches!(server.hub.store.chat(&id), Err(crate::store::StoreError::NotFound { .. })));
    let unforced = json!({"chat":chat,"force":false});
    assert_eq!(server.success("close", "close_chat", &unforced).await, args);
}

#[tokio::test]
async fn a_retried_stop_cannot_stop_what_was_sent_since_even_after_a_restart() {
    let (server, id, chat) = another_chat();
    let args = json!({"chat":chat});
    send(&server, &id, Timing::Later).await;
    server.success("stop", "stop_chat", &args).await;
    let stopped = server.hub.store.activity(&id).unwrap();
    assert!(stopped.held());
    assert_eq!(stopped.queued, 1);

    send(&server, &id, Timing::Now).await;
    let server = server.restarted().await;
    server.success("stop", "stop_chat", &args).await;
    // Its worker can't start here, which can fail the chat in the meantime but never stops it.
    let control = server.hub.store.saved_schedule(&id).unwrap().control;
    assert!(!matches!(control, ScheduleControl::Stopping { .. } | ScheduleControl::Stopped), "{control:?}");
}
