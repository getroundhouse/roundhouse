#![cfg(test)]

use std::process::Stdio;

use protocol::dialing::ClientProtocol::{self, V6, V7};
use test_hub::TestHub;
use tokio::time::timeout;

use super::application::{Local, WITHIN};

#[test]
fn auto_update_prints_the_saved_value_on_either_protocol_and_null_without_a_feed() {
    let local = Local::new();
    let mut manual = Local::new();
    manual.hub = TestHub::builder().runs_no_browser().build();
    client_dial::block_on(async {
        for (protocols, value) in [(&[V7], "false"), (&[V6], "true")] {
            let endpoint = local.bind(protocols).await;
            let printed = local.run(&endpoint, &["hub", "auto-update", value], protocols).await;
            assert_eq!(printed, format!("{value}\n"));
            assert_eq!(local.hub.hub_settings().auto_update, Some(value == "true"));
            endpoint.close().await;
        }

        let endpoint = manual.bind(&[V7]).await;
        let printed = manual.run(&endpoint, &["hub", "auto-update", "false"], &[V7]).await;
        assert_eq!(printed, "null\n");
        assert_eq!(manual.hub.hub_settings().auto_update, Some(true));
        endpoint.close().await;
    })
    .unwrap();
}

#[test]
fn losing_the_auto_update_reply_after_commit_does_not_redial() {
    let local = Local::new();
    client_dial::block_on(async {
        let endpoint = local.bind(ClientProtocol::SUPPORTED).await;
        let mut command = local.command(&["hub", "auto-update", "false"]);
        let child = command.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        let wire = timeout(WITHIN, async { endpoint.accept().await.unwrap().await.unwrap() }).await.unwrap();
        assert_eq!(wire.alpn(), V7.alpn());
        local.list_client();
        let hub = local.hub.hub().clone();
        let lost = wire.clone();
        let (held, ready) = tokio::sync::oneshot::channel();
        let disconnect = tokio::task::spawn_blocking(move || {
            let _held = hub.hold_switch_publication();
            held.send(()).unwrap();
            waiting::thread::until(WITHIN, "the stored preference to change", || {
                hub.store().hub_settings().unwrap().auto_update == Some(false)
            });
            lost.close(0u32.into(), b"lost switch reply");
        });
        ready.await.unwrap();
        let serving = tokio::spawn(local.hub.hub().clone().serve_loopback(wire));
        let output = timeout(WITHIN, async {
            tokio::select! {
                result = child.wait_with_output() => result.unwrap(),
                _ = endpoint.accept() => panic!("auto-update dialed again"),
            }
        })
        .await
        .unwrap();
        disconnect.await.unwrap();
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
        let error = String::from_utf8(output.stderr).unwrap();
        assert!(error.contains("changing whether the hub updates itself"), "{error}");
        timeout(WITHIN, serving).await.unwrap().unwrap();
        endpoint.close().await;
    })
    .unwrap();
}
