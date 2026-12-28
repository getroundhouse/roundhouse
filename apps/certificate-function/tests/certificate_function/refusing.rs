use certificate_function::{AuthorityError, NEW_HUBS_A_DAY};
use public_address::{Address, Answer, Refusal};

use crate::stand_ins::{HOME, Hub, NOW, ON_WITHOUT_A_CERTIFICATE, function, on};

const DONE: Answer = Answer::Done { certificate: None };

fn refused(why: Refusal) -> Answer {
    Answer::Refused { why }
}

#[tokio::test]
async fn a_request_the_hub_didnt_sign_changes_nothing() {
    let function = function();
    let hub = Hub::new(1);
    let mut forged = serde_json::to_value(hub.signed(ON_WITHOUT_A_CERTIFICATE)).unwrap();
    forged["name_signature"] = serde_json::to_value(Hub::new(2).signed(Address::Off)).unwrap()["name_signature"].take();

    let answer = function.answer(&serde_json::from_value(forged).unwrap(), hub.from, NOW).await.unwrap();

    assert_eq!(answer, refused(Refusal::NotSigned));
    assert!(function.table.hubs.lock().is_empty() && function.dns.records.lock().is_empty());
}

#[tokio::test]
async fn a_request_is_taken_once_and_none_from_before_it() {
    let function = function();
    let mut hub = Hub::new(1);
    let earlier = hub.signed(ON_WITHOUT_A_CERTIFICATE);
    assert_eq!(hub.asks(&function, Address::On { certificate_request: None }).await, DONE);
    hub.now_ms += 1;
    let off = hub.signed(Address::Off);

    for (request, answer) in [(&off, DONE), (&off, refused(Refusal::Replayed)), (&earlier, refused(Refusal::Replayed))]
    {
        assert_eq!(function.answer(request, hub.from, hub.now_ms).await.unwrap(), answer);
        assert!(function.dns.records.lock().is_empty());
    }
}

#[tokio::test]
async fn a_blocked_hub_can_only_turn_its_address_off() {
    let function = function();
    let mut hub = Hub::new(1);
    hub.asks(&function, ON_WITHOUT_A_CERTIFICATE).await;
    function.table.change(hub.name(), |known| known.blocked = true);

    assert_eq!(hub.asks(&function, on(b"request")).await, refused(Refusal::Blocked));
    assert_eq!(hub.asks(&function, Address::Off).await, DONE);
    assert!(function.dns.records.lock().is_empty());
}

#[tokio::test]
async fn a_network_can_only_bring_a_few_new_hubs_a_day() {
    let function = function();
    let mut hubs: Vec<Hub> = (0..=u8::try_from(NEW_HUBS_A_DAY).unwrap()).map(Hub::new).collect();
    let mut one_too_many = hubs.pop().unwrap();
    for hub in &mut hubs {
        assert_eq!(hub.asks(&function, ON_WITHOUT_A_CERTIFICATE).await, DONE);
    }

    assert_eq!(one_too_many.asks(&function, ON_WITHOUT_A_CERTIFICATE).await, refused(Refusal::TooManyNewHubs));
    assert!(!function.table.hubs.lock().contains_key(&one_too_many.name()));
    assert_eq!(hubs[0].asks(&function, ON_WITHOUT_A_CERTIFICATE).await, DONE, "a hub it knows");

    one_too_many.from = "192.0.2.2".parse().unwrap();
    assert_eq!(one_too_many.asks(&function, ON_WITHOUT_A_CERTIFICATE).await, DONE, "another network");

    let mut tomorrow = Hub::new(100);
    tomorrow.now_ms += 24 * 60 * 60 * 1000;
    assert_eq!(tomorrow.from, HOME.parse::<std::net::IpAddr>().unwrap());
    assert_eq!(tomorrow.asks(&function, ON_WITHOUT_A_CERTIFICATE).await, DONE, "another day");
}

#[tokio::test]
async fn a_hub_hears_why_lets_encrypt_refused() {
    let function = function();
    let mut hub = Hub::new(1);

    *function.authority.refuses.lock() = Some(AuthorityError::Limited("50 this week".to_owned()));
    assert_eq!(hub.asks(&function, on(b"request")).await, refused(Refusal::NoMoreCertificates));

    // The next order goes through, and what's refused is the certificate request that finishes it.
    hub.asks(&function, on(b"request")).await;
    *function.authority.refuses.lock() = Some(AuthorityError::BadRequest("another name".to_owned()));
    let answer = hub.asks_until_answered(&function, on(b"request")).await;
    assert_eq!(answer, refused(Refusal::CertificateRequest));
}
