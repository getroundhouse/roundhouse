//! A device authenticates first, then every client says hello.

use std::sync::Arc;
use std::time::Duration;

use protocol::client::{ApiError, ClientRequest, ClientResponse, ErrorCode, Hello, HelloReply, ReplyOutcome};
use protocol::frame;
use protocol::model::ClientDevice;
use protocol::pairing::device_name_from;
use tokio::sync::{OwnedSemaphorePermit, watch};
use tokio::time::Instant;
use tracing::warn;

use super::counted::Counted;
use crate::error::internal;
use crate::hub::Hub;
use crate::remote::{DeviceLink, Revoke};
use crate::worker_dial::Endpoint;

/// Where a connection comes from, which decides what it has to do first, what it may ask, and which device it's on.
/// Every one but a token's is the hub's user, however its key was listed, and may ask anything: the Unix socket, which
/// only this user can open, as `run::bind_socket` makes sure, and either of the hub's endpoints, where a client is
/// admitted only if its key is on the list, which pairing writes to as well as this user, as `dialing::client_list`
/// says.
enum Origin {
    /// The Unix socket, from a client on the hub's machine, which says which device it's on in its hello, such as the
    /// app's own machine, and `said` is what it said, if it said one the hub can show.
    Socket { said: Option<ClientDevice> },
    /// The hub's loopback endpoint, from a client on the hub's machine, which says which device it's on in its hello,
    /// such as the app's own machine, and `said` is what it said, if it said one the hub can show.
    Loopback { link: DeviceLink, said: Option<ClientDevice> },
    /// The endpoint with relays, from a client that may be on another machine, which is the device its key is, whatever
    /// its hello says.
    Relayed { link: DeviceLink },
    /// TLS over TCP with a token, from anything that can reach the port, which is the device that authenticated, once
    /// it has. It can't stop the hub or manage devices, which goes with TLS.
    Token { link: Option<DeviceLink> },
}

impl Origin {
    /// The device a connection's client is on, as [`Gate::client_device`] says.
    fn device(&self) -> Option<ClientDevice> {
        let of = |link: &DeviceLink| ClientDevice { id: link.device_id.clone(), name: link.device_name.clone() };
        match self {
            Self::Socket { said } | Self::Loopback { said, .. } => said.clone(),
            Self::Relayed { link } | Self::Token { link: Some(link) } => Some(of(link)),
            Self::Token { link: None } => None,
        }
    }

    /// The device the connection is noted as, which revoking closes it by.
    fn link(&self) -> Option<&DeviceLink> {
        match self {
            Self::Socket { .. } | Self::Token { link: None } => None,
            Self::Loopback { link, .. } | Self::Relayed { link } | Self::Token { link: Some(link) } => Some(link),
        }
    }
}

/// Far more than pairing or authenticating needs, and far less than the usual limit, so a connection that hasn't
/// authenticated can't make the hub hold much.
const MAX_FIRST_FRAME_BYTES: usize = 16 * 1024;
/// One deadline covers the TLS handshake and pairing or authenticating, so a connection can't take the whole of each.
pub(super) const AUTHENTICATE_WITHIN: Duration = Duration::from_secs(10);

enum Stage {
    /// Before pairing or authenticating, which it has to do by `deadline`. Until then it holds a place among the
    /// connections that haven't authenticated.
    Authenticating { deadline: Instant, _unproven: OwnedSemaphorePermit },
    /// Only a client on the hub's machine, or a device that has authenticated, is counted, so anyone on the network
    /// can't make the count say more than who's using it. `greeted` says whether its hello found a version both speak.
    Admitted { greeted: bool, _counted: Counted },
}

