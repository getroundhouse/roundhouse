use std::path::Path;
use std::time::Duration;

use public_address::{Address, CertificateRequest, Refusal};
use tempfile::TempDir;
use x509_parser::certification_request::X509CertificationRequest;
use x509_parser::prelude::FromDer as _;

use super::clock::Clock;
use super::function::{Function, LIFE, Says};
use crate::certificate::BadCertificate;
use crate::kept::KeptFailed;
use crate::registration::{Failed, Registration};

const NOW: i64 = 1_800_000_000_000;
const DAY: Duration = Duration::from_hours(24);

struct Asking {
    dir: TempDir,
    function: Function,
    clock: Clock,
}

impl Asking {
    fn new(says: Says) -> Self {
        let clock = Clock::at(NOW);
        Self { dir: tempfile::tempdir().unwrap(), function: Function::start(says, clock.clone()), clock }
    }

    /// As a hub that has just started has it.
    fn hub(&self) -> Registration {
        hub_in(self.dir.path(), &self.function, &self.clock)
    }

    /// The certificate request in the last request, which turned the address on.
    fn last_order(&self) -> Option<CertificateRequest> {
        match self.function.addresses().pop() {
            Some(Address::On { certificate_request }) => certificate_request,
            other => panic!("{other:?}"),
        }
    }
}

/// Two requests with the same key differ too, by their signatures.
fn key_in(request: &CertificateRequest) -> Vec<u8> {
    let (_, request) = X509CertificationRequest::from_der(&request.0).unwrap();
    request.certification_request_info.subject_pki.subject_public_key.data.to_vec()
}

fn hub_in(dir: &Path, function: &Function, clock: &Clock) -> Registration {
    Registration::new(dir, function.url.clone(), "hubs.example".to_owned(), clock.reader())
}

#[test]
fn a_hub_asks_with_the_same_request_until_it_has_its_certificate() {
    let asking = Asking::new(Says::Fails);

    assert!(matches!(asking.hub().turn_on(), Err(Failed::Answered { status: 500 })));
    let order = asking.last_order().unwrap();
    asking.function.now_says(Says::NotYet(5));
    assert_eq!(asking.hub().turn_on().unwrap(), Duration::from_secs(5));
    assert!(asking.hub().shown().unwrap().is_none());
    asking.function.now_says(Says::Done);
    assert_eq!(asking.hub().turn_on().unwrap(), DAY);
    assert_eq!(asking.function.addresses(), vec![Address::On { certificate_request: Some(order) }; 3]);

    let shown = asking.hub().shown().unwrap().unwrap();
    let asked = asking.function.asked();
    assert!(asked.iter().all(|asked| (asked.name_key.hub(), asked.iroh_key) == (shown.hub, shown.key.public())));
    assert_eq!(asking.hub().turn_on().unwrap(), DAY);
    assert_eq!(asking.last_order(), None);
}

#[test]
fn a_certificate_two_thirds_through_its_life_is_renewed_with_another_key() {
    let asking = Asking::new(Says::Done);
    asking.hub().turn_on().unwrap();
    let first = asking.last_order().unwrap();
    let renews_after = i64::try_from((LIFE / 3 * 2).as_millis()).unwrap();

    asking.clock.set(NOW + renews_after - 1000);
    asking.hub().turn_on().unwrap();
    assert_eq!(asking.last_order(), None);

    asking.clock.set(NOW + renews_after);
    asking.function.now_says(Says::NotYet(5));
    asking.hub().turn_on().unwrap();
    let renewal = asking.last_order().unwrap();
    assert_ne!(key_in(&renewal), key_in(&first));
    let shown = asking.hub().shown().unwrap().unwrap().certificate;
    assert!(shown.certified().is_ok(), "the hub shows the one it has until it's renewed");

    asking.function.now_says(Says::Done);
    asking.hub().turn_on().unwrap();
    assert_eq!(asking.last_order(), Some(renewal));
    let renewed = asking.hub().shown().unwrap().unwrap().certificate;
    assert_eq!(renewed.renew_at_ms().unwrap(), NOW + 2 * renews_after);
}

#[test]
fn an_address_that_has_never_been_on_leaves_nothing_and_asks_nothing() {
    let asking = Asking::new(Says::Done);

    asking.hub().turn_off().unwrap();

    assert_eq!(asking.function.addresses(), []);
    assert_eq!(std::fs::read_dir(asking.dir.path()).unwrap().count(), 0);
}

#[test]
fn a_hub_asks_to_turn_off_until_its_done_even_if_turning_on_failed() {
    let asking = Asking::new(Says::Fails);
    asking.hub().turn_on().unwrap_err();
    asking.hub().turn_off().unwrap_err();

    asking.function.now_says(Says::Done);
    asking.clock.set(NOW + 60_000);
    assert_eq!(asking.hub().turn_off().unwrap(), None);
    assert_eq!(asking.hub().turn_off().unwrap(), None);

    assert_eq!(asking.function.addresses()[1..], [Address::Off, Address::Off]);
}

#[test]
fn a_hub_asks_to_turn_off_again_once_an_earlier_request_cant_put_its_records_back() {
    let asking = Asking::new(Says::Done);
    asking.hub().turn_on().unwrap();

    asking.clock.set(NOW + 59_000);
    assert_eq!(asking.hub().turn_off().unwrap(), Some(Duration::from_secs(1)));
    asking.clock.set(NOW + 60_000);
    assert_eq!(asking.hub().turn_off().unwrap(), None);
    assert_eq!(asking.hub().turn_off().unwrap(), None);

    assert_eq!(asking.function.addresses()[1..], [Address::Off, Address::Off]);
}

#[test]
fn an_address_turned_on_again_has_the_same_name_and_certificate() {
    let asking = Asking::new(Says::Done);
    asking.hub().turn_on().unwrap();
    asking.hub().turn_off().unwrap();

    asking.hub().turn_on().unwrap();

    assert_eq!(asking.last_order(), None);
    let asked = asking.function.asked();
    assert!(asked.iter().all(|request| request.name_key == asked[0].name_key));
}

#[test]
fn a_file_the_hub_cant_read_is_left_alone() {
    let asking = Asking::new(Says::Done);
    let file = asking.dir.path().join("public-address.json");
    std::fs::write(&file, "{}").unwrap();

    for failed in [asking.hub().turn_on().unwrap_err(), asking.hub().turn_off().unwrap_err()] {
        assert!(matches!(failed, Failed::Kept(KeptFailed::Unreadable { .. })), "{failed}");
    }

    assert_eq!(std::fs::read_to_string(file).unwrap(), "{}");
    assert_eq!(asking.function.addresses(), []);
}

#[test]
fn a_refusal_or_another_keys_certificate_leaves_the_order_as_it_was() {
    let asking = Asking::new(Says::Refuses(Refusal::Blocked));

    assert!(matches!(asking.hub().turn_on(), Err(Failed::Refused(Refusal::Blocked))));
    let order = asking.last_order();
    asking.function.now_says(Says::AnothersCertificate);
    assert!(matches!(asking.hub().turn_on(), Err(Failed::Certificate(BadCertificate::Unusable(_)))));

    assert!(asking.hub().shown().unwrap().is_none());
    asking.hub().turn_on().unwrap_err();
    assert_eq!(asking.last_order(), order);
}
