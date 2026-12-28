use std::sync::Arc;

use protocol::attachment::{Attachment, AttachmentFile, MediaType};
use protocol::model::{AgentKind, SessionId};
use protocol::prompt::ModelSelection;
use protocol::worker::preparation::PrepareRefusal;
use protocol::worker::sessions::{LaunchRequest, Opening};
use rrpc::Error;

use super::super::super::State;
use super::super::super::tests::config;
use super::super::launching::Ready;
use super::super::worker_ending::delivery;
use super::chat::{Chat, Revisions};
use crate::session::{ConnectedSessions, OpenSessions, PreparedChat};

fn chat(room: &std::path::Path, ready: Result<Ready, String>, files: Vec<AttachmentFile>) -> Chat {
    let state = Arc::new(State::new(config(room), tokio::sync::watch::channel(None).1));
    Chat { state, session: "s".into(), agent: AgentKind::Claude, ready, files }
}

fn unprepared(room: &std::path::Path) -> Arc<dyn PreparedChat> {
    Arc::new(chat(room, Err("no login".into()), Vec::new()))
}

#[tokio::test]
async fn a_chats_newest_preparation_wins_until_another_connection_makes_its_first() {
    let room = tempfile::tempdir().unwrap();
    let (sessions, id) = (Arc::new(OpenSessions::default()), SessionId::from("s"));
    let (first, revisions) = (sessions.connect(), Revisions::default());
    let finish = |chats: &ConnectedSessions, revisions: &Revisions, revision| {
        revisions.finish(chats, id.clone(), revision, unprepared(room.path()))
    };

    revisions.begin(&id, 4).unwrap();
    revisions.begin(&id, 5).unwrap();
    assert_eq!(revisions.begin(&id, 4), Err(PrepareRefusal::Superseded));
    assert_eq!(finish(&first, &revisions, 4), Err(PrepareRefusal::Superseded), "its download ended after 5 began");
    assert_eq!(finish(&first, &revisions, 5), Ok(()));
    let (next, again) = (sessions.connect(), Revisions::default());
    again.begin(&id, 1).unwrap();
    assert_eq!(finish(&next, &again, 1), Ok(()));
    assert_eq!(finish(&first, &revisions, 5), Err(PrepareRefusal::Superseded), "its connection has gone");
    sessions.close();
    assert_eq!(finish(&next, &again, 1), Err(PrepareRefusal::Stopping));
}

#[tokio::test]
async fn a_delivery_for_another_agent_or_with_a_file_that_wasnt_placed_is_refused() {
    let room = tempfile::tempdir().unwrap();
    let attachment =
        |id: &str| Attachment { id: id.into(), name: "notes.txt".into(), media_type: MediaType::Text, size_bytes: 1 };
    let placed = AttachmentFile { attachment: attachment("placed"), path: "/placed".into() };
    let chat = chat(room.path(), Err("no login".into()), vec![placed.clone()]);
    let protocol::worker::sessions::PromptDelivery { opening, .. } = delivery("a");
    let request = |agent, opening: Opening| {
        let selection = ModelSelection { agent, ..ModelSelection::execution(&protocol::fixtures::session("s")) };
        LaunchRequest { selection, opening }
    };

    assert_eq!(chat.files(vec![attachment("placed")]).unwrap(), [placed]);
    assert!(matches!(chat.files(vec![attachment("placed"), attachment("missing")]), Err(Error::Conflict)));
    assert!(matches!(chat.launch(request(AgentKind::Codex, opening.clone())), Err(Error::Conflict)));
    assert!(chat.launch(request(AgentKind::Claude, opening)).is_ok(), "why it can't launch comes with the launch");
}
