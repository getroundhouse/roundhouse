use std::sync::Arc;

use client_core::{ClientError, Connection, Introduction, PipeClose, Transport};
use parking_lot::Mutex;

use crate::pipe::{AsyncPipeReader, AsyncPipeWriter, closable_pipe};
use crate::wire::CLIENT_KEY;
use crate::{TestHub, runtime};

/// The ends of every connection a client made to the hub, which it hangs up on as it goes, as a hub's process ending
/// does. Once it has, no client connects.
#[derive(Clone, Default)]
pub(crate) struct Connections(Arc<Mutex<Served>>);

#[derive(Default)]
struct Served {
    ends: Vec<PipeClose>,
    gone: bool,
}

impl Connections {
    /// A connection whose client dialed as `key`.
    pub(crate) fn open(&self, key: &str) -> client_core::Result<(Transport, AsyncPipeReader, AsyncPipeWriter)> {
        let mut served = self.0.lock();
        if served.gone {
            return Err(ClientError::Disconnected);
        }
        let (transport, read, write, end) = closable_pipe(key);
        served.ends.push(end);
        Ok((transport, read, write))
    }

    pub(crate) fn hang_up(&self) {
        let mut served = self.0.lock();
        served.gone = true;
        for end in served.ends.drain(..) {
            end.close();
        }
    }
}

impl TestHub {
    /// Exercise migrated services on Client 7 alongside the records the app still reads through Hello.
    pub fn connector_with_seven(
        &self,
    ) -> impl Fn(&Introduction) -> client_core::Result<Connection> + Send + Sync + Clone + 'static {
        self.connector_allowing(|_| std::future::ready(true))
    }

    pub fn connector_with_seven_as(
        &self,
        key: &str,
    ) -> impl Fn(&Introduction) -> client_core::Result<Connection> + Send + Sync + Clone + 'static {
        let (connect, hub, key, wire) = (self.connector_as(key), self.hub.clone(), key.to_string(), self.wire.clone());
        let pair_on_status = self.stand_ins.pair_on_status.clone();
        move |intro| {
            let connection = connect(intro)?;
            let (pair_hub, pair_on_status, wire) = (hub.clone(), pair_on_status.clone(), wire.clone());
            let client = hub.seven_with(
                &key,
                runtime::handle(),
                move |name| {
                    if name == "Pairing.status"
                        && let Some(device) = pair_on_status.said()
                    {
                        let pair_hub = pair_hub.clone();
                        runtime::handle().spawn(async move {
                            let code = protocol::pairing::PairingCode::from(crate::stand_ins::PAIRING_CODE);
                            let _ = pair_hub.pair_device(&code, &device, "dev-1").await;
                        });
                    }
                    std::future::ready(true)
                },
                move |name| wire.intercept_seven(name),
            );
            connection.use_client_seven(client, |work| Ok(runtime::schedule(work)))?;
            Ok(connection)
        }
    }

    pub fn connector_allowing<F: Future<Output = bool> + Send + 'static>(
        &self,
        allow: impl Fn(&str) -> F + Send + Sync + Clone + 'static,
    ) -> impl Fn(&Introduction) -> client_core::Result<Connection> + Send + Sync + Clone + 'static {
        let (connect, hub, wire) = (self.connector(), self.hub.clone(), self.wire.clone());
        let pair_on_status = self.stand_ins.pair_on_status.clone();
        move |intro| {
            let connection = connect(intro)?;
            let (pair_hub, pair_on_status, allow, wire) =
                (hub.clone(), pair_on_status.clone(), allow.clone(), wire.clone());
            let client = hub.seven_with(
                CLIENT_KEY,
                runtime::handle(),
                move |name| {
                    if name == "Pairing.status"
                        && let Some(device) = pair_on_status.said()
                    {
                        let pair_hub = pair_hub.clone();
                        runtime::handle().spawn(async move {
                            let code = protocol::pairing::PairingCode::from(crate::stand_ins::PAIRING_CODE);
                            let _ = pair_hub.pair_device(&code, &device, "dev-1").await;
                        });
                    }
                    allow(name)
                },
                move |name| wire.intercept_seven(name),
            );
            connection.use_client_seven(client, |work| Ok(runtime::schedule(work)))?;
            Ok(connection)
        }
    }
}
