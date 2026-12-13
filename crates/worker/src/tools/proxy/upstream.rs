use std::error::Error;
use std::net::SocketAddr;
use std::time::Duration;

use http_body_util::Full;
use hyper::body::{Bytes, Incoming};
use hyper::{Request, Response, Uri};
use hyper_util::client::legacy::connect::Connect;
use hyper_util::client::legacy::{self, Client};
use hyper_util::rt::{TokioExecutor, TokioTimer};
use tokio::sync::OnceCell;
use tool_server_http::{Http, Https, Names, Tls, http_connector, is_private};
use tracing::warn;

use super::{Failure, Sent};

/// What's kept of a server's connections between calls: enough for an agent's next call to go at once, and few, since
/// each holds a descriptor.
const IDLE_FOR: Duration = Duration::from_secs(30);
const IDLE_PER_SERVER: usize = 2;

/// A request carrying a sign-in's access token over plain `http` goes only to a private address, as [`is_private`]
/// says, so nobody on the internet between can read the token. It goes over a new connection, checked as it's sent,
/// since a name can come to another address by then. Other calls reuse connections by scheme, so an
/// HTTP server never depends on reading the system's certificates.
pub(super) struct Upstream {
    names: Names,
    tls: Tls,
    http: Client<Http, Full<Bytes>>,
    https: OnceCell<Client<Https, Full<Bytes>>>,
}

impl Default for Upstream {
    fn default() -> Self {
        Self::looking_up(Names::System)
    }
}

impl Upstream {
    pub(super) fn looking_up(names: Names) -> Self {
        Self { names, tls: Tls::default(), http: pooled(http_connector()), https: OnceCell::new() }
    }

    /// `request`'s URL is whole. Returns once the answer's headers have come.
    pub(super) async fn send(&self, request: Request<Full<Bytes>>, sent: Sent) -> Result<Response<Incoming>, Failure> {
        let answered = match request.uri().scheme_str() {
            Some("http") if sent == Sent::AccessToken => {
                let addresses = self.private(request.uri()).await?;
                tool_server_http::send(&self.tls, addresses, request).await
            }
            Some("http") => self.http.request(request).await.map_err(Into::into),
            Some("https") => self.https().await?.request(request).await.map_err(Into::into),
            _ => return Err(Failure::Unusable),
        };
        answered.map_err(|e| unanswered(&*e))
    }

    async fn https(&self) -> Result<&Client<Https, Full<Bytes>>, Failure> {
        let client = self.https.get_or_try_init(|| async { self.tls.connector().await.map(pooled) }).await;
        client.map_err(|e| {
            warn!(name: "tool_server.certificates_unread", error = %e, "Couldn't read the system's certificates");
            Failure::NoCertificates
        })
    }

    async fn private(&self, uri: &Uri) -> Result<Vec<SocketAddr>, Failure> {
        let found = self.names.at(uri).await.map_err(|e| unanswered(&e))?;
        let private: Vec<_> = found.into_iter().filter(|address| is_private(address.ip())).collect();
        // Its caller logs it, with which server it is.
        if private.is_empty() { Err(Failure::NotPrivate) } else { Ok(private) }
    }
}

fn pooled<C: Connect + Clone>(connector: C) -> Client<C, Full<Bytes>> {
    let mut client = Client::builder(TokioExecutor::new());
    client.pool_timer(TokioTimer::new()).pool_idle_timeout(IDLE_FOR).pool_max_idle_per_host(IDLE_PER_SERVER);
    client.build(connector)
}

fn unanswered(e: &(dyn Error + 'static)) -> Failure {
    warn!(name: "tool_server.unanswered", error = with_causes(e), "A tool server didn't answer");
    let connecting = e.downcast_ref::<legacy::Error>().is_none_or(legacy::Error::is_connect);
    if connecting { Failure::Unreachable } else { Failure::Lost }
}

/// None of the causes has the URL's query or a header.
fn with_causes(e: &dyn Error) -> String {
    let mut said = e.to_string();
    let mut source = e.source();
    while let Some(cause) = source {
        said.push_str(": ");
        said.push_str(&cause.to_string());
        source = cause.source();
    }
    said
}
