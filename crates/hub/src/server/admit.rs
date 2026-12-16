//! What a connection has to do before anything else, and what a client may ask. Every client admitted by its key is the
//! hub's user and may ask anything, as `docs/decisions/clients-dial-the-hub.md` says. Each says hello first, but for
//! what works without one.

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

/// Which endpoint a connection came through, which decides what its device is called. Either way the device is the key
/// the client was admitted by, as `docs/decisions/device-is-its-key.md` says. Every one is the hub's user and may ask
/// anything, since either endpoint admits a client only if its key is listed.
enum Origin {
    /// The hub's loopback endpoint, from a client on the hub's machine, which says in its hello what its device is
    /// called, such as the app's computer, and `said` is that name, if it said one the hub can show. `link` notes the
    /// key it was admitted by, so revoking it closes the connection.
    Loopback { link: DeviceLink, said: Option<String> },
    /// The endpoint with relays, from a client that may be on another machine, which is called what it paired as,
    /// whatever its hello says. `link` notes the key it was admitted by, so revoking it closes the connection.
    Relayed { link: DeviceLink },
}

impl Origin {
    /// The device a connection's client is on, as [`Gate::client_device`] says.
    fn device(&self) -> ClientDevice {
        let (link, said) = match self {
            Self::Loopback { link, said } => (link, said.as_ref()),
            Self::Relayed { link } => (link, None),
        };
        ClientDevice { id: link.device_id.clone(), name: said.unwrap_or(&link.device_name).clone() }
    }

    /// The key the connection is noted as.
    fn link(&self) -> &DeviceLink {
        match self {
            Self::Loopback { link, .. } | Self::Relayed { link } => link,
        }
    }
}

pub(super) struct Gate {
    pub(super) dialed: Option<connection_iroh::Connection>,
    origin: Origin,
    /// Whether its hello has found a version of the client protocol both speak.
    greeted: bool,
    pub(super) durable: bool,
    pub(super) projects: bool,
    /// Counted among the hub's clients from the start, so a connection that never says hello still counts. Let go of
    /// last, as the connection ends.
    _counted: Counted,
    /// Set if the key the connection was admitted by is revoked.
    revoke: Revoke,
}

#[derive(Clone)]
pub(super) struct Greeting {
    pub(super) operation_id: Option<protocol::model::RpcId>,
    pub(super) device: ClientDevice,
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
    /// A connection from a client admitted by the key `link` names, which `revoke` closes, to `endpoint`. It's the
    /// device its key is, and one on the hub's machine says in its hello what that's called.
    pub(super) fn dialed(hub: &Arc<Hub>, link: DeviceLink, revoke: Revoke, endpoint: Endpoint) -> Gate {
        let origin = match endpoint {
            Endpoint::Loopback => Origin::Loopback { link, said: None },
            Endpoint::Relayed => Origin::Relayed { link },
        };
        Gate {
            dialed: None,
            origin,
            greeted: false,
            durable: false,
            projects: false,
            _counted: Counted::client(hub),
            revoke,
        }
    }

    pub(super) fn greeting(&self) -> Greeting {
        Greeting { operation_id: None, device: self.client_device() }
    }

    /// The device the connection's client is on: the key it was admitted by, called what it paired as, or on the hub's
    /// machine what its hello said, if anything, and otherwise what its key is listed as.
    pub(super) fn client_device(&self) -> ClientDevice {
        self.origin.device()
    }

    /// The key the connection is noted as, which revoking closes it by.
    pub(super) fn link(&self) -> &DeviceLink {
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
                Ok(mut reply) => {
                    // Goes at client protocol 8 if 7 requires streams on iroh. Until then a client on 6
                    // can leave out the offer. A single-stream transport still has no dialed connection.
                    if !matches!(request, ClientRequest::Hello(Hello { streams: true, .. })) {
                        self.dialed = None;
                    }
                    reply.streams = self.dialed.is_some();
                    // Goes at client protocol 8 if 7 requires operation IDs. Clients on 6 may omit the offer.
                    self.durable = matches!(request, ClientRequest::Hello(Hello { durable_retries_v1: true, .. }));
                    reply.durable_retries_v1 = self.durable;
                    self.projects = reply.streams
                        && self.durable
                        && matches!(request, ClientRequest::Hello(Hello { rrpc_projects_v1: true, .. }));
                    reply.rrpc_projects_v1 = self.projects;
                    self.greeted = true;
                    // Only a client on the hub's machine says what its device is called. Any other is what it paired
                    // as.
                    if let Origin::Loopback { said, .. } = &mut self.origin {
                        *said = said_name(&request);
                    }
                    Admit::Answer(ReplyOutcome::Response(ClientResponse::Hello(reply)))
                }
                Err(error) => Admit::Refuse(ReplyOutcome::Error(error)),
            };
        }
        Admit::Handle(request)
    }
}

/// What a client's hello says its device is called. The hub doesn't read the ID it gives, since the device is the key
/// the client was admitted by. A hello isn't refused for a name the hub can't show, since a hello only finds a version
/// both sides speak, and the device is called what its key is listed as instead.
fn said_name(request: &ClientRequest) -> Option<String> {
    let ClientRequest::Hello(Hello { device: Some(device), .. }) = request else { return None };
    match device_name_from(&device.name) {
        Ok(name) => Some(name.to_string()),
        Err(e) => {
            warn!(
                name: "client.device_name_refused",
                error = %e,
                "A client said its device is called something that can't be shown, so it's called what its key is listed as"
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
impl Gate {
    /// A connection from a client on the hub's machine, taken to be admitted by `key`, listed as `name`, without the
    /// list being read, so revoking `key` doesn't close it.
    pub(super) fn on_this_machine(hub: &Arc<Hub>, key: &str, name: &str) -> Gate {
        let link = DeviceLink::named(key, name);
        Gate::dialed(hub, link, Arc::new(watch::Sender::new(false)), Endpoint::Loopback)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(id: &str, name: &str) -> ClientDevice {
        ClientDevice { id: id.into(), name: name.to_string() }
    }

    /// A client is the device its key proved on either endpoint, so a hello can't make a device out of a key it doesn't
    /// have. On the hub's machine its hello says what that device is called.
    #[test]
    fn a_client_is_the_device_its_key_proved_and_on_the_hubs_machine_its_hello_names_it() {
        let link = || DeviceLink::named("the-key", "desktop");

        let on_loopback = Origin::Loopback { link: link(), said: Some("Ada’s MacBook Air".to_string()) };
        let on_loopback_saying_nothing = Origin::Loopback { link: link(), said: None };
        let through_the_relay = Origin::Relayed { link: link() };

        assert_eq!(on_loopback.device(), device("the-key", "Ada’s MacBook Air"));
        assert_eq!(on_loopback_saying_nothing.device(), device("the-key", "desktop"));
        assert_eq!(through_the_relay.device(), device("the-key", "desktop"));
    }
}