pub(super) struct Gate {
    origin: Origin,
    stage: Stage,
    /// Set if the device the connection authenticated as is revoked.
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
    /// A connection on the Unix socket, counted among the hub's clients from the start.
    pub(super) fn local(hub: &Arc<Hub>) -> Gate {
        Gate {
            origin: Origin::Socket { said: None },
            stage: Stage::Admitted { greeted: false, _counted: Counted::client(hub) },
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
        Gate { origin, stage: Stage::Admitted { greeted: false, _counted: Counted::client(hub) }, revoke }
    }

    /// A connection from the network, accepted [`AUTHENTICATE_WITHIN`] before `deadline`, holding `unproven` until it
    /// authenticates.
    pub(super) fn network(deadline: Instant, unproven: OwnedSemaphorePermit) -> Gate {
        Gate {
            origin: Origin::Token { link: None },
            stage: Stage::Authenticating { deadline, _unproven: unproven },
            revoke: Arc::new(watch::Sender::new(false)),
        }
    }

    pub(super) fn greeting(&self) -> Greeting {
        Greeting { device: self.client_device() }
    }

    /// The one it authenticated as, from the network, and otherwise the one it said in its hello.
    pub(super) fn client_device(&self) -> Option<ClientDevice> {
        self.origin.device()
    }

    /// The device the connection is noted as, if it's one a revoke can close.
    pub(super) fn link(&self) -> Option<&DeviceLink> {
        self.origin.link()
    }

    pub(super) fn revoked(&self) -> watch::Receiver<bool> {
        self.revoke.subscribe()
    }

    pub(super) fn max_frame_bytes(&self) -> usize {
        match self.stage {
            Stage::Authenticating { .. } => MAX_FIRST_FRAME_BYTES,
            Stage::Admitted { .. } => frame::MAX_FRAME_BYTES,
        }
    }

    /// `None` where there's no limit.
    pub(super) fn deadline(&self) -> Option<Instant> {
        match self.stage {
            Stage::Authenticating { deadline, .. } => Some(deadline),
            Stage::Admitted { .. } => None,
        }
    }

    pub(super) async fn admit(&mut self, hub: &Arc<Hub>, request: ClientRequest) -> Admit {
        let token = matches!(self.origin, Origin::Token { .. });
        match &mut self.stage {
            Stage::Authenticating { .. } => self.authenticate(hub, &request).await,
            Stage::Admitted { greeted: false, .. } if !token && works_without_hello(&request) => Admit::Handle(request),
            Stage::Admitted { greeted: greeted @ false, .. } => match hello(hub, &request) {
                Ok(reply) => {
                    *greeted = true;
                    // Only a client on the hub's machine says which device it's on. Any other is the one it proved.
                    if let Origin::Socket { said } | Origin::Loopback { said, .. } = &mut self.origin {
                        *said = said_device(&request);
                    }
                    Admit::Answer(ReplyOutcome::Response(ClientResponse::Hello(reply)))
                }
                Err(error) => Admit::Refuse(ReplyOutcome::Error(error)),
            },
            Stage::Admitted { greeted: true, .. } if token && local_only(&request) => {
                let message = "only a client on the hub's own machine can ask that";
                Admit::Answer(ReplyOutcome::Error(ApiError::new(ErrorCode::LocalOnly, message)))
            }
            Stage::Admitted { greeted: true, .. } => Admit::Handle(request),
        }
    }

    async fn authenticate(&mut self, hub: &Arc<Hub>, request: &ClientRequest) -> Admit {
        let authenticated = if let ClientRequest::Pair(protocol::client::devices::Pair { code, device_name }) = request
        {
            hub.pair(code, device_name, &self.revoke).await.map(|(token, link)| {
                (
                    ClientResponse::Paired(protocol::client::devices::Paired {
                        device_id: link.device_id.clone(),
                        token,
                    }),
                    link,
                )
            })
        } else if let ClientRequest::Authenticate(protocol::client::devices::Authenticate { token }) = request {
            hub.authenticate(token, &self.revoke).await.map(|link| (ClientResponse::Ok, link))
        } else {
            let message = "a connection from the network has to pair or authenticate first";
            Err(ApiError::new(ErrorCode::Unauthorized, message))
        };
        match authenticated {
            Ok((response, link)) => {
                self.origin = Origin::Token { link: Some(link) };
                // Gives up its place among those that haven't authenticated.
                self.stage = Stage::Admitted { greeted: false, _counted: Counted::client(hub) };
                Admit::Answer(ReplyOutcome::Response(response))
            }
            Err(error) => Admit::Refuse(ReplyOutcome::Error(error)),
        }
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
/// Every client but a token's is the hub's user, so it gets this, and a token's connection, which may never stop the
/// hub, doesn't.
fn works_without_hello(request: &ClientRequest) -> bool {
    matches!(request, ClientRequest::HubStatus | ClientRequest::HubShutdown | ClientRequest::HubRestart)
}

/// What a token's connection may not ask: stopping the hub, and choosing which devices can reach it. Every other client
/// may. Every request is listed, so a new one has to be decided here.
#[expect(
    clippy::too_many_lines,
    reason = "every request is classified explicitly so new requests cannot accidentally expose local administration"
)]
fn local_only(request: &ClientRequest) -> bool {
    use ClientRequest as R;
    match request {
        R::PairingStart
        | R::PairingWait(..)
        | R::DeviceList
        | R::DeviceRevoke(..)
        | R::HubStatus
        | R::HubShutdown
        | R::HubShutdownIfIdle
        | R::HubRestart => true,
        // A hub installed as a service is used from other machines, so any paired device can update it, which
        // restarts it, as `docs/spec/hubs.md` says.
        R::HubUpdateTo(..)
        | R::Pair(..)
        | R::Authenticate(..)
        | R::Hello(..)
        | R::HubConfigure(..)
        | R::RepoAdd(..)
        | R::RepoAddLinked(..)
        | R::GithubRepositoryList(..)
        | R::RepoList
        | R::ModelsFor(_)
        | R::AgentList
        | R::WorkspaceCreate(..)
        | R::WorkspaceList(..)
        | R::WorkspaceArchive(..)
        | R::WorkspaceRestore(..)
        | R::WorkspaceRename(..)
        | R::WorkspaceRegenerateTitle(..)
        | R::WorkspaceStatus(..)
        | R::WorkspaceDiff(..)
        | R::WorkspaceFileDiff(..)
        | R::WorkspaceSetupLog(..)
        | R::WorkspaceRerunSetup(..)
        | R::WorkspacePullRequest(..)
        | R::ReferencesRead(..)
        | R::CommentAdd(..)
        | R::CommentList(..)
        | R::CommentEdit(..)
        | R::CommentDelete(..)
        | R::SessionCreate(..)
        | R::SessionEnsure(..)
        | R::SessionList(..)
        | R::SessionGet(..)
        | R::SessionRead(..)
        | R::SessionPromptList(..)
        | R::SessionCompactionList(..)
        | R::SessionFind(..)
        | R::ProposalAnswer(..)
        | R::ProposalAnotherRound(..)
        | R::ProposalRevisionsRead(..)
        | R::SessionReadPlaces(..)
        | R::SessionPrompt(..)
        | R::AttachmentAdd(..)
        | R::AttachmentRead(..)
        | R::AttachmentReadRange(..)
        | R::AttachmentRemove(..)
        | R::SessionAssignAccount(..)
        | R::AccountConnect(..)
        | R::AccountSetDefault(..)
        | R::AccountSetAutomatic(..)
        | R::AccountDisconnect(..)
        | R::AccountSetReserve(..)
        | R::GithubAccountConnect(..)
        | R::GithubAccountConnectGh
        | R::HubGhLogin
        | R::HubMachineLogins
        | R::GithubAccountDisconnect(..)
        | R::GithubAccountSetDefault(..)
        | R::GithubSignInStart(..)
        | R::GithubSignInCancel(..)
        | R::GithubAppManifestWrite(..)
        | R::GithubAppMake(..)
        | R::GithubAppInstallationsConnect(..)
        | R::GithubAppRemove(..)
        | R::ToolServerCheck(..)
        | R::ToolServerSave(..)
        | R::ToolServerSaveCancel(..)
        | R::ToolServerAdd(..)
        | R::ToolServerEdit(..)
        | R::ToolServerRemove(..)
        | R::ToolSignInStart(..)
        | R::ToolSignInFinish(..)
        | R::ToolSignInCancel(..)
        | R::WorkspaceFiles(..)
        | R::WorkspaceFolderRead(..)
        | R::WorkspaceFileRead(..)
        | R::WorkspaceFileReadAt(..)
        | R::WorkspaceFileOpenAt(..)
        | R::WorkspaceFilePages(..)
        | R::WorkspaceFileReadRange(..)
        | R::SessionQueue(..)
        | R::SessionChangeQueued(..)
        | R::SessionUnqueue(..)
        | R::SessionSendQueued(..)
        | R::SessionDecide(..)
        | R::SessionCancel(..)
        | R::SessionCompact(..)
        | R::SessionReloadToolServer(..)
        | R::SessionConfigure(..)
        | R::SessionClose(..)
        | R::SessionReopen(..)
        | R::SessionMarkRead(..)
        | R::SessionMarkUnread(..)
        | R::SessionConversationStart(..)
        | R::SessionConversationEnd(..)
        | R::SessionReplyHeard(..)
        | R::SessionSpeaking(..)
        | R::SessionCallOffWait(..)
        | R::SessionDraft(..)
        | R::SessionDecisionDraft(..)
        | R::WorkspaceCommentDraft(..)
        | R::NewWorkspaceDraftKeep(..)
        | R::NewWorkspaceDraftFileAdd(..)
        | R::NewWorkspaceDraftFileRead(..)
        | R::NewWorkspaceDraftFileRemove(..)
        | R::NewWorkspaceCreate(..)
        | R::SessionRename(..)
        | R::TerminalOpen(..)
        | R::TerminalRows(..)
        | R::TerminalBounds(..)
        | R::TerminalText(..)
        | R::TerminalTyped(..)
        | R::TerminalFit(..)
        | R::TerminalClose(..)
        | R::Subscribe(..)
        | R::Unknown => false,
    }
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

    /// A client is the device its connection proved, unless it's on the hub's machine, where it says which device it's
    /// on, and the socket's says none. So a hello can't make a device out of a key it doesn't have.
    #[test]
    fn a_client_is_the_device_its_key_proved_unless_it_is_on_the_hubs_machine() {
        let link = || DeviceLink::named("the-key", "Ada’s iPhone");
        let said = Some(device("what-it-said", "Whatever"));

        let on_the_socket = Origin::Socket { said: said.clone() };
        let on_loopback = Origin::Loopback { link: link(), said: said.clone() };
        let on_loopback_saying_nothing = Origin::Loopback { link: link(), said: None };
        let through_the_relay = Origin::Relayed { link: link() };
        let by_token = Origin::Token { link: Some(link()) };
        let before_authenticating = Origin::Token { link: None };

        assert_eq!(on_the_socket.device(), said);
        assert_eq!(on_loopback.device(), said);
        assert_eq!(on_loopback_saying_nothing.device(), None);
        assert_eq!(through_the_relay.device(), Some(device("the-key", "Ada’s iPhone")));
        assert_eq!(by_token.device(), Some(device("the-key", "Ada’s iPhone")));
        assert_eq!(before_authenticating.device(), None);
        assert!(on_the_socket.link().is_none());
        assert!(on_loopback.link().is_some() && through_the_relay.link().is_some());
    }
}
