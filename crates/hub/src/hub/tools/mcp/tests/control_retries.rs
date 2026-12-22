use protocol::capability::Control;
use protocol::capability::settings::Effort;
use protocol::model::DraftToKeep;
use protocol::worker::{WorkerRequest, WorkerResponse};
use serde_json::{Value, json};

use super::support::{Working, problem};
use crate::hub::stand_in_workers::{TIMEOUT, answering_first};

/// Lose the hub after its request reaches the worker but before the worker's reply reaches it.
async fn interrupted(w: Working, name: &str, args: &Value, matches: fn(&WorkerRequest) -> bool) -> Working {
    use parking_lot::Mutex;
    use tokio::sync::oneshot;

    use crate::hub::stand_in_workers::answering_first_in_time;
    use crate::worker_link::Answer;

    let hub = &w.server.hub;
    let workspace = hub.session_get(w.id.clone()).await.unwrap().workspace_id;
    let (finish, later) = oneshot::channel();
    let (tell, seen) = oneshot::channel();
    let waiting = Mutex::new(Some((tell, later)));
    answering_first_in_time(hub, &workspace, &w.asked, move |request| {
        if !matches(request) {
            return None;
        }
        let (tell, later) = waiting.lock().take().unwrap();
        tell.send(()).unwrap();
        Some(Answer::Later(later))
    });
    tokio::select! {
        result = Box::pin(w.call("lost", name, args)) => panic!("{name} answered before the worker: {result}"),
        result = tokio::time::timeout(TIMEOUT, seen) => result.unwrap().unwrap(),
    }
    finish.send(Ok(WorkerResponse::Ok)).unwrap();
    w.restarted()
}

#[tokio::test]
async fn a_hub_interrupted_after_sending_stop_cannot_confirm_it_or_send_it_again() {
    let w = Working::new().await;
    let args = json!({"chat":w.chat});
    let w = interrupted(
        w,
        "stop_chat",
        &args,
        |r| matches!(r, WorkerRequest::AgentControl(c) if matches!(c.control, Control::Cancel)),
    )
    .await;
    let retry = problem(&w.call("lost", "stop_chat", &args).await);
    assert_eq!(retry["code"], "unconfirmed");
}

#[tokio::test]
async fn retrying_an_interrupted_live_change_preserves_later_edits() {
    let w = Working::new().await;
    let args = json!({"chat":w.chat,"effort":"low","title":"First choice"});
    let w = interrupted(
        w,
        "change_chat",
        &args,
        |r| matches!(r, WorkerRequest::AgentControl(c) if matches!(c.control, Control::Change(_))),
    )
    .await;
    w.success("later", "change_chat", &json!({"chat":w.chat,"title":"Later choice","effort":"high"})).await;
    let retry = problem(&w.call("lost", "change_chat", &args).await);
    assert_eq!(retry["code"], "unconfirmed");
    let after = w.server.hub.store.get_session(&w.id).unwrap().session;
    assert_eq!(after.title.as_deref(), Some("Later choice"));
    assert_eq!(after.effort, Effort::High);
}

#[tokio::test]
async fn a_failed_stop_reports_the_committed_close_even_after_a_restart() {
    use protocol::client::{ApiError, ErrorCode};

    let w = Working::new().await;
    let hub = &w.server.hub;
    let workspace = hub.session_get(w.id.clone()).await.unwrap().workspace_id;
    hub.session_draft(w.id.clone(), DraftToKeep::new("unsent"), None).await.unwrap();
    answering_first(hub, &workspace, &w.asked, |request| {
        matches!(request, WorkerRequest::AgentStop(_)).then(|| Err(ApiError::new(ErrorCode::Worker, "busy")))
    });
    let args = json!({"chat":w.chat});
    let first = problem(&w.call("close", "close_chat", &args).await);
    assert_eq!(first["code"], "unconfirmed");
    assert!(first["message"].as_str().unwrap().contains("closed"));
    let after = hub.store.get_session(&w.id).unwrap().session;
    assert!(!after.is_open());
    assert!(after.draft.is_empty());

    let w = w.restarted();
    assert_eq!(problem(&w.call("close", "close_chat", &args).await), first);
}

#[tokio::test]
async fn an_interrupted_close_cannot_close_a_reopened_chat_or_stop_it_again() {
    let w = Working::new().await;
    let args = json!({"chat":w.chat});
    let w = interrupted(w, "close_chat", &args, |r| matches!(r, WorkerRequest::AgentStop(_))).await;
    w.success("reopen", "reopen_chat", &args).await;
    let retry = problem(&w.call("lost", "close_chat", &args).await);
    assert_eq!(retry["code"], "unconfirmed");
    assert!(w.server.hub.store.get_session(&w.id).unwrap().session.is_open());
    assert!(w.asked.requests(|r| matches!(r, WorkerRequest::AgentStop(_)).then_some(())).is_empty());
}

