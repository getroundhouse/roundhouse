use std::time::Duration;

use protocol::client::roundhouse_link::{NoCertificate, PublicAddressStanding};
use tokio::time::{Instant, timeout_at};

use super::super::Hub;
use super::configuring::revision_of;

/// Its first certificate takes about a minute.
const TURNS_ON_WITHIN: Duration = Duration::from_mins(3);

pub(super) const UNAVAILABLE: &str =
    "This hub uses its own relays. Only hubs on Roundhouse's can have a public address.";

/// The hub's settings that an agent can read, and ask to change.
#[derive(serde::Serialize)]
pub(super) struct HubRead {
    name: String,
    public_address: AddressRead,
}

#[derive(serde::Serialize)]
struct AddressRead {
    revision: String,
    state: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    address: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    problem: Option<&'static str>,
}

/// Every state in [`AddressRead`].
pub(super) const STATES: [&str; 7] =
    ["unavailable", "off", "turning_on", "on", "unreachable", "no_certificate", "blocked"];

impl Hub {
    pub(super) async fn settings_for_agent(&self) -> HubRead {
        let revision = revision_of(&*self.public_address.setting().borrow());
        let public_address = if self.public_address.can_be_on() {
            AddressRead::of(&self.public_address.status().standing, revision)
        } else {
            AddressRead { revision, state: "unavailable", address: None, problem: Some(UNAVAILABLE) }
        };
        HubRead { name: self.machine_name.read().await, public_address }
    }

    /// Waits until the address works or something stops it, or it's turned off again.
    pub(super) async fn address_settles(&self, answer_by: Instant) {
        let until = answer_by.min(Instant::now() + TURNS_ON_WITHIN);
        let (mut standing, mut setting) = (self.public_address.changes(), self.public_address.setting());
        let settles = async {
            while *setting.borrow_and_update()
                && matches!(
                    self.public_address.status().standing,
                    PublicAddressStanding::Off | PublicAddressStanding::TurningOn
                )
            {
                tokio::select! {
                    changed = standing.changed() => if changed.is_err() { return },
                    changed = setting.changed() => if changed.is_err() { return },
                }
            }
        };
        let _still_turning_on = timeout_at(until, settles).await;
    }
}

impl AddressRead {
    fn of(standing: &PublicAddressStanding, revision: String) -> Self {
        let (state, problem) = match standing {
            PublicAddressStanding::Off | PublicAddressStanding::Unknown => ("off", None),
            PublicAddressStanding::TurningOn => ("turning_on", None),
            PublicAddressStanding::On { .. } => ("on", None),
            PublicAddressStanding::Unreachable { .. } => {
                ("unreachable", Some("The hub's own request to its address isn't getting through. It keeps trying."))
            }
            PublicAddressStanding::NoCertificate { why } => ("no_certificate", Some(no_certificate(*why))),
            PublicAddressStanding::Blocked => ("blocked", Some("Roundhouse blocked this hub.")),
        };
        Self { revision, state, address: standing.hostname().map(str::to_owned), problem }
    }
}

fn no_certificate(why: NoCertificate) -> &'static str {
    match why {
        NoCertificate::NoAnswer => "Roundhouse's certificate service is unavailable. The hub keeps trying.",
        NoCertificate::Clock => "The clock on the hub's computer is wrong.",
        NoCertificate::TooManyNewHubs => "Too many new hubs on this network have asked today. The hub keeps trying.",
        NoCertificate::NoMoreCertificates => "Let's Encrypt isn't giving out more for now. The hub keeps trying.",
        NoCertificate::Unknown => "The hub couldn't get a certificate. Its log says why. It keeps trying.",
    }
}
