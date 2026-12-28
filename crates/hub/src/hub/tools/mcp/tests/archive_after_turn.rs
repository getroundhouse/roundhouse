use protocol::event::{EventBody, NoticeLevel, TurnOutcome};
use protocol::fixtures::events::replied;
use protocol::fixtures::turn_ended;
use protocol::model::{GitFile, GitStatus, Seq, WorkspaceId, WorkspaceStatus};
use protocol::worker::RemoveWorkspace;
use serde_json::{Value, json};

use super::support::{Working, problem};
use crate::hub::stand_in_workers::{TIMEOUT, the_agent_says};

const ARCHIVE: &str = "archive_self_after_turn";

fn workspace(w: &Working) -> WorkspaceId {
    w.server.hub.store.get_session(&w.id).unwrap().session.workspace_id
}

fn status(w: &Working) -> WorkspaceStatus {
    w.server.hub.store.get_workspace(&workspace(w)).unwrap().status
}

async fn asks_to_archive(w: &Working) -> Value {
    let receipt = w.calls_itself("archive", ARCHIVE, &json!({})).await;
    assert_eq!(receipt["isError"], false, "{receipt}");
    receipt
}

#[tokio::test]
async fn the_workspace_is_archived_after_the_reply_and_a_retry_never_archives_it_again() {
    let w = Working::new().await;
    let hub = &w.server.hub;

    let receipt = asks_to_archive(&w).await;
    assert!(receipt["structuredContent"]["after_turn"].as_str().unwrap().contains("when you finish this turn"));
    assert_eq!(status(&w), WorkspaceStatus::Ready);
    the_agent_says(hub, &w.asked, &w.id, [replied("Merged.", 2, 0.01)]).await;
    waiting::task::until(TIMEOUT, "archived", || status(&w) == WorkspaceStatus::Archived).await;
    let reply = hub.store.get_session(&w.id).unwrap().session.reply_seq;
    let events = hub.store.read_events(&w.id, reply, 1, u64::MAX, false).unwrap();
    assert!(matches!(&events[0].body, EventBody::TurnEnded { result: Some(text), .. } if text == "Merged."));

    hub.workspace_restore(workspace(&w)).await.unwrap();
    assert_eq!(asks_to_archive(&w).await, receipt);
    assert_eq!(status(&w), WorkspaceStatus::Ready);
}

#[tokio::test]
async fn an_agent_can_cancel_the_archive_it_asked_for() {
    let w = Working::new().await;
    let none = w.calls_itself("early", "cancel_self_archive", &json!({})).await;
    assert_eq!(problem(&none)["code"], "refused");
    asks_to_archive(&w).await;

    let cancelled = w.calls_itself("cancel", "cancel_self_archive", &json!({})).await;
    assert_eq!(cancelled["isError"], false, "{cancelled}");
    the_agent_says(&w.server.hub, &w.asked, &w.id, [turn_ended(TurnOutcome::Success)]).await;
    assert_eq!(status(&w), WorkspaceStatus::Ready);
}

/// Ends the turn, and returns what the chat then says went wrong.
async fn failure(w: &Working) -> String {
    let hub = &w.server.hub;
    the_agent_says(hub, &w.asked, &w.id, [turn_ended(TurnOutcome::Success)]).await;
    let error = || {
        let events = hub.store.read_events(&w.id, Seq::FIRST, 100, u64::MAX, false).unwrap();
        let said = events.into_iter().find_map(|event| {
            let EventBody::Notice { level: NoticeLevel::Error, message, .. } = event.body else { return None };
            Some(message)
        });
        said.ok_or("no error in the chat")
    };
    let message = waiting::task::until_ok(TIMEOUT, error).await;
    waiting::task::until(TIMEOUT, "the workspace to be ready", || status(w) == WorkspaceStatus::Ready).await;
    message
}

#[tokio::test]
async fn uncommitted_changes_are_kept_and_the_chat_says_so() {
    let w = Working::new().await;
    asks_to_archive(&w).await;
    w.asked.on(|_: &protocol::worker::GitStatus| {
        let file = GitFile { path: "modified".into(), orig_path: None, status: ".M".into() };
        Some(Ok(GitStatus { files: vec![file], ..GitStatus::default() }))
    });

    assert!(failure(&w).await.contains("1 uncommitted change"));
    assert!(w.asked.requests::<RemoveWorkspace>().is_empty());
}

#[tokio::test]
async fn a_terminal_opened_during_the_reply_prevents_the_archive() {
    let w = Working::new().await;
    asks_to_archive(&w).await;
    let mut open = crate::hub::tests::terminal_in_w("terminal");
    open.workspace_id = workspace(&w);
    w.server.hub.terminal_open(open).await.unwrap();

    assert!(failure(&w).await.contains("terminal"));
}
