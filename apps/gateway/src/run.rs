use std::sync::Arc;

use anyhow::Context as _;
use connection_iroh::dns::DnsResolver;
use telemetry_sdk::Telemetry;
use tokio::net::TcpListener;
use tracing::info;

use crate::{Args, Hubs, serve};

/// Its events and any panic, and nothing its dependencies log, since they quote what clients send. People are told
/// exactly what the gateway keeps, so nothing can turn on more.
const LOGGED: &str = "off,gateway=info,telemetry_sdk=info";

/// Runs until the process is interrupted, which cuts what it's carrying.
pub fn run(args: Args) -> anyhow::Result<()> {
    Telemetry::new("gateway", Some(LOGGED)).json_to(std::io::stdout).start()?;
    process::run_to_end(async {
        let listener = TcpListener::bind(args.listen).await.with_context(|| format!("listening on {}", args.listen))?;
        let hubs = Arc::new(Hubs::new(args.domain, args.relay, DnsResolver::new()).await?);
        info!(name: "gateway.started", listen = %listener.local_addr()?, "Accepting connections");
        let interrupted = tokio::select! {
            never = serve(listener, hubs.clone()) => match never {},
            interrupted = tokio::signal::ctrl_c() => interrupted,
        };
        hubs.close().await;
        interrupted.context("waiting to be interrupted")
    })?
}
