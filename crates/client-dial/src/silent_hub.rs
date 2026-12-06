//! A hub for tests that takes every connection and stream and never says or reads anything on them.

use client_endpoint::ClientKey;
use dialing::{Clients, HubEndpoint, LOOPBACK_PORTS, Relays, client_list};

use crate::PairedHub;

/// A hub on loopback that lists `listed` and says nothing to any stream a client opens, and what a device keeps of it.
pub(crate) async fn silent_hub(
    dir: &std::path::Path,
    listed: Option<&ClientKey>,
) -> (PairedHub, tokio::task::JoinHandle<()>) {
    let list = dir.join("authorized-clients");
    if let Some(key) = listed {
        client_list::add(&list, &key.public(), "test").unwrap();
    }
    let clients = Clients { list, pairing: false };
    let hub =
        HubEndpoint::bind(&dir.join("endpoint.json"), Relays::None, LOOPBACK_PORTS, Some(&clients)).await.unwrap();
    let address = hub.address().await;
    let paired =
        PairedHub { hub_name: "Studio".into(), hub_key: address.key.into(), relay: None, direct: address.direct };
    let holding = tokio::spawn(async move {
        // Held, so the connection and its stream stay open and nothing is said on them.
        let mut held = Vec::new();
        while let Some(incoming) = hub.accept().await {
            if let Ok(connection) = incoming.await {
                let stream = connection.accept_bi().await;
                held.push((connection, stream));
            }
        }
    });
    (paired, holding)
}
