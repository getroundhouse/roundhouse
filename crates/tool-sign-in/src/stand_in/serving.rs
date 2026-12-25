use std::convert::Infallible;
use std::sync::Arc;

use http::Request;
use http::header::AUTHORIZATION;
use http_body_util::BodyExt as _;
use hyper::body::Incoming;
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper_util::rt::TokioIo;
use parking_lot::Mutex;
use protocol::model::ToolServerUrl;
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::task::{JoinHandle, JoinSet};
use url::Url;

use super::authorization::{sends_back, visited};
use super::replies::{Reply, said, status};
use super::script::{Asks, Query, Script, ServerMetadataAt, Wants};
use super::tokens::Tokens;
use super::{Asked, metadata, registering};
use crate::AuthorizationPage;
use crate::failure::host_of;

/// Dropping the stand-in stops the listener and any pending replies, even on a shared runtime.
pub struct StandIn {
    state: Arc<State>,
    serving: JoinHandle<()>,
}

impl Drop for StandIn {
    fn drop(&mut self) {
        self.serving.abort();
    }
}

struct State {
    at: Addresses,
    script: Mutex<Script>,
    tokens: Mutex<Tokens>,
    asked: Mutex<Vec<Asked>>,
}

pub(super) struct Addresses {
    pub(super) host: String,
}

impl Addresses {
    fn server(&self, script: &Script) -> String {
        match script.query {
            Query::None => format!("{}/mcp", self.host),
            Query::Repeated(query) | Query::LeftOut(query) => format!("{}/mcp?{query}", self.host),
        }
    }

    pub(super) fn resource(&self, script: &Script) -> String {
        if matches!(script.server_metadata_at, ServerMetadataAt::ItsHost | ServerMetadataAt::SaidAtItsHost) {
            return self.host.clone();
        }
        match script.query {
            Query::None | Query::Repeated(_) => self.server(script),
            Query::LeftOut(_) => format!("{}/mcp", self.host),
        }
    }

    pub(super) fn issuer(&self, script: &Script) -> String {
        format!("{}{}", self.host, script.issuer_path)
    }
}

impl StandIn {
    pub async fn with(script: Script) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let at = Addresses { host: format!("http://{}", listener.local_addr().unwrap()) };
        let (tokens, asked) = (Mutex::default(), Mutex::default());
        let state = Arc::new(State { at, script: Mutex::new(script), tokens, asked });
        let shared = state.clone();
        let serving = tokio::spawn(async move {
            let mut connections = JoinSet::new();
            loop {
                let (stream, _) = listener.accept().await.unwrap();
                let state = shared.clone();
                let service = service_fn(move |request| {
                    let state = state.clone();
                    async move { Ok::<_, Infallible>(state.answer(request).await) }
                });
                // One that breaks off is the client's to notice.
                connections.spawn(http1::Builder::new().serve_connection(TokioIo::new(stream), service));
                while connections.try_join_next().is_some() {}
            }
        });
        Self { state, serving }
    }

    pub fn server(&self) -> ToolServerUrl {
        ToolServerUrl::typed(&self.state.at.server(&self.state.script.lock())).unwrap()
    }

    pub fn issuer(&self) -> String {
        self.state.at.issuer(&self.state.script.lock())
    }

    pub fn issuer_host(&self) -> String {
        host_of(&self.issuer()).unwrap()
    }

    pub fn change(&self, change: impl FnOnce(&mut Script)) {
        change(&mut self.state.script.lock());
    }

    pub fn register_client(&self, redirect: String) -> String {
        self.state.tokens.lock().register(vec![redirect])
    }

    pub fn end_access_tokens(&self) {
        self.state.tokens.lock().end_access();
    }

    pub fn forget_clients(&self) {
        self.state.tokens.lock().forget_clients();
    }

    pub fn sends_back(&self, page: &AuthorizationPage) -> bool {
        let page = Url::parse(page.as_str()).unwrap();
        sends_back(&page, &self.state.script.lock(), &self.state.tokens.lock())
    }

    /// Has the person do on `page` what the script says, and gives the query of the address they're sent back to.
    pub fn visit(&self, page: &AuthorizationPage) -> String {
        let page = Url::parse(page.as_str()).unwrap();
        assert!(page.as_str().starts_with(&self.state.at.host), "the page is on the stand-in's host");
        visited(&page, &self.state.script.lock(), &self.state.at, &mut self.state.tokens.lock())
    }

    /// In the order they came.
    pub fn asked(&self) -> Vec<Asked> {
        self.state.asked.lock().clone()
    }

    pub fn asked_for(&self, line: &str) -> Vec<Asked> {
        self.asked().into_iter().filter(|asked| asked.line == line).collect()
    }
}

impl State {
    async fn answer(&self, request: Request<Incoming>) -> Reply {
        let (head, body) = request.into_parts();
        let body = String::from_utf8(body.collect().await.unwrap().to_bytes().to_vec()).unwrap();
        let path = head.uri.path().to_string();
        let asked = Asked { line: format!("{} {path}", head.method), headers: head.headers, body };
        self.asked.lock().push(asked.clone());
        let script = self.script.lock().clone();
        match asked.line.as_str() {
            "POST /mcp" => {
                if let Some(gate) = &script.server_after {
                    gate.opened().await;
                }
                self.mcp(&asked, &script)
            }
            "POST /token" => {
                let reply = self.tokens.lock().answer(&asked, &script);
                if let Some(gate) = &script.answers_after {
                    gate.opened().await;
                }
                reply
            }
            "POST /register" => {
                let reply = registering::answer(&asked, &script, &mut self.tokens.lock());
                if let Some(gate) = &script.answers_after {
                    gate.opened().await;
                }
                reply
            }
            _ => metadata::at(&path, &script, &self.at).await.unwrap_or_else(|| status(404)),
        }
    }

    fn mcp(&self, asked: &Asked, script: &Script) -> Reply {
        let message: Value = serde_json::from_str(&asked.body).unwrap();
        if script.refuses_method.is_some_and(|refused| message["method"] == refused) {
            return status(400);
        }
        if let Asks::Answers(answered) = script.asks {
            return status(answered);
        }
        let token = asked.headers.get(AUTHORIZATION).and_then(|value| value.to_str().ok()?.strip_prefix("Bearer "));
        let allowed = token.and_then(|token| self.tokens.lock().allowed(token));
        if script.asks != Asks::Nothing && allowed.is_none() {
            return metadata::unauthorized(script, &self.at);
        }
        let tool = message["params"]["name"].as_str();
        let lacks = |wants: &&Wants| {
            tool == Some(wants.tool) && !allowed.as_ref().is_some_and(|allowed| allowed.has(wants.scope))
        };
        if let Some(Wants { scope, .. }) = script.wants.iter().find(lacks) {
            return metadata::forbidden(scope);
        }
        let result = match message["method"].as_str() {
            Some("tools/list") => json!({"tools": [{"name": "find_issue"}, {"name": "close_issue"}]}),
            Some("tools/call") if tool == Some("close_issue") => {
                json!({"content": [{"type": "text", "text": "Closed issue 7"}]})
            }
            Some("tools/call") => json!({"content": [{"type": "text", "text": "Found issue 7"}]}),
            _ => json!({}),
        };
        said(200, &json!({"jsonrpc": "2.0", "id": message["id"], "result": result}))
    }
}
