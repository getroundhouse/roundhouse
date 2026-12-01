//! What a connection has to do before anything else, and what a client may ask. Every admitted client, by key or by the
//! socket, is the hub's user and may ask anything, as `docs/decisions/clients-dial-the-hub.md` says. Each says hello first,
//! but for what works without one.

use std::sync::Arc;

use protocol::client::{ApiError, ClientRequest, ClientResponse, Hello, HelloReply, ReplyOutcome};
use protocol::model::ClientDevice;
use protocol::pairing::device_name_from;
use tokio::sync::watch;
use tracing::warn;

use super::counted::Counted;
use crate::error::internal;
use crate::hub::Hub;
use crate::remote::{DeviceLink, Revoke};
use crate::worker_dial::Endpoint;

/// Where a connection comes from, which decides which device it's on. Every one is the hub's user and may ask anything: the
/// Unix socket, which only this user can open, and either endpoint, which admits a client only if its key is listed.
enum Origin {
    /// The Unix socket, from a client on the hub's machine, which says which device it's on in its hello, such as the
    /// app's own machine, and `said` is what it said, if it said one the hub can show.
    Socket { said: Option<ClientDevice> },
    /// The hub's loopback endpoint, from a client on the hub's machine, which says which device it's on in its hello as
    /// the socket's does. `link` notes the key it was admitted by, so revoking it closes the connection.
    Loopback { link: DeviceLink, said: Option<ClientDevice> },
    /// The endpoint with relays, from a client that may be on another machine, which is the device its key is, whatever
    /// its hello says. `link` notes the key it was admitted by, so revoking it closes the connection.
    Relayed { link: DeviceLink },
}

impl Origin {
    /// The device a connection's client is on, as [`Gate::client_device`] says.
    fn device(&self) -> Option<ClientDevice> {
        match self {
            Self::Socket { said } | Self::Loopback { said, .. } => said.clone(),
            Self::Relayed { link } => Some(ClientDevice { id: link.device_id.clone(), name: link.device_name.clone() }),
        }
    }

    /// The key the connection is noted as, if it came through an endpoint.
    fn link(&self) -> Option<&DeviceLink> {
        match self {
            Self::Socket { .. } => None,
            Self::Loopback { link, .. } | Self::Relayed { link } => Some(link),
        }
    }
}

pub(super) struct Gate {
    origin: Origin,
    /// Whether its hello has found a version of the client protocol both speak.
    greeted: bool,
    /// Counted among the hub's clients from the start, so a connection that never says hello still counts. Let go of
    /// last, as the connection ends.
    _counted: Counted,
    /// Set if the key the connection was admitted by is revoked.
    revoke: Revoke,
}

pub(super) struct Greeting {
    pub(super) device: Option<ClientDevice>,
}

pub(super) enum Admit {
    /// Answer it as usual, alongside whatever comes after it.
    Handle(ClientRequest),
    /// Answered here, before anything after it is read.
    Answer(ReplyOutcome),
    /// Answered here, and then the connection closes.
    Refuse(ReplyOutcome),
}

impl Gate {
    /// A connection on the Unix socket, which only this user can open.
    pub(super) fn local(hub: &Arc<Hub>) -> Gate {
        Gate {
            origin: Origin::Socket { said: None },
            greeted: false,
            _counted: Counted::client(hub),
            revoke: Arc::new(watch::Sender::new(false)),
        }
    }

    /// A connection from a client admitted by the key `link` names, which `revoke` closes, to `endpoint`. One that came
    /// through the endpoint with relays is the device its key is, and one on the hub's machine says its device in its
    /// hello.
    pub(super) fn dialed(hub: &Arc<Hub>, link: DeviceLink, revoke: Revoke, endpoint: Endpoint) -> Gate {
        let origin = match endpoint {
            Endpoint::Loopback => Origin::Loopback { link, said: None },
            Endpoint::Relayed => Origin::Relayed { link },
        };
        Gate { origin, greeted: false, _counted: Counted::client(hub), revoke }
    }

    pub(super) fn greeting(&self) -> Greeting {
        Greeting { device: self.client_device() }
    }

