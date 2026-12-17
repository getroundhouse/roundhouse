//! DNS-SD for systems without Apple's Bonjour API. Resolve only into the caller's pending
//! lookup. No cache or network listener outlives the search or the advertised names.

use std::io;
use std::net::{SocketAddr, SocketAddrV6};
use std::num::NonZeroU16;

use mdns_sd::{DaemonEvent, ResolvedService, ScopedIp, ServiceDaemon, ServiceEvent, ServiceInfo};
use ring::rand::{SecureRandom as _, SystemRandom};
use tokio::sync::mpsc;

use super::DiscoveryKey;

const SERVICE: &str = "_roundhouse._udp.local.";

// Dropping ServiceDaemon alone leaves its thread running. Shutdown also sends goodbye records.
struct Session(ServiceDaemon);

impl Session {
    async fn start() -> io::Result<Self> {
        tokio::task::spawn_blocking(|| ServiceDaemon::new().map(Self).map_err(io::Error::other)).await?
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.0.shutdown();
    }
}

pub(super) async fn advertise(port: NonZeroU16, names: Vec<String>) -> io::Result<()> {
    let session = Session::start().await?;
    let events = session.0.monitor().map_err(io::Error::other)?;
    let host = temporary_host()?;
    for name in names {
        let info = service(&host, &name, port).map_err(io::Error::other)?;
        session.0.register(info).map_err(io::Error::other)?;
        // Drain each registration before the next so a full command queue can't prevent shutdown.
        session.0.status().map_err(io::Error::other)?.recv_async().await.map_err(io::Error::other)?;
    }
    while let Ok(event) = events.recv_async().await {
        if let DaemonEvent::Error(error) = event {
            return Err(io::Error::other(error));
        }
    }
    Err(io::Error::other("mDNS publisher stopped"))
}

// DNS-SD requires an SRV target. Rotate it with the names instead of publishing a stable machine ID.
fn temporary_host() -> io::Result<String> {
    let mut random = [0; 16];
    SystemRandom::new().fill(&mut random).map_err(|_| io::Error::other("no discovery hostname"))?;
    Ok(format!("{:032x}.local.", u128::from_be_bytes(random)))
}

fn service(host: &str, name: &str, port: NonZeroU16) -> mdns_sd::Result<ServiceInfo> {
    let mut info = ServiceInfo::new(SERVICE, name, host, "", port.get(), None)?.enable_addr_auto();
    // Match the address lifetime. Otherwise a lost goodbye leaves PTR records for 75 minutes.
    info.set_other_ttl(120)?;
    Ok(info)
}

/// Dropping the receiver stops the search. Unavailable multicast leaves normal iroh routes alone.
pub fn browse(key: DiscoveryKey) -> Option<mpsc::Receiver<SocketAddr>> {
    let runtime = tokio::runtime::Handle::try_current().ok()?;
    let (answers, receiver) = mpsc::channel(8);
    runtime.spawn(async move {
        let Ok(session) = Session::start().await else { return };
        if answers.is_closed() {
            return;
        }
        let Ok(events) = session.0.browse(SERVICE) else { return };
        loop {
            let event = tokio::select! {
                () = answers.closed() => return,
                event = events.recv_async() => event,
            };
            let Ok(event) = event else { return };
            if let ServiceEvent::ServiceResolved(info) = event {
                for address in candidates(&key, &info) {
                    if answers.send(address).await.is_err() {
                        return;
                    }
                }
            }
        }
    });
    Some(receiver)
}

fn candidates(key: &DiscoveryKey, info: &ResolvedService) -> impl Iterator<Item = SocketAddr> {
    let port = info.get_port();
    let local = info
        .get_hostname()
        .trim_end_matches('.')
        .rsplit_once('.')
        .is_some_and(|(host, domain)| !host.is_empty() && domain.eq_ignore_ascii_case("local"));
    let matched = local
        && info.get_fullname().split_once('.').is_some_and(|(name, service)| {
            service.eq_ignore_ascii_case(SERVICE)
                && key.recognize(name.as_bytes()).is_some_and(|expected| expected.get() == port)
        });
    matched.then_some(info.get_addresses()).into_iter().flatten().map(move |ip| {
        if let ScopedIp::V6(ip) = ip
            && ip.addr().is_unicast_link_local()
        {
            return SocketAddr::V6(SocketAddrV6::new(*ip.addr(), port, 0, ip.scope_id().index));
        }
        SocketAddr::new(ip.to_ip_addr(), port)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_matching_name_domain_and_port_supply_addresses() {
        let key = DiscoveryKey::from_bytes([7; 32]);
        let port = NonZeroU16::new(4242).unwrap();
        let name = key.name(port).unwrap();
        let host = temporary_host().unwrap();
        let mut record = service(&host, &name, port).unwrap().as_resolved_service();
        let address: SocketAddr = "192.0.2.5:4242".parse().unwrap();
        record.addresses.insert(address.ip().into());

        assert_ne!(host, temporary_host().unwrap());
        assert_eq!(record.get_fullname(), format!("{name}.{SERVICE}"));
        assert_eq!(candidates(&key, &record).collect::<Vec<_>>(), [address]);
        assert!(candidates(&DiscoveryKey::from_bytes([8; 32]), &record).next().is_none());
        record.port += 1;
        assert!(candidates(&key, &record).next().is_none());
        record.port = port.get();
        record.host = "host.example.org.".into();
        assert!(candidates(&key, &record).next().is_none());
        record.host = host;
        record.fullname.push_str("example.org.");
        assert!(candidates(&key, &record).next().is_none());
    }
}
