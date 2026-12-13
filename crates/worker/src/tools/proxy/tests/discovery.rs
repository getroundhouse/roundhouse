use std::time::Duration;

use http_body_util::{BodyExt, Full};
use hyper::body::Bytes;
use hyper::{Method, Response};
use parking_lot::Mutex;
use serde_json::json;
use tokio::sync::mpsc;
use tokio::time::timeout;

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

#[tokio::test]
async fn only_the_answer_to_the_listing_is_read_across_frames_while_the_stream_stays_open() {
    let (events, sent) = mpsc::channel(1);
    let sent = Mutex::new(Some(sent));
    let server = StandIn::answering(move |_| {
        let body = Events(sent.lock().take().unwrap());
        Response::builder().header("content-type", "text/event-stream; charset=utf-8").body(body).unwrap()
    })
    .await;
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
        let frame = timeout(Duration::from_secs(10), stream.frame()).await.unwrap().unwrap();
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
