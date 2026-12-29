use protocol::client::system_permissions::MacOsHubStart;

/// What macOS lets a hub's agents do on its Mac, in the order the hub's page lists them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgentPermission {
    /// Every folder macOS guards, such as Desktop, Documents and Downloads.
    FullDiskAccess,
    /// Recording the screen, which an agent's screenshot needs.
    ScreenRecording,
    /// macOS's Accessibility, which Computer use needs.
    ControlOtherApps,
    /// macOS doesn't say whether it's allowed.
    LocalNetwork,
}

/// The app macOS lists in System Settings, which it holds a permission for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListedApp {
    Roundhouse,
    /// The small app that starts the hub, inside Roundhouse or installed with a service.
    RoundhouseHub,
}

impl ListedApp {
    pub(crate) fn name(self) -> &'static str {
        match self {
            ListedApp::Roundhouse => "Roundhouse",
            ListedApp::RoundhouseHub => "Roundhouse Hub",
        }
    }
}

impl AgentPermission {
    pub(crate) const ALL: [Self; 4] =
        [Self::FullDiskAccess, Self::ScreenRecording, Self::ControlOtherApps, Self::LocalNetwork];

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::FullDiskAccess => "Full Disk Access",
            Self::ScreenRecording => "Screen Recording",
            Self::ControlOtherApps => "Control other apps",
            Self::LocalNetwork => "Local Network",
        }
    }

    pub(crate) fn does(self) -> &'static str {
        match self {
            Self::FullDiskAccess => {
                "Lets agents open any folder without macOS asking about each one, such as Desktop, Documents and \
                 Downloads."
            }
            Self::ScreenRecording => "Lets agents take screenshots, such as to check what they’ve built.",
            Self::ControlOtherApps => "Lets agents click and type in apps while Computer use is on.",
            Self::LocalNetwork => {
                "Lets agents reach other devices on your network. macOS doesn’t say whether it’s allowed."
            }
        }
    }

    /// An ID for tests and a screen reader to find its row's parts by.
    pub(crate) fn id(self) -> &'static str {
        match self {
            Self::FullDiskAccess => "full-disk-access",
            Self::ScreenRecording => "screen-recording",
            Self::ControlOtherApps => "agents-control-other-apps",
            Self::LocalNetwork => "local-network",
        }
    }

    /// `None` for a way of starting a hub that this app doesn't know.
    pub(crate) fn listed_app(self, started: MacOsHubStart) -> Option<ListedApp> {
        match (started, self) {
            (MacOsHubStart::App, _) | (MacOsHubStart::Launcher, Self::FullDiskAccess | Self::ScreenRecording) => {
                Some(ListedApp::Roundhouse)
            }
            (MacOsHubStart::Service, _) | (MacOsHubStart::Launcher, Self::ControlOtherApps | Self::LocalNetwork) => {
                Some(ListedApp::RoundhouseHub)
            }
            (MacOsHubStart::Unknown, _) => None,
        }
    }
}
