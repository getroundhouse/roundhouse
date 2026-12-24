use std::net::{Ipv4Addr, SocketAddr};

use iroh::endpoint::{Connection, presets};
use iroh::{Endpoint, EndpointAddr};
use print_shop::ALPN;
use rrpc::{Router, Spec, Task};
use rrpc_runtime::{Channel, Limits, Pipe, Server, Session, Transport};
use tokio::io::{duplex, split};

pub(super) fn connected(spec: Spec, channel: &Channel) -> rrpc::Result<Session> {
    let mut session = Session::new(spec);
    session.authenticated(channel)?;
    Ok(session)
}

pub(super) fn local(router: Router) -> Session {
    connected(router.spec.clone(), &loopback(router, Limits::default())).unwrap()
}

pub(super) fn loopback(router: Router, limits: Limits) -> Channel {
    Channel::new(Loopback(Server::new(router, limits)), limits)
}

struct Loopback(Server);
impl Transport for Loopback {
    fn peer(&self) -> Vec<u8> {
        vec![1]
    }

    fn open(&self) -> Task<'_, Pipe> {
        Box::pin(async {
            let (a, b) = duplex(512);
            let (rx, tx) = split(a);
            let server = self.0.clone();
            tokio::spawn(async move {
                let _ = server.serve(Pipe::new(tx, rx)).await;
            });
            let (rx, tx) = split(b);
            Ok(Pipe::new(tx, rx))
        })
    }
}

pub(super) async fn endpoint() -> Endpoint {
    Endpoint::builder(presets::Minimal).alpns(vec![ALPN.to_vec()]).bind().await.unwrap()
}

pub(super) async fn peers(caller: &Endpoint, owner: &Endpoint) -> (Connection, Connection) {
    let port = owner.bound_sockets().into_iter().find(SocketAddr::is_ipv4).unwrap().port();
    let address = EndpointAddr::new(owner.id()).with_ip_addr(SocketAddr::from((Ipv4Addr::LOCALHOST, port)));
    let (a, b) = tokio::join!(caller.connect(address, ALPN), async { owner.accept().await.unwrap().await.unwrap() });
    (a.unwrap(), b)
}
