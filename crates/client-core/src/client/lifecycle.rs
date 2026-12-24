use std::time::{Duration, Instant};

use protocol::client::hub::HubClient;
use protocol::client::{HubStatus, admin};
use protocol::client_to_hub::INITIAL_READ;

use super::{ClientError, Connection, Result, hub_is_missing};

/// Longer than a hub waits for a stuck worker, which is 15 seconds.
const STOP_TIMEOUT: Duration = Duration::from_secs(30);

impl crate::Hub {
    /// A one-time reading, also available on a connection with only the control stream.
    pub fn read_status(&self) -> crate::Reply<HubStatus> {
        let api: HubClient = self.client();
        self.start_read(
            move |connection| {
                if connection.has_application() { status(&api) } else { connection.hub_status() }
            },
        )
    }
}

fn status(api: &HubClient) -> Result<HubStatus> {
    let deadline = Instant::now() + INITIAL_READ;
    let snapshot = api.status().until(deadline).snapshot();
    Ok(rrpc::Pending::new(deadline, Box::pin(snapshot)).wait()?.reading)
}

impl Connection {
    /// A one-time reading of the hub's process and activity, excluding the read itself from the request count.
    pub fn hub_status(&self) -> Result<HubStatus> {
        if let Some(client) = self.application_client::<HubClient>() {
            return status(&client);
        }
        let mut reading = self.call(admin::HubStatus)?;
        reading.requests = reading.requests.saturating_sub(1);
        Ok(reading)
    }

    /// Requests shutdown without waiting for exit. Success requires a reply unless the hub is local and
    /// the error matches [`hub_is_missing`].
    pub fn hub_shutdown(&self) -> Result<()> {
        let result = if let Some(client) = self.application_client::<HubClient>() {
            client.shutdown().enqueue().and_then(rrpc::CommandReply::wait).map_err(Into::into)
        } else {
            self.call(admin::HubShutdown)
        };
        self.stopping(result)
    }

    /// A service manager can start the next hub before a caller sees the old one release its lock.
    /// Return once the request is answered, without waiting for either process.
    pub fn request_restart(&self) -> Result<()> {
        let client = self.application_client::<HubClient>().ok_or(rrpc::Error::Unsupported)?;
        client.restart().enqueue().and_then(rrpc::CommandReply::wait).map_err(Into::into)
    }

    /// A local caller can check the lock if the hub exits before replying. A lost relay proves nothing.
    fn stopping(&self, result: Result<()>) -> Result<()> {
        match result {
            Err(e) if self.hub_on_this_machine() && hub_is_missing(&e) => Ok(()),
            other => other,
        }
    }

    /// After [`Self::hub_shutdown`], waits up to 30 seconds for disconnection and any exit check by the transport.
    /// The local dialer checks that the original hub no longer holds the lock. A remote connection can't confirm exit.
    pub fn stop_hub(&self) -> Result<()> {
        self.hub_shutdown()?;
        wait_for_exit(self)
    }

    /// Requests a restart with the same local fallback and exit checks as [`Self::stop_hub`].
    /// Use [`Self::request_restart`] if the caller needs an acknowledgement from the hub.
    pub fn restart_and_wait(&self) -> Result<()> {
        self.stopping(self.request_restart())?;
        wait_for_exit(self)
    }
}

fn wait_for_exit(connection: &Connection) -> Result<()> {
    if exited_within(connection, STOP_TIMEOUT) {
        Ok(())
    } else {
        Err(ClientError::Unexpected(format!("the hub didn't stop within {STOP_TIMEOUT:?}")))
    }
}

