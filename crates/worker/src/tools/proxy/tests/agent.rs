use std::net::Ipv4Addr;
use std::sync::Arc;

use agents::HubToolServer;
use http_body_util::{BodyExt, Full};
use hyper::body::{Bytes, Incoming};
use hyper::client::conn::http1::SendRequest;
use hyper::header::{HOST, HeaderMap, HeaderName, HeaderValue};
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use protocol::worker::{AskAnswer, AskOutcome, ProxiedServer, ToolsToken, WorkerAsk, WorkerFrame};
use serde_json::Value;
use tokio::io::AsyncWriteExt;
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use tool_server_http::{KEY, Names};

use super::super::Upstream;
use crate::asks::Asks;
use crate::tools::{Caller, Listing, Tools};

pub(super) struct Agent {
    pub(super) tools: Arc<Tools>,
    pub(super) listings: mpsc::Receiver<Listing>,
    port: u16,
}

impl Agent {
    pub(super) async fn with(servers: Vec<ProxiedServer>) -> Self {
        Self::whose_hub(servers, |ask| panic!("{ask:?}")).await
    }

    pub(super) async fn whose_hub(
        servers: Vec<ProxiedServer>,
        answer: impl FnMut(WorkerAsk) -> AskOutcome + Send + 'static,
    ) -> Self {
        Self::reaching(servers, Upstream::default(), answer).await
    }

    pub(super) async fn looking_up(servers: Vec<ProxiedServer>, names: Names) -> Self {
        Self::reaching(servers, Upstream::looking_up(names), |ask| panic!("{ask:?}")).await
    }

    async fn reaching(
        servers: Vec<ProxiedServer>,
        upstream: Upstream,
        mut answer: impl FnMut(WorkerAsk) -> AskOutcome + Send + 'static,
    ) -> Self {
        let (frames, mut sent) = mpsc::channel(8);
        let mut tools = Tools::for_a_test(Arc::new(Asks::new(frames)));
        tools.proxy.upstream = upstream;
        let (listings, received) = mpsc::channel(8);
        let caller = Caller {
            questions: agents::ChatQuestions::default(),
            listings,
            session_id: "s".into(),
            worktree: "/no/worktree".into(),
        };
        tools.admit(ToolsToken::new("token-s"), caller);
        tools.proxy.set(servers);
        let tools = Arc::new(tools);
        let port = tools.serve(None).await.unwrap();
        let asks = Arc::clone(&tools.asks);
        tokio::spawn(async move {
            while let Some(queued) = sent.recv().await {
                let frame = queued.frame;
                let WorkerFrame::Ask { id, session_id, ask, .. } = frame else { panic!("{frame:?}") };
                assert_eq!(session_id.as_str(), "s");
                asks.answer(AskAnswer { answer: id, outcome: answer(ask) });
            }
        });
        Self { tools, port, listings: received }
    }

    pub(super) async fn path(&self) -> String {
        let addresses = self.tools.addresses().await.unwrap();
        let [HubToolServer { url, .. }] = &addresses.servers[..] else { panic!("{addresses:?}") };
        url.strip_prefix(&format!("http://127.0.0.1:{}", self.port)).unwrap().to_string()
    }

    /// An empty value in `headers` takes that header off.
    pub(super) async fn request(
        &self,
        method: Method,
        path: &str,
        headers: &[(&'static str, &str)],
        body: impl Into<Bytes>,
    ) -> Response<Incoming> {
        self.keeping(method, path, headers, body).await.unwrap().0
    }

    /// The connection stays open while what's returned with the answer is held. An error where the worker didn't take
    /// the connection.
    pub(super) async fn keeping(
        &self,
        method: Method,
        path: &str,
        headers: &[(&'static str, &str)],
        body: impl Into<Bytes>,
    ) -> hyper::Result<(Response<Incoming>, SendRequest<Full<Bytes>>)> {
        let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, self.port)).await.unwrap();
        let (mut sender, connection) = hyper::client::conn::http1::handshake(TokioIo::new(stream)).await?;
        tokio::spawn(connection);
        let mut request = Request::new(Full::new(body.into()));
        *request.method_mut() = method;
        *request.uri_mut() = path.parse().unwrap();
        let host = format!("127.0.0.1:{}", self.port);
        let sent = [(HOST.as_str(), host.as_str()), ("authorization", "Bearer token-s")];
        for (name, value) in sent.into_iter().chain(headers.iter().copied()) {
            let name = HeaderName::from_bytes(name.as_bytes()).unwrap();
            if value.is_empty() {
                request.headers_mut().remove(name);
            } else {
                request.headers_mut().insert(name, HeaderValue::from_str(value).unwrap());
            }
        }
        Ok((sender.send_request(request).await?, sender))
    }

    pub(super) async fn raw(&self, method: &Method, path: &str, body: &str) -> TcpStream {
        let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, self.port)).await.unwrap();
        let headers = format!("Host: 127.0.0.1:{}\r\nAuthorization: Bearer token-s", self.port);
        let request = format!("{method} {path} HTTP/1.1\r\n{headers}\r\nContent-Length: {}\r\n\r\n{body}", body.len());
        stream.write_all(request.as_bytes()).await.unwrap();
        stream
    }

    pub(super) async fn post(&self, body: impl Into<Bytes>) -> Answer {
        Answer::of(self.request(Method::POST, &self.path().await, &[], body).await).await
    }

    pub(super) async fn get(&self) -> Answer {
        Answer::of(self.request(Method::GET, &self.path().await, &[], "").await).await
    }
}

/// None of it may have the key, or what the server's URL has in its query.
#[derive(Debug)]
pub(super) struct Answer {
    pub(super) status: StatusCode,
    pub(super) headers: HeaderMap,
    pub(super) body: String,
}

impl Answer {
    pub(super) async fn of(response: Response<Incoming>) -> Self {
        let (parts, body) = response.into_parts();
        let body = String::from_utf8(body.collect().await.unwrap().to_bytes().to_vec()).unwrap();
        let answer = Self { status: parts.status, headers: parts.headers, body };
        let all = format!("{answer:?}");
        assert!(!all.contains(KEY) && !all.contains("made-up"), "{all}");
        answer
    }

    pub(super) fn header(&self, name: &str) -> &str {
        self.headers[name].to_str().unwrap()
    }

    pub(super) fn error(&self) -> (Value, String) {
        assert_eq!((self.status, self.header("content-type")), (StatusCode::OK, "application/json"), "{self:?}");
        let body: Value = serde_json::from_str(&self.body).unwrap();
        assert_eq!((&body["jsonrpc"], &body["error"]["code"]), (&"2.0".into(), &(-32603).into()), "{body}");
        (body["id"].clone(), body["error"]["message"].as_str().unwrap().to_string())
    }
}
