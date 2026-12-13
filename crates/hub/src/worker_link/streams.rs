use std::sync::Arc;

use protocol::client::{ApiError, ErrorCode};
use protocol::worker::{Request, WorkerCall, WorkerFrame};

use super::connection::lost;
use super::{Carrier, WorkerLink};
use crate::error::internal;
use crate::hub::Hub;

impl WorkerLink {
    /// A reply of another kind fails here, so a caller has only the reply it asked for to handle.
    pub(crate) async fn call<R: Request>(&self, request: R) -> Result<R::Reply, ApiError> {
        let request = request.into_request();
        let route = request.route();
        if route != protocol::rpc::Route::Ordered
            && let Some(streams) = self.streams.get()
        {
            if !self.is_open() {
                return Err(lost());
            }
            let encode = move || protocol::frame::encode(&request).map_err(|e| internal(e.to_string()));
            let line = if route == protocol::rpc::Route::Transfer {
                tokio::task::spawn_blocking(encode).await.map_err(|e| internal(e.to_string()))??
            } else {
                encode()?
            };
            let response = streams.call(&line, route).await.map_err(|_| lost())?;
            let decode = move || {
                protocol::frame::decode::<protocol::client::Outcome<R::Reply>>(&response)
                    .map_err(|e| ApiError::new(ErrorCode::Worker, format!("couldn't read the worker's reply: {e}")))?
                    .into_result()
            };
            return if route == protocol::rpc::Route::Transfer {
                tokio::task::spawn_blocking(decode).await.map_err(|e| internal(e.to_string()))?
            } else {
                decode()
            };
        }
        self.send_call(|id| WorkerCall { id, request }).await?.await
    }

    pub(super) fn receive_pictures(self: &Arc<Self>, hub: &Arc<Hub>) {
        let Carrier::Dialed(connection) = &self.carrier else { return };
        if self.streams.get().is_none() {
            return;
        }
        let (connection, hub, link) = (connection.clone(), hub.clone(), self.clone());
        tokio::spawn(async move {
            let mut closed = link.closed.subscribe();
            let receive = connection_rpc::feeds::receive(connection, move |frame| {
                match frame {
                    WorkerFrame::TerminalPicture { terminal, picture } => {
                        hub.terminal_picture(&link, &terminal, picture);
                    }
                    WorkerFrame::Terminal { terminal, update } => hub.terminal_update(&link, terminal, &update),
                    WorkerFrame::Reply { .. }
                    | WorkerFrame::AgentEvent { .. }
                    | WorkerFrame::AgentDelta { .. }
                    | WorkerFrame::AgentRetrying { .. }
                    | WorkerFrame::AgentTail { .. }
                    | WorkerFrame::AgentReport { .. }
                    | WorkerFrame::Ask { .. }
                    | WorkerFrame::Branches { .. }
                    | WorkerFrame::ChildBranches { .. }
                    | WorkerFrame::Changes { .. } => return false,
                }
                true
            });
            tokio::select! {
                () = receive => {}
                _ = closed.wait_for(|ended| *ended) => {}
            }
        });
    }
}
