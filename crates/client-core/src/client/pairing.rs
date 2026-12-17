use std::sync::{Arc, Weak};

use protocol::client::pairing::{PairedDevice, PairingClient, PairingId, StartOutcome, Status, StatusRefusal};
use protocol::client::{ApiError, ErrorCode, devices};
use protocol::pairing::{Device, Pairing, PairingCode, PairingLink};
use rrpc::{Admission, Update};

use super::connection::Inner;
use super::devices::PairingWait;
use super::{ClientError, Connection, Reply, Result};
use crate::Hub;

pub struct Invitation {
    pub link: PairingLink,
    pub expires_at_ms: i64,
    origin: Weak<Inner>,
    target: Target,
}

enum Starting {
    Application(rrpc::Pending<StartOutcome>),
    Legacy(Reply<Invitation>),
}

#[derive(Clone)]
enum Target {
    Status(PairingId),
    // Goes at client protocol 7. Only 6 asks for the secret again.
    Code(PairingCode),
}

impl Connection {
    /// A single attempt, even if a companion connection could also issue a link.
    pub fn pairing_start(&self) -> Result<Invitation> {
        if let Some(client) = self.pairing_client()? {
            self.created(client.start().enqueue()?.wait()?)
        } else {
            Ok(self.legacy_invitation(self.call(devices::PairingStart)?))
        }
    }

    fn pairing_client(&self) -> Result<Option<PairingClient>> {
        if self.is_disconnected() {
            return Err(ClientError::Disconnected);
        }
        Ok(self.application_client().cloned().map(PairingClient::new))
    }

    fn created(&self, outcome: StartOutcome) -> Result<Invitation> {
        let invitation = match outcome {
            StartOutcome::Created(invitation) => invitation,
            StartOutcome::Unavailable { reason } => return Err(ApiError::new(ErrorCode::Unavailable, reason).into()),
        };
        if self.is_disconnected() {
            return Err(ClientError::Disconnected);
        }
        Ok(Invitation {
            link: invitation.link,
            expires_at_ms: invitation.expires_at_ms,
            origin: Arc::downgrade(&self.inner),
            target: Target::Status(invitation.id),
        })
    }

    fn legacy_invitation(&self, pairing: Pairing) -> Invitation {
        Invitation {
            link: pairing.link,
            expires_at_ms: pairing.expires_at_ms,
            origin: Arc::downgrade(&self.inner),
            target: Target::Code(pairing.code),
        }
    }

    /// For the command line. On Client 6 this blocks the polling thread until the pairing succeeds or expires.
    pub async fn pairing_wait(&self, invitation: &Invitation) -> Result<PairedDevice> {
        self.check_origin(&invitation.origin)?;
        match &invitation.target {
            Target::Status(id) => self.paired(id.clone()).await,
            Target::Code(code) => self.call(devices::PairingWait { code: code.clone() }).map(paired_on_six),
        }
    }

    async fn paired(&self, id: PairingId) -> Result<PairedDevice> {
        let client = self.pairing_client()?.ok_or(ClientError::Disconnected)?;
        let watch = match client.status(id).watch().await? {
            Admission::Accepted(watch) => watch,
            Admission::Refused(StatusRefusal::UnknownOrExpired) => return Err(expired()),
        };
        let (mut current, mut changes) = watch.into_parts();
        loop {
            match current {
                Status::Paired(device) => return Ok(device),
                Status::Expired => return Err(expired()),
                Status::Waiting { .. } => {}
            }
            match changes.next().await? {
                Update::Value(value) | Update::Replace(value) => current = value,
                Update::Progress => {}
            }
        }
    }

    fn check_origin(&self, origin: &Weak<Inner>) -> Result<()> {
        if self.is_disconnected() || !origin.ptr_eq(&Arc::downgrade(&self.inner)) {
            return Err(ClientError::Disconnected);
        }
        Ok(())
    }
}

// Goes at client protocol 7. A wait on 6 returns the entire device list entry.
fn paired_on_six(device: Device) -> PairedDevice {
    PairedDevice { id: device.id, name: device.name, paired_at_ms: device.paired_at_ms }
}

fn expired() -> ClientError {
    ApiError::new(ErrorCode::NotFound, "that pairing code has expired").into()
}

impl Hub {
    /// Submit before returning to the UI. A late response belongs only to the original connection.
    pub fn pairing_start(&self) -> impl Future<Output = Result<Invitation>> + use<> {
        let hub = self.clone();
        let start = self.ready().and_then(|connection| {
            let pending = match connection.pairing_client()? {
                Some(client) => Starting::Application(client.start().enqueue()?),
                None => Starting::Legacy(connection.start(Connection::pairing_start)),
            };
            Ok((connection, pending))
        });
        async move {
            let (connection, pending) = start?;
            let invitation = match pending {
                Starting::Application(call) => connection.created(call.await?)?,
                Starting::Legacy(reply) => reply.recv().await?,
            };
            hub.ready()?.check_origin(&invitation.origin)?;
            Ok(invitation)
        }
    }

