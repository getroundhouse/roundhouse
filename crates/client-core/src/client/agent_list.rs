use std::time::Instant;

use protocol::client::admin;
use protocol::client::agent_catalog::AgentCatalogClient;
use protocol::client_to_hub::INITIAL_READ;
use protocol::model::{AgentDescription, ModelListKey, Rev};

use super::{ClientError, Connection, Result};
use crate::{Hub, Reply, Round};

impl Connection {
    /// In the order a client offers them.
    pub fn agent_list(&self) -> Result<Vec<AgentDescription>> {
        let Some(client) = self.application_client() else {
            // Goes at client protocol 7. Only a connection negotiated on 6 needs the JSON request.
            return Ok(self.call(admin::AgentList)?.agents);
        };
        if self.is_disconnected() {
            return Err(ClientError::Disconnected);
        }
        let answer = AgentCatalogClient::new(client.clone()).agent_list().enqueue().and_then(rrpc::Pending::wait);
        // Neither a list nor a refusal from a retired connection belongs to its replacement.
        if self.is_disconnected() {
            return Err(ClientError::Disconnected);
        }
        answer.map_err(Into::into)
    }

    /// Ask for discovery or join a lookup already in progress.
    pub fn models_for(&self, asked: admin::ModelsFor) -> Result<protocol::model::ModelList> {
        self.call(asked)
    }
}

impl Hub {
    /// On a background thread, outside the commands that must finish before exit.
    /// Only the source and revision identify the selection. The watch supplies all choices.
    pub fn request_models(&self, round: Round, request: admin::ModelsFor) -> Reply<(ModelListKey, Rev)> {
        let Ok(connection) = self.ready() else { return Reply::now(Err(ClientError::Disconnected)) };
        if round != self.round() {
            return Reply::now(Err(ClientError::Disconnected));
        }
        let deadline = Instant::now() + INITIAL_READ;
        let Some(watch) = connection.watch_models() else {
            // Goes at client protocol 7. Only 6 needs the answer folded into records.
            return connection.start(move |client| client.models_for(request).map(|list| (list.key, list.rev)));
        };
        Reply::without_exit_wait(move || {
            if Instant::now() >= deadline {
                return Err(rrpc::Error::Timeout.into());
            }
            let list = connection.send_call(request)?.reply_until(deadline)?;
            watch.wait_through(list.rev, deadline)?;
            if connection.is_disconnected() {
                return Err(ClientError::Disconnected);
            }
            Ok((list.key, list.rev))
        })
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use protocol::client::admin::{ModelTarget, ModelsFor};
    use protocol::client::{ClientRequest, ClientResponse, ReplyOutcome};
    use protocol::model::AgentKind;

    use super::*;
    use crate::stand_in_hub::{self, Does};

    fn lookup() -> ModelsFor {
        ModelsFor { agent: AgentKind::Codex, target: ModelTarget::Project("r".into()), again: false }
    }

    #[test]
    fn timing_out_one_lookup_doesnt_close_the_connection_or_leave_a_waiter() {
        let (client, _) = stand_in_hub::pipe(|request| {
            if matches!(request, ClientRequest::ModelsFor(_)) {
                return Does::Nothing;
            }
            let agents = ClientResponse::Agents(admin::Agents { agents: Vec::new() });
            Does::Answers(Box::new(ReplyOutcome::Response(agents)))
        });
        let pending = client.send_call(lookup()).unwrap();
        assert_eq!(client.inner.pending.lock().len(), 1);
        let error = pending.reply_until(Instant::now()).unwrap_err();
        assert!(matches!(error, ClientError::Io(e) if e.kind() == std::io::ErrorKind::TimedOut));
        assert!(client.inner.pending.lock().is_empty());
        assert!(client.agent_list().unwrap().is_empty());
    }

    #[test]
    fn a_dropped_picker_wait_doesnt_hold_up_exit() {
        use protocol::client::v7::ClientToHub;

        use crate::client::queries::Peer;
        use crate::stand_in_hub::StandIn;

        let (send, heard) = flume::bounded(1);
        let (allow, held) = flume::bounded(1);
        let (client, _) = StandIn::default()
            .dialed_as("phone")
            .connect_pipe("test", move |request| {
                if matches!(request, ClientRequest::ModelsFor(_)) {
                    send.send(()).unwrap();
                    let refusal = protocol::client::ApiError::new(protocol::client::ErrorCode::Unavailable, "busy");
                    let answer = Does::Answers(Box::new(ReplyOutcome::Error(refusal)));
                    return Does::After(held.clone(), Box::new(answer));
                }
                Does::Nothing
            })
            .unwrap();
        // Keep the optional watch unopened throughout.
        let peer = ClientToHub::client(Peer(flume::unbounded().0));
        client.use_client_seven(peer, |work| Ok(Box::new(parking_lot::Mutex::new(work)))).unwrap();
        let kept = std::sync::Arc::new(crate::hub::Kept::new());
        kept.set_ready(Some(client.clone()));
        let hub = Hub::of(kept);
        let wait = Duration::from_secs(5);
        let reading = hub.request_models(hub.round(), lookup());
        heard.recv_timeout(wait).unwrap();
        drop(reading);
        assert!(client.commands().finished().try_recv().is_ok());
        assert_eq!(client.inner.pending.lock().len(), 1);
        allow.send(()).unwrap();
        waiting::thread::until(wait, "a dropped reader leaked its reply", || client.inner.pending.lock().is_empty());
        client.disconnect();
    }
}
