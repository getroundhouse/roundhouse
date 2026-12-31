use std::sync::Arc;
use std::time::Duration;

use futures_util::{FutureExt, stream};
use http_body_util::{BodyExt, Full, StreamBody};
use hyper::body::{Bytes, Frame};
use hyper::header::{AUTHORIZATION, HOST, HeaderMap, HeaderValue, ORIGIN};
use hyper::{Method, StatusCode, Uri};
use protocol::model::RunId;
use protocol::worker::ToolsToken;
use protocol::worker::computer::Permission;
use serde_json::{Value, json};
use tokio::sync::mpsc;

use super::*;
use crate::tools::http::connection::READ_TIMEOUT;
use crate::tools::stand_in_hub::{Answered, Asked, Hub};
use crate::tools::{Caller, Lease, Listing, Source};

pub(super) const PORT: u16 = 50_123;

fn tools() -> Tools {
    with_listings().0
}

fn with_listings() -> (Tools, mpsc::Receiver<Listing>) {
    let (tools, received, _) = connected();
    (tools, received)
}

pub(super) fn connected() -> (Tools, mpsc::Receiver<Listing>, Hub) {
    let (listings, received) = mpsc::channel(1);
    let (calls, hub) = Hub::connected();
    let tools = Tools::for_a_test(calls);
    let caller = Caller { listings, ..Caller::for_a_test("s") };
    tools.admit(ToolsToken::new("token-s"), caller);
    (tools, received, hub)
}

pub(super) fn sent_headers() -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert(HOST, HeaderValue::from_static("127.0.0.1:50123"));
    headers.insert(AUTHORIZATION, HeaderValue::from_static("Bearer token-s"));
    headers.insert(VERSION_HEADER, HeaderValue::from_static("2026-07-28"));
    headers.insert(METHOD_HEADER, HeaderValue::from_static("tools/list"));
    headers
}

fn computer(tools: &Tools) -> (Lease, HeaderMap) {
    let caller = tools.caller_for(&ToolsToken::new("token-s")).unwrap();
    let lease = tools.computers.lease(caller, RunId::new(1));
    let mut headers = sent_headers();
    let authorization = format!("Bearer {}", lease.token().as_str());
    headers.insert(AUTHORIZATION, HeaderValue::from_str(&authorization).unwrap());
    (lease, headers)
}

