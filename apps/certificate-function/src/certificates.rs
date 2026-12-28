use public_address::{Answer, CertificateRequest, HubName};
use tracing::{info, warn};

use crate::stopped::Stopped;
use crate::{Authority, CertificateId, Dns, Function, Known, Order, Progress, Record, RequestHash, Table, Value};

/// How long a hub waits after an order before it can make another. A renewal comes weeks later, so only a hub that lost
/// its certificate is held up. Let's Encrypt doesn't limit replacements, so a broken hub would have no other limit.
pub const AFTER_AN_ORDER_MS: u64 = 24 * 60 * 60 * 1000;

/// How long it waits when that order failed, since someone may be waiting for the address to turn on. Let's Encrypt
/// stops checking a name after five failures in an hour.
pub const AFTER_A_FAILURE_MS: u64 = 15 * 60 * 1000;

/// DNS and Let's Encrypt each take from a few seconds to a minute.
const ASK_AGAIN: Answer = Answer::NotYet { ask_again_s: 3 };

impl<T: Table, D: Dns, A: Authority> Function<T, D, A> {
    /// Takes a hub's order one step on, as far as it can go without waiting. The hub asks again until it's done.
    pub(crate) async fn certificate(
        &self,
        hub: HubName,
        known: Known,
        request: &CertificateRequest,
        now_ms: u64,
    ) -> Result<Answer, Stopped> {
        let hash = RequestHash::of(request);
        let order = match known.order {
            Some(order) if order.request == hash && !order.failed => order,
            Some(last) if now_ms < next_order_ms(&last) => return Ok(ask_after(&last, now_ms)),
            Some(_) | None => self.order(hub, known.certificate.as_ref(), hash, now_ms).await?,
        };
        match self.authority.progress(&order.url).await? {
            Progress::NeedsRecord(proofs) => self.prove(hub, order, proofs).await?,
            Progress::Waiting => {}
            Progress::Ready => {
                self.authority.finish(&order.url, request).await?;
                // An alarm counts the ones that aren't renewals, before they reach Let's Encrypt's limit for the
                // domain. It's counted now, since it's issued even if the hub never asks again.
                let renewal = known.certificate.is_some();
                info!(name: "certificate_function.issued", %hub, renewal, "Issued a certificate");
            }
            Progress::Issued => return self.issued(hub, known.certificate.as_ref(), &order).await,
            Progress::Failed(why) => {
                warn!(name: "certificate_function.order_failed", %hub, why, "An order failed");
                let failed = Order { failed: true, ..order };
                self.table.save_order(hub, &failed).await?;
                return Ok(ask_after(&failed, now_ms));
            }
        }
        Ok(ASK_AGAIN)
    }

    async fn order(
        &self,
        hub: HubName,
        replaces: Option<&CertificateId>,
        request: RequestHash,
        now_ms: u64,
    ) -> Result<Order, Stopped> {
        let url = self.authority.order(&hub.hostnames(&self.domain), replaces).await?;
        let order = Order { url, request, ordered_at_ms: now_ms, record: None, failed: false };
        self.table.save_order(hub, &order).await?;
        Ok(order)
    }

    /// Shows Let's Encrypt that the function controls the hub's names.
    async fn prove(&self, hub: HubName, order: Order, proofs: Vec<String>) -> Result<(), Stopped> {
        match &order.record {
            None => {
                let name = format!("_acme-challenge.{hub}.{}", self.domain);
                let change = self.dns.set(vec![Record { name, value: Value::Txt(proofs) }]).await?;
                self.table.save_order(hub, &Order { record: Some(change), ..order }).await?;
            }
            // Let's Encrypt looks once, so every server has to have it first.
            Some(change) if self.dns.is_everywhere(change).await? => {
                self.authority.record_is_there(&order.url).await?;
            }
            Some(_) => {}
        }
        Ok(())
    }

    async fn issued(&self, hub: HubName, last: Option<&CertificateId>, order: &Order) -> Result<Answer, Stopped> {
        let issued = self.authority.certificate(&order.url).await?;
        if last != Some(&issued.id) {
            self.table.save_certificate(hub, &issued.id).await?;
        }
        Ok(Answer::Done { certificate: Some(issued.chain) })
    }
}

fn next_order_ms(last: &Order) -> u64 {
    last.ordered_at_ms + if last.failed { AFTER_A_FAILURE_MS } else { AFTER_AN_ORDER_MS }
}

fn ask_after(last: &Order, now_ms: u64) -> Answer {
    Answer::NotYet { ask_again_s: next_order_ms(last).saturating_sub(now_ms).div_ceil(1000) }
}
