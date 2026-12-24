use std::io;

use protocol::client::{ApiError, ErrorCode};
use protocol::model::ProviderDeclaration;
use protocol::provider::machines::{Binding, MachinesClient, OPEN_TIMEOUT, OpenOutcome};
use protocol::provider::v2::{HubToProvider, ProviderV2};
use providers::ProviderError;
use rrpc::{Error, Side};
use rrpc_runtime::{Connection, Limits, Session};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::time::{Instant, timeout_at};
use tracing::info;

use super::ProgramProvider;

pub(super) struct Rpc {
    connection: Connection<ProviderV2>,
    pub(super) session: Session,
}

impl Rpc {
    pub(super) fn close(&self, reason: Error) {
        self.session.end(reason);
        self.connection.close(reason);
    }

    pub(super) fn is_stopped(&self) -> bool {
        self.connection.is_stopped()
    }

    pub(super) async fn closed(&self) -> Error {
        self.connection.closed().await
    }
}

impl ProgramProvider {
    pub(super) async fn open_machines(
        &self,
        reader: impl AsyncRead + Unpin + Send + 'static,
        writer: impl AsyncWrite + Unpin + Send + 'static,
        until: Option<std::time::Instant>,
    ) -> Result<(Rpc, ProviderDeclaration), ProviderError> {
        let deadline = Instant::now() + self.hello_within.min(OPEN_TIMEOUT);
        let deadline = until.map_or(deadline, |until| deadline.min(until.into()));
        let failed = |error: Error| {
            let kind = if error == Error::Timeout { io::ErrorKind::TimedOut } else { io::ErrorKind::Other };
            ProviderError::io(format!("opening machines on provider {}", self.name), io::Error::new(kind, error))
        };
        let peer = self.name.as_bytes().to_vec();
        let preface =
            rrpc_stdio::negotiate_profile::<ProviderV2>(reader, writer, Side::Initiator, peer, Limits::default());
        let pipes = timeout_at(deadline, preface).await.map_err(|_| failed(Error::Timeout))?.map_err(failed)?;
        let connection = Connection::<ProviderV2>::builder(pipes).start().map_err(failed)?;
        let mut session = Session::new(HubToProvider::spec());
        session.authenticated(connection.channel()).map_err(failed)?;
        let machines = MachinesClient::new(session.client());
        let binding = Binding { hub: self.hub_id.clone(), worker_build: self.build.version().into() };
        let outcome = machines.open(binding).until(deadline.into_std()).await.map_err(failed)?;
        let declared = match outcome {
            OpenOutcome::Opened(value) => value,
            OpenOutcome::AlreadyBound => {
                return Err(ProviderError::Answered(ApiError::new(
                    ErrorCode::Conflict,
                    "The provider is bound to a different hub or worker build.",
                )));
            }
            OpenOutcome::Unavailable => {
                return Err(ProviderError::Answered(ApiError::new(
                    ErrorCode::Unavailable,
                    "The provider couldn't describe its machines.",
                )));
            }
        };
        let (called, build) = (declared.provider.clone(), declared.build.clone());
        let declaration = declared.try_into().map_err(failed)?;
        info!(name: "provider.opened", provider = self.name, called, build, "Opened a provider's machines");
        Ok((Rpc { connection, session }, declaration))
    }
}
