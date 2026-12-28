use std::collections::{BTreeMap, HashMap, VecDeque};
use std::net::IpAddr;

use certificate_function::{
    Authority, AuthorityError, CertificateId, ChangeId, Day, Dns, Function, Issued, Known, Network, Order, OrderUrl,
    Progress, Record, Table, Value,
};
use iroh_base::SecretKey;
use parking_lot::Mutex;
use public_address::{Address, Answer, CertificateRequest, HubName, NameKey, SignedRequest};

/// The start of a day.
pub(crate) const NOW: u64 = 20_000 * 24 * 60 * 60 * 1000;
pub(crate) const HOME: &str = "192.0.2.1";

pub(crate) type StandInFunction = Function<StandInTable, StandInDns, StandInAuthority>;

pub(crate) fn function() -> StandInFunction {
    Function {
        table: StandInTable::default(),
        dns: StandInDns::default(),
        authority: StandInAuthority::default(),
        domain: "hubs.example".to_owned(),
        gateway: "gateway.example".to_owned(),
    }
}

pub(crate) struct Hub {
    pub(crate) name_key: NameKey,
    pub(crate) iroh_key: SecretKey,
    /// The hub's clock and the function's.
    pub(crate) now_ms: u64,
    pub(crate) from: IpAddr,
}

impl Hub {
    pub(crate) fn new(seed: u8) -> Self {
        Self {
            name_key: NameKey::from_seed(&[seed; 32]).unwrap(),
            iroh_key: SecretKey::from_bytes(&[seed; 32]),
            now_ms: NOW,
            from: HOME.parse().unwrap(),
        }
    }

    pub(crate) fn name(&self) -> HubName {
        self.name_key.public().hub()
    }

    pub(crate) fn signed(&self, address: Address) -> SignedRequest {
        SignedRequest::new(address, self.now_ms, &self.name_key, &self.iroh_key).unwrap()
    }

    /// Asks a second after it last did.
    pub(crate) async fn asks(&mut self, function: &StandInFunction, address: Address) -> Answer {
        self.now_ms += 1000;
        function.answer(&self.signed(address), self.from, self.now_ms).await.unwrap()
    }

    /// Asks until the function has an answer other than to ask again, waiting as long as it says.
    pub(crate) async fn asks_until_answered(&mut self, function: &StandInFunction, address: Address) -> Answer {
        for _ in 0..20 {
            match self.asks(function, address.clone()).await {
                Answer::NotYet { ask_again_s } => self.now_ms += ask_again_s * 1000,
                answer => return answer,
            }
        }
        panic!("the function never had an answer");
    }
}

pub(crate) fn on(certificate_request: &[u8]) -> Address {
    Address::On { certificate_request: Some(CertificateRequest(certificate_request.to_vec())) }
}

pub(crate) const ON_WITHOUT_A_CERTIFICATE: Address = Address::On { certificate_request: None };

#[derive(Default)]
pub(crate) struct StandInTable {
    pub(crate) hubs: Mutex<HashMap<HubName, (u64, Known)>>,
    new_hubs: Mutex<HashMap<(Network, Day), u32>>,
}

impl StandInTable {
    pub(crate) fn change(&self, hub: HubName, change: impl FnOnce(&mut Known)) {
        change(&mut self.hubs.lock().get_mut(&hub).unwrap().1);
    }
}

#[expect(clippy::unused_async_trait_impl, reason = "it has its answers in memory")]
impl Table for StandInTable {
    async fn known(&self, hub: HubName) -> anyhow::Result<Option<Known>> {
        Ok(self.hubs.lock().get(&hub).map(|(_, known)| known.clone()))
    }

    async fn note_request(&self, hub: HubName, sent_at_ms: u64) -> anyhow::Result<bool> {
        let mut hubs = self.hubs.lock();
        let (last, _) = hubs.entry(hub).or_default();
        let later = sent_at_ms > *last;
        *last = sent_at_ms.max(*last);
        Ok(later)
    }

    async fn save_order(&self, hub: HubName, order: &Order) -> anyhow::Result<()> {
        self.change(hub, |known| known.order = Some(order.clone()));
        Ok(())
    }

