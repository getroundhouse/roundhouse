use std::error::Error;
use std::sync::Arc;

use hyper_rustls::{ConfigBuilderExt as _, HttpsConnectorBuilder};
use hyper_util::client::legacy::connect::HttpConnector;
use rustls::ClientConfig;
use rustls::crypto::aws_lc_rs;
use tokio::sync::OnceCell;

use crate::connecting::{ConnectsInTime, Https, configured};

/// TLS on aws-lc, for its post-quantum key exchange, trusting the system's certificates, which are read the first time
/// a call needs them, since that takes a moment and may never be needed.
#[derive(Default)]
pub struct Tls(OnceCell<ClientConfig>);

impl Tls {
    /// Connects only over HTTPS, using the system's lookup of the server's name.
    pub async fn connector(&self) -> Result<Https, Box<dyn Error + Send + Sync>> {
        self.over(configured(HttpConnector::new())).await
    }

    pub(crate) async fn over<R>(&self, mut http: HttpConnector<R>) -> Result<Https<R>, Box<dyn Error + Send + Sync>> {
        // Only the connector inside TLS may open a socket for an https URL.
        http.enforce_http(false);
        let https = HttpsConnectorBuilder::new().with_tls_config(self.config().await?).https_only().enable_http1();
        Ok(ConnectsInTime(https.wrap_connector(http)))
    }

    async fn config(&self) -> Result<ClientConfig, Box<dyn Error + Send + Sync>> {
        let read = || async {
            tokio::task::spawn_blocking(|| {
                let builder = ClientConfig::builder_with_provider(Arc::new(aws_lc_rs::default_provider()));
                let config = builder.with_safe_default_protocol_versions()?.with_native_roots()?;
                Ok::<_, Box<dyn Error + Send + Sync>>(config.with_no_client_auth())
            })
            .await?
        };
        Ok(self.0.get_or_try_init(read).await?.clone())
    }
}
