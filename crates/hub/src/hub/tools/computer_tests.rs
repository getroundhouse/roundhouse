//! A chat's worker asks before each use of an app, which the hub allows only while computer use is on.

use std::sync::Arc;

use protocol::client::{ApiError, ErrorCode};
use protocol::model::{HubSettings, HubSettingsChange, SessionId, WorkspaceId};
use protocol::worker::{AskReply, ComputerAllowed, UseComputer, WorkerAsk};

use super::super::Hub;
use crate::hub::stand_in_workers::{a_chat, hub_with_stand_in_workers};
use crate::worker_link::WorkerLink;

async fn turn(hub: &Arc<Hub>, on: bool) -> Result<HubSettings, ApiError> {
    hub.hub_configure(HubSettingsChange { computer_on: Some(on), ..HubSettingsChange::default() }).await
}

async fn ask(hub: &Arc<Hub>, workspace: &WorkspaceId, chat: &SessionId) -> Result<AskReply, ApiError> {
    let ask = WorkerAsk::Computer(UseComputer {});
    hub.answer_ask(workspace, &WorkerLink::unconnected(), chat.clone(), ask).await
}

fn refused(answer: Result<AskReply, ApiError>) -> String {
    let refused = answer.expect_err("allowed");
    assert_eq!(refused.code, ErrorCode::Unavailable, "{refused:?}");
    refused.message
}

/// Each use is asked first, so turning it off refuses a running agent's next one.
#[tokio::test]
async fn a_chat_uses_apps_only_while_computer_use_is_on() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, _) = hub_with_stand_in_workers(dir.path());
    let (w, chat) = a_chat(&hub).await;

    let at_first = ask(&hub, &w.id, &chat.id).await;
    turn(&hub, true).await.unwrap();
    let on = ask(&hub, &w.id, &chat.id).await;
    turn(&hub, false).await.unwrap();
    let off = ask(&hub, &w.id, &chat.id).await;

    assert_eq!(on.unwrap(), AskReply::Computer(ComputerAllowed {}));
    assert!(refused(at_first).contains("Computer use is off"));
    assert!(refused(off).contains("Computer use is off"));
}