    /// Dropping the future stops the watch. Only Client 6 needs a separate connection.
    pub fn pairing_wait<F: FnOnce() -> Result<Connection> + Send + 'static>(
        &self,
        invitation: &Invitation,
        connect_six: F,
    ) -> impl Future<Output = Result<PairedDevice>> + use<F> {
        let hub = self.clone();
        let origin = invitation.origin.clone();
        let target = invitation.target.clone();
        async move {
            let connection = hub.ready()?;
            connection.check_origin(&origin)?;
            let result = match target {
                Target::Status(id) => connection.paired(id).await,
                Target::Code(code) => {
                    let key = connection.closer.hub_key();
                    let wait = PairingWait::start(
                        move || {
                            let other = connect_six()?;
                            if other.application_client().is_some() || other.closer.hub_key() != key {
                                return Err(ClientError::Disconnected);
                            }
                            Ok(other)
                        },
                        code,
                    );
                    wait.recv().recv_async().await.unwrap_or(Err(ClientError::Disconnected)).map(paired_on_six)
                }
            };
            hub.ready()?.check_origin(&origin)?;
            result
        }
    }
}

#[cfg(test)]
mod tests {
    use std::task::{Context, Poll, Waker};

    use protocol::client::ClientRequest;
    use protocol::client::v7::ClientToHub;
    use rrpc::{Delivery, Error, Kind, Opening, Pending, Retry};

    use super::*;
    use crate::stand_in_hub::{Does, StandIn};

    enum Peer {
        Lost(flume::Sender<()>),
        Expires,
        Refuses,
    }

    struct Expiry;

    impl rrpc::Incoming for Expiry {
        fn ready(&self) -> bool {
            true
        }

        fn next(&mut self) -> rrpc::Task<'_, Delivery> {
            Box::pin(async { Ok(Delivery::Value(rrpc::encode(Status::Expired)?, 1)) })
        }
    }

    impl rrpc::Link for Peer {
        fn identity(&self, _: Option<Vec<u8>>) -> rrpc::Result<rrpc::OperationId> {
            panic!("an invitation cannot have a receipt")
        }

        fn enqueue(&self, request: rrpc::Request) -> rrpc::Result<Pending<Vec<u8>>> {
            assert_eq!(request.method.name, "Pairing.start");
            assert_eq!(request.method.kind, Kind::Command(Retry::Never));
            assert!(request.id.is_none());
            let Peer::Lost(calls) = self else { panic!("unexpected command") };
            calls.send(()).unwrap();
            let deadline = std::time::Instant::now() + request.method.timeout.unwrap();
            Ok(Pending::new(deadline, Box::pin(async { Err(Error::Timeout) })))
        }

        fn exchange(&self, request: rrpc::Request) -> rrpc::Task<'_, Opening> {
            assert_eq!(request.method.name, "Pairing.status");
            assert!(request.watching);
            Box::pin(async move {
                Ok(match self {
                    Peer::Lost(_) => panic!("unexpected subscription"),
                    Peer::Refuses => Opening::Refused(rrpc::encode(StatusRefusal::UnknownOrExpired)?),
                    Peer::Expires => Opening::Accepted {
                        initial: rrpc::encode(Status::Waiting { expires_at_ms: 1 })?,
                        through: 0,
                        next: Some(Box::new(Expiry)),
                    },
                })
            })
        }
    }

    #[test]
    fn expiry_during_the_watch_and_refusal_at_opening_both_report_not_found() {
        for peer in [Peer::Expires, Peer::Refuses] {
            let client = ClientToHub::client(peer);
            let (connection, _) =
                Connection::application(client, None, crate::stand_in_hub::Device, |_| panic!()).unwrap();
            let mut wait = std::pin::pin!(connection.paired("invitation".into()));
            let result = wait.as_mut().poll(&mut Context::from_waker(Waker::noop()));
            assert!(matches!(result, Poll::Ready(Err(error)) if error.is_not_found()));
        }
    }

    #[test]
    fn neither_caller_repeats_a_lost_start_on_either_connection() {
        let (calls, sent) = flume::unbounded();
        let (client, control) =
            StandIn::default().dialed_as("desktop").connect_pipe("test", |_| Does::HangsUp).unwrap();
        client
            .use_client_seven(ClientToHub::client(Peer::Lost(calls)), |_| panic!("unexpected scheduled read"))
            .unwrap();
        let hub = Hub::caught_up_on(&client);

        assert!(matches!(client.pairing_start(), Err(ClientError::Io(e)) if e.kind() == std::io::ErrorKind::TimedOut));
        assert_eq!(sent.len(), 1);
        let mut start = std::pin::pin!(hub.pairing_start());
        let result = start.as_mut().poll(&mut Context::from_waker(Waker::noop()));
        assert!(matches!(result, Poll::Ready(Err(ClientError::Io(e))) if e.kind() == std::io::ErrorKind::TimedOut));
        assert_eq!(sent.len(), 2);
        assert!(control.try_iter().all(|request| matches!(request, ClientRequest::Hello(_))));
    }
}
