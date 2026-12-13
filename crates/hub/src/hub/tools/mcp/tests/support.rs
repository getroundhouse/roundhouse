use std::sync::Arc;

use protocol::mcp::{Answer, Headers, Reply};
use protocol::worker::{AskReply, ForwardMcp, WorkerAsk};
use serde_json::Value;

use super::super::{Caller, wire};
use crate::hub::Hub;
use crate::hub::tests::hub_in;
use crate::worker_link::WorkerLink;

pub(super) struct Server {
    pub(super) hub: Arc<Hub>,
    pub(super) link: Arc<WorkerLink>,
    pub(super) dir: tempfile::TempDir,
}

impl Server {
    pub(super) fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        Self { hub: hub_in(dir.path()), link: WorkerLink::unconnected(), dir }
    }

    pub(super) async fn serve(&self, headers: &Headers, body: &[u8]) -> Reply {
        let session = self.hub.session_get("s".into()).await.unwrap();
        let caller = Caller { hub: &self.hub, session: &session, link: &self.link, key: crate::hub::new_id().into() };
        wire::serve(&caller, headers, body).await
    }

    pub(super) async fn forward(&self, key: &str, headers: Headers, body: &[u8]) -> Value {
        let ask = ForwardMcp { key: key.into(), headers, body: String::from_utf8(body.to_vec()).unwrap() };
        let reply = self.hub.answer_ask(&"w".into(), &self.link, "s".into(), WorkerAsk::ForwardMcp(ask)).await.unwrap();
        let AskReply::Mcp(response) = reply else { panic!("expected an MCP reply") };
        assert_eq!(response.status, 200, "{response:?}");
        response.body.unwrap()
    }
}

pub(super) async fn answered(server: &Server, headers: &Headers, body: &[u8]) -> Answer {
    let Reply::Answer(answer) = server.serve(headers, body).await else { panic!("a request is answered") };
    answer
}
