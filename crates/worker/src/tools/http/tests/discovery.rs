use futures_util::FutureExt;
use http_body_util::{BodyExt, Full};
use hyper::body::Bytes;
use hyper::header::{ACCEPT, CONTENT_TYPE, HeaderMap, HeaderValue};
use hyper::{Method, Response, StatusCode};
use protocol::client::{ApiError, ErrorCode};
use protocol::fixtures::mcp::{body, request};
use protocol::mcp::LEGACY;
use protocol::worker::catalog::{ToolCatalog, fingerprint};
use serde_json::{Value, json};

use super::requests::{PORT, connected, list, sent_headers};
use super::{AnswerBody, METHOD_HEADER, Tools, VERSION_HEADER, respond};
use crate::tools::stand_in_hub::{Answered, Asked, Hub};

const SUBSCRIPTION: &str = "io.modelcontextprotocol/subscriptionId";
const CHANGED: &str = "notifications/tools/list_changed";
const LISTEN: &str = "subscriptions/listen";

fn catalog(list: &Value) -> ToolCatalog {
    let hash = fingerprint(list);
    ToolCatalog { tools: hash, with_questions: hash }
}

fn publish(tools: &Tools, list: &Value) {
    tools.set_catalog(Some(catalog(list)), || true);
}

fn definitions(description: &str) -> Value {
    json!([{"name":"read","inputSchema":{"type":"object","description":description}}])
}

async fn send_to(tools: &Tools, method: Method, headers: &HeaderMap, body: Vec<u8>) -> Response<AnswerBody> {
    let uri = "/mcp".parse().unwrap();
    respond(tools, PORT, &method, &uri, headers, Full::new(Bytes::from(body))).await
}

async fn forwarded(
    tools: &Tools,
    hub: &mut Hub,
    headers: &HeaderMap,
    body: Vec<u8>,
    result: Value,
) -> Response<AnswerBody> {
    let answer = async {
        let call = hub.next().await;
        let Asked::Mcp(request) = &call.asked else { panic!("expected a forwarded request") };
        let message: Value = serde_json::from_str(&request.body).unwrap();
        let reply = json!({"jsonrpc":"2.0","id":message["id"],"result":result});
        call.answer(Answered::Mcp(protocol::mcp::Response { status: 200, body: Some(reply) }));
    };
    let (response, ()) = tokio::join!(send_to(tools, Method::POST, headers, body), answer);
    assert_eq!(response.status(), StatusCode::OK);
    response
}

async fn json(response: Response<AnswerBody>) -> Value {
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).unwrap()
}

async fn event(stream: &mut AnswerBody) -> Value {
    let bytes = stream.frame().await.unwrap().unwrap().into_data().unwrap();
    assert!(bytes.ends_with(b"\n\n"));
    serde_json::from_slice(bytes.strip_prefix(b"data: ").unwrap()).unwrap()
}

async fn subscribe(tools: &Tools, filter: Value, id: Value) -> AnswerBody {
    let mut headers = sent_headers();
    headers.insert(ACCEPT, HeaderValue::from_static("application/json, text/event-stream"));
    headers.insert(METHOD_HEADER, HeaderValue::from_static(LISTEN));
    let mut listen: Value = serde_json::from_slice(&request(LISTEN, &json!({"notifications":filter}))).unwrap();
    listen["id"] = id;
    let response = send_to(tools, Method::POST, &headers, listen.to_string().into_bytes()).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()[CONTENT_TYPE], "text/event-stream");
    response.into_body()
}

async fn listed(tools: &Tools, hub: &mut Hub, tools_list: &Value) {
    let result = json!({"tools":tools_list});
    let response = forwarded(tools, hub, &sent_headers(), list().to_vec(), result.clone()).await;
    assert_eq!(json(response).await["result"], result);
}

