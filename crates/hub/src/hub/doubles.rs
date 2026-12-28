//! What the hub's own tests give an in-memory hub.

use std::sync::Arc;

use async_trait::async_trait;
use github::GithubConfig;
use protocol::Build;
use protocol::client::{ApiError, HubStart};
use protocol::dialing::HubAddress;
use protocol::model::{GithubToken, ProviderName, SshLogin};
use protocol::pairing::{PairingCode, PairingLink};
use providers::WorkerReach;
use test_worker::{ConnectWorker, InMemoryProvider, WorkerRegistry};
use tool_sign_in::{CLIENT_DOCUMENT, ToolSignIn};

use super::tests::NO_GITHUB;
use super::{FilesInMemory, InMemoryHub};
use crate::clock::Clock;
use crate::gh::{Gh, GhRead, GhTokens, GhUnread};
use crate::incoming::InMemoryDial;
use crate::remote::PairingHost;
use crate::ssh::Ssh;
use crate::store::migrated_for_memory;
use crate::timers::Timers;

/// Where an in-memory dial's workers are told the hub is.
pub(crate) fn in_memory_dial() -> InMemoryDial {
    InMemoryDial::new(HubAddress { key: "the-hubs-key".into(), relay: None, direct: Vec::new() })
}

/// A hub on the machine with no agents, no `gh` and no SSH key, which pairs as `Test Mac`.
pub(crate) fn in_memory_hub(clock: Clock) -> InMemoryHub {
    let dial = in_memory_dial();
    let arriving = dial.clone();
    let connect: ConnectWorker = Arc::new(move |instance_id, stream| arriving.arrive(instance_id, stream));
    let provider =
        InMemoryProvider::new(ProviderName::LOCAL, WorkerReach::Loopback, connect, WorkerRegistry::default());
    InMemoryHub {
        build: Build::UNSTAMPED,
        store: crate::store::Store::in_memory(clock, migrated_for_memory()).unwrap(),
        agents: Vec::new(),
        start: HubStart::ByHand,
        timers: Timers::FOR_TESTS,
        provider: Arc::new(provider),
        create_provider: None,
        extra_providers: Vec::new(),
        github: GithubConfig::at(NO_GITHUB.to_string()),
        gh: Arc::new(GhSays { taken_out: GhRead::NotInstalled, as_agents: GhRead::NotInstalled }),
        ssh: Arc::new(SshSays(SshLogin::NoKey)),
        pairing: Arc::new(PairingSays(PairingLink {
            hub_name: "Test Mac".to_string(),
            hub_key: "test-hub-key".to_string(),
            relay: Some("https://relay.example".to_string()),
            direct: Vec::new(),
            code: PairingCode::from("test-code"),
        })),
        tool_sign_in: ToolSignIn::offline(CLIENT_DOCUMENT),
        browser: None,
        update_feed: None,
        dial,
        files: FilesInMemory::default(),
        on_roundhouses_relays: false,
    }
}

/// `ssh` that says the same whenever it's asked.
pub(crate) struct SshSays(pub(crate) SshLogin);

#[async_trait]
impl Ssh for SshSays {
    async fn read(&self) -> SshLogin {
        self.0.clone()
    }
}

/// `gh` that says the same of each login whenever it's asked, and renews nothing.
pub(crate) struct GhSays {
    pub(crate) taken_out: GhRead,
    pub(crate) as_agents: GhRead,
}

#[async_trait]
impl Gh for GhSays {
    async fn read(&self, tokens: GhTokens) -> Result<GhRead, GhUnread> {
        Ok(match tokens {
            GhTokens::TakenOut => self.taken_out.clone(),
            GhTokens::AsAgentsHaveThem => self.as_agents.clone(),
        })
    }

    async fn renewed(&self, _: GhTokens) -> Option<GithubToken> {
        None
    }
}

/// Pairing by the same link every time.
pub(crate) struct PairingSays(pub(crate) PairingLink);

#[async_trait]
impl PairingHost for PairingSays {
    async fn prepare(&self) -> Result<PairingLink, ApiError> {
        Ok(self.0.clone())
    }
}
