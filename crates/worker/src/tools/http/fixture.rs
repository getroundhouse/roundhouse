//! The daemon's loopback tests supply a synthetic launch while Worker 7 has no agent service.
//! Drive the HTTP handler directly so the test can replace a launch as the body arrives.

use std::io;
use std::path::PathBuf;
use std::sync::Arc;

use agents::AgentProcess;
use http_body_util::{BodyExt, Full};
use hyper::Request;
use hyper::body::Bytes;
use hyper::header::{AUTHORIZATION, HOST};
use protocol::Build;
use protocol::model::{RunId, SessionId};
use protocol::worker::ToolsToken;
use serde_json::Value;
use tokio::sync::{oneshot, watch};

use super::connection::{METHOD_HEADER, VERSION_HEADER, respond};
use crate::HubLinkV7;
use crate::tools::{Caller, ComputerHelper, Computers, Tools};

pub struct TestToolsV7(Tools<watch::Receiver<Option<HubLinkV7>>>);

impl TestToolsV7 {
    pub fn new(
        connected: watch::Receiver<Option<HubLinkV7>>,
        helper: ComputerHelper,
        machine: process::Environment,
        records: PathBuf,
    ) -> Self {
        let computers = Computers::new(helper, machine, records, computer::Limits::PRODUCT);
        Self(Tools::new(connected, Build::UNSTAMPED, computers))
    }

    pub fn launch(
        &self,
        session_id: SessionId,
        run: RunId,
        process: Arc<dyn AgentProcess>,
    ) -> (ToolsToken, impl Drop + use<>) {
        let caller = self.0.admit(
            ToolsToken::new("session"),
            Caller {
                questions: agents::ChatQuestions::default(),
                listings: tokio::sync::mpsc::channel(1).0,
                session_id,
                worktree: PathBuf::new(),
            },
        );
        let lease = self.0.computers.lease(caller, run);
        lease.started(process);
        (lease.token(), lease)
    }

    /// Delay acting on a received reply outside the RPC deadline.
    pub fn pause_after_reply(&self) -> (oneshot::Receiver<()>, oneshot::Sender<()>) {
        let (decided, decision) = oneshot::channel();
        let (resume, resumed) = oneshot::channel();
        *self.0.computers.pause.lock() = Some((decided, resumed));
        (decision, resume)
    }

    pub async fn queued(&self) {
        self.0.computers.queued.notified().await;
    }

    pub async fn post(
        &self,
        token: &ToolsToken,
        name: &str,
        arguments: Value,
        mut on_body: impl FnMut(),
    ) -> io::Result<(u16, Bytes)> {
        let params = serde_json::json!({"name":name,"arguments":arguments});
        let body = Bytes::from(protocol::fixtures::mcp::request("tools/call", &params));
        let request = Request::post("/computer")
            .header(HOST, "127.0.0.1:50123")
            .header(AUTHORIZATION, format!("Bearer {}", token.as_str()))
            .header(VERSION_HEADER, protocol::mcp::VERSION)
            .header(METHOD_HEADER, "tools/call")
            .header("mcp-name", name)
            .body(Full::new(body))
            .map_err(io::Error::other)?;
        let (parts, body) = request.into_parts();
        let body = body.map_frame(move |frame| {
            on_body();
            frame
        });
        let response = respond(&self.0, 50123, &parts.method, &parts.uri, &parts.headers, body).await;
        let status = response.status().as_u16();
        let body = response.into_body().collect().await.map_err(io::Error::other)?;
        Ok((status, body.to_bytes()))
    }
}
