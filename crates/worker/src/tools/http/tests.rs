use std::sync::Arc;

use http_body_util::{BodyExt, Full};
use hyper::body::Bytes;
use hyper::header::{AUTHORIZATION, HOST, HeaderMap, HeaderValue, ORIGIN};
use hyper::{Method, StatusCode, Uri};
use protocol::client::{ApiError, ErrorCode};
use protocol::worker::{AskAnswer, AskReply, ToolsToken, WorkerAsk, WorkerFrame};
use serde_json::{Value, json};
use tokio::sync::mpsc;

use super::*;
use crate::asks::Asks;
use crate::tools::{Listing, Source};

const PORT: u16 = 50_123;

fn tools() -> Tools {
    with_listings().0
}

fn with_listings() -> (Tools, mpsc::Receiver<Listing>) {
    let (tools, received, _) = connected();
    (tools, received)
}

fn connected() -> (Tools, mpsc::Receiver<Listing>, mpsc::Receiver<crate::asks::QueuedAsk>) {
    let (listings, received) = mpsc::channel(1);
    let (frames, sent) = mpsc::channel(8);
    let tools = Tools::for_a_test(Arc::new(Asks::new(frames)));
    let caller = crate::tools::Caller {
        questions: agents::ChatQuestions::default(),
        listings,
        session_id: "s".into(),
        worktree: "/no/worktree".into(),
    };
    tools.admit(ToolsToken::new("token-s"), caller);
    (tools, received, sent)
}

fn sent_headers() -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert(HOST, HeaderValue::from_static("127.0.0.1:50123"));
    headers.insert(AUTHORIZATION, HeaderValue::from_static("Bearer token-s"));
    headers.insert(VERSION_HEADER, HeaderValue::from_static("2026-07-28"));
    headers.insert(METHOD_HEADER, HeaderValue::from_static("tools/list"));
    headers
}

fn list() -> Bytes {
    let meta = json!({ "io.modelcontextprotocol/protocolVersion": "2026-07-28" });
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": { "_meta": meta } });
    Bytes::from(body.to_string())
}

async fn post(tools: &Tools, headers: &HeaderMap, body: Bytes) -> (StatusCode, Bytes) {
    send(tools, &Method::POST, "/mcp", headers, body).await
}

async fn send(tools: &Tools, method: &Method, path: &str, headers: &HeaderMap, body: Bytes) -> (StatusCode, Bytes) {
    let uri: Uri = path.parse().unwrap();
    let response = respond(tools, PORT, method, &uri, headers, Full::new(body)).await;
    let status = response.status();
    (status, response.into_body().collect().await.unwrap().to_bytes())
}

#[tokio::test]
async fn an_authenticated_request_reaches_the_hub_and_the_run_sees_only_what_that_hub_lists() {
    let (tools, mut listings, mut sent) = connected();
    let headers = sent_headers();
    let reply =
        json!({"jsonrpc":"2.0","id":1,"result":{"tools":[{"name":"new_in_the_hub","inputSchema":{"type":"object"}}]}});
    let mut hub = async || {
        let frame = sent.recv().await.unwrap().frame;
        tools.asks.ask_again(None, true).await;
        assert_eq!(sent.try_recv().unwrap().frame, frame, "a reconnect keeps the same key and input");
        let WorkerFrame::Ask { id, session_id, ask: WorkerAsk::ForwardMcp(request), .. } = frame else { panic!() };
        assert_eq!(session_id.as_str(), "s");
        assert_eq!(request.body.as_bytes(), list());
        assert_eq!(request.headers.method, Said::Value("tools/list".into()));
        let answer = AskReply::Mcp(protocol::mcp::Response { status: 200, body: Some(reply.clone()) });
        tools.asks.answer(AskAnswer { answer: id, outcome: Ok(answer).into() });
        request.key
    };

    let ((status, body), first) = tokio::join!(post(&tools, &headers, list()), hub());

    assert_eq!(status, StatusCode::OK);
    assert_eq!(serde_json::from_slice::<Value>(&body).unwrap(), reply);
    let Listing::Tools { source, tools: listed, .. } = listings.try_recv().unwrap() else { panic!() };
    assert!(source == Source::BuiltIn("roundhouse".into()));
    assert_eq!(listed[0].name, "new_in_the_hub");

    let (_, second) = tokio::join!(post(&tools, &headers, list()), hub());
    assert_ne!(first, second, "a fresh POST has its own key even with the same JSON-RPC ID");
}