#[expect(
    clippy::disallowed_methods,
    reason = "the pace a client looks again whether the hub it asked to stop has closed the connection"
)]
fn exited_within(connection: &Connection, wait: Duration) -> bool {
    let deadline = Instant::now() + wait;
    while !connection.is_disconnected() {
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    connection.hub_has_gone(deadline)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Restart {
    /// The exit checks described by [`Connection::stop_hub`] passed.
    Exited,
    /// The status showed active setup scripts or requests, or the wait for exit timed out.
    Finishing,
}

/// Check [`HubStatus::keeps_workers`] first to ensure workers and agents can carry on through the restart.
/// After reading status, the restart request uses the same local fallback as [`Connection::restart_and_wait`].
/// Stay connected while known setup scripts or requests finish.
pub fn restart_hub(connection: &Connection) -> Result<Restart> {
    let status = connection.hub_status()?;
    connection.stopping(connection.request_restart())?;
    let exited = status.running_setups == 0 && status.requests == 0 && exited_within(connection, STOP_TIMEOUT);
    Ok(if exited { Restart::Exited } else { Restart::Finishing })
}

#[cfg(test)]
mod tests {
    use protocol::client::v7::ClientToHub;
    use protocol::client::{ClientRequest, ClientResponse, ReplyOutcome};
    use rrpc::{Error, Kind, Link, Opening, Pending, Request, Task};

    use super::*;
    use crate::Hub;
    use crate::client::queries::control_pipe;
    use crate::stand_in_hub::Does;

    #[test]
    fn a_restart_that_times_out_is_sent_only_once() {
        use crate::client::queries::{Peer, Query};

        let (client, heard) = control_pipe("desktop");
        let (send, calls) = flume::unbounded();
        client.use_client_seven(ClientToHub::client(Peer(send)), |_| panic!("unexpected watch")).unwrap();
        let restart = std::thread::spawn(move || client.restart_and_wait());
        let Query { request, respond } = calls.recv_timeout(waiting::LIMIT).unwrap();
        assert_eq!(request.method.name, "Hub.restart");
        respond.send(Err(Error::Timeout)).unwrap();
        assert!(matches!(restart.join().unwrap(), Err(ClientError::Rpc(rrpc::Error::Timeout))));
        assert!(calls.is_empty());
        assert!(!heard.try_iter().any(|call| matches!(call, ClientRequest::HubShutdown)));
    }

    struct StatusRead {
        request: Request,
        refuse: flume::Sender<Error>,
    }

    struct StatusPeer(flume::Sender<StatusRead>);

    impl Link for StatusPeer {
        fn enqueue(&self, _: Request) -> rrpc::Result<Pending<Vec<u8>>> {
            panic!("status must open a snapshot")
        }

        fn exchange(&self, request: Request) -> Task<'_, Opening> {
            let (refuse, error) = flume::bounded(1);
            self.0.send(StatusRead { request, refuse }).unwrap();
            Box::pin(async move { Err(error.recv_async().await.unwrap()) })
        }
    }

    #[test]
    fn a_management_status_snapshot_has_a_shorter_deadline_and_does_not_retry() {
        let (client, heard) = control_pipe("phone");
        let (asked, requests) = flume::unbounded();
        client
            .use_client_seven(ClientToHub::client(StatusPeer(asked)), |_| panic!("status needs no scheduled watch"))
            .unwrap();
        let hub = Hub::caught_up_on(&client);

        let started = Instant::now();
        let read = hub.read_status();
        let StatusRead { request, refuse } = requests.recv_timeout(waiting::LIMIT).unwrap();
        let received = Instant::now();
        assert_eq!(request.method.name, "Hub.status");
        assert_eq!(request.method.kind, Kind::State);
        assert!(!request.watching);
        assert!((started + INITIAL_READ..=received + INITIAL_READ).contains(&request.deadline.unwrap()));
        assert!(hub.commands().finished().try_recv().is_ok(), "status shouldn't hold up exit");
        refuse.send(Error::Timeout).unwrap();
        assert!(matches!(read.wait(), Err(ClientError::Rpc(rrpc::Error::Timeout))));

        let revoked = hub.read_status();
        let StatusRead { refuse, .. } = requests.recv_timeout(waiting::LIMIT).unwrap();
        client.disconnect();
        refuse.send(Error::Unauthorized).unwrap();
        assert!(revoked.wait().unwrap_err().is_unauthorized());

        assert!(requests.is_empty());
        assert!(!heard.try_iter().any(|request| matches!(request, ClientRequest::HubStatus)));
    }

    #[test]
    fn a_json_status_read_discounts_its_own_request() {
        let reading = |requests| {
            let status = serde_json::from_str::<HubStatus>(&format!(
                r#"{{"pid":7,"hub_version":"older","protocol_version":6,"started_at_ms":0,"workers":0,
                    "running_sessions":0,"clients":1,"requests":{requests}}}"#
            ))
            .unwrap();
            let (client, _) = crate::stand_in_hub::pipe(move |request| {
                assert!(matches!(request, ClientRequest::HubStatus));
                Does::Answers(Box::new(ReplyOutcome::Response(ClientResponse::HubStatus(status.clone()))))
            });
            client.hub_status().unwrap()
        };

        let busy = reading(2);
        assert_eq!(busy.requests, 1);
        assert!(!busy.is_idle());
        let idle = reading(1);
        assert_eq!(idle.requests, 0);
        assert!(idle.is_idle());
    }
}
