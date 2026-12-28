use std::sync::Arc;

use parking_lot::Mutex;
use rrpc::{Error, Router, Task};
use rrpc_runtime::{Channel, Limits, Pipe, Server, Session, Transport};
use tokio::io::{duplex, split};
use tokio::task::JoinSet;

const PIPE_BYTES: usize = 64 * 1024;

/// A connection in this process to what a router serves. Dropping it fails the calls under way, as losing one does.
pub struct Loopback {
    session: Session,
    serving: Arc<Mutex<JoinSet<rrpc::Result<()>>>>,
}

impl Loopback {
    /// # Panics
    ///
    /// If the connection is refused.
    pub fn to(router: Router) -> Self {
        let (limits, serving) = (Limits::default(), Arc::default());
        let mut session = Session::new(router.spec.clone());
        let wire = Wire { server: Server::new(router, limits), serving: Arc::clone(&serving) };
        let connected = session.authenticated(&Channel::new(wire, limits));
        connected.unwrap_or_else(|error| panic!("couldn't connect: {error}"));
        Self { session, serving }
    }

    pub fn client(&self) -> rrpc::Client {
        self.session.client()
    }
}

impl Drop for Loopback {
    fn drop(&mut self) {
        self.session.end(Error::Disconnected);
        self.serving.lock().abort_all();
    }
}

struct Wire {
    server: Server,
    serving: Arc<Mutex<JoinSet<rrpc::Result<()>>>>,
}

impl Transport for Wire {
    fn peer(&self) -> Vec<u8> {
        b"scripted worker".to_vec()
    }

    fn open(&self) -> Task<'_, Pipe> {
        Box::pin(async {
            let (hub, worker) = duplex(PIPE_BYTES);
            let server = self.server.clone();
            let (read, write) = split(worker);
            self.serving.lock().spawn(async move { server.serve(Pipe::new(write, read)).await });
            let (read, write) = split(hub);
            Ok(Pipe::new(write, read))
        })
    }
}