    async fn save_certificate(&self, hub: HubName, id: &CertificateId) -> anyhow::Result<()> {
        self.change(hub, |known| known.certificate = Some(id.clone()));
        Ok(())
    }

    async fn count_new_hub(&self, from: Network, day: Day) -> anyhow::Result<u32> {
        let mut new_hubs = self.new_hubs.lock();
        let count = new_hubs.entry((from, day)).or_default();
        *count += 1;
        Ok(*count)
    }
}

#[derive(Default)]
pub(crate) struct StandInDns {
    pub(crate) records: Mutex<BTreeMap<String, Value>>,
    /// Whether some server has yet to hear of the last change.
    pub(crate) spreading: Mutex<bool>,
}

#[expect(clippy::unused_async_trait_impl, reason = "it has its answers in memory")]
impl Dns for StandInDns {
    async fn set(&self, records: Vec<Record>) -> anyhow::Result<ChangeId> {
        self.records.lock().extend(records.into_iter().map(|record| (record.name, record.value)));
        Ok(ChangeId("a change".to_owned()))
    }

    async fn is_everywhere(&self, _: &ChangeId) -> anyhow::Result<bool> {
        Ok(!*self.spreading.lock())
    }

    async fn remove(&self, hub: HubName) -> anyhow::Result<()> {
        self.records.lock().retain(|name, _| !name.contains(&hub.to_string()));
        Ok(())
    }
}

/// One for each hostname the order is for.
pub(crate) fn proofs(order: &str) -> Vec<String> {
    vec![format!("proof {order}"), format!("wildcard proof {order}")]
}

#[derive(Default)]
pub(crate) struct StandInAuthority {
    pub(crate) orders: Mutex<Vec<StandInOrder>>,
    /// What it answers the next order or certificate request with instead.
    pub(crate) refuses: Mutex<Option<AuthorityError>>,
}

pub(crate) struct StandInOrder {
    pub(crate) hostnames: Vec<String>,
    pub(crate) replaces: Option<CertificateId>,
    /// Each time it's asked, the next of these until the last, which stays.
    pub(crate) progress: VecDeque<Progress>,
    pub(crate) finished_with: Option<CertificateRequest>,
}

impl StandInAuthority {
    fn with<R>(&self, order: &OrderUrl, act: impl FnOnce(&mut StandInOrder) -> R) -> R {
        act(&mut self.orders.lock()[order.0.parse::<usize>().unwrap()])
    }

    fn refused(&self) -> Result<(), AuthorityError> {
        self.refuses.lock().take().map_or(Ok(()), Err)
    }
}

#[expect(clippy::unused_async_trait_impl, reason = "it has its answers in memory")]
impl Authority for StandInAuthority {
    async fn order(&self, hostnames: &[String], replaces: Option<&CertificateId>) -> Result<OrderUrl, AuthorityError> {
        self.refused()?;
        let mut orders = self.orders.lock();
        let url = OrderUrl(orders.len().to_string());
        orders.push(StandInOrder {
            hostnames: hostnames.to_vec(),
            replaces: replaces.cloned(),
            progress: [Progress::NeedsRecord(proofs(&url.0))].into(),
            finished_with: None,
        });
        Ok(url)
    }

    async fn progress(&self, order: &OrderUrl) -> Result<Progress, AuthorityError> {
        Ok(self.with(order, |order| {
            if order.progress.len() > 1 { order.progress.pop_front().unwrap() } else { order.progress[0].clone() }
        }))
    }

    async fn record_is_there(&self, order: &OrderUrl) -> Result<(), AuthorityError> {
        self.with(order, |order| order.progress = [Progress::Waiting, Progress::Ready].into());
        Ok(())
    }

    async fn finish(&self, order: &OrderUrl, request: &CertificateRequest) -> Result<(), AuthorityError> {
        self.refused()?;
        self.with(order, |order| {
            order.finished_with = Some(request.clone());
            order.progress = [Progress::Waiting, Progress::Issued].into();
        });
        Ok(())
    }

    async fn certificate(&self, order: &OrderUrl) -> Result<Issued, AuthorityError> {
        Ok(Issued { chain: format!("chain {}", order.0), id: CertificateId(format!("certificate {}", order.0)) })
    }
}