#[tokio::test]
async fn a_hub_that_predates_forwarding_cannot_supply_a_tool_list() {
    let (tools, mut listings, mut sent) = connected();
    let headers = sent_headers();
    let hub = async {
        let WorkerFrame::Ask { id, .. } = sent.recv().await.unwrap().frame else { panic!() };
        let error = ApiError::new(ErrorCode::Unsupported, "unknown ask");
        tools.asks.answer(AskAnswer { answer: id, outcome: Err(error).into() });
    };
    let ((status, body), ()) = tokio::join!(post(&tools, &headers, list()), hub);

    assert_eq!(status, StatusCode::OK);
    let reply: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(reply["id"], 1);
    assert!(reply["error"]["message"].as_str().unwrap().contains("Update the hub"));
    assert!(listings.try_recv().is_err());
}

#[tokio::test(start_paused = true)]
async fn a_call_whose_reply_never_arrives_warns_that_it_may_have_changed_something() {
    let (tools, _, _sent) = connected();
    let mut headers = sent_headers();
    headers.insert(METHOD_HEADER, HeaderValue::from_static("tools/call"));
    headers.insert("mcp-name", HeaderValue::from_static("new_tool"));
    let body = json!({"jsonrpc":"2.0","method":"tools/call","id":"call","params":{"name":"new_tool",
        "_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28"}}});

    let (status, response) = post(&tools, &headers, Bytes::from(body.to_string())).await;

    let reply: Value = serde_json::from_slice(&response).unwrap();
    assert_eq!(status, StatusCode::OK);
    assert_eq!(reply["id"], "call");
    assert_eq!(reply["result"]["isError"], true);
    assert!(reply["result"]["content"][0]["text"].as_str().unwrap().contains("may have succeeded"));
}

/// An agent sees each of the worker's servers as separate, each at its own path.
#[tokio::test]
async fn the_browsers_and_the_computers_tools_are_answered_at_their_own_paths() {
    let (tools, mut listings) = with_listings();

    for (path, first) in [("/browser", "navigate"), ("/computer", "open_app")] {
        let (status, body) = send(&tools, &Method::POST, path, &sent_headers(), list()).await;

        assert_eq!(status, StatusCode::OK, "{path}");
        let body: Value = serde_json::from_slice(&body).unwrap();
        let offered = body["result"]["tools"].as_array().unwrap();
        assert_eq!(offered[0]["name"], first, "{path}");
        let Listing::Tools { source, tools: catalog, .. } = listings.try_recv().unwrap() else { panic!() };
        assert!(source == Source::BuiltIn(path[1..].into()));
        assert_eq!(catalog.len(), offered.len());
        let listed = catalog.iter().find(|tool| tool.name == first).unwrap();
        assert_eq!(listed.description.as_deref(), offered[0]["description"].as_str());
        assert!(!listed.inputs.is_empty());
    }
}

struct NotToBeRead;

impl hyper::body::Body for NotToBeRead {
    type Data = Bytes;
    type Error = std::io::Error;

