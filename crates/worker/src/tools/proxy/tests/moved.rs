use http_body_util::{BodyExt, Full};
use hyper::body::Bytes;
use hyper::{Method, Response, StatusCode};
use parking_lot::Mutex;
use protocol::worker::{ProxiedServer, ServerHeader};
use tokio::sync::mpsc;

use super::signed_in::{FIRST, answered_by, with};
use super::{Agent, Answer, Events, StandIn, as_set};
use crate::tools::stand_in_hub::Answered;

const INITIALIZE: &str = r#"{"jsonrpc":"2.0","id":0,"method":"initialize","params":{}}"#;
const CALL: &str = r#"{"jsonrpc":"2.0","id":"call-7","method":"tools/call","params":{"name":"list"}}"#;
const CONTINUE: &str = r#"{"jsonrpc":"2.0","id":"call-8","method":"tools/call","params":{"name":"list","inputResponses":{"reply":{"action":"accept","content":{"answer":"private"}}},"requestState":"opaque"}}"#;
const REPLY: &str = r#"{"jsonrpc":"2.0","id":9,"result":{"action":"accept","content":{"answer":"private"}}}"#;
const LISTEN: &str = r#"{"jsonrpc":"2.0","id":"listen-1","method":"subscriptions/listen","params":{}}"#;

async fn giving(session: &'static str) -> StandIn {
    StandIn::answering(move |asked| {
        let reply = Response::builder().header("mcp-session-id", session);
        reply.body(Full::new(asked.body.clone())).unwrap()
    })
    .await
}

async fn send(agent: &Agent, method: Method, session: &str, body: &'static str) -> Answer {
    let path = agent.path().await;
    Answer::of(agent.request(method, &path, &[("mcp-session-id", session)], body).await).await
}

async fn connected(server: &StandIn, session: &'static str) -> Agent {
    let agent = Agent::with(vec![as_set(server)]).await;
    let answer = send(&agent, Method::POST, "", INITIALIZE).await;
    assert_eq!((answer.status, answer.header("mcp-session-id")), (StatusCode::OK, session));
    agent
}

fn move_to(agent: &Agent, server: &StandIn) {
    agent.tools.proxy.set(vec![as_set(server)]);
}

/// The call goes there in whatever session the agent sends. A server answers one it didn't give with 404, as MCP has
/// it, after which Claude and Codex connect afresh and send the call again.
#[tokio::test]
async fn an_agents_call_goes_where_its_server_is_moved_at_once() {
    let (before, after) = (giving("before").await, giving("after").await);
    let agent = connected(&before, "before").await;

    let path = agent.path().await;
    move_to(&agent, &after);

    let continued = Answer::of(agent.request(Method::POST, &path, &[], CONTINUE).await).await;
    assert!(continued.error().1.contains("withheld"));
    let called = Answer::of(agent.request(Method::POST, &path, &[("mcp-session-id", "before")], CALL).await).await;
    assert_eq!((called.status, called.body.as_str()), (StatusCode::OK, CALL));
    let heard = after.heard();
    let [heard] = &heard[..] else { panic!("{heard:?}") };
    assert_eq!((heard.headers["mcp-session-id"].to_str().unwrap(), &heard.body[..]), ("before", CALL.as_bytes()));
    assert_eq!(before.heard().len(), 1, "nor does it reach the old one");
}

#[tokio::test]
async fn replies_and_continuations_keep_the_original_sign_in_or_key_even_at_the_same_address() {
    let server = giving("same").await;
    let first = with(&server, "made-up-first", FIRST);
    let refreshed = with(&server, "made-up-second", FIRST.next());
    let other = ProxiedServer { signed_in_by: Some("other".into()), ..refreshed.clone() };
    let key = as_set(&server);
    let other_key = ProxiedServer { header: Some(ServerHeader::bearer("another")), ..key.clone() };

    for (start, same, replacement) in [(first, refreshed, other), (key.clone(), key, other_key)] {
        let agent = Agent::with(vec![start]).await;
        let path = agent.path().await;
        let post = |body| agent.request(Method::POST, &path, &[], body);
        agent.tools.proxy.set(vec![same]);
        assert_eq!(Answer::of(post(REPLY).await).await.body, REPLY);
        agent.tools.proxy.set(vec![replacement]);

        let before = server.heard().len();
        assert_eq!(Answer::of(post(REPLY).await).await.status, StatusCode::BAD_GATEWAY);
        assert!(Answer::of(post(CONTINUE).await).await.error().1.contains("withheld"));
        assert_eq!(server.heard().len(), before);
        assert_eq!(Answer::of(post(CALL).await).await.body, CALL);
    }
}