#[tokio::test(start_paused = true)]
async fn a_schema_change_before_listen_follows_the_ack_and_is_not_repeated() {
    let (tools, _run, mut hub) = connected();
    let (old, new) = (definitions("old"), definitions("new"));
    publish(&tools, &old);
    let mut head = sent_headers();
    head.insert(METHOD_HEADER, HeaderValue::from_static("server/discover"));
    let discover = request("server/discover", &json!({}));
    let result = json!({"capabilities":{"tools":{},"extensions":{"tasks":{}}}});
    let reply = json(forwarded(&tools, &mut hub, &head, discover, result).await).await;
    assert_eq!(reply["result"]["capabilities"]["tools"]["listChanged"], true);
    assert_eq!(reply["result"]["capabilities"]["extensions"], json!({"tasks":{}}));
    listed(&tools, &mut hub, &old).await;
    publish(&tools, &new);
    let filter = json!({"toolsListChanged":true,"promptsListChanged":true});
    let mut stream = subscribe(&tools, filter, json!("abc")).await;
    let ack = event(&mut stream).await;
    assert_eq!(ack["method"], "notifications/subscriptions/acknowledged");
    assert_eq!(ack["params"]["notifications"], json!({"toolsListChanged":true}));
    assert_eq!(ack["params"]["_meta"][SUBSCRIPTION], "abc");
    let change = event(&mut stream).await;
    assert_eq!(change["method"], CHANGED);
    assert_eq!(change["params"]["_meta"][SUBSCRIPTION], "abc");
    publish(&tools, &new);
    assert!(stream.frame().now_or_never().is_none());
    listed(&tools, &mut hub, &old).await;
    assert!(stream.frame().now_or_never().is_none());
    listed(&tools, &mut hub, &new).await;
    publish(&tools, &new);
    assert!(stream.frame().now_or_never().is_none());
    publish(&tools, &definitions("newer"));
    assert_eq!(event(&mut stream).await["method"], CHANGED);
}

#[tokio::test(start_paused = true)]
async fn a_failed_list_does_not_hide_the_next_change_on_the_same_stream() {
    let (tools, _run, mut hub) = connected();
    let old = definitions("old");
    publish(&tools, &old);
    listed(&tools, &mut hub, &old).await;
    let mut stream = subscribe(&tools, json!({"toolsListChanged":true}), json!(7)).await;
    event(&mut stream).await;
    publish(&tools, &definitions("new"));
    assert_eq!(event(&mut stream).await["method"], CHANGED);

    let headers = sent_headers();
    let refresh = send_to(&tools, Method::POST, &headers, list().to_vec());
    let refuse = async {
        hub.next().await.answer(Answered::Refused(ApiError::new(ErrorCode::Unavailable, "unavailable")));
    };
    let (reply, ()) = tokio::join!(refresh, refuse);
    assert_eq!(json(reply).await["error"]["code"], -32603);
    assert!(stream.frame().now_or_never().is_none());

    publish(&tools, &definitions("newer"));
    assert_eq!(event(&mut stream).await["method"], CHANGED);
    tools.catalog.send_replace(None);
    publish(&tools, &definitions("newer"));
    assert_eq!(event(&mut stream).await["method"], CHANGED);
}

#[tokio::test(start_paused = true)]
async fn a_list_from_an_earlier_hub_can_arrive_late_and_the_run_ending_closes_the_stream() {
    let (tools, run, mut hub) = connected();
    let old = definitions("old");
    publish(&tools, &old);
    let mut stream = subscribe(&tools, json!({"toolsListChanged":true}), json!(42)).await;
    assert_eq!(event(&mut stream).await["params"]["_meta"][SUBSCRIPTION], 42);
    let mut in_flight = std::pin::pin!(listed(&tools, &mut hub, &old));
    assert!(in_flight.as_mut().now_or_never().is_none());
    publish(&tools, &definitions("new"));
    assert!(stream.frame().now_or_never().is_none());
    in_flight.await;
    assert_eq!(event(&mut stream).await["method"], CHANGED);
    drop(run);
    assert!(stream.frame().await.is_none());
    let mut headers = sent_headers();
    headers.insert(METHOD_HEADER, HeaderValue::from_static(LISTEN));
    headers.insert(ACCEPT, HeaderValue::from_static("text/event-stream"));
    let listen = request(LISTEN, &json!({"notifications":{"toolsListChanged":true}}));
    assert_eq!(send_to(&tools, Method::POST, &headers, listen).await.status(), StatusCode::FORBIDDEN);
}