    fn poll_frame(
        self: std::pin::Pin<&mut Self>,
        _: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<Result<hyper::body::Frame<Bytes>, Self::Error>>> {
        panic!("the body was read");
    }
}

#[tokio::test]
async fn a_request_without_a_token_of_this_workers_is_refused_before_its_body_is_read() {
    let tools = tools();
    let mut wrong = sent_headers();
    wrong.insert(AUTHORIZATION, HeaderValue::from_static("Bearer someone-else"));
    let mut other_scheme = sent_headers();
    other_scheme.insert(AUTHORIZATION, HeaderValue::from_static("Basic token-s"));
    let mut none = sent_headers();
    none.remove(AUTHORIZATION);

    for (path, headers) in ["/mcp", "/browser", "/computer"]
        .into_iter()
        .flat_map(|path| [wrong.clone(), other_scheme.clone(), none.clone()].map(|headers| (path, headers)))
    {
        let uri: Uri = path.parse().unwrap();
        let response = respond(&tools, PORT, &Method::POST, &uri, &headers, NotToBeRead).await;

        assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{path}");
        assert_eq!(response.headers().get(hyper::header::WWW_AUTHENTICATE).unwrap(), "Bearer");
    }
}

#[tokio::test]
async fn a_request_from_a_web_page_or_by_another_name_is_forbidden() {
    let tools = tools();
    let mut from_a_page = sent_headers();
    from_a_page.insert(ORIGIN, HeaderValue::from_static("https://example.com"));
    let mut by_another_name = sent_headers();
    by_another_name.insert(HOST, HeaderValue::from_static("rebound.example.com:50123"));
    let mut another_port = sent_headers();
    another_port.insert(HOST, HeaderValue::from_static("127.0.0.1:80"));
    let mut localhost = sent_headers();
    localhost.insert(HOST, HeaderValue::from_static("LocalHost:50123"));

    for headers in [from_a_page, by_another_name, another_port] {
        assert_eq!(post(&tools, &headers, list()).await.0, StatusCode::FORBIDDEN, "{headers:?}");
    }
    assert_eq!(send(&tools, &Method::POST, "/browser", &localhost, list()).await.0, StatusCode::OK);
}

#[tokio::test]
async fn only_posts_to_its_paths_are_taken() {
    let tools = tools();

    let elsewhere = send(&tools, &Method::POST, "/other", &sent_headers(), list()).await.0;
    let get = send(&tools, &Method::GET, "/mcp", &sent_headers(), Bytes::new()).await.0;
    let delete = send(&tools, &Method::DELETE, "/mcp", &sent_headers(), Bytes::new()).await.0;
    let get_browser = send(&tools, &Method::GET, "/browser", &sent_headers(), Bytes::new()).await.0;

    assert_eq!(elsewhere, StatusCode::NOT_FOUND);
    assert_eq!((get, delete), (StatusCode::METHOD_NOT_ALLOWED, StatusCode::METHOD_NOT_ALLOWED));
    assert_eq!(get_browser, StatusCode::METHOD_NOT_ALLOWED);
}

#[tokio::test]
async fn a_body_too_large_is_refused() {
    let tools = tools();

    let (status, _) =
        post(&tools, &sent_headers(), Bytes::from(vec![b' '; Route::Roundhouse.max_body_bytes() + 1])).await;

    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
}

#[tokio::test]
async fn each_refusal_has_streamable_https_status() {
    let tools = tools();
    let mut mismatched = sent_headers();
    mismatched.insert(METHOD_HEADER, HeaderValue::from_static("tools/call"));
    let notification = Bytes::from_static(br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#);
    let unknown = json!({ "jsonrpc": "2.0", "id": 2, "method": "nothing/here",
        "params": { "_meta": { "io.modelcontextprotocol/protocolVersion": "2026-07-28" } } });
    let mut asking_unknown = sent_headers();
    asking_unknown.insert(METHOD_HEADER, HeaderValue::from_static("nothing/here"));

    assert_eq!(send(&tools, &Method::POST, "/computer", &mismatched, list()).await.0, StatusCode::BAD_REQUEST);
    assert_eq!(
        send(&tools, &Method::POST, "/computer", &sent_headers(), notification).await,
        (StatusCode::ACCEPTED, Bytes::new())
    );
    assert_eq!(
        send(&tools, &Method::POST, "/computer", &asking_unknown, Bytes::from(unknown.to_string())).await.0,
        StatusCode::NOT_FOUND
    );
}

#[test]
fn a_name_that_isnt_plain_ascii_is_read_from_base64() {
    assert_eq!(decoded("get_pull_request"), Said::Value("get_pull_request".into()));
    assert_eq!(decoded("=?base64?SGVsbG8sIOS4lueVjA==?="), Said::Value("Hello, 世界".into()));
    assert_eq!(decoded("=?base64?not base64?="), Said::Unreadable);
}
