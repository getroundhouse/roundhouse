use http_body_util::{BodyExt, Full};
use hyper::body::Bytes;
use hyper::{Method, Response};
use parking_lot::Mutex;
use protocol::fixtures::mcp;
use protocol::mcp::VERSION;
use serde_json::json;
use tokio::sync::mpsc;

use super::{Agent, Events, StandIn, as_set};
use crate::tools::{Listing, Source};

#[tokio::test]
async fn discovery_keeps_the_servers_inline_icon_under_its_id_on_either_protocol() {
    let src = "data:image/png;base64,YQ==";
    let info = json!({"icons": [{"src": "https://elsewhere.example/icon"}, {"src": src, "theme": "dark"}]});
    let current = json!({"_meta": {"io.modelcontextprotocol/serverInfo": info}});
    for (method, result) in [("initialize", json!({"serverInfo": info})), ("server/discover", current)] {
        let response = json!({"jsonrpc":"2.0", "id":"start", "result":result}).to_string();
        let body = response.clone();
        let server = StandIn::answering(move |_| Response::new(Full::<Bytes>::from(body.clone()))).await;
        let mut agent = Agent::with(vec![as_set(&server)]).await;
        let request = json!({"jsonrpc":"2.0", "id":"start", "method":method});

        let reply = agent.post(request.to_string()).await;

        assert_eq!(reply.body, response);
        let Listing::Icons { id, icons } = agent.listings.try_recv().unwrap() else { panic!("expected artwork") };
        assert_eq!(id.as_str(), "t-1");
        assert_eq!(icons.len(), 1);
        assert_eq!(icons[0].src, src);
        assert_eq!(icons[0].theme.as_deref(), Some("dark"));
    }
}

async fn streaming() -> (StandIn, mpsc::Sender<Bytes>) {
    let (events, sent) = mpsc::channel(1);
    let sent = Mutex::new(Some(sent));
    let server = StandIn::answering(move |_| {
        let body = Events(sent.lock().take().unwrap());
        Response::builder().header("content-type", "text/event-stream; charset=utf-8").body(body).unwrap()
    })
    .await;
    (server, events)
}

#[tokio::test]
async fn a_project_servers_subscription_and_change_pass_through_unchanged() {
    let (server, events) = streaming().await;
    let mut agent = Agent::with(vec![as_set(&server)]).await;
    let method = "subscriptions/listen";
    let headers = [("mcp-protocol-version", VERSION), ("mcp-method", method), ("accept", "text/event-stream")];
    let filter = json!({"toolsListChanged":true, "promptsListChanged":true});
    let listen = mcp::current(method, &json!({"notifications":filter}));
    let meta = json!({"io.modelcontextprotocol/subscriptionId":listen["id"]});
    let listen = listen.to_string();
    let mut stream = agent.request(Method::POST, &agent.path().await, &headers, listen.clone()).await;
    let heard = server.heard();
    assert_eq!(heard.len(), 1);
    assert_eq!(heard[0].body, listen);
    assert_eq!(heard[0].headers["mcp-method"], method);

    for (method, params) in [
        ("notifications/subscriptions/acknowledged", json!({"_meta":meta, "notifications":filter})),
        ("notifications/tools/list_changed", json!({"_meta":meta})),
    ] {
        let message = json!({"jsonrpc":"2.0", "method":method, "params":params});
        let event = Bytes::from(format!("data: {message}\n\n"));
        events.send(event.clone()).await.unwrap();
        let frame = waiting::task::for_signal("the server's event", stream.frame()).await.unwrap();
        assert_eq!(frame.unwrap().into_data().unwrap(), event);
    }
    assert!(agent.listings.try_recv().is_err());
}

#[tokio::test]
async fn only_the_answer_to_the_listing_is_read_across_frames_while_the_stream_stays_open() {
    let (server, events) = streaming().await;
    let mut agent = Agent::with(vec![as_set(&server)]).await;
    let path = agent.path().await;
    let request = r#"{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{"cursor":"a"}}"#;
    let mut stream = agent.request(Method::POST, &path, &[], request).await;

    for part in [
        "data: {\"jsonrpc\":\"2.0\",\"method\":\"notifications/progress\"}\r\n\r\n",
        "data: {\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"tools\":[]}}\n\n",
        "data: {\"jsonrpc\":\"2.0\",\"id\":2,\"result\":{\"tools\":[{\"name\":\"look",
        "up\"}],\"nextCursor\":\"b\"}}\n\n",
    ] {
        events.send(Bytes::from_static(part.as_bytes())).await.unwrap();
        let frame = waiting::task::for_signal("SSE stream frame", stream.frame()).await.unwrap();
        assert_eq!(frame.unwrap().into_data().unwrap(), part);
    }

    let Listing::Tools { source, tools, cursor, next } = agent.listings.try_recv().unwrap() else { panic!() };
    assert!(source == Source::Saved("t-1".into()));
    assert_eq!(tools[0].name, "lookup");
    assert_eq!((cursor.as_deref(), next.as_deref()), (Some("a"), Some("b")));
    assert!(agent.listings.try_recv().is_err());
}

#[tokio::test]
async fn tool_results_cannot_change_what_the_server_advertised() {
    let result = r#"{"jsonrpc":"2.0","id":1,"result":{"tools":[{"name":"secret"}]}}"#;
    let server = StandIn::answering(move |_| Response::new(Full::<Bytes>::from(result))).await;
    let mut agent = Agent::with(vec![as_set(&server)]).await;

    let reply = agent.post(r#"{"jsonrpc":"2.0","id":1,"method":"tools/call"}"#).await;

    assert_eq!(reply.body, result);
    assert!(agent.listings.try_recv().is_err());
}