#[tokio::test(start_paused = true)]
async fn a_stream_survives_a_gap_and_ignores_changes_to_other_lists() {
    let (tools, _run, mut hub) = connected();
    let (old, new) = (definitions("old"), definitions("new"));
    publish(&tools, &old);
    listed(&tools, &mut hub, &old).await;
    let mut stream = subscribe(&tools, json!({"toolsListChanged":true}), json!(7)).await;
    event(&mut stream).await;
    tools.catalog.send_replace(None);
    let beat = stream.frame().await.unwrap().unwrap().into_data().unwrap();
    assert!(beat.starts_with(b":"));
    let mut other_variant = catalog(&new);
    other_variant.tools = fingerprint(&old);
    tools.set_catalog(Some(other_variant), || true);
    assert!(stream.frame().now_or_never().is_none());
    publish(&tools, &new);
    assert_eq!(event(&mut stream).await["method"], CHANGED);
}

#[tokio::test(start_paused = true)]
async fn an_unsupported_filter_gets_an_empty_ack_and_finishes() {
    let (tools, _run, mut hub) = connected();
    let mut stream = subscribe(&tools, json!({"promptsListChanged":true}), json!(8)).await;
    assert_eq!(event(&mut stream).await["params"]["notifications"], json!({}));
    let end = event(&mut stream).await;
    assert_eq!(end["id"], 8);
    assert_eq!(end["result"]["resultType"], "complete");
    assert!(stream.frame().await.is_none());
    assert!(hub.heard_nothing_more());
}

#[tokio::test]
async fn legacy_initialization_does_not_offer_live_discovery() {
    let (tools, _run, mut hub) = connected();
    let mut head = sent_headers();
    head.remove(METHOD_HEADER);
    head.remove(VERSION_HEADER);
    let init = body("initialize", &json!({"protocolVersion": LEGACY}));
    let result = json!({"protocolVersion":LEGACY,"capabilities":{"tools":{}}});
    let reply = forwarded(&tools, &mut hub, &head, init, result.clone()).await;
    assert!(!reply.headers().contains_key("mcp-session-id"));
    assert_eq!(json(reply).await["result"], result);
    head.insert(VERSION_HEADER, HeaderValue::from_static(LEGACY));
    for method in [Method::GET, Method::DELETE] {
        let response = send_to(&tools, method, &head, vec![]).await;
        assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
    }
}

#[tokio::test]
async fn listen_requires_matching_headers_and_a_filter_and_stays_local() {
    let (tools, _run, mut hub) = connected();
    let mut head = sent_headers();
    head.insert(METHOD_HEADER, HeaderValue::from_static(LISTEN));
    let listen = request(LISTEN, &json!({}));
    let reply = send_to(&tools, Method::POST, &head, listen.clone()).await;
    assert_eq!(reply.status(), StatusCode::NOT_ACCEPTABLE);
    head.insert(ACCEPT, HeaderValue::from_static("text/event-stream"));
    let invalid = send_to(&tools, Method::POST, &head, listen).await;
    assert_eq!(json(invalid).await["error"]["code"], -32602);
    let mismatch = send_to(&tools, Method::POST, &head, list().to_vec()).await;
    assert_eq!(mismatch.status(), StatusCode::BAD_REQUEST);
    assert!(hub.heard_nothing_more());
}
