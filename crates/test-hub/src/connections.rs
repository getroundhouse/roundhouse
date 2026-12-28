use std::sync::Arc;

use client_core::{ApplicationChannel, Connection, Introduction, PipeClose, Transport};
use parking_lot::Mutex;

use crate::pipe::{AsyncPipeReader, AsyncPipeWriter, closable_pipe};
use crate::wire::{CLIENT_KEY, CLIENT_NAME, WireRules};
use crate::{TestHub, runtime};

/// The ends of every connection a client made to the hub, which it hangs up on as it goes, as a hub's process ending
/// does. No client connects from then on, unless the hub comes back.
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
        let (transport, read, write, _) = self.open_parts(key)?;
        Ok((transport, read, write))
    }

    pub(crate) fn open_parts(
        &self,
        key: &str,
    ) -> client_core::Result<(Transport, AsyncPipeReader, AsyncPipeWriter, PipeClose)> {
        let mut served = self.0.lock();
        if served.gone {
            return Err(rrpc::Error::Disconnected.into());
        }
        let (transport, read, write, end) = closable_pipe(key);
        served.ends.push(end.clone());
        Ok((transport, read, write, end))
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
    /// Hangs up on every client, and takes none until it [comes back](Self::come_back).
    pub fn go_away(&self) {
        self.connections.hang_up();
    }

    pub fn come_back(&self) {
        self.connections.0.lock().gone = false;
    }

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
        self.connector_allowing_as(key, |_| std::future::ready(true))
    }

    pub fn connector_allowing<F: Future<Output = bool> + Send + 'static>(
        &self,
        allow: impl Fn(&rrpc::Request) -> F + Send + Sync + Clone + 'static,
    ) -> impl Fn(&Introduction) -> client_core::Result<Connection> + Send + Sync + Clone + 'static {
        self.connector_allowing_as(CLIENT_KEY, allow)
    }

    fn connector_allowing_as<F: Future<Output = bool> + Send + 'static>(
        &self,
        key: &str,
        allow: impl Fn(&rrpc::Request) -> F + Send + Sync + Clone + 'static,
    ) -> impl Fn(&Introduction) -> client_core::Result<Connection> + Send + Sync + Clone + 'static {
        let (connect, hub, key, wire) = (self.connector_as(key), self.hub.clone(), key.to_string(), self.wire.clone());
        move |intro| {
            let connection = connect(intro)?;
            let wire_for_intercept = wire.clone();
            let seven = hub.seven_session_with(
                &key,
                runtime::handle(),
                allow.clone(),
                move |request| wire_for_intercept.intercept_seven(request),
                Some(wire.seven_pause()),
                serves(intro, &key),
            );
            let rpc = admitted(seven, &wire);
            connection.use_client_seven_on(rpc, runtime::handle())?;
            Ok(connection)
        }
    }

    /// Like [`Self::connector_with_seven`], using [`Connection::with_control`] so `Connection.set_activity`
    /// runs over the real rRPC session rather than the legacy JSON control call.
    pub fn connector_with_seven_control(
        &self,
    ) -> impl Fn(&Introduction) -> client_core::Result<Connection> + Send + Sync + Clone + 'static {
        let (hub, wire, connections, key) =
            (Arc::clone(&self.hub), self.wire.clone(), self.connections.clone(), CLIENT_KEY.to_string());
        self.list_client(&key, CLIENT_NAME);
        move |intro| {
            let (transport, server_read, server_write, pipe) = connections.open_parts(&key)?;
            let (client_read, client_write, open) = transport.into_parts();
            let (hub_for_serve, rules_for_serve, key_for_serve) = (Arc::clone(&hub), wire.clone(), key.clone());
            runtime::handle().spawn(async move {
                crate::wire::serve(hub_for_serve, rules_for_serve, key_for_serve, server_read, server_write, true);
            });
            let wire_for_intercept = wire.clone();
            let seven = hub.seven_session_with(
                &key,
                runtime::handle(),
                |_| std::future::ready(true),
                move |request| wire_for_intercept.intercept_seven(request),
                Some(wire.seven_pause()),
                serves(intro, &key),
            );
            let ends = TestEnds { key: key.clone(), seven: seven.closer(), pipe: Some((pipe, open)) };
            let rpc = admitted(seven, &wire);
            let transport = Transport::new(client_read, client_write, ends);
            let (connection, _ended) = Connection::with_control(rpc, transport, runtime::handle())?;
            connection.hello(intro.clone())?;
            Ok(connection)
        }
    }

    /// A standalone Client 7 connection with no control pipe, drafts keeper, or records feed.
    /// Dropping the last clone closes the in-memory session, matching production transport drop.
    pub fn connect_seven_only(&self) -> client_core::Result<(Connection, hub::SevenCloser)> {
        let (hub, wire, key) = (Arc::clone(&self.hub), self.wire.clone(), CLIENT_KEY.to_string());
        let wire_for_intercept = wire.clone();
        let seven = hub.seven_session_with(
            &key,
            runtime::handle(),
            |_| std::future::ready(true),
            move |request| wire_for_intercept.intercept_seven(request),
            Some(wire.seven_pause()),
            None,
        );
        let closer = seven.closer();
        let ends = TestEnds { key, seven: closer.clone(), pipe: None };
        let rpc = admitted(seven, &wire);
        let (connection, _ended) = Connection::application(rpc, None, ends, runtime::handle())?;
        Ok((connection, closer))
    }
}

/// What the hub calls the client's computer, and what answers its calls there.
fn serves<'a>(intro: &'a Introduction, key: &str) -> Option<(&'a str, rrpc::Router)> {
    let serves = intro.serves.as_ref()?;
    Some((intro.device_name.as_deref().unwrap_or(CLIENT_NAME), serves.on(key.into())))
}

fn admitted(seven: hub::SevenSession, wire: &WireRules) -> ApplicationChannel {
    let status = wire.status_read(seven.status.clone());
    let asked = wire.asked.clone();
    let rpc = ApplicationChannel::with_drain(seven.client.clone(), move |excluded| {
        // The hub's calls to the client last as long as all of it does.
        let seven = &seven;
        asked.record_drain();
        Box::pin(seven.session.drain_commands_except(excluded))
    });
    rpc.admitted(&status)
}

struct TestEnds {
    key: String,
    seven: hub::SevenCloser,
    pipe: Option<(PipeClose, client_core::Open)>,
}

impl client_core::Ends for TestEnds {
    fn end(&self) {
        self.seven.close();
        if let Some((pipe, _)) = &self.pipe {
            pipe.close();
        }
    }

    fn hub_key(&self) -> Option<String> {
        Some("in-memory".into())
    }

    fn client_key(&self) -> Option<String> {
        Some(self.key.clone())
    }

    fn on_this_machine(&self) -> bool {
        true
    }
}
