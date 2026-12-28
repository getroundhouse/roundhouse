use std::convert::Infallible;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use connection_iroh::RelayMode;
use protocol::client::roundhouse_link::{NoCertificate, PublicAddressStanding, TurningOnStep};
use public_address::Refusal;
use tokio::sync::{Mutex, oneshot, watch};
use tokio::task::{JoinError, JoinHandle, spawn_blocking};
use tokio::time::{Instant, sleep_until};
use tracing::{info, warn};

use crate::DOMAIN;
use crate::address::PublicAddress;
use crate::certificate::BadCertificate;
use crate::check::Check;
use crate::entrance::{Entrance, Limits, Unopened};
use crate::oidc::{Issuer, NotIssued};
use crate::own_names::OwnNames;
use crate::registration::{Failed, Registration, Shown};

const CERTIFICATE_FUNCTION: &str = "https://link.getroundhouse.dev/v1/address";

/// Soon enough for a person who's watching it turn on, and then rare enough for a hub that's offline for days.
const FIRST_PAUSE: Duration = Duration::from_mins(1);
const LONGEST_PAUSE: Duration = Duration::from_hours(1);

#[derive(thiserror::Error, Debug)]
enum Stuck {
    #[error(transparent)]
    Registration(#[from] Failed),
    #[error(transparent)]
    Certificate(#[from] BadCertificate),
    #[error(transparent)]
    Entrance(#[from] Unopened),
    #[error("showing what checks the hub's tokens: {0}")]
    Issuer(#[from] NotIssued),
    #[error("asking the certificate function: {0}")]
    Asking(#[from] JoinError),
    #[error("the hub's request to its address didn't get through: {0}")]
    Unreachable(String),
}

impl Stuck {
    fn no_certificate(&self) -> NoCertificate {
        let Self::Registration(failed) = self else { return NoCertificate::Unknown };
        match failed {
            Failed::Unanswered(_) | Failed::Answered { .. } => NoCertificate::NoAnswer,
            Failed::Refused(Refusal::Clock) => NoCertificate::Clock,
            Failed::Refused(Refusal::TooManyNewHubs) => NoCertificate::TooManyNewHubs,
            Failed::Refused(Refusal::NoMoreCertificates) => NoCertificate::NoMoreCertificates,
            Failed::Refused(
                Refusal::Unreadable
                | Refusal::NotSigned
                | Refusal::Replayed
                | Refusal::Blocked
                | Refusal::CertificateRequest
                | Refusal::Unknown,
            )
            | Failed::Kept(_)
            | Failed::NameKey(_)
            | Failed::Order(_)
            | Failed::Signing(_)
            | Failed::Unfit
            | Failed::Certificate(_) => NoCertificate::Unknown,
        }
    }
}

/// Turns the hub's public address on and off as its setting says, and keeps it working while it's on. Dropping this
/// stops it too, without waiting.
pub struct PublicEntrance {
    stop: oneshot::Sender<()>,
    keeping: JoinHandle<()>,
}

impl PublicEntrance {
    /// Keeps the address's keys and certificate in `data_dir`. A hub whose address has never been on contacts nothing.
    /// `issuer`'s public files are under it.
    pub fn start(data_dir: &Path, address: Arc<PublicAddress>, issuer: Arc<Issuer>) -> Self {
        let (function, domain) = (CERTIFICATE_FUNCTION.to_owned(), DOMAIN.to_owned());
        let registration = Registration::new(data_dir, function, domain, Box::new(now_ms));
        Self::keeping(Arc::new(registration), address, issuer, Check::over_the_internet())
    }

    pub(crate) fn keeping(
        registration: Arc<Registration>,
        address: Arc<PublicAddress>,
        issuer: Arc<Issuer>,
        check: Check,
    ) -> Self {
        let (stop, stopped) = oneshot::channel();
        let on = address.setting();
        let asking = Arc::default();
        let in_dns = Some(Instant::now());
        let keeper = Keeper { registration, asking, address, issuer, on, check, in_dns, hostname: None, open: None };
        Self { stop, keeping: tokio::spawn(keeper.run(stopped)) }
    }

    /// Closes it as the hub stops. The address stays on, for the next hub, which has the files to itself once this
    /// returns.
    pub async fn close(self) {
        drop(self.stop);
        if let Err(error) = self.keeping.await {
            warn!(name: "public_address.unclosed", %error, "Couldn't close the hub's public address as the hub stopped");
        }
    }
}

struct Keeper {
    registration: Arc<Registration>,
    /// Has each request wait for the one before, even one whose round has ended.
    asking: Arc<Mutex<()>>,
    address: Arc<PublicAddress>,
    issuer: Arc<Issuer>,
    on: watch::Receiver<bool>,
    check: Check,
    /// When the address can be looked up. `None` while it has no DNS records.
    in_dns: Option<Instant>,
    /// Known once the hub has a certificate.
    hostname: Option<String>,
    open: Option<Entrance>,
}

/// How a try at having the address as it's set went.
struct Round {
    /// How long the function said to wait. `None` when it didn't, or there's nothing to ask it for.
    ask_again: Option<Duration>,
    stuck: Option<Stuck>,
}

impl Keeper {
    async fn run(mut self, stopped: oneshot::Receiver<()>) {
        tokio::select! {
            never = self.keep() => match never {},
            _ = stopped => {}
        }
        self.close().await;
        // A request can still be waiting for its answer, on a thread that nothing can stop.
        let registration = self.registration;
        if let Err(error) = spawn_blocking(move || registration.close()).await {
            warn!(name: "public_address.unclosed", %error, "Couldn't close the hub's public address as the hub stopped");
        }
    }

    /// Has the address as the setting says.
    async fn keep(&mut self) -> Infallible {
        let mut pause = FIRST_PAUSE;
        loop {
            let on = *self.on.borrow_and_update();
            let mut setting = self.on.clone();
            self.address.say_trying(true);
            let Round { ask_again, stuck } = match self.address.relays().filter(|_| on) {
                Some(relays) => tokio::select! {
                    round = self.turn_on(&relays) => round,
                    // Whatever the hub is waiting for, it closes the address now.
                    _ = setting.changed() => continue,
                },
                None => self.turn_off().await,
            };
            self.address.say_trying(false);
            if let Some(error) = &stuck {
                warn!(name: "public_address.stuck", on, %error, "Couldn't have the hub's public address as it's set");
            }
            let ask_again = if stuck.is_none() {
                pause = FIRST_PAUSE;
                ask_again
            } else if ask_again.is_some_and(|soon| soon < pause) {
                // An unfinished order goes on, since the address may need its certificate to work.
                ask_again
            } else {
                let ask_again = pause;
                pause = (pause * 2).min(LONGEST_PAUSE);
                Some(ask_again)
            };
            let sooner = async {
                tokio::select! {
                    () = self.address.asked_again() => {}
                    _ = self.on.changed() => {}
                }
            };
            match ask_again {
                // Whichever comes first, it's time for another round.
                Some(ask_again) => _ = tokio::time::timeout(ask_again, sooner).await,
                None => sooner.await,
            }
        }
    }

    /// Can stop at any point, as the setting changes.
    async fn turn_on(&mut self, relays: &RelayMode) -> Round {
        if self.address.status().standing == PublicAddressStanding::Off {
            self.address.say(PublicAddressStanding::TurningOn);
        }
        // First with the certificate it has, so a hub that starts while the function is down still answers.
        let _shown_again_below = self.show(relays).await;
        self.address.say_step(match (&self.hostname, self.in_dns) {
            (None, _) => TurningOnStep::Certificate,
            (Some(_), None) => TurningOnStep::Dns,
            (Some(_), Some(_)) => TurningOnStep::Check,
        });
        let registered = self.registered(Registration::turn_on).await;
        if registered.is_ok() {
            self.in_dns.get_or_insert_with(|| Instant::now() + self.check.in_dns_within);
        }
        let shown = self.show(relays).await;
        let through = self.gets_through().await;
        self.address.say(self.standing(&registered, through.as_ref()));
        let unanswered = through.and_then(Result::err).map(Stuck::Unreachable);
        match registered {
            Ok(ask_again) => Round { ask_again: Some(ask_again), stuck: shown.err().or(unanswered) },
            Err(error) => Round { ask_again: None, stuck: Some(error) },
        }
    }

    /// `None` when there's nothing to get through to yet.
    #[expect(clippy::disallowed_methods, reason = "the time new DNS records take")]
    async fn gets_through(&self) -> Option<Result<(), String>> {
        let (Some(_), Some(hostname), Some(in_dns)) = (&self.open, &self.hostname, self.in_dns) else { return None };
        sleep_until(in_dns).await;
        self.address.say_step(TurningOnStep::Check);
        Some(self.check.gets_through(hostname).await)
    }

    fn standing(
        &self,
        registered: &Result<Duration, Stuck>,
        through: Option<&Result<(), String>>,
    ) -> PublicAddressStanding {
        match (registered, self.hostname.clone()) {
            (Err(Stuck::Registration(Failed::Refused(Refusal::Blocked))), _) => PublicAddressStanding::Blocked,
            // The hub's daily request can fail while the address works.
            (_, Some(hostname)) if through.is_some_and(Result::is_ok) => PublicAddressStanding::On { hostname },
            (_, Some(hostname)) => PublicAddressStanding::Unreachable { hostname },
            (Ok(_), None) => PublicAddressStanding::TurningOn,
            (Err(stuck), None) => PublicAddressStanding::NoCertificate { why: stuck.no_certificate() },
        }
    }

    async fn turn_off(&mut self) -> Round {
        self.close().await;
        self.address.say(PublicAddressStanding::Off);
        match self.registered(Registration::turn_off).await {
            Ok(ask_again) => {
                self.in_dns = None;
                Round { ask_again, stuck: None }
            }
            Err(error) => Round { ask_again: None, stuck: Some(error) },
        }
    }

    /// Opens the entrance once there's a certificate, and has it show the newest.
    async fn show(&mut self, relays: &RelayMode) -> Result<(), Stuck> {
        let Some(Shown { hub, key, certificate }) = self.registered(Registration::shown).await? else {
            return Ok(());
        };
        self.hostname = Some(hub.hostname(self.registration.domain()));
        let certificate = certificate.certified()?;
        if let Some(open) = &self.open {
            open.names().show(certificate);
            return Ok(());
        }
        let issuer = self.issuer.clone();
        let oidc = spawn_blocking(move || issuer.files(hub)).await??;
        let names = OwnNames::new(hub, self.registration.domain().to_owned(), certificate);
        self.open = Some(Entrance::open(key, relays.clone(), names, oidc, Limits::DEFAULT).await?);
        info!(name: "public_address.open", %hub, "The hub answers at its public address");
        Ok(())
    }

    async fn close(&mut self) {
        if let Some(open) = self.open.take() {
            open.close().await;
        }
    }

    async fn registered<T: Send + 'static>(
        &self,
        ask: impl FnOnce(&Registration) -> Result<T, Failed> + Send + 'static,
    ) -> Result<T, Stuck> {
        let registration = self.registration.clone();
        let turn = self.asking.clone().lock_owned().await;
        let asked = spawn_blocking(move || {
            let answered = ask(&registration);
            drop(turn);
            answered
        });
        Ok(asked.await??)
    }
}

fn now_ms() -> i64 {
    let since_1970 = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
    i64::try_from(since_1970.as_millis()).unwrap_or(i64::MAX)
}
