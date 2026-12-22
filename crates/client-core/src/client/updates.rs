use std::sync::Arc;
use std::time::Instant;

use protocol::client::updates::{CHECK_TIMEOUT, HubUpdatesClient, UpdateOutcome, UpdateStatus};

use crate::{Connection, ListWatch, Result};

impl Connection {
    pub fn check_and_update_hub(&self) -> Result<UpdateOutcome> {
        let client = self.ready_application()?.client(Instant::now() + CHECK_TIMEOUT);
        self.send_update(HubUpdatesClient::new(client).check_and_update())
    }

    pub(crate) fn update_hub_until(&self, deadline: Instant) -> Result<UpdateOutcome> {
        let client = self.ready_application()?.client(deadline);
        self.send_update(HubUpdatesClient::new(client).update())
    }

    fn send_update(&self, call: rrpc::Command<UpdateOutcome>) -> Result<UpdateOutcome> {
        let mut attempt = self.inner.lasting.lock().recorder.begin::<UpdateOutcome>(false);
        let result = call.enqueue().and_then(rrpc::CommandReply::wait).map_err(crate::ClientError::from);
        if let (Some(attempt), Err(error)) = (&mut attempt, &result) {
            attempt.failed(error);
        }
        result
    }

    /// One finite reading of the hub's offer and attempt.
    pub fn update_status(&self) -> Result<UpdateStatus> {
        Ok(self.snapshot(|client| HubUpdatesClient::new(client).current().snapshot())?)
    }
}

impl ListWatch<UpdateStatus> {
    /// Never offer an update from a stale connection.
    pub fn updates(&self) -> Option<Arc<UpdateStatus>> {
        self.current().ok()?.filter(|status| status.fresh).map(|status| status.value)
    }
}

#[cfg(test)]
mod tests {
    use std::task::{Context, Waker};

    use protocol::client::ClientRequest;
    use protocol::client::v7::ClientToHub;

    use crate::stand_in_hub::{Does, StandIn};

    #[test]
    fn an_update_that_disconnects_is_never_replayed_or_sent_on_control() {
        use protocol::client::updates::UpdateOutcome;

        use crate::client::queries::{Peer, control_pipe};
        use crate::{ClientError, Connection};

        let (client, control) = control_pipe("desktop");
        assert!(client.check_and_update_hub().unwrap_err().is_unsupported());
        let (send, requests) = flume::unbounded();
        client.use_client_seven(ClientToHub::client(Peer(send)), |_| panic!("unexpected read")).unwrap();
        let send_once = |answer| {
            let reply = client.start(Connection::check_and_update_hub);
            let call = requests.recv_timeout(protocol::client_to_hub::RPC_TIMEOUT).unwrap();
            assert_eq!(call.request.method.name, "HubUpdates.check_and_update");
            call.respond.send(answer).unwrap();
            reply.wait()
        };

        assert!(matches!(send_once(Err(rrpc::Error::Disconnected)), Err(ClientError::Rpc(rrpc::Error::Disconnected))));
        assert!(requests.is_empty());
        assert!(send_once(Err(rrpc::Error::Unsupported)).unwrap_err().is_unsupported());
        let retry = UpdateOutcome::Updating { to: "1.2.4".into() };
        assert_eq!(send_once(rrpc::encode(&retry)).unwrap(), retry);
        assert!(requests.is_empty());
        assert!(control.try_iter().all(|call| matches!(call, ClientRequest::Hello(_))));
    }

    struct Refused;

    impl rrpc::Link for Refused {
        fn enqueue(&self, _: rrpc::Request) -> rrpc::Result<rrpc::Pending<Vec<u8>>> {
            panic!("expected a snapshot")
        }

        fn exchange(&self, request: rrpc::Request) -> rrpc::Task<'_, rrpc::Opening> {
            assert_eq!(request.method.name, "HubUpdates.current");
            assert!(!request.watching);
            Box::pin(async { Err(rrpc::Error::Unsupported) })
        }
    }

    #[test]
    fn an_unsupported_update_read_on_seven_never_asks_the_companion_for_records() {
        let (client, heard) = StandIn::default().dialed_as("cli").connect_pipe("cli", |_| Does::HangsUp).unwrap();
        client
            .use_client_seven(ClientToHub::client(Refused), |mut read| {
                assert!(read.as_mut().poll(&mut Context::from_waker(Waker::noop())).is_ready());
                Ok(Box::new(()))
            })
            .unwrap();

        let result = client.update_status();

        assert!(heard.try_iter().all(|call| matches!(call, ClientRequest::Hello(_))));
        assert!(result.unwrap_err().is_unsupported());
    }
}
