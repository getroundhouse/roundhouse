use std::sync::Arc;

use parking_lot::Mutex;
use rrpc_core::{Client, Error, Kind, Link, Opening, Pending, Request, Result, Side, Spec, Task};
use tokio::sync::watch;

use crate::recovery::{self, Route};
use crate::{Channel, Limits};

type Observe = dyn Fn(&'static str, Pending<Vec<u8>>) -> Pending<Vec<u8>> + Send + Sync;

/// Issues clients for one authenticated peer. Dropping the owner retires those clients.
pub struct Session {
    client: Client,
    admission: Arc<Mutex<State>>,
    route: Route,
    identity: Option<Identity>,
}

struct Identity {
    peer: Vec<u8>,
    protocol: Option<Vec<u8>>,
    side: Option<Side>,
    limits: Limits,
}

struct State {
    generation: u64,
    active: Result<Channel>,
    ended: bool,
}

struct Admission {
    state: Arc<Mutex<State>>,
    route: Route,
    observe: Box<Observe>,
}

impl Session {
    pub fn new(spec: Spec) -> Self {
        Self::observed(spec, |_, pending| pending)
    }

    pub fn observed(
        spec: Spec,
        observe: impl Fn(&'static str, Pending<Vec<u8>>) -> Pending<Vec<u8>> + Send + Sync + 'static,
    ) -> Self {
        let state = Arc::new(Mutex::new(State { generation: 0, active: Err(Error::Disconnected), ended: false }));
        let route = watch::channel(Ok(None)).0;
        let link = Admission { state: state.clone(), route: route.clone(), observe: Box::new(observe) };
        Self { client: Client::new(spec, link), admission: state, route, identity: None }
    }

    pub fn client(&self) -> Client {
        self.client.clone()
    }

    /// Install the selected connection for calls and watches after authentication.
    pub fn authenticated(&mut self, channel: &Channel) -> Result<()> {
        let wire = channel.checked(self.client.spec())?;
        if let Some(wire) = &wire {
            let protocol = wire.transport.protocol();
            let next = Identity {
                peer: wire.transport.peer(),
                protocol: protocol.map(<[u8]>::to_vec),
                side: channel.negotiated.map(|(_, side)| side),
                limits: channel.limits,
            };
            if let Some(previous) = &self.identity {
                if previous.protocol != next.protocol || previous.side != next.side || previous.limits != next.limits {
                    return Err(Error::Incompatible);
                }
                if previous.peer != next.peer {
                    return Err(Error::Unauthorized);
                }
            }
            self.identity = Some(next);
        }
        let mut state = self.admission.lock();
        if state.ended {
            return Err(Error::Disconnected);
        }
        state.generation += 1;
        state.active = Ok(channel.clone());
        self.route.send_modify(|route| {
            *route = Ok(wire);
            drop(state);
        });
        Ok(())
    }

    #[doc(hidden)]
    pub fn unsupported(&self) {
        let mut state = self.admission.lock();
        if !state.ended {
            state.active = Err(Error::Unsupported);
        }
    }

    pub fn disconnected(&self) {
        let mut state = self.admission.lock();
        if state.ended {
            return;
        }
        state.active = Err(Error::Disconnected);
        self.route.send_modify(|route| {
            *route = Ok(None);
            drop(state);
        });
    }

    pub fn end(&self, reason: Error) {
        let mut state = self.admission.lock();
        if state.ended {
            return;
        }
        *state = State { generation: 0, active: Err(reason), ended: true };
        self.route.send_modify(|route| {
            *route = Err(reason);
            drop(state);
        });
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.end(Error::Disconnected);
    }
}

impl Admission {
    // Subscribe under the admission lock. A writer releases that lock inside send_modify
    // before waking readers, so take the version that goes with the published wire.
    fn source(&self) -> recovery::Connection {
        let mut source = self.route.subscribe();
        source.borrow_and_update();
        source
    }
}

impl Link for Admission {
    fn connection_generation(&self) -> Option<u64> {
        let state = self.state.lock();
        state.active.is_ok().then_some(state.generation)
    }

    fn enqueue(&self, request: Request) -> Result<Pending<Vec<u8>>> {
        let state = self.state.lock();
        let channel = state.active.as_ref().map_err(|e| *e)?;
        let method = request.method;
        let source = (method.kind == Kind::Query).then(|| self.source());
        let pending = channel.enqueue_checked(request)?;
        drop(state);
        let pending = (self.observe)(method.name, pending);
        Ok(match source {
            Some(source) => pending.map(move |result| answer(&source, result)),
            None => pending,
        })
    }

    fn exchange(&self, request: Request) -> Task<'_, Opening> {
        Box::pin(async move {
            let (active, source) = {
                let state = self.state.lock();
                (state.active.clone(), self.source())
            };
            if request.watching {
                return match active {
                    #[cfg(feature = "testing")]
                    Ok(channel) if channel.is_adapter() => channel.exchange_checked(request).await,
                    Err(Error::Unsupported) => Err(Error::Unsupported),
                    _ => recovery::watch(source, request).await,
                };
            }
            let channel = active?;
            answer(&source, channel.exchange_checked(request).await)
        })
    }
}

// A refusal can be the cause of the disconnect. A subsequent dial supersedes even that answer.
pub(crate) fn answer<T>(source: &recovery::Connection, result: Result<T>) -> Result<T> {
    if matches!(source.has_changed(), Ok(false)) {
        return result;
    }
    if matches!(result, Err(Error::Unauthorized)) && !matches!(&*source.borrow(), Ok(Some(_))) {
        return result;
    }
    Err(Error::Disconnected)
}
