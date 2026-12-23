use std::sync::{Arc, Weak};

use protocol::client::pairing::{PairedDevice, PairingClient, PairingId, StartOutcome, Status, StatusRefusal};
use protocol::client::{ApiError, ErrorCode};
use protocol::model::DeviceId;
use protocol::pairing::{Device, PairingLink};
use rrpc::{Admission, Update};

use super::connection::Inner;
use super::{ClientError, Connection, Result};
use crate::Hub;

pub struct Invitation {
    pub link: PairingLink,
    pub expires_at_ms: i64,
    origin: Weak<Inner>,
    id: PairingId,
}

impl Connection {
    /// A single attempt, even if a companion connection could also issue a link.
    pub fn pairing_start(&self) -> Result<Invitation> {
        self.created(self.pairing_client()?.start().enqueue()?.wait()?)
    }

    pub fn device_list(&self) -> Result<Vec<Device>> {
        Ok(self.pairing_client()?.paired().enqueue()?.wait()?)
    }

    pub fn device_revoke(&self, id: &DeviceId) -> Result<()> {
        Ok(self.pairing_client()?.revoke(id.clone()).enqueue()?.wait()?)
    }

    fn pairing_client(&self) -> Result<PairingClient> {
        if self.is_disconnected() {
            return Err(rrpc::Error::Disconnected.into());
        }
        let client = self.application_client().ok_or(rrpc::Error::Unsupported)?;
        Ok(PairingClient::new(client.clone()))
    }

    fn created(&self, outcome: StartOutcome) -> Result<Invitation> {
        let invitation = match outcome {
            StartOutcome::Created(invitation) => invitation,
            StartOutcome::Unavailable { reason } => return Err(ApiError::new(ErrorCode::Unavailable, reason).into()),
        };
        if self.is_disconnected() {
            return Err(rrpc::Error::Disconnected.into());
        }
        Ok(Invitation {
            link: invitation.link,
            expires_at_ms: invitation.expires_at_ms,
            origin: Arc::downgrade(&self.inner),
            id: invitation.id,
        })
    }

    pub async fn pairing_wait(&self, invitation: &Invitation) -> Result<PairedDevice> {
        self.check_origin(&invitation.origin)?;
        self.paired(invitation.id.clone()).await
    }

    async fn paired(&self, id: PairingId) -> Result<PairedDevice> {
        let client = self.pairing_client()?;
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
            return Err(rrpc::Error::Disconnected.into());
        }
        Ok(())
    }
}

fn expired() -> ClientError {
    ApiError::new(ErrorCode::NotFound, "that pairing code has expired").into()
}

impl Hub {
    /// Submit before returning to the UI. A late response belongs only to the original connection.
    pub fn pairing_start(&self) -> impl Future<Output = Result<Invitation>> + use<> {
        let hub = self.clone();
        let start = self.ready().and_then(|connection| {
            let pending = connection.pairing_client()?.start().enqueue()?;
            Ok((connection, pending))
        });
        async move {
            let (connection, pending) = start?;
            let invitation = connection.created(pending.await?)?;
            hub.ready()?.check_origin(&invitation.origin)?;
            Ok(invitation)
        }
    }

    /// Dropping the future stops the watch on the invitation's connection.
    pub fn pairing_wait(&self, invitation: &Invitation) -> impl Future<Output = Result<PairedDevice>> + use<> {
        let hub = self.clone();
        let (origin, id) = (invitation.origin.clone(), invitation.id.clone());
        async move {
            let connection = hub.ready()?;
            connection.check_origin(&origin)?;
            let result = connection.paired(id).await;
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
    use rrpc::{Delivery, Error, Kind, Opening, Pending};

    use super::*;
    use crate::stand_in_hub::{Does, StandIn};

    enum Peer {
        TimesOut(flume::Sender<&'static str>),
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
        fn enqueue(&self, request: rrpc::Request) -> rrpc::Result<Pending<Vec<u8>>> {
            assert_eq!(request.method.kind, Kind::Command);

            let Peer::TimesOut(calls) = self else { panic!("unexpected command") };
            calls.send(request.method.name).unwrap();
            let deadline = std::time::Instant::now() + request.method.timeout.unwrap();
            Ok(Pending::new(deadline, Box::pin(async { Err(Error::Timeout) })))
        }

        fn exchange(&self, request: rrpc::Request) -> rrpc::Task<'_, Opening> {
            assert_eq!(request.method.name, "Pairing.status");
            assert!(request.watching);
            Box::pin(async move {
                Ok(match self {
                    Peer::TimesOut(_) => panic!("unexpected subscription"),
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
                Connection::application_with_scheduler(client, None, crate::stand_in_hub::Device, |_| panic!())
                    .unwrap();
            let mut wait = std::pin::pin!(connection.paired("invitation".into()));
            let result = wait.as_mut().poll(&mut Context::from_waker(Waker::noop()));
            assert!(matches!(result, Poll::Ready(Err(error)) if error.is_not_found()));
        }
    }

    #[test]
    fn neither_start_nor_revoke_is_sent_again_on_either_connection_after_a_timeout() {
        let (calls, sent) = flume::unbounded();
        let (client, control) =
            StandIn::default().dialed_as("desktop").connect_pipe("test", |_| Does::HangsUp).unwrap();
        client
            .use_client_seven(ClientToHub::client(Peer::TimesOut(calls)), |_| panic!("unexpected scheduled read"))
            .unwrap();
        let hub = Hub::caught_up_on(&client);

        assert!(matches!(client.pairing_start(), Err(ClientError::Rpc(rrpc::Error::Timeout))));
        assert_eq!(sent.try_recv().unwrap(), "Pairing.start");
        let mut start = std::pin::pin!(hub.pairing_start());
        let result = start.as_mut().poll(&mut Context::from_waker(Waker::noop()));
        assert!(matches!(result, Poll::Ready(Err(ClientError::Rpc(rrpc::Error::Timeout)))));
        assert_eq!(sent.try_recv().unwrap(), "Pairing.start");
        let result = client.device_revoke(&"phone".into());
        assert!(matches!(result, Err(ClientError::Rpc(rrpc::Error::Timeout))));
        assert_eq!(sent.try_recv().unwrap(), "Pairing.revoke");
        assert!(sent.is_empty());
        // The hub subscribes to its records there from another thread, sometimes before this looks.
        let expected = |request| matches!(request, ClientRequest::Hello(_) | ClientRequest::Subscribe(_));
        assert!(control.try_iter().all(expected));
    }
}
