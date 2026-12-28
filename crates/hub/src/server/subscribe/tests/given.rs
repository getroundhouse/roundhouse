use std::sync::Arc;

use protocol::client::listed::Listed;
use protocol::client::subscriptions::{Subject, Subscription};
use protocol::client::{ClientResponse, HubFrame, HubNotice, Outcome, Request};
use protocol::event::SessionEvent;
use protocol::model::{DiffComment, DiffSide, RunId};
use protocol::tail::Tail;
use protocol::terminal::TerminalPicture;
use test_worker::WorkerHandle;

use crate::hub::tests::writing;
use crate::hub::{Hub, TerminalWorker};
use crate::scheduling::SessionHandle;
use crate::server::tests::{Connection, the_chat, writes};

pub(super) struct Given {
    pub(super) hub: Arc<Hub>,
    pub(super) worker: WorkerHandle,
    pub(super) session: SessionHandle,
}

impl Given {
    pub(super) async fn new(dir: &std::path::Path) -> Self {
        let TerminalWorker { hub, worker } = TerminalWorker::with_terminal(dir).await;
        // Read once, so following `w` reads the same again, and changes nothing a client is sent.
        let _ = hub.workspace_pull_request("w".into()).await;
        let session = the_chat(&hub).await;
        Self { hub, worker, session }
    }

    pub(super) fn changes(&self) {
        self.hub.notify(comment_made(&self.hub, "why"));
        self.hub.notify(subagent_made(&self.hub));
        writes(&self.session, writing(RunId::new(1), "Reading the"));
        self.worker.write_terminal_output(&"t".into(), b"$ ls").unwrap();
    }
}

#[derive(Debug, Default, PartialEq)]
pub(super) struct ByKind {
    pub(super) notices: Vec<HubNotice>,
    pub(super) events: Vec<SessionEvent>,
    pub(super) tails: Vec<Tail>,
    pub(super) pictures: Vec<TerminalPicture>,
    pub(super) listed: Vec<Listed>,
}

impl ByKind {
    pub(super) fn of(sent: &[HubFrame]) -> Self {
        let mut kinds = Self::default();
        for frame in sent.iter().cloned() {
            match frame {
                HubFrame::Notice { notice, .. } => kinds.notices.push(notice),
                HubFrame::Event { event, .. } => kinds.events.push(event),
                HubFrame::Tail { tail, .. } => kinds.tails.push(tail),
                HubFrame::TerminalPicture { picture, .. } => kinds.pictures.push(picture),
                HubFrame::Listed { listed, .. } => kinds.listed.push(listed),
                frame @ (HubFrame::Reply { .. } | HubFrame::Delta { .. } | HubFrame::Terminal { .. }) => {
                    panic!("not sent here: {frame:?}")
                }
            }
        }
        kinds
    }
}

pub(super) async fn ok(connection: &mut Connection, id: u64, request: impl Request) -> ClientResponse {
    match connection.reply(id, &request.into_request()).await {
        Outcome::Response(response) => response,
        Outcome::Error(error) => panic!("call {id}: {error:?}"),
    }
}

pub(super) fn start(subscription_id: u64, subject: Subject) -> Subscription {
    Subscription::new(subscription_id, subject)
}

/// A comment made at a revision newer than any the hub has told of, so it's sent. A test sends it after something, as a
/// marker that a client sent it has been sent that too.
pub(super) fn comment_made(hub: &Hub, text: &str) -> HubNotice {
    HubNotice::Comment(DiffComment {
        id: "c".into(),
        workspace_id: "w".into(),
        path: "a.rs".into(),
        side: DiffSide::New,
        line: 1,
        range: None,
        text: text.into(),
        created_at_ms: 1,
        rev: crate::hub::tests::store_of(hub).next_rev().unwrap(),
    })
}

pub(super) fn subagent_made(hub: &Hub) -> HubNotice {
    let rev = crate::hub::tests::store_of(hub).next_rev().unwrap();
    HubNotice::Subagent(protocol::model::Subagent { rev, ..protocol::fixtures::subagent("c") })
}

pub(super) async fn mark(hub: &crate::hub::Hub, client: &mut Connection) {
    let marker = comment_made(hub, "after");
    hub.notify(marker.clone());
    let at_the_marker = |sent: &[HubFrame]| {
        sent.iter().any(|frame| matches!(frame, HubFrame::Notice { notice, .. } if *notice == marker))
    };
    client.until("the marker", at_the_marker).await;
}
