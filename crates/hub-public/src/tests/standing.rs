use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use connection_iroh::TestRelay;
use parking_lot::Mutex;
use protocol::client::roundhouse_link::{NoCertificate, PublicAddressStanding as Standing, TurningOnStep};
use public_address::{Address, Refusal};
use tempfile::TempDir;

use super::clock::Clock;
use super::function::{Function, Says};
use crate::check::Check;
use crate::registration::Registration;
use crate::{Issuer, PublicAddress, PublicEntrance};

/// A hub whose address is set to be on.
struct Hub {
    address: Arc<PublicAddress>,
    function: Function,
    /// Whether the hub's requests to its address get through.
    through: Arc<AtomicBool>,
    checked: Arc<Mutex<Vec<String>>>,
    entrance: PublicEntrance,
    _relay: TestRelay,
    _dir: TempDir,
}

impl Hub {
    async fn start(says: Says, through: bool) -> Self {
        let (through, checked) = (Arc::new(AtomicBool::new(through)), Arc::<Mutex<Vec<String>>>::default());
        let (gets_through, asked) = (through.clone(), checked.clone());
        let check = Check::once(move |hostname| {
            asked.lock().push(hostname.to_owned());
            if gets_through.load(Ordering::Relaxed) { Ok(()) } else { Err("nothing answered".to_owned()) }
        });
        Self { through, checked, ..Self::checked_by(says, check).await }
    }

    async fn checked_by(says: Says, check: Check) -> Self {
        let relay = TestRelay::start().await.unwrap();
        let dir = tempfile::tempdir().unwrap();
        let clock = Clock::now();
        let function = Function::start(says, clock.clone());
        let registration =
            Registration::new(dir.path(), function.url.clone(), "hubs.example".to_owned(), clock.reader());
        let issuer = Issuer::on_domain(dir.path(), "hubs.example".to_owned());
        let address = Arc::new(PublicAddress::new(Some(relay.mode())));
        address.turn(true);
        let entrance = PublicEntrance::keeping(Arc::new(registration), address.clone(), Arc::new(issuer), check);
        let (through, checked) = Default::default();
        Self { address, function, through, checked, entrance, _relay: relay, _dir: dir }
    }

    /// Once the hub has asked the function `times` times, and done what follows from the last answer.
    async fn after(&self, times: usize) -> Standing {
        waiting::task::wait("the hub to finish trying", || {
            self.function.asked().len() == times && !self.address.status().trying
        })
        .await;
        self.address.status().standing
    }

    fn hostname(&self) -> String {
        self.function.asked()[0].name_key.hub().hostname("hubs.example")
    }
}

#[tokio::test]
async fn the_hub_says_whether_its_address_works_and_why_not() {
    let without = |why| Standing::NoCertificate { why };
    for (says, expected) in [
        (Says::NotYet(300), Standing::TurningOn),
        (Says::Fails, without(NoCertificate::NoAnswer)),
        (Says::Refuses(Refusal::Clock), without(NoCertificate::Clock)),
        (Says::Refuses(Refusal::TooManyNewHubs), without(NoCertificate::TooManyNewHubs)),
        (Says::Refuses(Refusal::NoMoreCertificates), without(NoCertificate::NoMoreCertificates)),
        (Says::Refuses(Refusal::Unknown), without(NoCertificate::Unknown)),
        (Says::Refuses(Refusal::Blocked), Standing::Blocked),
    ] {
        let hub = Hub::start(says, true).await;

        assert_eq!(hub.after(1).await, expected);
        assert!(hub.checked.lock().is_empty(), "there's nothing to get through to without a certificate");
        hub.entrance.close().await;
    }
}

#[tokio::test]
async fn an_address_is_on_only_once_a_request_to_it_gets_through() {
    let hub = Hub::start(Says::Done, false).await;
    assert_eq!(hub.after(1).await, Standing::Unreachable { hostname: hub.hostname() });
    assert!(!hub.checked.lock().is_empty());

    hub.through.store(true, Ordering::Relaxed);
    hub.address.try_now();

    assert_eq!(hub.after(2).await, Standing::On { hostname: hub.hostname() });
    assert!(hub.checked.lock().iter().all(|asked| *asked == hub.hostname()));
    hub.entrance.close().await;
}

#[tokio::test]
async fn an_address_that_works_stays_on_while_the_function_is_down_but_not_once_its_blocked() {
    let hub = Hub::start(Says::Done, true).await;
    let on = hub.after(1).await;
    assert_eq!(on, Standing::On { hostname: hub.hostname() });

    for (times, says, expected) in [(2, Says::Fails, on), (3, Says::Refuses(Refusal::Blocked), Standing::Blocked)] {
        hub.function.now_says(says);
        hub.address.try_now();

        assert_eq!(hub.after(times).await, expected);
    }
    hub.entrance.close().await;
}

