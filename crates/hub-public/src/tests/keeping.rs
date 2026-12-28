use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use connection_iroh::{EndpointId, RelayMode};
use fetching::serving::NOWHERE;
use protocol::client::roundhouse_link::PublicAddressStanding;
use public_address::Address;
use rustls::version::TLS13;

use super::clock::Clock;
use super::function::{Function, LIFE, Says};
use super::gateway::{Gateway, get};
use crate::check::Check;
use crate::registration::Registration;
use crate::{Issuer, PublicAddress, PublicEntrance};

fn registration(dir: &Path, function: &str, clock: &Clock) -> Arc<Registration> {
    Arc::new(Registration::new(dir, function.to_owned(), "hubs.example".to_owned(), clock.reader()))
}

fn issuer(dir: &Path) -> Arc<Issuer> {
    Arc::new(Issuer::on_domain(dir, "hubs.example".to_owned()))
}

fn set_on(relays: Option<RelayMode>) -> Arc<PublicAddress> {
    let address = Arc::new(PublicAddress::new(relays));
    address.turn(true);
    address
}

/// The hub's request to its address gets through.
fn reached() -> Check {
    Check::once(|_| Ok(()))
}

/// Dials until the hub refuses.
async fn wait_until_closed(gateway: &Gateway, hub: EndpointId) {
    waiting::task::wait_ok_async(async || match gateway.dial(hub).await {
        Ok(_) => Err("the hub still answers"),
        Err(_) => Ok(()),
    })
    .await;
}

#[tokio::test]
async fn an_address_answers_from_when_its_turned_on_until_its_turned_off() {
    let gateway = Gateway::start().await;
    let dir = tempfile::tempdir().unwrap();
    let until_renewal = i64::try_from((LIFE / 3 * 2).as_millis()).unwrap();
    let clock = Clock::at(Clock::now().now_ms() - until_renewal);
    let function = Function::start(Says::Done, clock.clone());
    let address = Arc::new(PublicAddress::new(Some(gateway.relay.mode())));
    let registration = registration(dir.path(), &function.url, &clock);
    let hub = PublicEntrance::keeping(registration, address.clone(), issuer(dir.path()), reached());

    address.turn(true);
    waiting::task::wait("the hub to ask", || !function.asked().is_empty()).await;
    let asked = function.asked().remove(0);
    let hostname = format!("oidc.{}.hubs.example", asked.name_key.hub());
    let connection = gateway.reach(asked.iroh_key).await;
    let (first, answer) = get(&connection, &hostname, &function.root, &TLS13).await.unwrap();
    assert!(answer.starts_with("HTTP/1.1 404 "), "{answer}");
    let own = format!("{}.hubs.example", asked.name_key.hub());
    let connection = gateway.reach(asked.iroh_key).await;
    let (_, answer) = get(&connection, &own, &function.root, &TLS13).await.unwrap();
    assert!(answer.starts_with("HTTP/1.1 200 "), "the certificate is for the hub's own name too: {answer}");

    clock.set(clock.now_ms() + until_renewal);
    address.try_now();
    waiting::task::wait_ok_async(async || {
        let connection = gateway.reach(asked.iroh_key).await;
        let (shown, _) = get(&connection, &hostname, &function.root, &TLS13).await.map_err(|e| e.to_string())?;
        if shown == first { Err("the hub shows its first certificate".to_owned()) } else { Ok(()) }
    })
    .await;

    address.turn(false);
    waiting::task::wait("the hub to ask to turn off", || function.addresses().contains(&Address::Off)).await;
    assert!(gateway.dial(asked.iroh_key).await.is_err(), "the hub still answers");
    waiting::task::for_signal("the hub to stop", hub.close()).await;
}

#[tokio::test]
async fn an_address_turned_off_stops_answering_while_the_hub_still_waits_for_the_function() {
    let gateway = Gateway::start().await;
    let dir = tempfile::tempdir().unwrap();
    let clock = Clock::now();
    let function = Function::start(Says::Done, clock.clone());
    let address = set_on(Some(gateway.relay.mode()));
    let registration = registration(dir.path(), &function.url, &clock);
    let hub = PublicEntrance::keeping(registration, address.clone(), issuer(dir.path()), reached());
    waiting::task::wait("the hub to ask", || !function.asked().is_empty()).await;
    let iroh_key = function.asked()[0].iroh_key;
    gateway.reach(iroh_key).await;
    function.now_says(Says::Holds);
    address.try_now();
    waiting::task::wait("the hub to ask again", || function.asked().len() == 2).await;

    address.turn(false);

    wait_until_closed(&gateway, iroh_key).await;
    let standing = || address.status().standing;
    waiting::task::wait("the hub to say it's off", || standing() == PublicAddressStanding::Off).await;
    address.turn(true);
    assert!(gateway.dial(iroh_key).await.is_err(), "it's on again before the hub has the function's answer");
    assert_eq!(standing(), PublicAddressStanding::Off);
    assert!(!function.addresses().contains(&Address::Off), "the hub asked without waiting for an answer");

    function.now_says(Says::Done);
    waiting::task::wait("the hub to ask to turn off", || function.addresses().contains(&Address::Off)).await;
    waiting::task::wait("the address to be on again", || matches!(standing(), PublicAddressStanding::On { .. })).await;
    gateway.reach(iroh_key).await;
    waiting::task::for_signal("the hub to stop", hub.close()).await;
}

