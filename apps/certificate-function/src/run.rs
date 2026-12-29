use std::convert::Infallible;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::Context as _;
use aws_config::BehaviorVersion;
use instant_acme::Account;
use lambda_http::service_fn;
use telemetry_sdk::Telemetry;

use crate::dynamo::Dynamo;
use crate::route53::Route53;
use crate::{Function, LetsEncrypt, respond};

/// Its events and any panic, and nothing its dependencies log. People are told exactly what the function keeps, so
/// nothing can turn on more.
const LOGGED: &str = "off,certificate_function=info,telemetry_sdk=info";

/// Answers requests until Lambda ends the process.
pub fn run() -> anyhow::Result<()> {
    Telemetry::new("certificate-function", Some(LOGGED)).json_to(std::io::stdout).start()?;
    // Lambda gives each process one request at a time.
    tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(serve())
}

async fn serve() -> anyhow::Result<()> {
    let set = |name: &str| std::env::var(name).with_context(|| format!("reading {name}"));
    let domain = set("DOMAIN")?;
    let aws = aws_config::load_defaults(BehaviorVersion::latest()).await;
    let function = Function {
        table: Dynamo { client: aws_sdk_dynamodb::Client::new(&aws), table: set("TABLE")? },
        dns: Route53 { client: aws_sdk_route53::Client::new(&aws), zone: set("ZONE")?, domain: domain.clone() },
        authority: LetsEncrypt::new(set("ACME_ACCOUNT")?, Account::builder),
        domain,
        gateway: set("GATEWAY")?,
    };
    let function = &function;
    lambda_http::run(service_fn(async |request| Ok::<_, Infallible>(respond(function, request, now_ms()).await)))
        .await
        .map_err(anyhow::Error::from_boxed)
}

/// 0 when the clock is before 1970, which refuses every request, since none is from about then.
fn now_ms() -> u64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
}