#[tokio::test]
async fn an_address_turned_on_again_isnt_looked_up_until_its_records_are_back() {
    let looked_up = Arc::<Mutex<Vec<Instant>>>::default();
    let noted = looked_up.clone();
    let mut check = Check::once(move |_| {
        noted.lock().push(Instant::now());
        Ok(())
    });
    check.in_dns_within = Duration::from_millis(200);
    let hub = Hub::checked_by(Says::Done, check).await;
    let on = hub.after(1).await;
    assert_eq!(on, Standing::On { hostname: hub.hostname() });
    hub.address.turn(false);
    assert_eq!(hub.after(2).await, Standing::Off);

    hub.function.now_says(Says::Fails);
    hub.address.turn(true);
    assert_eq!(hub.after(3).await, Standing::Unreachable { hostname: hub.hostname() });
    assert_eq!(looked_up.lock().len(), 1, "a resolver would remember that it's not there");

    hub.function.now_says(Says::Done);
    let asked_again = Instant::now();
    hub.address.try_now();
    assert_eq!(hub.after(4).await, on);
    assert!(looked_up.lock()[1] >= asked_again + Duration::from_millis(200));
    hub.entrance.close().await;
}

#[tokio::test]
async fn an_address_says_what_its_waiting_for_as_it_turns_on() {
    let (answer, answered) = std::sync::mpsc::channel();
    let answered = Mutex::new(answered);
    let mut check = Check::once(move |_| answered.lock().recv().map_err(|gone| gone.to_string()));
    // Long enough that the hub is still waiting when the test looks.
    check.in_dns_within = Duration::from_hours(1);
    let hub = Hub::checked_by(Says::NotYet(300), check).await;
    let waits_for = async |step| waiting::task::wait("the hub's next step", || hub.address.status().step == step).await;
    hub.after(1).await;
    assert_eq!(hub.address.status().step, Some(TurningOnStep::Certificate));

    hub.function.now_says(Says::Done);
    hub.address.try_now();
    waits_for(Some(TurningOnStep::Check)).await;
    answer.send(()).unwrap();
    assert!(matches!(hub.after(2).await, Standing::On { .. }));
    assert_eq!(hub.address.status().step, None);

    hub.address.turn(false);
    assert_eq!(hub.after(3).await, Standing::Off);
    hub.address.turn(true);
    waits_for(Some(TurningOnStep::Dns)).await;
    hub.entrance.close().await;
}

#[tokio::test]
async fn an_address_turned_off_while_the_hub_checks_it_is_off_at_once() {
    let (asked, mut is_asked) = tokio::sync::mpsc::unbounded_channel();
    let (answer, answered) = std::sync::mpsc::channel();
    let answered = Mutex::new(answered);
    let check = Check::once(move |_| {
        asked.send(()).unwrap();
        answered.lock().recv().map_err(|gone| gone.to_string())
    });
    let hub = Hub::checked_by(Says::Done, check).await;
    waiting::task::for_signal("the hub to check", is_asked.recv()).await.unwrap();
    answer.send(()).unwrap();
    hub.after(1).await;
    hub.address.try_now();
    waiting::task::for_signal("the hub to check again", is_asked.recv()).await.unwrap();

    hub.address.turn(false);

    waiting::task::wait("the address to be off", || hub.address.status().standing == Standing::Off).await;
    waiting::task::wait("the hub to ask for its records to go", || hub.function.asked().len() == 3).await;
    assert_eq!(hub.function.addresses()[2], Address::Off);
    drop(answer);
    hub.entrance.close().await;
}

#[test]
fn only_a_change_moves_the_revision_clients_follow() {
    let address = PublicAddress::new(None);
    let changes = address.changes();
    let before = address.status().through;

    address.say(Standing::Off);
    assert_eq!((address.status().through, changes.has_changed().unwrap()), (before, false));

    address.say(Standing::Blocked);
    assert!(address.status().through > before);
    assert!(changes.has_changed().unwrap());
}

#[tokio::test(start_paused = true)]
async fn the_hub_gives_its_address_a_moment_to_answer() {
    for (fails, gets_through) in [(3, true), (1000, false)] {
        let left = Mutex::new(fails);
        let check = Check::over(move |_| {
            let mut left = left.lock();
            if *left == 0 {
                return Ok(());
            }
            *left -= 1;
            Err("not yet".to_owned())
        });

        assert_eq!(check.gets_through("ada.hubs.example").await.is_ok(), gets_through);
    }
}
