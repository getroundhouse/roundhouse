use std::path::PathBuf;
use std::sync::Arc;

use computer_host::{Commands, Host};
use process::testing::WholeEnvironment;
use protocol::computer::{AccessId, ComputerAccessClient, Refusal};
use tokio::runtime::Handle;

use crate::SevenSession;
use crate::hub::Hub;

/// A desktop connected to the hub.
pub(in crate::hub) struct Desk {
    pub(super) key: &'static str,
    pub(super) host: Host,
    session: SevenSession,
    home: tempfile::TempDir,
}

impl Desk {
    /// Its person has said nothing about this hub yet.
    pub(super) fn connected(hub: &Arc<Hub>, key: &'static str) -> Self {
        let home = tempfile::tempdir().unwrap();
        let machine = WholeEnvironment::for_a_test(home.path()).given().with("SHELL", "/bin/sh");
        let host = Host::new(Commands::new(machine, home.path().to_path_buf()));
        let session = hub.seven_serving(key, "Studio", Handle::current(), host.answering(key.into()));
        Self { key, host, session, home }
    }

    pub(in crate::hub) async fn allowing(hub: &Arc<Hub>, key: &'static str) -> Self {
        let desk = Self::connected(hub, key);
        desk.allow(Some("first")).await;
        desk
    }

    pub(super) async fn allow(&self, access: Option<&str>) {
        self.host.allow(access.map(AccessId::from));
        self.advertise().await;
    }

    pub(super) async fn advertise(&self) {
        let access = ComputerAccessClient::new(self.session.client.clone());
        access.advertise(self.host.offer()).await.unwrap().unwrap();
    }

    pub(super) async fn disconnect(&self, hub: &Hub) {
        self.session.closer().close();
        let gone = || hub.computers.offers.of(&self.key.into()).err() == Some(Refusal::NotConnected);
        waiting::task::wait("the desktop to go", gone).await;
    }

    #[cfg(unix)]
    pub(super) async fn reconnect(&mut self, hub: &Arc<Hub>) {
        let serves = self.host.answering(self.key.into());
        self.session = hub.seven_serving(self.key, "Studio", Handle::current(), serves);
        self.advertise().await;
    }

    pub(super) fn home(&self) -> PathBuf {
        dunce::canonicalize(self.home.path()).unwrap()
    }

    pub(in crate::hub) fn has(&self, file: &str) -> bool {
        self.home.path().join(file).exists()
    }

    #[cfg(unix)]
    pub(super) fn write(&self, file: &str) {
        std::fs::write(self.home.path().join(file), "").unwrap();
    }

    #[cfg(unix)]
    pub(super) fn read(&self, file: &str) -> String {
        std::fs::read_to_string(self.home.path().join(file)).unwrap()
    }
}
