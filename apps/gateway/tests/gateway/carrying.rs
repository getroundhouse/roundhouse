use serde_json::Value;
use telemetry_sdk::testing::Logs;
use tokio::net::TcpStream;
use tokio::sync::oneshot;

use crate::stand_ins::{DOMAIN, HUB, Running};

/// What the gateway itself logged.
fn logged(logs: &Logs) -> Vec<Value> {
    let ours = |event: &Value| event["event"].as_str().is_some_and(|name| name.starts_with("gateway."));
    logs.events().into_iter().filter(ours).collect()
}

#[tokio::test]
async fn a_client_reaches_the_hub_it_names_and_the_log_has_only_what_the_settings_say() {
    let logs = Logs::capture();
    let running = Running::start().await;

    // The client trusts only the hub's certificate, so nothing between them could have read this.
    let answer = running.ask(&format!("oidc.{HUB}.{DOMAIN}"), "hello").await.unwrap();

    assert_eq!(answer, "the hub heard hello");
    waiting::task::until(waiting::LIMIT, "the connection never ended", || !logged(&logs).is_empty()).await;
    let [ended] = &logged(&logs)[..] else { panic!("one connection is one line") };
    assert_eq!(ended["event"], "gateway.connection.ended");
    let mut fields: Vec<_> = ended["fields"].as_object().unwrap().keys().map(String::as_str).collect();
    fields.sort_unstable();
    assert_eq!(fields, ["bytes", "hub", "ip"]);
    assert_eq!((ended["fields"]["ip"].as_str(), ended["fields"]["hub"].as_str()), (Some("127.0.0.1"), Some(HUB)));
    assert!(ended["fields"]["bytes"].as_u64().unwrap() > 1000, "a TLS handshake alone is more: {ended}");

    let at_its_own_name = running.ask(&format!("{HUB}.{DOMAIN}"), "hello").await.unwrap();
    assert_eq!(at_its_own_name, "the hub heard hello");
}

#[tokio::test]
async fn a_client_that_names_no_hub_is_let_go_and_not_logged() {
    let logs = Logs::capture();
    let running = Running::start().await;
    let other = format!("{}y", &HUB[..51]);

    for hostname in [
        format!("{other}.{DOMAIN}"),
        format!("oidc.{other}.{DOMAIN}"),
        format!("oidc.{HUB}.other.example"),
        DOMAIN.to_owned(),
    ] {
        assert!(running.ask(&hostname, "hello").await.is_err(), "{hostname}");
    }

    assert_eq!(logged(&logs), Vec::<Value>::new());
}

#[tokio::test]
async fn a_hub_can_send_only_a_little_ahead_and_on_only_one_stream() {
    let (tell, told) = oneshot::channel();
    let running = Running::with_hub(|hub, _| async move {
        let connection = hub.accept().await.unwrap().await.unwrap();
        let (mut answer, _question) = connection.accept_bi().await.unwrap();
        // Each is ready at once if the gateway allows it, since the hub has its limits from the handshake.
        let another = tokio::select! {
            biased;
            _ = connection.open_uni() => true,
            _ = connection.open_bi() => true,
            () = std::future::ready(()) => false,
        };
        let datagram = connection.max_datagram_size().is_some();
        // A write takes what the gateway has room for now.
        let ahead = answer.write(&vec![0; 1024 * 1024]).await.unwrap();
        tell.send((another, datagram, ahead)).unwrap();
        answer.finish().unwrap();
        connection.closed().await;
    })
    .await;

    // This hub doesn't speak TLS.
    assert!(running.ask(&format!("oidc.{HUB}.{DOMAIN}"), "hello").await.is_err());

    assert_eq!(told.await.unwrap(), (false, false, 64 * 1024));
}

#[tokio::test]
async fn one_address_cant_take_every_place() {
    let running = Running::start().await;
    let mut taken = Vec::new();
    for _ in 0..gateway::EACH_ADDRESS {
        taken.push(TcpStream::connect(running.gateway).await.unwrap());
    }

    let hostname = format!("oidc.{HUB}.{DOMAIN}");

    assert!(running.ask(&hostname, "hello").await.is_err());

    drop(taken);
    waiting::task::until_ok_async(waiting::LIMIT, || running.ask(&hostname, "hello")).await;
}
