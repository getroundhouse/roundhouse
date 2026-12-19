use clap::{Parser, Subcommand};
use client_core::ControlConnection;

#[derive(Parser)]
#[command(name = "roundhouse", version = crate::BUILD.version(), about = "Install, update and stop the Roundhouse hub, and pair devices with it")]
#[command(after_help = include_str!("../../../tools/package/minicbor.txt"))]
pub(crate) struct Args {
    #[command(subcommand)]
    pub(crate) command: Cmd,
}

#[derive(Subcommand)]
pub(crate) enum Cmd {
    /// Pair and manage devices that can reach this hub over the network.
    #[command(subcommand)]
    Device(DeviceCmd),
    /// Inspect or stop the hub. It starts by itself when a command needs it.
    #[command(subcommand)]
    Hub(HubCmd),
}

/// Whose hub a command acts on, and which build of `roundhouse` does it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Acts {
    /// On a hub an administrator names, for its user: installing a service and removing one.
    ForAnother,
    /// On its caller's hub, as the build it was run from. An installer and a hub updating itself run these of the build
    /// they're putting in place, which the hub's own build may be older than.
    AsThisBuild,
    /// On its caller's hub, as that hub's build where a service runs it. A service's hub updates itself, and so gets
    /// ahead of the `roundhouse` it was installed with.
    AsTheHubsBuild,
}

impl Cmd {
    /// Names every command, so that one added here is given a kind.
    pub(crate) fn acts(&self) -> Acts {
        match self {
            Self::Hub(HubCmd::Install { .. } | HubCmd::Uninstall) => Acts::ForAnother,
            // `hub stop` also runs as the hub’s user during installation.
            Self::Hub(HubCmd::Place | HubCmd::Running | HubCmd::AutoUpdate { .. } | HubCmd::Stop) => Acts::AsThisBuild,
            Self::Hub(HubCmd::Status | HubCmd::Update) | Self::Device(_) => Acts::AsTheHubsBuild,
        }
    }
}

#[derive(Subcommand)]
pub(crate) enum HubCmd {
    Status,
    Stop,
    /// Update a hub installed as a service to the release `hub status` says it would update to. It downloads it, checks
    /// it, and restarts on it, and agents at work keep running.
    Update,
    /// Make this build's hub a service that starts at boot, with nobody logged in, and start it. Run it as an
    /// administrator, with sudo. It keeps a copy of this build for every user of the machine, and puts `roundhouse` on
    /// their PATH. Run again, it moves the service to the build it's run from, unless the hub has updated itself to a
    /// newer one.
    Install {
        /// Who the hub runs as, which is whoever ran sudo if it's left out. Its data, and the builds it runs, go in
        /// that user's data directory.
        #[arg(long)]
        user: Option<String>,
        /// Whether the hub updates itself once nobody is using a client of it, as it does until this turns it off.
        /// Left out, it stays as it was.
        #[arg(long, value_name = "true|false")]
        auto_update: Option<bool>,
    },
    /// Remove the service `hub install` made, which stops its hub, and the `roundhouse` it put on the PATH. The hub's
    /// data and its builds stay where they are.
    Uninstall,
    /// An older hub runs a newer release's to update to it, so it keeps taking no arguments and finding where to place
    /// the build from its environment, as `docs/principles/versions.md` says.
    #[command(hide = true)]
    Place,
    /// `hub install` runs this as the hub's user, to learn which hub has their data directory without connecting to it
    /// as the administrator. It prints that hub's status as JSON, or `null` where none is running. `hub install` runs
    /// only its own build's, so what this prints can change.
    #[command(hide = true)]
    Running,
    /// `hub install --auto-update` runs this as the hub's user once the service's hub answers, to change the setting
    /// without connecting to the hub as the administrator. It prints whether the hub now updates itself, as JSON, or
    /// `null` where it doesn't read the update feed. `hub install` runs only its own build's, so what this prints can
    /// change.
    #[command(hide = true)]
    AutoUpdate {
        #[arg(value_name = "true|false", action = clap::ArgAction::Set)]
        on: bool,
    },
}

#[derive(Subcommand)]
pub(crate) enum DeviceCmd {
    Pair,
    List,
    Revoke { device: String },
}

impl DeviceCmd {
    /// The application connection it needs. Hub administration connects separately.
    pub(crate) fn control(&self) -> ControlConnection {
        match self {
            Self::Pair => ControlConnection::OnlyOnSix,
            Self::List | Self::Revoke { .. } => ControlConnection::Required,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `hub install` runs each of these as the hub's user, and a hub updating itself runs `hub place`, each of the
    /// build being put in place.
    #[test]
    fn what_an_installer_runs_of_the_build_it_installs_stays_that_build_s() {
        let acts = |typed: &[&str]| Args::try_parse_from(typed).unwrap().command.acts();

        for of_this_build in [&["running"][..], &["place"], &["stop"], &["auto-update", "false"]] {
            let typed = [&["roundhouse", "hub"][..], of_this_build].concat();
            assert_eq!(acts(&typed), Acts::AsThisBuild, "hub {of_this_build:?}");
        }
        assert_eq!(acts(&["roundhouse", "hub", "install", "--user", "agent"]), Acts::ForAnother);
        assert_eq!(acts(&["roundhouse", "hub", "uninstall"]), Acts::ForAnother);
        for of_the_hubs in [&["hub", "status"][..], &["hub", "update"], &["device", "pair"], &["device", "list"]] {
            let typed = [&["roundhouse"][..], of_the_hubs].concat();
            assert_eq!(acts(&typed), Acts::AsTheHubsBuild, "{of_the_hubs:?}");
        }
    }

    #[test]
    fn hub_install_changes_whether_the_hub_updates_itself_only_where_it_s_told_to() {
        let auto_update = |typed: &[&str]| {
            let typed = [&["roundhouse", "hub", "install"][..], typed].concat();
            let Cmd::Hub(HubCmd::Install { auto_update, .. }) = Args::try_parse_from(typed).unwrap().command else {
                panic!("not hub install")
            };
            auto_update
        };

        assert_eq!(auto_update(&["--auto-update=false"]), Some(false));
        assert_eq!(auto_update(&["--auto-update", "true"]), Some(true));
        assert_eq!(auto_update(&["--user", "agent"]), None);
    }

    #[test]
    fn hub_place_takes_no_arguments() {
        let parsed = Args::try_parse_from(["roundhouse", "hub", "place"]).unwrap();

        assert!(matches!(parsed.command, Cmd::Hub(HubCmd::Place)));
    }
}
