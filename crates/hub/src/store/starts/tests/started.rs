//! A start `store_with_session`'s chat `s` asked for, of `w-lisbon`, at each step of its making.

use std::path::Path;

use protocol::fixtures::start_follow;
use protocol::model::{
    AgentKind, AskKey, FollowEnd, QueuedPrompt, SessionId, SetupStatus, StartedBy, Workspace, WorkspaceId,
    WorkspaceStatus,
};
use protocol::prompt::{Prompt, PromptFrom};

use super::super::pending::{pending_on, set_pending_on};
use super::super::{PendingStart, StartRecorded};
use crate::store::tests::{idle_session, store_with_session};
use crate::store::{Queued, Store, WorkspacePlacement, lock};

pub(super) fn lisbon() -> Workspace {
    Workspace {
        name: "lisbon".into(),
        branch: "lisbon".into(),
        status: WorkspaceStatus::Creating,
        setup: SetupStatus::NotStarted,
        started_by: StartedBy::Session { session_id: "s".into(), call: Some("toolu_f".into()) },
        ..protocol::fixtures::workspace("w-lisbon")
    }
}

pub(super) fn start() -> PendingStart {
    PendingStart {
        follow: "f".into(),
        prompt: "Make the build faster".into(),
        agent: AgentKind::Claude,
        model: None,
        effort: None,
        mode: None,
        session: None,
    }
}

pub(super) fn key(call: &str) -> AskKey {
    call.into()
}

pub(super) fn record(store: &Store, workspace: &Workspace, call: &str) -> Option<StartRecorded> {
    let follow = protocol::model::Follow { call: Some(call.into()), ..start_follow("f", workspace.id.as_str()) };
    let placement = WorkspacePlacement::local_checkout("/repo");
    store.record_start(workspace, &placement, &start(), &follow, &key(call)).unwrap()
}

/// `store_with_session`'s chat `s` started `w-lisbon`, which is being made.
pub(super) fn started(dir: &Path) -> Store {
    let store = store_with_session(dir);
    let recorded = record(&store, &lisbon(), "toolu_f");
    assert!(matches!(recorded, Some(StartRecorded::Started { .. })), "{recorded:?}");
    store
}

pub(super) fn lisbon_id() -> WorkspaceId {
    "w-lisbon".into()
}

pub(super) fn chat() -> SessionId {
    "s-lisbon".into()
}

pub(super) fn pending(store: &Store) -> Option<PendingStart> {
    pending_on(&lock(&store.writer), &lisbon_id()).unwrap()
}

/// Made, before its chat is recorded.
pub(super) fn made(store: &Store) {
    store.workspace_ready(&lisbon_id(), "/w-lisbon", &"lisbon".into(), "main").unwrap();
}

/// Made, with its chat `s-lisbon` recorded, before the prompt is queued.
pub(super) fn with_its_chat(store: &Store) {
    made(store);
    let mut chat = idle_session(1);
    (chat.session.id, chat.session.workspace_id) = (self::chat(), lisbon_id());
    store.insert_session(&chat, None).unwrap();
    let start = PendingStart { session: Some(self::chat()), ..start() };
    set_pending_on(&lock(&store.writer), &lisbon_id(), Some(&start)).unwrap();
}

/// Its setup ended, so the prompt is queued in its chat, and nothing more is kept for the start to send.
pub(super) fn with_its_prompt_queued(store: &Store) {
    with_its_chat(store);
    let from = PromptFrom::Session { session: "s".into() };
    let prompt = QueuedPrompt {
        client_msg_id: start().prompt_id(),
        prompt: Prompt::new(start().prompt),
        from,
        compaction: None,
    };
    let Queued::Done(_) = store.queue_prompt(&chat(), &prompt).unwrap() else { panic!("refused") };
    set_pending_on(&lock(&store.writer), &lisbon_id(), None).unwrap();
}

/// What the asking chat's queue has been told.
pub(super) fn told(store: &Store) -> Vec<String> {
    let queue = store.queue(&"s".into()).unwrap();
    queue.into_iter().filter(|queued| !queued.from.is_person()).map(|queued| queued.prompt.text).collect()
}

pub(super) fn how_it_ended(store: &Store) -> Option<FollowEnd> {
    store.follow(&"f".into()).unwrap().ended.map(|ended| ended.how)
}
