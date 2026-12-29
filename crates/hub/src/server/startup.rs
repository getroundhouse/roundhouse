//! What a client can ask while the hub starts, and how that connection goes on to be served like any other.

use protocol::client::startup::{HubStartup, HubStartupService, Startup};
use protocol::client::v7::{ClientToHub, ClientV7};
use rrpc::{Change, Context, Error, Feed, Rest, Result, Router};
use rrpc_iroh::Iroh;
use rrpc_runtime::ServerDrain;
use tokio::sync::watch;

use super::rpc::{self, Service};
use crate::incoming::Endpoint;

/// A listed client's connection, which hears how the start goes and is refused every other call until it's served.
pub(crate) struct Early {
    rpc: rrpc_runtime::Connection<ClientV7>,
    rest: Rest,
    ready: watch::Sender<bool>,
}

impl Early {
    pub(crate) fn start(
        connection: connection_iroh::Connection,
        endpoint: Endpoint,
        startup: watch::Receiver<Startup>,
        drain: ServerDrain,
    ) -> Result<Self> {
        let (ready, readied) = watch::channel(false);
        let mut router = Router::new(ClientToHub::spec());
        HubStartupService::register(&mut router, std::sync::Arc::new(Starting { startup, ready: readied }));
        let (router, rest) = router.rest_later();
        let rpc = rpc::builder(Iroh::new(connection), endpoint, drain).serve(router).start()?;
        Ok(Self { rpc, rest, ready })
    }

    /// Says it's ready only once every call is answered, since the client makes its first as soon as it hears.
    pub(super) fn serve(self, services: Router) -> rrpc_runtime::Connection<ClientV7> {
        self.rest.serve(services);
        self.ready.send_replace(true);
        self.rpc
    }
}

#[derive(Clone)]
struct Starting {
    startup: watch::Receiver<Startup>,
    ready: watch::Receiver<bool>,
}

impl HubStartup for Starting {
    fn current(&self, _: Context) -> impl Future<Output = Result<Feed<Startup, Startup>>> {
        let mut starting = self.clone();
        let feed = if *starting.ready.borrow() {
            Feed::new(Startup::Ready, 0)
        } else {
            let now = starting.startup.borrow_and_update().clone();
            Feed::new(now, 0).follow(Following { starting, told: 0, ready: false })
        };
        std::future::ready(Ok(feed))
    }
}

struct Following {
    starting: Starting,
    told: u64,
    ready: bool,
}

impl rrpc::FeedSource<Startup> for Following {
    async fn next(&mut self) -> Result<Change<Startup>> {
        if self.ready {
            std::future::pending::<()>().await;
        }
        let Starting { startup, ready } = &mut self.starting;
        let value = tokio::select! {
            biased;
            readied = ready.wait_for(|ready| *ready) => {
                readied.map_err(|_| Error::Disconnected)?;
                self.ready = true;
                Startup::Ready
            }
            changed = startup.changed() => {
                changed.map_err(|_| Error::Disconnected)?;
                startup.borrow_and_update().clone()
            }
        };
        self.told += 1;
        Ok(Change::Value { value, through: self.told })
    }
}

impl HubStartup for Service {
    fn current(&self, _: Context) -> impl Future<Output = Result<Feed<Startup, Startup>>> {
        std::future::ready(Ok(Feed::new(Startup::Ready, 0)))
    }
}