/// Whichever way its protocol asks for the stream, and once the server is left out of the set too.
#[tokio::test]
async fn a_servers_stream_ends_as_its_moved_or_removed_and_a_calls_answer_goes_on() {
    let after = giving("after").await;
    for removed in [false, true] {
        let (senders, streams): (Vec<_>, Vec<_>) = (0..3).map(|_| mpsc::channel(1)).unzip();
        let [get, listening, call] = <[_; 3]>::try_from(senders).unwrap();
        let streams = Mutex::new(streams.into_iter());
        let before = StandIn::answering(move |_| {
            Response::builder()
                .header("content-type", "text/event-stream")
                .body(Events(streams.lock().next().unwrap()))
                .unwrap()
        })
        .await;
        let agent = Agent::with(vec![as_set(&before)]).await;
        let path = agent.path().await;
        let got = agent.request(Method::GET, &path, &[], "").await;
        let listened = agent.request(Method::POST, &path, &[], LISTEN).await;
        let mut answer = agent.request(Method::POST, &path, &[], CALL).await;

        if removed {
            agent.tools.proxy.set(vec![]);
        } else {
            move_to(&agent, &after);
        }

        for (mut stream, servers) in [(got, get), (listened, listening)] {
            let ended = waiting::task::for_signal("the stream to end", stream.frame()).await;
            assert!(ended.is_none(), "{ended:?}");
            waiting::task::for_signal("the server's end of it to end", servers.closed()).await;
        }
        call.send(Bytes::from_static(b"data: 1\n\n")).await.unwrap();
        let event = waiting::task::for_signal("the answer", answer.frame()).await.unwrap().unwrap();
        assert_eq!(event.into_data().unwrap(), "data: 1\n\n");
    }
}

#[tokio::test]
async fn a_call_is_made_again_where_its_server_has_moved_as_its_sign_in_is_renewed() {
    let refusing =
        StandIn::answering(|_| Response::builder().status(StatusCode::UNAUTHORIZED).body(Full::default()).unwrap())
            .await;
    let after = giving("after").await;
    let renewed = with(&after, "made-up-second", FIRST.next());
    let set = with(&refusing, "made-up-first", FIRST);
    let (agent, _asks) = answered_by(set, move |_| Answered::ToolServer(renewed.clone())).await;

    let called = agent.post(CALL).await;

    assert_eq!((called.status, called.body.as_str()), (StatusCode::OK, CALL));
    let heard: Vec<_> = after.heard().into_iter().map(|heard| heard.headers["authorization"].clone()).collect();
    assert_eq!(heard, ["Bearer made-up-second"], "with the hub's other token");
}

#[tokio::test]
async fn a_new_token_can_carry_an_answer_only_to_the_same_address_and_sign_in() {
    for (moved, sign_in) in [(true, Some("first")), (false, Some("other")), (false, None), (false, Some("first"))] {
        let before = StandIn::answering(|asked| {
            let first = asked.headers["authorization"] == "Bearer made-up-first";
            let status = if first { StatusCode::UNAUTHORIZED } else { StatusCode::OK };
            Response::builder().status(status).body(Full::new(asked.body.clone())).unwrap()
        })
        .await;
        let after = giving("after").await;
        let mut renewed = with(if moved { &after } else { &before }, "made-up-second", FIRST.next());
        renewed.signed_in_by = sign_in.map(Into::into);
        let mut set = with(&before, "made-up-first", FIRST);
        if sign_in.is_none() {
            set.signed_in_by = None;
        }
        let (agent, _asks) = answered_by(set, move |_| Answered::ToolServer(renewed.clone())).await;
        let called = agent.post(CONTINUE).await;
        if moved || sign_in != Some("first") {
            assert_eq!(before.heard().len(), 1);
            assert!(called.error().1.contains("withheld"));
        } else {
            assert_eq!(called.body, CONTINUE);
        }
        assert!(after.heard().is_empty());
    }
}
