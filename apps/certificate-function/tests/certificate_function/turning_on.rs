use std::collections::BTreeMap;

use certificate_function::{AFTER_A_FAILURE_MS, AFTER_AN_ORDER_MS, Progress, Value};
use iroh_base::SecretKey;
use public_address::{Address, Answer, CertificateRequest, HubName};
use telemetry_sdk::testing::Logs;

use crate::stand_ins::{Hub, ON_WITHOUT_A_CERTIFICATE, StandInFunction, function, on, proofs};

const DONE: Answer = Answer::Done { certificate: None };

fn certificate(chain: &str) -> Answer {
    Answer::Done { certificate: Some(chain.to_owned()) }
}

fn address_of(hub: &Hub) -> BTreeMap<String, Value> {
    let (name, iroh_key) = (hub.name(), hub.iroh_key.public());
    BTreeMap::from([
        (format!("{name}.hubs.example"), Value::Cname("gateway.example".to_owned())),
        (format!("*.{name}.hubs.example"), Value::Cname("gateway.example".to_owned())),
        (format!("_roundhouse.{name}.hubs.example"), Value::Txt(vec![format!("iroh={iroh_key}")])),
    ])
}

fn proof(function: &StandInFunction, hub: HubName) -> Option<Value> {
    function.dns.records.lock().get(&format!("_acme-challenge.{hub}.hubs.example")).cloned()
}

#[tokio::test]
async fn turning_on_leads_the_hubs_names_to_the_gateway_and_the_gateway_to_the_hub() {
    let function = function();
    let mut hub = Hub::new(1);

    assert_eq!(hub.asks(&function, ON_WITHOUT_A_CERTIFICATE).await, DONE);
    assert_eq!(*function.dns.records.lock(), address_of(&hub));

    hub.iroh_key = SecretKey::from_bytes(&[9; 32]);

    assert_eq!(hub.asks(&function, ON_WITHOUT_A_CERTIFICATE).await, DONE);
    assert_eq!(*function.dns.records.lock(), address_of(&hub));
    assert!(function.authority.orders.lock().is_empty());
}

#[tokio::test]
async fn a_hub_asks_until_it_has_its_certificate() {
    let function = function();
    let mut hub = Hub::new(1);

    let answer = hub.asks_until_answered(&function, on(b"request")).await;

    assert_eq!(answer, certificate("chain 0"));
    assert_eq!(proof(&function, hub.name()), Some(Value::Txt(proofs("0"))));
    let orders = function.authority.orders.lock();
    assert_eq!(orders.len(), 1);
    let own = format!("{}.hubs.example", hub.name());
    assert_eq!(orders[0].hostnames, [own.clone(), format!("*.{own}")]);
    assert_eq!(orders[0].finished_with, Some(CertificateRequest(b"request".to_vec())));
}

#[tokio::test]
async fn lets_encrypt_looks_for_the_record_only_once_every_server_has_it() {
    let function = function();
    let mut hub = Hub::new(1);
    *function.dns.spreading.lock() = true;

    for _ in 0..3 {
        assert!(matches!(hub.asks(&function, on(b"request")).await, Answer::NotYet { .. }));
        assert!(matches!(function.authority.orders.lock()[0].progress[0], Progress::NeedsRecord(_)));
    }
    *function.dns.spreading.lock() = false;

    assert_eq!(hub.asks_until_answered(&function, on(b"request")).await, certificate("chain 0"));
}

#[tokio::test]
async fn the_same_request_gets_the_same_certificate_and_another_gets_the_next() {
    let function = function();
    let mut hub = Hub::new(1);
    let first = hub.asks_until_answered(&function, on(b"request")).await;

    assert_eq!(hub.asks(&function, on(b"request")).await, first);
    assert_eq!(function.authority.orders.lock().len(), 1);

    hub.now_ms += AFTER_AN_ORDER_MS;

    assert_eq!(hub.asks_until_answered(&function, on(b"renewal")).await, certificate("chain 1"));
}

#[tokio::test]
async fn a_hub_waits_a_day_for_another_certificate_but_not_so_long_after_a_failure() {
    let function = function();
    let mut hub = Hub::new(1);
    let orders = || function.authority.orders.lock().len();
    // Each ask is a second after the last, and the first is when it orders.
    let wait = |after_ms: u64, asks: u64| Answer::NotYet { ask_again_s: after_ms / 1000 - asks };
    hub.asks(&function, on(b"first")).await;

    assert_eq!(hub.asks(&function, on(b"second")).await, wait(AFTER_AN_ORDER_MS, 1));
    assert_eq!(orders(), 1);

    hub.now_ms += AFTER_AN_ORDER_MS;
    hub.asks(&function, on(b"second")).await;
    assert_eq!(orders(), 2);
    function.authority.orders.lock()[1].progress = [Progress::Failed("no record".to_owned())].into();

    assert_eq!(hub.asks(&function, on(b"second")).await, wait(AFTER_A_FAILURE_MS, 1));
    assert_eq!(hub.asks(&function, on(b"second")).await, wait(AFTER_A_FAILURE_MS, 2));
    assert_eq!(orders(), 2);

    hub.now_ms += AFTER_A_FAILURE_MS;
    assert_eq!(hub.asks_until_answered(&function, on(b"second")).await, certificate("chain 2"));
}

#[tokio::test]
async fn turning_off_deletes_the_records_and_turning_on_again_carries_on_with_the_order() {
    let function = function();
    let (mut hub, mut other) = (Hub::new(1), Hub::new(2));
    other.asks(&function, ON_WITHOUT_A_CERTIFICATE).await;
    hub.asks(&function, on(b"request")).await;
    assert!(proof(&function, hub.name()).is_some());

    assert_eq!(hub.asks(&function, Address::Off).await, DONE);
    assert_eq!(*function.dns.records.lock(), address_of(&other));

    assert_eq!(hub.asks_until_answered(&function, on(b"request")).await, certificate("chain 0"));
    assert_eq!(proof(&function, hub.name()), Some(Value::Txt(proofs("0"))));
}

#[tokio::test]
async fn turning_off_an_address_that_was_never_on_leaves_nothing_behind() {
    let function = function();

    assert_eq!(Hub::new(1).asks(&function, Address::Off).await, DONE);

    assert!(function.table.hubs.lock().is_empty());
}

/// The alarm in `infra/certificate-function.tf` counts these lines.
#[tokio::test]
async fn a_hub_is_logged_as_new_only_the_first_time_it_asks() {
    let logs = Logs::capture();
    let function = function();
    let mut hub = Hub::new(1);

    hub.asks_until_answered(&function, on(b"request")).await;
    hub.asks(&function, Address::Off).await;
    hub.asks(&function, ON_WITHOUT_A_CERTIFICATE).await;

    assert_eq!(logs.text().matches("certificate_function.new_hub").count(), 1);
}
