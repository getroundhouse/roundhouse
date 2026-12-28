use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use connection_iroh::RelayMode;
use tokio::sync::{oneshot, watch};
use tokio::task::{JoinError, JoinHandle, spawn_blocking};
use tracing::{info, warn};

use crate::certificate::BadCertificate;
use crate::entrance::{Entrance, Limits, Unopened};
use crate::own_names::OwnNames;
use crate::registration::{Failed, Registration, Shown};

const DOMAIN: &str = "roundhouse.systems";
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
    #[error("asking the certificate function: {0}")]
    Asking(#[from] JoinError),
}

/// Turns the hub's public address on and off as its setting says, and keeps it working while it's on. Dropping this
/// stops it too, without waiting.
pub struct PublicEntrance {
    stop: oneshot::Sender<()>,
    keeping: JoinHandle<()>,
}

impl PublicEntrance {
    /// Keeps the address's keys and certificate in `data_dir`. A hub whose address has never been on contacts nothing.
    ///
    /// `relays` are Roundhouse's, since the gateway reaches hubs only through those. On a hub with others it's `None`,
    /// and the address is off whatever `on` says.
    pub fn start(data_dir: &Path, relays: Option<RelayMode>, on: watch::Receiver<bool>) -> Self {
        let (function, domain) = (CERTIFICATE_FUNCTION.to_owned(), DOMAIN.to_owned());
        let registration = Registration::new(data_dir, function, domain, Box::new(now_ms));
        Self::keeping(Arc::new(registration), relays, on)
    }

    pub(crate) fn keeping(
        registration: Arc<Registration>,
        relays: Option<RelayMode>,
        on: watch::Receiver<bool>,
    ) -> Self {
        let (stop, stopped) = oneshot::channel();
        let keeper = Keeper { registration, relays, on, open: None };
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
    relays: Option<RelayMode>,
    on: watch::Receiver<bool>,
    open: Option<Entrance>,
}

impl Keeper {
    async fn run(mut self, stopped: oneshot::Receiver<()>) {
        tokio::select! {
            () = self.keep() => {}
            _ = stopped => {}
        }
        self.close().await;
        // A request can still be waiting for its answer, on a thread that nothing can stop.
        let registration = self.registration;
        if let Err(error) = spawn_blocking(move || registration.close()).await {
            warn!(name: "public_address.unclosed", %error, "Couldn't close the hub's public address as the hub stopped");
        }
    }

    /// Has the address as the setting says, until the setting's sender goes.
    async fn keep(&mut self) {
        let mut pause = FIRST_PAUSE;
        loop {
            let on = *self.on.borrow_and_update();
            let done = match self.relays.clone().filter(|_| on) {
                Some(relays) => self.turn_on(&relays).await.map(Some),
                None => self.turn_off().await,
            };
            let ask_again = match done {
                Ok(ask_again) => {
                    pause = FIRST_PAUSE;
                    ask_again
                }
                Err(error) => {
                    warn!(name: "public_address.stuck", on, %error, "Couldn't have the hub's public address as it's set");
                    let ask_again = pause;
                    pause = (pause * 2).min(LONGEST_PAUSE);
                    Some(ask_again)
                }
            };
            let changed = match ask_again {
                Some(ask_again) => tokio::time::timeout(ask_again, self.on.changed()).await.unwrap_or(Ok(())),
                None => self.on.changed().await,
            };
            if changed.is_err() {
                return;
            }
        }
    }

    async fn turn_on(&mut self, relays: &RelayMode) -> Result<Duration, Stuck> {
        // First with the certificate it has, so a hub that starts while the function is down still answers.
        self.show(relays).await?;
        let registration = self.registration.clone();
        let mut asking = spawn_blocking(move || registration.turn_on());
        let mut setting = self.on.clone();
        let answered = tokio::select! {
            answered = &mut asking => answered,
            true = async { setting.wait_for(|on| !on).await.is_ok() } => {
                self.close().await;
                // The hub waits for each answer before it asks for anything else.
                asking.await
            }
        };
        let ask_again = answered??;
        if *self.on.borrow() {
            self.show(relays).await?;
        }
        Ok(ask_again)
    }

    async fn turn_off(&mut self) -> Result<Option<Duration>, Stuck> {
        self.close().await;
        self.registered(Registration::turn_off).await
    }

    /// Opens the entrance once there's a certificate, and has it show the newest.
    async fn show(&mut self, relays: &RelayMode) -> Result<(), Stuck> {
        let Some(Shown { hub, key, certificate }) = self.registered(Registration::shown).await? else {
            return Ok(());
        };
        let certificate = certificate.certified()?;
        if let Some(open) = &self.open {
            open.names().show(certificate);
            return Ok(());
        }
        let names = OwnNames::new(hub, self.registration.domain().to_owned(), certificate);
        self.open = Some(Entrance::open(key, relays.clone(), names, Limits::DEFAULT).await?);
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
        Ok(spawn_blocking(move || ask(&registration)).await??)
    }
}

fn now_ms() -> i64 {
    let since_1970 = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
    i64::try_from(since_1970.as_millis()).unwrap_or(i64::MAX)
}
