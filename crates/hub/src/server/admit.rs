//! What a connection has to do before anything else, and what a client may ask. Every client the hub admits, by the key
//! its endpoint's handshake proved or by the socket only this user can open, is the hub's user and may ask anything, as
//! `docs/decisions/clients-dial-the-hub.md` says. Each says hello first, but for what works without one.

use std::sync::Arc;

use protocol::client::{ApiError, ClientRequest, ClientResponse, Hello, HelloReply, ReplyOutcome};
use protocol::frame;
use protocol::model::ClientDevice;
use protocol::pairing::device_name_from;
use tokio::sync::watch;
use tracing::warn;

use super::counted::Counted;
use crate::error::internal;
use crate::hub::Hub;
use crate::remote::{DeviceLink, Revoke};

pub(super) struct Gate {
    /// Whether its hello has found a version of the client protocol both speak.
    greeted: bool,
    /// Counted among the hub's clients from the start, so a connection that never says hello still counts. Let go of
    /// last, as the connection ends.
    _counted: Counted,
    /// The key the connection is noted as, under the name it's listed under, if it came through an endpoint, so revoking
    /// it closes the connection.
    pub(super) device: Option<DeviceLink>,
    /// Whether the device a request says it's from is `device`, as a key through the endpoint with relays is, and not
    /// what the hello says. A client on the hub's machine says which device it's on, such as the app's own machine.
    device_by_key: bool,
    /// The device a client on the hub's machine said in its hello it's on, if it said one the hub can show.
    said: Option<ClientDevice>,
    /// Set if the key the connection was admitted by is revoked.
    revoke: Revoke,
}

/// What a connection's hello said, which a request it sends after can depend on.
pub(super) struct Greeting {
    /// The device its client is on, as [`Gate::client_device`] says.
    pub(super) device: Option<ClientDevice>,
}

/// What to do with a request.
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
            greeted: false,
            _counted: Counted::client(hub),
            device: None,
            device_by_key: false,
            said: None,
            revoke: Arc::new(watch::Sender::new(false)),
        }
    }

    /// A connection from a client admitted by the key `link` names, which `revoke` closes. One that came through the
    /// endpoint with relays is the device its key is, and one on the hub's machine says its device in its hello.
    pub(super) fn dialed(hub: &Arc<Hub>, link: DeviceLink, revoke: Revoke, device_by_key: bool) -> Gate {
        Gate { greeted: false, _counted: Counted::client(hub), device: Some(link), device_by_key, said: None, revoke }
    }

    /// What the connection's hello said, as [`Greeting`] says.
    pub(super) fn greeting(&self) -> Greeting {
        Greeting { device: self.client_device() }
    }

    /// The device the connection's client is on: the key it was admitted by, if it came through the endpoint with
    /// relays, and otherwise the one it said in its hello, if any.
    pub(super) fn client_device(&self) -> Option<ClientDevice> {
        match &self.device {
            Some(link) if self.device_by_key => {
                Some(ClientDevice { id: link.device_id.clone(), name: link.device_name.clone() })
            }
            _ => self.said.clone(),
        }
    }

    /// Becomes true if the key the connection was admitted by is revoked.
    pub(super) fn revoked(&self) -> watch::Receiver<bool> {
        self.revoke.subscribe()
    }

    pub(super) fn max_frame_bytes() -> usize {
        frame::MAX_FRAME_BYTES
    }

    pub(super) fn admit(&mut self, hub: &Arc<Hub>, request: ClientRequest) -> Admit {
        if !self.greeted && works_without_hello(&request) {
            return Admit::Handle(request);
        }
        if !self.greeted {
            return match hello(hub, &request) {
                Ok(reply) => {
                    self.greeted = true;
                    // A device known by its key is the one the connection proved, whatever it says.
                    if !self.device_by_key {
                        self.said = said_device(&request);
                    }
                    Admit::Answer(ReplyOutcome::Response(ClientResponse::Hello(reply)))
                }
                Err(error) => Admit::Refuse(ReplyOutcome::Error(error)),
            };
        }
        Admit::Handle(request)
    }
}

/// The device a hello says its client is on, if it says one with an ID and a name the hub can show, by the rules a
/// paired device's name follows. A hello isn't refused for it, since a hello only finds a version both sides speak, so
/// one the hub can't show is as good as none, and a request that needs a device says so.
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
