use std::time::Instant;

use protocol::client::{ClientRequest, Reply as _, Request};
use protocol::frame::{self, Invocation};

use super::frames::end_connection;
use super::{ClientError, Connection, Result};
use crate::diagnostics::Progress;

impl Connection {
    pub(super) fn exchange<R: Request>(
        &self,
        call: &Invocation<ClientRequest>,
        deadline: Option<Instant>,
        progress: Option<&mut Progress>,
    ) -> Result<R::Reply> {
        // Goes at client protocol 7. Only Client 6 can submit these JSON edits.
        if self.application_client().is_some()
            && matches!(
                call.request,
                ClientRequest::HubConfigure(_) | ClientRequest::WorkspaceRename(_) | ClientRequest::SessionRename(_)
            )
        {
            return Err(rrpc::Error::Unsupported.into());
        }
        // Goes at client protocol 7. Clients on 6 can send bare JSON on separate streams. Recovery stays on control.
        let route = call.request.route();
        let response = if self.inner.streams.get().is_some()
            && route != protocol::rpc::Route::Ordered
            && let Some(streams) = self.closer.streams()
        {
            if self.is_disconnected() {
                return Err(ClientError::Disconnected);
            }
            let unexpected = |e: serde_json::Error| {
                ClientError::Unexpected(format!("{:?} error at line {}, column {}", e.classify(), e.line(), e.column()))
            };
            let bytes =
                if self.inner.durable.get().is_some() { frame::encode(call) } else { frame::encode(&call.request) }
                    .map_err(unexpected)?;
            let reply = streams.call(&bytes, route, progress).inspect_err(|error| {
                if matches!(error, ClientError::Disconnected) {
                    end_connection(&self.inner);
                }
            })?;
            frame::decode::<protocol::client::Outcome<R::Reply>>(&reply).map_err(unexpected)?.into_result()?
        } else {
            let response = self.exchange_until(call, deadline)?;
            R::Reply::read(response).map_err(|response| ClientError::Unexpected(format!("{response:?}")))?
        };
        Ok(response)
    }
}
