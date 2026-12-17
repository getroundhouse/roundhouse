use std::sync::Arc;
use std::time::Instant;

use protocol::client::providers::{EXTERNAL_TIMEOUT, ProvidersClient, TestOutcome};
use protocol::model::ProviderName;

use crate::{ClientError, Hub, Reply};

impl Hub {
    /// Tests the saved connection selected in Settings. A failed wait gives no verdict about the provider.
    pub fn test_provider(&self, provider: ProviderName) -> Reply<TestOutcome> {
        let deadline = Instant::now() + EXTERNAL_TIMEOUT;
        let hub = self.clone();
        self.start(move |connection| {
            let client = connection.application_client().ok_or(rrpc::Error::Unsupported)?;
            let test = ProvidersClient::new(client.clone()).test(provider).until(deadline);
            let answer = test.enqueue()?.wait()?;
            // Settings may have moved to a replacement connection while this check was in flight.
            if connection.is_disconnected() || !Arc::ptr_eq(&connection.inner, &hub.ready()?.inner) {
                return Err(ClientError::Disconnected);
            }
            Ok(answer)
        })
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use protocol::client::ClientRequest;
    use protocol::client::v7::ClientToHub;
    use rrpc::{Error, Pending, Result};

    use super::*;
    use crate::Connection;
    use crate::stand_in_hub::{self, Does};

    struct Check {
        request: rrpc::Request,
        respond: flume::Sender<Result<Vec<u8>>>,
    }

    struct Peer(flume::Sender<Check>);

    impl rrpc::Link for Peer {
        fn identity(&self, _: Option<Vec<u8>>) -> Result<rrpc::OperationId> {
            panic!("a provider check is a query")
        }

        fn enqueue(&self, request: rrpc::Request) -> Result<Pending<Vec<u8>>> {
            let deadline = request.deadline.unwrap();
            let (respond, response) = flume::bounded(1);
            self.0.send(Check { request, respond }).unwrap();
            Ok(Pending::new(deadline, Box::pin(async move { response.recv_async().await.unwrap() })))
        }

        fn exchange(&self, _: rrpc::Request) -> rrpc::Task<'_, rrpc::Opening> {
            panic!("unexpected subscription")
        }
    }

    #[test]
    fn a_timeout_is_unknown_and_a_late_success_cannot_follow_a_reconnect() {
        let (send, checks) = flume::unbounded();
        let open = || {
            let client = ClientToHub::client(Peer(send.clone()));
            Connection::application(client, stand_in_hub::Device, |_| panic!("unexpected read")).unwrap().0
        };
        let hub = Hub::caught_up_on(&open());
        let next = || checks.recv_timeout(Duration::from_secs(5)).unwrap();
        let key = ProviderName::from("saved-id");
        let before = Instant::now();
        let pending = hub.test_provider(key.clone());
        let submitted = Instant::now();
        let Check { request, respond } = next();
        assert_eq!(request.method.name, "Providers.test");
        assert!(request.id.is_none() && request.order.is_none());
        assert_eq!(request.input, rrpc::encode((&key,)).unwrap());
        assert!((before + EXTERNAL_TIMEOUT..=submitted + EXTERNAL_TIMEOUT).contains(&request.deadline.unwrap()));
        respond.send(Err(Error::Timeout)).unwrap();
        assert!(matches!(pending.wait(), Err(ClientError::Io(e)) if e.kind() == std::io::ErrorKind::TimedOut));

        let late = hub.test_provider(key);
        let old = next();
        hub.carry_on_to(&open());
        old.respond.send(rrpc::encode(rrpc::Reply::new(TestOutcome::Reachable))).unwrap();
        assert!(matches!(late.wait(), Err(ClientError::Disconnected)));
        assert!(checks.is_empty());
    }

    #[test]
    fn a_client_seven_check_never_sends_a_settings_request_on_six() {
        let (connection, heard) = stand_in_hub::pipe(|_| Does::HangsUp);
        let hub = Hub::caught_up_on(&connection);
        assert!(hub.test_provider("local".into()).wait().unwrap_err().is_unsupported());
        assert!(!heard.try_iter().any(|r| matches!(r, ClientRequest::ChangeProvider(_))));
    }
}