pub(super) fn list() -> Bytes {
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
async fn a_body_read_during_the_next_turn_keeps_the_turn_at_authentication_even_on_retry() {
    for observed in [None, Some(1)] {
        let (calls, mut hub) = Hub::connected();
        let tools = Tools::for_a_test(calls);
        let (turns, turn) = tokio::sync::watch::channel(observed);
        tools.admit(ToolsToken::new("token-s"), Caller { turn, ..Caller::for_a_test("s") });
        let body = Full::new(list()).map_frame(|frame| {
            turns.send_replace(Some(2));
            frame
        });
        let uri = "/mcp".parse().unwrap();
        let headers = sent_headers();
        let reply = async {
            let first = hub.next().await;
            assert_eq!(*turns.borrow(), Some(2));
            hub.reconnect();
            let again = hub.next().await;
            assert_eq!(first.asked, again.asked);
            let Asked::Mcp(request) = &again.asked else { panic!("expected a forwarded POST") };
            assert_eq!(request.turn, observed);
            again.answer(Answered::Mcp(protocol::mcp::Response { status: 200, body: None }));
        };
        let (response, ()) = tokio::join!(respond(&tools, PORT, &Method::POST, &uri, &headers, body), reply);
        assert_eq!(response.status(), StatusCode::OK);
    }
}

#[tokio::test]
async fn an_authenticated_request_reaches_the_hub_and_the_run_sees_only_what_that_hub_lists() {
    let (tools, mut listings, mut hub) = connected();
    let headers = sent_headers();
    let reply =
        json!({"jsonrpc":"2.0","id":1,"result":{"tools":[{"name":"new_in_the_hub","inputSchema":{"type":"object"}}]}});
    let mut answering = async || {
        let lost = hub.next().await;
        hub.reconnect();
        let call = hub.next().await;
        assert_eq!(call.asked, lost.asked, "a reconnect keeps the same key and input");
        assert_eq!(call.agent(), ("s", 1));
        let Asked::Mcp(request) = call.asked.clone() else { panic!("{:?}", call.asked) };
        assert_eq!(request.body.as_bytes(), list());
        assert_eq!(request.headers.method, Said::Value("tools/list".into()));
        call.answer(Answered::Mcp(protocol::mcp::Response { status: 200, body: Some(reply.clone()) }));
        request.key
    };

    let ((status, body), first) = tokio::join!(post(&tools, &headers, list()), answering());

    assert_eq!(status, StatusCode::OK);
    assert_eq!(serde_json::from_slice::<Value>(&body).unwrap(), reply);
    let Listing::Tools { source, tools: listed, .. } = listings.try_recv().unwrap() else { panic!() };
    assert!(source == Source::BuiltIn("roundhouse".into()));
    assert_eq!(listed[0].name, "new_in_the_hub");

    let (_, second) = tokio::join!(post(&tools, &headers, list()), answering());
    assert_ne!(first, second, "a fresh POST has its own key even with the same JSON-RPC ID");
}

#[tokio::test(start_paused = true)]
async fn a_call_whose_reply_never_arrives_warns_that_it_may_have_changed_something() {
    let (tools, _, _hub) = connected();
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

    let (_lease, launch) = computer(&tools);
    for (path, first, headers) in [("/browser", "navigate", sent_headers()), ("/computer", "open_app", launch)] {
        let (status, body) = send(&tools, &Method::POST, path, &headers, list()).await;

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

fn opening(mut headers: HeaderMap) -> (HeaderMap, Bytes) {
    headers.insert(METHOD_HEADER, HeaderValue::from_static("tools/call"));
    headers.insert("mcp-name", HeaderValue::from_static("open_app"));
    let params = json!({"name":"open_app","arguments":{"app":"TextEdit"}});
    let request = protocol::fixtures::mcp::request("tools/call", &params);
    (headers, Bytes::from(request))
}

#[tokio::test(start_paused = true)]
async fn an_agent_replaced_while_the_body_arrives_cannot_ask_as_its_successor() {
    let (tools, _, mut hub) = connected();
    let (lease, headers) = computer(&tools);
    lease.started(Arc::new(agents::testing::Process::default()));
    let (headers, request) = opening(headers);
    let mut replacement = None;
    let body = Full::new(request).map_frame(|frame| {
        let caller = tools.admit(ToolsToken::new("token-s"), Caller::for_a_test("s"));
        let next = tools.computers.lease(caller, RunId::new(2));
        next.started(Arc::new(agents::testing::Process::default()));
        replacement = Some(next);
        frame
    });

    let response = respond(&tools, PORT, &Method::POST, &Uri::from_static("/computer"), &headers, body).await;

    assert!(replacement.is_some());
    assert_eq!(response.status(), StatusCode::OK);
    let body = response.into_body().collect().await.unwrap().to_bytes();
    let reply: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(reply["result"]["isError"], true);
    assert!(hub.heard_nothing_more(), "the old agent asked for permission");
    assert!(reply["result"]["content"][0]["text"].as_str().unwrap().contains("isn't running"), "{reply}");
}

/// Keep each HTTP request at the hub until the new helper opens a window. Poll it again only
/// once its reply is ready, so starting a helper never races the hub's deadline.
#[tokio::test]
async fn late_permission_and_refusal_cannot_open_or_close_windows_on_the_next_agents_helper() {
    let dir = tempfile::tempdir().unwrap();
    let (mut tools, _, mut hub) = connected();
    tools.computers = Arc::new(crate::tools::Computers::stand_in(dir.path().to_owned()));
    let open = ::computer::Action::Open { app: "TextEdit".into(), files: vec![] };
    let (old, headers) = computer(&tools);
    old.started(Arc::new(agents::testing::Process::default()));
    let original = tools.computers.caller_for(&old.token()).unwrap();
    tools.computers.act(&original, open.clone()).await.unwrap();
    let (headers, request) = opening(headers);
    let mut pending = Vec::new();
    for permission in [Permission::Allowed, Permission::Disabled] {
        let mut call = Box::pin(send(&tools, &Method::POST, "/computer", &headers, request.clone()));
        let asked = tokio::select! {
            reply = &mut call => panic!("answered before permission: {reply:?}"),
            asked = hub.next() => asked,
        };
        assert_eq!(asked.asked, Asked::Computer);
        pending.push((asked, permission, call));
    }
    drop(old);
    waiting::task::wait("the first helper to exit", || std::fs::read_dir(dir.path()).unwrap().next().is_none()).await;
    let caller = tools.admit(ToolsToken::new("token-s"), Caller::for_a_test("s"));
    let next = tools.computers.lease(caller.clone(), RunId::new(2));
    next.started(Arc::new(agents::testing::Process::default()));
    tools.computers.act(&caller, open).await.unwrap();

    for (asked, permission, call) in pending {
        let expected = if permission == Permission::Allowed { "isn't running" } else { "didn't allow it" };
        asked.answer(Answered::Computer(permission));
        let (status, body) = call.await;
        assert_eq!(status, StatusCode::OK);
        let reply: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(reply["result"]["isError"], true, "{reply}");
        assert!(reply["result"]["content"][0]["text"].as_str().unwrap().contains(expected), "{reply}");
    }
    let listed = tools.computers.act(&caller, ::computer::Action::Windows { app: None }).await.unwrap();
    assert_eq!(listed.text.matches("- window").count(), 1, "{}", listed.text);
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

    let (_lease, launch) = computer(&tools);
    let wrong_server = [
        ("/computer", sent_headers()),
        ("/mcp", launch.clone()),
        ("/browser", launch.clone()),
        ("/tool-servers/t-1", launch),
    ];
    for (path, headers) in ["/mcp", "/browser", "/computer"]
        .into_iter()
        .flat_map(|path| [wrong.clone(), other_scheme.clone(), none.clone()].map(|headers| (path, headers)))
        .chain(wrong_server)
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

    let (_lease, launch) = computer(&tools);
    for mut headers in [from_a_page, by_another_name, another_port] {
        assert_eq!(post(&tools, &headers, list()).await.0, StatusCode::FORBIDDEN, "{headers:?}");
        headers.insert(AUTHORIZATION, launch[AUTHORIZATION].clone());
        assert_eq!(send(&tools, &Method::POST, "/computer", &headers, list()).await.0, StatusCode::FORBIDDEN);
    }
    assert_eq!(send(&tools, &Method::POST, "/browser", &localhost, list()).await.0, StatusCode::OK);
}

#[tokio::test]
async fn built_in_servers_only_accept_posts() {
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

#[tokio::test(start_paused = true)]
async fn a_body_that_never_finishes_times_out_before_forwarding() {
    let (tools, _run, mut hub) = connected();
    let uri = "/mcp".parse().unwrap();
    let headers = sent_headers();
    let body = StreamBody::new(stream::pending::<Result<Frame<Bytes>, std::io::Error>>());
    let mut reply = std::pin::pin!(respond(&tools, PORT, &Method::POST, &uri, &headers, body));
    assert!(reply.as_mut().now_or_never().is_none());

    let tick = Duration::from_millis(1);
    tokio::time::advance(READ_TIMEOUT.checked_sub(tick).unwrap()).await;
    assert!(reply.as_mut().now_or_never().is_none());
    tokio::time::advance(tick).await;
    assert_eq!(reply.now_or_never().unwrap().status(), StatusCode::REQUEST_TIMEOUT);
    assert!(hub.heard_nothing_more());
}

#[tokio::test]
async fn each_refusal_has_streamable_https_status() {
    let tools = tools();
    let (_lease, launch) = computer(&tools);
    let mut mismatched = launch.clone();
    mismatched.insert(METHOD_HEADER, HeaderValue::from_static("tools/call"));
    let notification = Bytes::from_static(br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#);
    let unknown = json!({ "jsonrpc": "2.0", "id": 2, "method": "nothing/here",
        "params": { "_meta": { "io.modelcontextprotocol/protocolVersion": "2026-07-28" } } });
    let mut asking_unknown = launch.clone();
    asking_unknown.insert(METHOD_HEADER, HeaderValue::from_static("nothing/here"));

    assert_eq!(send(&tools, &Method::POST, "/computer", &mismatched, list()).await.0, StatusCode::BAD_REQUEST);
    assert_eq!(
        send(&tools, &Method::POST, "/computer", &launch, notification).await,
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