#[tokio::test]
async fn a_hub_that_stops_doesnt_wait_for_the_function_and_leaves_its_file_to_the_next_hub() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Clock::now();
    let function = Function::start(Says::Holds, clock.clone());
    let registration = registration(dir.path(), &function.url, &clock);
    let hub =
        PublicEntrance::keeping(registration.clone(), set_on(Some(RelayMode::Disabled)), issuer(dir.path()), reached());
    waiting::task::wait("the hub to ask", || !function.asked().is_empty()).await;

    waiting::task::for_signal("the hub to stop", hub.close()).await;

    let left = || std::fs::read(dir.path().join("public-address.json")).unwrap();
    let as_it_stopped = left();
    function.now_says(Says::Done);
    waiting::task::wait("the request to end", || Arc::strong_count(&registration) == 1).await;
    assert_eq!(left(), as_it_stopped);
}

#[tokio::test]
async fn a_hub_that_starts_while_the_function_is_down_still_answers() {
    let gateway = Gateway::start().await;
    let dir = tempfile::tempdir().unwrap();
    let clock = Clock::now();
    let function = Function::start(Says::Done, clock.clone());
    let start = |function: &str| {
        let registration = registration(dir.path(), function, &clock);
        PublicEntrance::keeping(registration, set_on(Some(gateway.relay.mode())), issuer(dir.path()), reached())
    };
    let earlier = start(&function.url);
    waiting::task::wait("the hub to ask", || !function.asked().is_empty()).await;
    let asked = function.asked().remove(0);
    gateway.reach(asked.iroh_key).await;
    earlier.close().await;
    assert!(gateway.dial(asked.iroh_key).await.is_err(), "a hub that's stopped still answers");

    let hub = start(NOWHERE);
    let connection = gateway.reach(asked.iroh_key).await;
    let hostname = format!("oidc.{}.hubs.example", asked.name_key.hub());

    assert!(get(&connection, &hostname, &function.root, &TLS13).await.is_ok());
    hub.close().await;
}

#[tokio::test]
async fn a_hub_the_gateway_cant_reach_turns_its_address_off() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Clock::now();
    let function = Function::start(Says::Done, clock.clone());
    let registration = registration(dir.path(), &function.url, &clock);
    registration.turn_on().unwrap();

    let hub = PublicEntrance::keeping(registration, set_on(None), issuer(dir.path()), reached());

    waiting::task::wait("the hub to ask", || function.asked().len() == 2).await;
    assert_eq!(function.addresses()[1], Address::Off);
    hub.close().await;
}

#[tokio::test(start_paused = true)]
async fn a_hub_asks_again_when_its_told_to_and_ever_less_often_while_that_fails() {
    for (says, over, times) in [
        (Says::NotYet(300), Duration::from_mins(59), 12),
        // After 1, 2, 4, 8, 16 and 32 minutes, then each hour.
        (Says::Fails, Duration::from_hours(4), 9),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let clock = Clock::now();
        let function = Function::start(says, clock.clone());
        let registration = registration(dir.path(), &function.url, &clock);
        let hub =
            PublicEntrance::keeping(registration, set_on(Some(RelayMode::Disabled)), issuer(dir.path()), reached());

        #[expect(clippy::disallowed_methods, reason = "moves the paused clock past every time the hub asks")]
        tokio::time::sleep(over).await;

        assert_eq!(function.asked().len(), times);
        hub.close().await;
    }
}

#[tokio::test(start_paused = true)]
async fn an_address_that_doesnt_answer_still_gets_its_new_certificate_as_soon_as_it_can() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Clock::now();
    let function = Function::start(Says::Done, clock.clone());
    let registration = registration(dir.path(), &function.url, &clock);
    registration.turn_on().unwrap();
    function.now_says(Says::NotYet(3));
    let unanswered = Check::once(|_| Err("its certificate has expired".to_owned()));
    let hub = PublicEntrance::keeping(registration, set_on(Some(RelayMode::Disabled)), issuer(dir.path()), unanswered);

    #[expect(clippy::disallowed_methods, reason = "moves the paused clock past every time the hub asks")]
    tokio::time::sleep(Duration::from_secs(31)).await;

    assert!(function.asked().len() > 10, "the hub waited longer than the function said to");
    hub.close().await;
}
