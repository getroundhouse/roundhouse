//! What a [`TestHub`](crate::TestHub)'s hub reaches in place of the programs and the network outside its process: `gh`,
//! `ssh`, and the machine's name and relay it pairs by. A test changes each while the hub runs, through the clone
//! `TestHub` keeps.

use std::sync::Arc;

use async_trait::async_trait;
use hub::{Gh, GhRead, GhTokens, GhUnread, PairingHost, Ssh};
use parking_lot::Mutex;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{GithubToken, SshLogin};
use protocol::pairing::{PairingCode, PairingLink};

/// What one of them says, which the hub reads each time it asks.
pub(crate) struct Scripted<T>(Mutex<T>);

impl<T: Clone> Scripted<T> {
    fn new(said: T) -> Arc<Self> {
        Arc::new(Self(Mutex::new(said)))
    }

    pub(crate) fn set(&self, edit: impl FnOnce(&mut T)) {
        edit(&mut self.0.lock());
    }

    pub(crate) fn said(&self) -> T {
        self.0.lock().clone()
    }
}

/// What `gh` says of each login, an `Err` being why it couldn't be read.
#[derive(Clone, Debug)]
pub struct GhStandIn {
    pub taken_out: Result<GhRead, String>,
    pub as_agents: Result<GhRead, String>,
    pub renewed: Option<GithubToken>,
}

pub const PAIRING_CODE: &str = "9f3k7m2p4q8w1x6z";

/// What a hub that a device can pair with gives it.
pub(crate) fn pairing_link() -> PairingLink {
    PairingLink {
        hub_name: "Ada’s MacBook Pro".to_string(),
        hub_key: "ab".repeat(32),
        relay: Some("https://usw1.relay.getroundhouse.dev/".to_string()),
        direct: Vec::new(),
        code: PairingCode::from(PAIRING_CODE),
    }
}

pub(crate) struct StandIns {
    pub(crate) gh: Arc<Scripted<GhStandIn>>,
    pub(crate) ssh: Arc<Scripted<SshLogin>>,
    /// The link `pairing_start` gives, or the error it refuses with.
    pub(crate) pairing: Arc<Scripted<Result<PairingLink, ApiError>>>,
    /// When set, `Pairing.status` on Client 7 pairs a device with this name using [`PAIRING_CODE`].
    pub(crate) pair_on_status: Arc<Scripted<Option<String>>>,
}

impl StandIns {
    /// A `gh` that can't be read, no SSH key, and pairing refused.
    pub(crate) fn new() -> Self {
        let unread = || Err("gh isn't configured in this test hub".to_string());
        Self {
            gh: Scripted::new(GhStandIn { taken_out: unread(), as_agents: unread(), renewed: None }),
            ssh: Scripted::new(SshLogin::NoKey),
            pairing: Scripted::new(Err(ApiError::new(
                ErrorCode::Unsupported,
                "pairing isn't configured in this test hub",
            ))),
            pair_on_status: Scripted::new(None),
        }
    }
}

#[async_trait]
impl Gh for Scripted<GhStandIn> {
    async fn read(&self, tokens: GhTokens) -> Result<GhRead, GhUnread> {
        let said = self.said();
        let read = match tokens {
            GhTokens::TakenOut => said.taken_out,
            GhTokens::AsAgentsHaveThem => said.as_agents,
        };
        read.map_err(GhUnread::new)
    }

    async fn renewed(&self, _: GhTokens) -> Option<GithubToken> {
        self.said().renewed
    }
}

#[async_trait]
impl Ssh for Scripted<SshLogin> {
    async fn read(&self) -> SshLogin {
        self.said()
    }
}

#[async_trait]
impl PairingHost for Scripted<Result<PairingLink, ApiError>> {
    async fn prepare(&self) -> Result<PairingLink, ApiError> {
        self.said()
    }
}
