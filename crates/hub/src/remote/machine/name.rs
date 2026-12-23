#[cfg(unix)]
use super::unix::this_machine_name;
#[cfg(windows)]
use super::windows::this_machine_name;

/// What people and scripts are told the hub's machine is called.
pub(crate) enum MachineName {
    /// The OS's name for it, read each time since the person can change it while the hub runs.
    FromOs,
    /// An in-memory hub's. The real one would put the name of whoever's computer draws the galleries in their pictures.
    MadeUp(&'static str),
}

impl MachineName {
    pub(crate) async fn read(&self) -> String {
        match self {
            Self::FromOs => this_machine_name().await,
            Self::MadeUp(name) => (*name).to_owned(),
        }
    }
}
