use std::net::IpAddr;

use public_address::{Address, Answer, HubName, Refusal, SignedRequest, record_name, record_text};
use tracing::info;

use crate::stopped::Stopped;
use crate::{Authority, Day, Dns, Known, NEW_HUBS_A_DAY, Network, Order, Record, Table, Value};

/// What answers each hub, given what it remembers by, the zone it changes and who issues certificates.
pub struct Function<T, D, A> {
    pub table: T,
    pub dns: D,
    pub authority: A,
    /// The domain hubs' names are under.
    pub domain: String,
    /// The hostname of the gateway that hubs' names lead to.
    pub gateway: String,
}

impl<T: Table, D: Dns, A: Authority> Function<T, D, A> {
    pub async fn answer(&self, request: &SignedRequest, from: IpAddr, now_ms: u64) -> anyhow::Result<Answer> {
        match self.act(request, from, now_ms).await {
            Ok(answer) => Ok(answer),
            Err(Stopped::Refused(why)) => Ok(Answer::Refused { why }),
            Err(Stopped::Failed(error)) => Err(error),
        }
    }

    async fn act(&self, request: &SignedRequest, from: IpAddr, now_ms: u64) -> Result<Answer, Stopped> {
        let request = request.check(now_ms)?;
        let hub = request.name_key.hub();
        info!(name: "certificate_function.asked", %from, %hub, "A hub asked");

        let known = self.table.known(hub).await?;
        match (&request.address, &known) {
            (Address::Off, None) => return Ok(Answer::Done { certificate: None }),
            (Address::On { .. }, None) => {
                if self.table.count_new_hub(Network::of(from), Day::at(now_ms)).await? > NEW_HUBS_A_DAY {
                    return Err(Refusal::TooManyNewHubs.into());
                }
                // An alarm counts these, since Let's Encrypt limits how many new hubs can have certificates.
                info!(name: "certificate_function.new_hub", %hub, "A new hub asked for an address");
            }
            (Address::On { .. }, Some(known)) if known.blocked => return Err(Refusal::Blocked.into()),
            (Address::On { .. } | Address::Off, Some(_)) => {}
        }
        if !self.table.note_request(hub, request.sent_at_ms).await? {
            return Err(Refusal::Replayed.into());
        }

        let known = known.unwrap_or_default();
        match request.address {
            Address::On { certificate_request } => {
                self.dns.set(self.address_records(hub, &record_text(request.iroh_key))).await?;
                match certificate_request {
                    Some(asked_for) => self.certificate(hub, known, &asked_for, now_ms).await,
                    None => Ok(Answer::Done { certificate: None }),
                }
            }
            Address::Off => self.turn_off(hub, known).await,
        }
    }

    fn address_records(&self, hub: HubName, iroh_key: &str) -> Vec<Record> {
        let to_gateway =
            hub.hostnames(&self.domain).map(|name| Record { name, value: Value::Cname(self.gateway.clone()) });
        let key = Record { name: record_name(hub, &self.domain), value: Value::Txt(vec![iroh_key.to_owned()]) };
        to_gateway.into_iter().chain([key]).collect()
    }

    async fn turn_off(&self, hub: HubName, known: Known) -> Result<Answer, Stopped> {
        self.dns.remove(hub).await?;
        // That removed the record an unfinished order needs, so the order has to set it again if the hub is turned on.
        if let Some(order) = known.order
            && order.record.is_some()
        {
            self.table.save_order(hub, &Order { record: None, ..order }).await?;
        }
        Ok(Answer::Done { certificate: None })
    }
}
