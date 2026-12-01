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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Origin {
    /// The Unix socket, which only this user can open, or the loopback endpoint, where a client is admitted only if its
    /// key is on the list only this user can write.
    Local,
    /// TLS over TCP, from anything that can reach the port.
    Network,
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
    pub(super) device: Option<DeviceLink>,
    /// If it said one the hub can show.
    said: Option<ClientDevice>,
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
    /// Counted among the hub's clients from the start.
    pub(super) fn local(hub: &Arc<Hub>) -> Gate {
        Gate {
            origin: Origin::Local,
            stage: Stage::Admitted { greeted: false, _counted: Counted::client(hub) },
            device: None,
            said: None,
            revoke: Arc::new(watch::Sender::new(false)),
        }
    }

    /// Holding `unproven` until it authenticates.
    pub(super) fn network(deadline: Instant, unproven: OwnedSemaphorePermit) -> Gate {
        Gate {
            origin: Origin::Network,
            stage: Stage::Authenticating { deadline, _unproven: unproven },
            device: None,
            said: None,
            revoke: Arc::new(watch::Sender::new(false)),
        }
    }

    pub(super) fn greeting(&self) -> Greeting {
        Greeting { device: self.client_device() }
    }

    /// The one it authenticated as, from the network, and otherwise the one it said in its hello.
    pub(super) fn client_device(&self) -> Option<ClientDevice> {
        match &self.device {
            Some(link) => Some(ClientDevice { id: link.device_id.clone(), name: link.device_name.clone() }),
            None => self.said.clone(),
        }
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
        let origin = self.origin;
        match &mut self.stage {
            Stage::Authenticating { .. } => self.authenticate(hub, &request).await,
            Stage::Admitted { greeted: false, .. } if origin == Origin::Local && works_without_hello(&request) => {
                Admit::Handle(request)
            }
            Stage::Admitted { greeted: greeted @ false, .. } => match hello(hub, &request) {
                Ok(reply) => {
                    *greeted = true;
                    // Over the network, the device is the one the connection authenticated as, whatever it says.
                    if origin == Origin::Local {
                        self.said = said_device(&request);
                    }
                    Admit::Answer(ReplyOutcome::Response(ClientResponse::Hello(reply)))
                }
                Err(error) => Admit::Refuse(ReplyOutcome::Error(error)),
            },
            Stage::Admitted { greeted: true, .. } if origin == Origin::Network && local_only(&request) => {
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
                self.device = Some(link);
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

/// So a hub a client can't otherwise talk to can still be seen and stopped. Only the socket gets this, because a
/// device on the network may never stop the hub.
fn works_without_hello(request: &ClientRequest) -> bool {
    matches!(request, ClientRequest::HubStatus | ClientRequest::HubShutdown | ClientRequest::HubRestart)
}

/// Every request is listed, so a new one has to be decided here.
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
