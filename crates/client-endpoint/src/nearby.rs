//! A local lookup supplies candidate IP addresses to the dial already in progress.
//! Only the dial knows which hub to authenticate. Discovery cannot change its identity or relay.

use std::collections::BTreeSet;
use std::net::SocketAddr;

use connection_iroh::address_lookup::{Error, Item};
use connection_iroh::{EndpointAddr, EndpointId};
use n0_future::boxed::BoxStream;
use n0_future::stream;
use tokio::sync::{mpsc, watch};
use tokio::time::{Instant, timeout_at};

// Bound both the addresses handed to iroh and the work a burst of duplicate service updates can cause.
const MAX_ADDRESSES: usize = 8;
const MAX_ANSWERS: usize = 64;

pub(crate) fn candidates(
    hub: EndpointId,
    addresses: mpsc::Receiver<SocketAddr>,
    deadline: Instant,
    ends: watch::Receiver<()>,
) -> BoxStream<Result<Item, Error>> {
    let state = (addresses, BTreeSet::new(), MAX_ANSWERS, ends);
    Box::pin(stream::unfold(state, move |(mut addresses, mut seen, mut left, mut ends)| async move {
        while left > 0 && seen.len() < MAX_ADDRESSES && Instant::now() < deadline {
            // iroh can keep polling after another path won the handshake.
            let addr = tokio::select! {
                biased;
                _ = ends.changed() => return None,
                answer = timeout_at(deadline, addresses.recv()) => answer.ok()??,
            };
            left -= 1;
            if usable(addr) && seen.insert(addr) {
                let candidate = EndpointAddr::new(hub).with_ip_addr(addr);
                let item = Item::new(candidate.into(), "dns-sd", None);
                return Some((Ok(item), (addresses, seen, left, ends)));
            }
        }
        None
    }))
}

fn usable(addr: SocketAddr) -> bool {
    let ip = addr.ip().to_canonical();
    if addr.port() == 0 || ip.is_unspecified() || ip.is_multicast() || ip.is_loopback() {
        return false;
    }
    match addr {
        SocketAddr::V4(a) => !a.ip().is_broadcast(),
        // Link-local IPv6 addresses are ambiguous without the interface where the service was found.
        SocketAddr::V6(a) => {
            a.ip().to_ipv4_mapped().is_none() && (!a.ip().is_unicast_link_local() || a.scope_id() != 0)
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use connection_iroh::SecretKey;
    use n0_future::StreamExt as _;

    use super::*;

    const WITHIN: Duration = Duration::from_secs(3);

    fn hub() -> EndpointId {
        SecretKey::from_bytes(&[7; 32]).public()
    }

    #[tokio::test(start_paused = true)]
    async fn answers_are_for_the_requested_key_and_end_with_the_browse() {
        let (send, answers) = mpsc::channel(4);
        let (_active, ends) = watch::channel(());
        let mut stream = candidates(hub(), answers, Instant::now() + WITHIN, ends);
        let addr = "192.0.2.1:3456".parse().unwrap();
        send.send(addr).await.unwrap();
        send.send(addr).await.unwrap();
        let answer = stream.next().await.unwrap().unwrap();
        assert_eq!(answer.into_endpoint_addr(), EndpointAddr::new(hub()).with_ip_addr(addr));
        drop(send);
        assert!(stream.next().await.is_none());

        let (send, answers) = mpsc::channel(1);
        let (active, ends) = watch::channel(());
        let mut next = candidates(hub(), answers, Instant::now() + WITHIN, ends);
        send.try_send(addr).unwrap();
        drop(active);
        assert!(next.next().await.is_none());
        assert!(send.is_closed());
    }

    #[tokio::test(start_paused = true)]
    async fn even_a_late_answer_does_not_extend_the_browse() {
        let (send, answers) = mpsc::channel(1);
        let (_active, ends) = watch::channel(());
        let start = Instant::now();
        let mut stream = candidates(hub(), answers, start + WITHIN, ends);
        tokio::time::advance(Duration::from_secs(2)).await;
        send.send("[fe80::1%3]:1234".parse().unwrap()).await.unwrap();
        assert!(stream.next().await.unwrap().is_ok());
        assert!(stream.next().await.is_none());
        assert!(send.is_closed());
        assert_eq!(start.elapsed(), WITHIN);
    }

    #[tokio::test(start_paused = true)]
    async fn ignore_invalid_addresses_and_bound_the_number_of_distinct_paths() {
        let (send, answers) = mpsc::channel(MAX_ANSWERS);
        for invalid in [
            "0.0.0.0:5",
            "[::]:5",
            "127.0.0.1:5",
            "[::1]:5",
            "224.0.0.1:5",
            "[ff02::1]:5",
            "[::ffff:127.0.0.1]:5",
            "255.255.255.255:5",
            "[fe80::1]:5",
            "192.0.2.1:0",
        ] {
            send.try_send(invalid.parse().unwrap()).unwrap();
        }
        for port in 1..=16 {
            send.try_send(SocketAddr::from(([192, 0, 2, 1], port))).unwrap();
        }
        let (_active, ends) = watch::channel(());
        let mut stream = candidates(hub(), answers, Instant::now() + WITHIN, ends);
        for port in 1..=MAX_ADDRESSES {
            let addr = format!("192.0.2.1:{port}").parse().unwrap();
            let item = stream.next().await.unwrap().unwrap();
            assert_eq!(item.into_endpoint_addr(), EndpointAddr::new(hub()).with_ip_addr(addr));
        }
        assert!(stream.next().await.is_none());
    }

    #[tokio::test(start_paused = true)]
    async fn a_burst_of_duplicates_cannot_keep_a_search_open() {
        let (send, answers) = mpsc::channel(MAX_ANSWERS + 1);
        for _ in 0..MAX_ANSWERS {
            send.try_send("192.0.2.1:1234".parse().unwrap()).unwrap();
        }
        send.try_send("192.0.2.2:1234".parse().unwrap()).unwrap();
        let (_active, ends) = watch::channel(());
        let mut stream = candidates(hub(), answers, Instant::now() + WITHIN, ends);
        assert!(stream.next().await.unwrap().is_ok());
        assert!(stream.next().await.is_none());
    }
}