    /// The device the connection's client is on: the key it was admitted by, if it came through the endpoint with
    /// relays, and otherwise the one it said in its hello, if any.
    pub(super) fn client_device(&self) -> Option<ClientDevice> {
        self.origin.device()
    }

    /// The key the connection is noted as, if it came through an endpoint, which revoking closes it by.
    pub(super) fn link(&self) -> Option<&DeviceLink> {
        self.origin.link()
    }

    /// Becomes true if the key the connection was admitted by is revoked.
    pub(super) fn revoked(&self) -> watch::Receiver<bool> {
        self.revoke.subscribe()
    }

    pub(super) fn admit(&mut self, hub: &Arc<Hub>, request: ClientRequest) -> Admit {
        if !self.greeted && works_without_hello(&request) {
            return Admit::Handle(request);
        }
        if !self.greeted {
            return match hello(hub, &request) {
                Ok(reply) => {
                    self.greeted = true;
                    // Only a client on the hub's machine says which device it's on. Any other is the one it proved.
                    if let Origin::Socket { said } | Origin::Loopback { said, .. } = &mut self.origin {
                        *said = said_device(&request);
                    }
                    Admit::Answer(ReplyOutcome::Response(ClientResponse::Hello(reply)))
                }
                Err(error) => Admit::Refuse(ReplyOutcome::Error(error)),
            };
        }
        Admit::Handle(request)
    }
}

/// A hello isn't refused for one the hub can't show, since a hello only finds a version both sides speak, and a
/// request that needs a device says so.
fn said_device(request: &ClientRequest) -> Option<ClientDevice> {
    let ClientRequest::Hello(Hello { device: Some(device), .. }) = request else { return None };
    match device_name_from(&device.name) {
        Ok(name) if !device.id.as_str().trim().is_empty() => {
            Some(ClientDevice { id: device.id.clone(), name: name.to_string() })
        }
        Ok(_) => {
            warn!(
                name: "client.device_without_id",
                "A client said it's on a device with no ID, so it's taken to be on none"
            );
            None
        }
        Err(e) => {
            warn!(
                name: "client.device_name_refused",
                error = %e,
                "A client said it's on a device whose name can't be shown, so it's taken to be on none"
            );
            None
        }
    }
}

/// What a client of any version can do, so that a hub it can't otherwise talk to can still be seen and stopped.
/// Every client is the hub's user, so any gets this.
fn works_without_hello(request: &ClientRequest) -> bool {
    matches!(request, ClientRequest::HubStatus | ClientRequest::HubShutdown | ClientRequest::HubRestart)
}

fn hello(hub: &Hub, request: &ClientRequest) -> Result<HelloReply, ApiError> {
    match super::hello::hello(hub.build(), Some(request)).0 {
        ReplyOutcome::Response(ClientResponse::Hello(reply)) => Ok(reply),
        ReplyOutcome::Response(_) => Err(internal("a hello was answered with another request's reply")),
        ReplyOutcome::Error(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(id: &str, name: &str) -> ClientDevice {
        ClientDevice { id: id.into(), name: name.to_string() }
    }

    /// A client is the device its key proved unless it's on the hub's machine, where it says which device it's on. So a
    /// hello can't make a device out of a key it doesn't have.
    #[test]
    fn a_client_is_the_device_its_key_proved_unless_it_is_on_the_hubs_machine() {
        let link = || DeviceLink::named("the-key", "Ada’s iPhone");
        let said = Some(device("what-it-said", "Whatever"));

        let on_the_socket = Origin::Socket { said: said.clone() };
        let on_loopback = Origin::Loopback { link: link(), said: said.clone() };
        let on_loopback_saying_nothing = Origin::Loopback { link: link(), said: None };
        let through_the_relay = Origin::Relayed { link: link() };

        assert_eq!(on_the_socket.device(), said);
        assert_eq!(on_loopback.device(), said);
        assert_eq!(on_loopback_saying_nothing.device(), None);
        assert_eq!(through_the_relay.device(), Some(device("the-key", "Ada’s iPhone")));
        assert!(on_the_socket.link().is_none());
        assert!(on_loopback.link().is_some() && through_the_relay.link().is_some());
    }
}