/// The agent's worker never answers the stop, so nothing says the agent stopped, which the close says within a time
/// limit rather than keeping its caller waiting.
#[tokio::test(start_paused = true)]
async fn a_close_whose_stop_is_never_answered_is_unconfirmed_and_cannot_close_the_chat_again() {
    use parking_lot::Mutex;
    use tokio::sync::oneshot;

    use crate::hub::stand_in_workers::answering_first_in_time;
    use crate::session::STOP_ANSWERED_WITHIN;
    use crate::worker_link::Answer;

    let w = Working::new().await;
    let hub = &w.server.hub;
    let workspace = hub.session_get(w.id.clone()).await.unwrap().workspace_id;
    let (_never_answered, later) = oneshot::channel();
    let later = Mutex::new(Some(later));
    answering_first_in_time(hub, &workspace, &w.asked, move |request| {
        if !matches!(request, WorkerRequest::AgentStop(_)) {
            return None;
        }
        later.lock().take().map(Answer::Later)
    });
    let args = json!({"chat":w.chat});

    let closing = tokio::time::timeout(STOP_ANSWERED_WITHIN * 2, w.call("close", "close_chat", &args)).await;
    let closed = !hub.store.get_session(&w.id).unwrap().session.is_open();
    w.success("reopen", "reopen_chat", &args).await;
    let retry = problem(&w.call("close", "close_chat", &args).await);

    let first = problem(&closing.expect("closing waited for the worker for ever"));
    assert_eq!(first["code"], "unconfirmed");
    assert!(closed);
    assert_eq!(retry, first);
    assert!(hub.store.get_session(&w.id).unwrap().session.is_open());
    assert_eq!(w.asked.requests(|r| matches!(r, WorkerRequest::AgentStop(_)).then_some(())).len(), 1);
}

#[tokio::test]
async fn a_confirmed_live_change_is_not_sent_to_the_worker_twice() {
    let w = Working::new().await;
    let args = json!({"chat":w.chat,"title":"First choice","effort":"low"});
    let first = w.success("edit", "change_chat", &args).await;
    let stored = w.server.hub.store.get_session(&w.id).unwrap().session;
    assert_eq!(stored.effort, Effort::Low);
    assert_eq!(stored.title.as_deref(), Some("First choice"));
    w.server.hub.session_rename(w.id.clone(), "Later choice").await.unwrap();
    assert_eq!(w.success("edit", "change_chat", &args).await, first);
    let changes = w.asked.requests(|r| {
        let WorkerRequest::AgentControl(c) = r else { return None };
        matches!(c.control, Control::Change(_)).then_some(c.session_id.clone())
    });
    assert_eq!(changes, std::slice::from_ref(&w.id));
    let w = w.restarted();
    assert_eq!(w.success("edit", "change_chat", &args).await, first);
    let after = w.server.hub.store.get_session(&w.id).unwrap().session;
    assert_eq!(after.title.as_deref(), Some("Later choice"));
}

#[tokio::test]
async fn a_stop_waiting_for_reconnection_is_unconfirmed_and_sent_once() {
    use crate::hub::carrying_on::Cause;

    let w = Working::new().await;
    let hub = &w.server.hub;
    let id = hub.session_get(w.id.clone()).await.unwrap().workspace_id;
    let workspace = hub.store.get_workspace(&id).unwrap();
    let link = hub.workers.lock().remove(&id).unwrap();
    hub.disconnected.mark(&id, &workspace.instance_id, Cause::ConnectionDropped, true, None);
    let args = json!({"chat":w.chat});
    let first = problem(&w.call("close", "close_chat", &args).await);
    assert_eq!(first["code"], "unconfirmed");
    assert!(!hub.store.get_session(&w.id).unwrap().session.is_open());
    let stops = || w.asked.requests(|r| matches!(r, WorkerRequest::AgentStop(_)).then_some(())).len();
    assert_eq!(stops(), 0);
    hub.workers.lock().insert(id.clone(), link);
    hub.disconnected.clear(&id);
    waiting::task::until(TIMEOUT, "the deferred stop", || stops() == 1).await;
    assert_eq!(problem(&w.call("close", "close_chat", &args).await), first);
    assert_eq!(stops(), 1);
}
