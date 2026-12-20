use std::error::Error;
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::Duration;

use http::Uri;
use hyper_rustls::HttpsConnector;
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::client::legacy::connect::dns::GaiResolver;
use tower_service::Service;

/// A server that's there connects and agrees on TLS in well under a second. A call has no limit once it's sent, since a
/// tool can take long, and an agent's CLI sets a limit itself.
pub const CONNECT_WITHIN: Duration = Duration::from_secs(15);

/// Keepalives start after a minute of quiet, so a connection that went without a word, such as a stream of events,
/// ends in a minute or two.
const KEEPALIVE_AFTER: Duration = Duration::from_secs(60);
const KEEPALIVE_EVERY: Duration = Duration::from_secs(15);
const KEEPALIVE_TIMES: u32 = 4;

pub type Http = ConnectsInTime<HttpConnector>;
pub type Https<R = GaiResolver> = ConnectsInTime<HttpsConnector<HttpConnector<R>>>;

pub fn http_connector() -> Http {
    ConnectsInTime(configured(HttpConnector::new()))
}

pub(crate) fn configured<R>(mut http: HttpConnector<R>) -> HttpConnector<R> {
    http.set_nodelay(true);
    http.set_keepalive(Some(KEEPALIVE_AFTER));
    http.set_keepalive_interval(Some(KEEPALIVE_EVERY));
    http.set_keepalive_retries(Some(KEEPALIVE_TIMES));
    http
}

/// Gives up after [`CONNECT_WITHIN`], TLS and all, where hyper-util's own limit is only for TCP.
#[derive(Clone)]
pub struct ConnectsInTime<C>(pub(crate) C);

impl<C> Service<Uri> for ConnectsInTime<C>
where
    C: Service<Uri>,
    C::Response: 'static,
    C::Error: Into<Box<dyn Error + Send + Sync>>,
    C::Future: Send + 'static,
{
    type Error = Box<dyn Error + Send + Sync>;
    type Future = Pin<Box<dyn Future<Output = Result<C::Response, Self::Error>> + Send>>;
    type Response = C::Response;

    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        self.0.poll_ready(cx).map_err(Into::into)
    }

    fn call(&mut self, to: Uri) -> Self::Future {
        let connecting = self.0.call(to);
        Box::pin(async move { tokio::time::timeout(CONNECT_WITHIN, connecting).await?.map_err(Into::into) })
    }
}
