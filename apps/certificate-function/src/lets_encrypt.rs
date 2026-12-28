use anyhow::Context as _;
use instant_acme::{
    Account, AccountBuilder, CertificateIdentifier, ChallengeStatus, ChallengeType, Error, Identifier, NewOrder,
    OrderStatus, Problem,
};
use lambda_http::http::StatusCode;
use public_address::CertificateRequest;
use rustls::pki_types::CertificateDer;
use rustls::pki_types::pem::PemObject as _;
use tokio::sync::OnceCell;
use tracing::warn;

use crate::{Authority, AuthorityError, CertificateId, Issued, OrderUrl, Progress};

type Builder = Box<dyn Fn() -> Result<AccountBuilder, Error> + Send + Sync>;

/// Let's Encrypt, over ACME, with Roundhouse's account.
pub struct LetsEncrypt {
    /// The account's key and which of Let's Encrypt's servers it's on, as `instant_acme` writes them in JSON.
    credentials: String,
    builder: Builder,
    account: OnceCell<Account>,
}

impl LetsEncrypt {
    /// Connects when it's first needed, so a hub can still turn its address off while Let's Encrypt is down.
    pub fn new(
        credentials: String,
        builder: impl Fn() -> Result<AccountBuilder, Error> + Send + Sync + 'static,
    ) -> Self {
        Self { credentials, builder: Box::new(builder), account: OnceCell::new() }
    }

    async fn account(&self) -> anyhow::Result<&Account> {
        self.account
            .get_or_try_init(async || {
                let credentials = serde_json::from_str(&self.credentials).context("reading the ACME account")?;
                (self.builder)()?.from_credentials(credentials).await.context("connecting to Let's Encrypt")
            })
            .await
    }

    async fn saved(&self, order: &OrderUrl) -> anyhow::Result<Result<instant_acme::Order, Error>> {
        Ok(self.account().await?.order(order.0.clone()).await)
    }
}

impl Authority for LetsEncrypt {
    async fn order(&self, hostnames: &[String], replaces: Option<&CertificateId>) -> Result<OrderUrl, AuthorityError> {
        let account = self.account().await?;
        let names: Vec<_> = hostnames.iter().cloned().map(Identifier::Dns).collect();
        if let Some((authority, serial)) = replaces.and_then(|id| id.0.split_once('.')) {
            let id = CertificateIdentifier { authority_key_identifier: authority.into(), serial: serial.into() };
            match account.new_order(&NewOrder::new(&names).replaces(id)).await {
                Ok(order) => return Ok(OrderUrl(order.url().to_owned())),
                // Such as when that certificate has been replaced already. It's ordered as new instead.
                Err(error) => {
                    warn!(name: "certificate_function.replacement_refused", %error, "Let's Encrypt refused a replacement");
                }
            }
        }
        match account.new_order(&NewOrder::new(&names)).await {
            Ok(order) => Ok(OrderUrl(order.url().to_owned())),
            Err(Error::Api(problem)) if is(&problem, "rateLimited") => {
                Err(AuthorityError::Limited(problem.to_string()))
            }
            Err(error) => Err(failed(error, "ordering a certificate")),
        }
    }

    async fn progress(&self, order: &OrderUrl) -> Result<Progress, AuthorityError> {
        let mut order = match self.saved(order).await? {
            Ok(order) => order,
            // Let's Encrypt forgets an order a week after it's made if it isn't finished.
            Err(Error::Api(problem)) if problem.status == Some(StatusCode::NOT_FOUND.as_u16()) => {
                return Ok(Progress::Failed(problem.to_string()));
            }
            Err(error) => return Err(failed(error, "reading an order")),
        };
        Ok(match order.state().status {
            OrderStatus::Pending => {
                let proofs =
                    each_to_prove(&mut order, async |challenge| Ok(challenge.key_authorization().dns_value())).await?;
                if proofs.is_empty() { Progress::Waiting } else { Progress::NeedsRecord(proofs) }
            }
            OrderStatus::Ready => Progress::Ready,
            OrderStatus::Processing => Progress::Waiting,
            OrderStatus::Valid => Progress::Issued,
            OrderStatus::Invalid => Progress::Failed(
                order.state().error.as_ref().map_or_else(|| "no reason given".to_owned(), Problem::to_string),
            ),
        })
    }

    async fn record_is_there(&self, order: &OrderUrl) -> Result<(), AuthorityError> {
        let mut order = self.saved(order).await?.map_err(|error| failed(error, "reading an order"))?;
        each_to_prove(&mut order, async |challenge| challenge.set_ready().await).await?;
        Ok(())
    }

    async fn finish(&self, order: &OrderUrl, request: &CertificateRequest) -> Result<(), AuthorityError> {
        let mut order = self.saved(order).await?.map_err(|error| failed(error, "reading an order"))?;
        match order.finalize_csr(&request.0).await {
            Ok(()) => Ok(()),
            // It's `unauthorized` when the request is for other names than the order.
            Err(Error::Api(problem)) if is(&problem, "badCSR") || is(&problem, "unauthorized") => {
                Err(AuthorityError::BadRequest(problem.to_string()))
            }
            Err(error) => Err(failed(error, "finishing an order")),
        }
    }

    async fn certificate(&self, order: &OrderUrl) -> Result<Issued, AuthorityError> {
        let mut order = self.saved(order).await?.map_err(|error| failed(error, "reading an order"))?;
        let chain = order.certificate().await.map_err(|error| failed(error, "fetching a certificate"))?;
        let chain = chain.context("the order has no certificate")?;
        let first = CertificateDer::from_pem_slice(chain.as_bytes()).context("reading a certificate")?;
        let id = CertificateIdentifier::try_from(&first).map_err(anyhow::Error::msg)?;
        Ok(Issued { id: CertificateId(id.to_string()), chain })
    }
}

/// Acts on each of the order's hostnames that Let's Encrypt hasn't been told to look for yet.
async fn each_to_prove<R>(
    order: &mut instant_acme::Order,
    mut act: impl AsyncFnMut(&mut instant_acme::ChallengeHandle<'_>) -> Result<R, Error>,
) -> Result<Vec<R>, AuthorityError> {
    let mut done = Vec::new();
    let mut names = order.authorizations();
    while let Some(name) = names.next().await {
        let mut name = name.map_err(|error| failed(error, "reading what an order needs"))?;
        let mut challenge = name.challenge(ChallengeType::Dns01).context("the order can't be proved with DNS")?;
        // Let's Encrypt can remember a proof from an earlier order.
        if challenge.status == ChallengeStatus::Pending {
            done.push(act(&mut challenge).await.map_err(|error| failed(error, "proving a name"))?);
        }
    }
    Ok(done)
}

fn is(problem: &Problem, kind: &str) -> bool {
    problem.r#type.as_deref().and_then(|full| full.strip_prefix("urn:ietf:params:acme:error:")) == Some(kind)
}

fn failed(error: Error, doing: &'static str) -> AuthorityError {
    AuthorityError::Failed(anyhow::Error::new(error).context(doing))
}
