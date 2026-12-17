//! The client protocols with a Hello exchange. Admission by key precedes any request.

use protocol::Build;
use protocol::client::{
    ApiError, ClientRequest, ClientResponse, ErrorCode, Hello, HelloReply, HubRefusing, ReplyOutcome,
};
use protocol::model::ClientDevice;
use protocol::pairing::device_name_from;
use protocol::versions::Versions;
use rrpc_runtime::Compression;
use tracing::warn;

use crate::incoming::{AdmittedClient, Endpoint};
use crate::remote::DeviceLink;
use crate::versions;

/// Only the loopback endpoint uses the name from Hello. The key always determines the identity.
fn device(link: &DeviceLink, endpoint: Endpoint, said: Option<&str>) -> ClientDevice {
    let name = match endpoint {
        Endpoint::Loopback => said.unwrap_or(&link.device_name),
        Endpoint::Relayed => &link.device_name,
    };
    ClientDevice { id: link.device_id.clone(), name: name.to_owned() }
}

pub(super) struct HelloState<'a> {
    pub(super) client: &'a mut AdmittedClient,
    said: Option<String>,
    pub(super) dialed: Option<connection_iroh::Connection>,
    /// A version selected in ALPN fixes the only version a hello can confirm.
    versions: Versions,
    /// Whether its hello has found a version of the client protocol both speak.
    greeted: bool,
    pub(super) durable: bool,
    pub(super) projects: Option<Compression>,
}

#[derive(Clone)]
pub(super) struct Greeting {
    pub(super) operation_id: Option<protocol::model::RpcId>,
    pub(super) device: ClientDevice,
}

pub(super) enum HelloAction {
    /// Answer it as usual, alongside whatever comes after it.
    Handle(ClientRequest),
    /// Answered here, before anything after it is read.
    Answer(ReplyOutcome),
    /// Answered here, and then the connection closes.
    Refuse(ReplyOutcome),
}

impl<'a> HelloState<'a> {
    pub(super) fn new(
        client: &'a mut AdmittedClient,
        versions: Versions,
        dialed: Option<connection_iroh::Connection>,
    ) -> Self {
        Self { client, said: None, dialed, versions, greeted: false, durable: false, projects: None }
    }

    pub(super) fn greeting(&self) -> Greeting {
        Greeting { operation_id: None, device: self.client_device() }
    }

    /// The device the connection's client is on: the key it was admitted by, called what it paired as, or on the hub's
    /// machine what its hello said, if anything, and otherwise what its key is listed as.
    fn client_device(&self) -> ClientDevice {
        device(&self.client.link, self.client.endpoint, self.said.as_deref())
    }

    pub(super) fn receive(&mut self, build: Build, request: ClientRequest, in_use: &crate::hub::InUse) -> HelloAction {
        if self.greeted || works_without_hello(&request) {
            return HelloAction::Handle(request);
        }
        let (offer, mut reply) = match negotiate(build, &request, self.versions) {
            Ok(agreed) => agreed,
            Err(error) => return HelloAction::Refuse(ReplyOutcome::Error(error)),
        };
        // Goes at client protocol 8. Only JSON clients negotiate streams, retries, Projects and compression here.
        if !offer.streams {
            self.dialed = None;
        }
        reply.streams = self.dialed.is_some();
        self.durable = offer.durable_retries_v1;
        reply.durable_retries_v1 = self.durable;
        // Goes at client protocol 8. The client counts on 7. Keep this admission for revocation and
        // count its requests normally. Retiring the hold also makes late activity reports harmless.
        if offer.rrpc.companion
            && self.dialed.as_ref().is_some_and(|wire| wire.alpn() == protocol::dialing::ClientProtocol::V6.alpn())
        {
            self.client.counted.take();
            in_use.end();
            reply.rrpc.companion = true;
        } else if reply.streams && self.durable && offer.rrpc.projects_v1 {
            reply.rrpc.projects_v1 = true;
            reply.rrpc.zstd_v1 = offer.rrpc.zstd_v1 && self.client.endpoint == Endpoint::Relayed;
            self.projects = Some(if reply.rrpc.zstd_v1 { Compression::Zstd } else { Compression::Plain });
        }
        self.greeted = true;
        if self.client.endpoint == Endpoint::Loopback {
            self.said = said_name(offer);
        }
        HelloAction::Answer(ReplyOutcome::Response(ClientResponse::Hello(reply)))
    }
}

fn negotiate(build: Build, request: &ClientRequest, offered: Versions) -> Result<(&Hello, HelloReply), ApiError> {
    let ClientRequest::Hello(hello) = request else {
        let message = "the first request on a connection must be hello";
        return Err(ApiError::new(ErrorCode::VersionMismatch, message));
    };
    let theirs = Versions::from_hello(hello.protocol_version, hello.oldest_protocol_version);
    let Some(chosen) = offered.newest_shared(theirs) else {
        let message = format!(
            "this hub is version {} on {}, and this client speaks {theirs}. Stopping the hub, which also stops its agents, lets one that matches start",
            build.version(),
            offered,
        );
        let hub = HubRefusing { version: build.version().to_string(), speaks: versions::CLIENTS };
        return Err(ApiError::versions_differ(message, hub));
    };
    let reply = HelloReply {
        rrpc: protocol::client::Rrpc::default(),
        durable_retries_v1: false,
        streams: false,
        protocol_version: chosen,
        hub_version: build.version().to_string(),
    };
    Ok((hello, reply))
}

/// What a client's hello says its device is called. The hub doesn't read the ID it gives, since the device is the key
/// the client was admitted by. A hello isn't refused for a name the hub can't show, since a hello only finds a version
/// both sides speak, and the device is called what its key is listed as instead.
fn said_name(hello: &Hello) -> Option<String> {
    let device = hello.device.as_ref()?;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_loopback_can_name_the_device_and_neither_endpoint_can_change_its_key() {
        let link = DeviceLink::named("the-key", "desktop");
        let named = |name: &str| ClientDevice { id: "the-key".into(), name: name.to_string() };
        let name = "Ada’s MacBook Air".to_string();
        assert_eq!(device(&link, Endpoint::Loopback, Some(&name)), named(&name));
        assert_eq!(device(&link, Endpoint::Loopback, None), named("desktop"));
        assert_eq!(device(&link, Endpoint::Relayed, Some(&name)), named("desktop"));
    }
}
