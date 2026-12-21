use std::time::Instant;

use protocol::client::providers::{EXTERNAL_TIMEOUT, LocalStorage, ProvidersClient, StorageOutcome, TestOutcome};
use protocol::model::ProviderName;

use crate::{Hub, Reply};

impl Hub {
    pub fn local_storage(&self) -> Reply<LocalStorage> {
        let deadline = Instant::now() + EXTERNAL_TIMEOUT;
        self.start_read(move |connection| {
            let client = connection.application_client().ok_or(rrpc::Error::Unsupported)?;
            Ok(ProvidersClient::new(client.clone()).storage().until(deadline).enqueue()?.wait()?)
        })
    }

    pub fn change_local_storage(&self, folder: String, expected: u64) -> Reply<StorageOutcome> {
        let deadline = Instant::now() + EXTERNAL_TIMEOUT;
        self.start(move |connection| {
            let client = connection.application_client().ok_or(rrpc::Error::Unsupported)?;
            Ok(ProvidersClient::new(client.clone())
                .change_storage(folder, expected)
                .until(deadline)
                .enqueue()?
                .wait()?)
        })
    }

    /// Tests the saved connection selected in Settings. A failed wait gives no verdict about the provider.
    pub fn test_provider(&self, provider: ProviderName) -> Reply<TestOutcome> {
        let deadline = Instant::now() + EXTERNAL_TIMEOUT;
        self.start_read(move |connection| {
            let client = connection.application_client().ok_or(rrpc::Error::Unsupported)?;
            let test = ProvidersClient::new(client.clone()).test(provider).until(deadline);
            Ok(test.enqueue()?.wait()?)
        })
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use protocol::client::ClientRequest;
    use protocol::client::v7::ClientToHub;
    use rrpc::Error;

    use super::*;
    use crate::client::queries::{Peer, Query, control_pipe};
    use crate::{ClientError, Connection, stand_in_hub};

    #[test]
    fn a_timeout_is_unknown_and_a_late_success_cannot_follow_a_reconnect() {
        let (send, checks) = flume::unbounded();
        let open = || {
            let client = ClientToHub::client(Peer(send.clone()));
            Connection::application_with_scheduler(client, None, stand_in_hub::Device, |_| panic!("unexpected read"))
                .unwrap()
                .0
        };
        let hub = Hub::caught_up_on(&open());
        let next = || checks.recv_timeout(Duration::from_secs(5)).unwrap();
        let key = ProviderName::from("saved-id");
        let before = Instant::now();
        let pending = hub.test_provider(key.clone());
        let submitted = Instant::now();
        let Query { request, respond } = next();
        assert_eq!(request.method.name, "Providers.test");
        assert!(request.order.is_none());
        assert_eq!(request.input, rrpc::encode((&key,)).unwrap());
        assert!((before + EXTERNAL_TIMEOUT..=submitted + EXTERNAL_TIMEOUT).contains(&request.deadline.unwrap()));
        respond.send(Err(Error::Timeout)).unwrap();
        assert!(matches!(pending.wait(), Err(ClientError::Io(e)) if e.kind() == std::io::ErrorKind::TimedOut));

        let late = hub.test_provider(key);
        let old = next();
        hub.carry_on_to(&open());
        old.respond.send(rrpc::encode(TestOutcome::Reachable)).unwrap();
        assert!(matches!(late.wait(), Err(ClientError::Disconnected)));
        assert!(checks.is_empty());
    }

    #[test]
    fn a_client_seven_check_never_sends_a_settings_request_on_six() {
        let (connection, heard) = control_pipe("phone");
        let hub = Hub::caught_up_on(&connection);
        assert!(hub.test_provider("local".into()).wait().unwrap_err().is_unsupported());
        assert!(!heard.try_iter().any(|r| matches!(r, ClientRequest::ChangeProvider(_))));
    }
}
