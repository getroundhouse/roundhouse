/// Only a Mac asks, so elsewhere Settings has no Permissions page rather than an empty one.
pub(crate) const HAS_PERMISSIONS: bool = cfg!(target_os = "macos");

/// A permission Settings shows, in the order the page lists them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Permission {
    Background,
    Notifications,
    /// Every folder macOS guards, such as Desktop, Documents and Downloads, which agents open.
    FullDiskAccess,
    /// Recording the screen, which an agent's screenshot needs.
    ScreenRecording,
    Microphone,
    /// Seeing keys pressed while another app is in front, which holding Space to dictate needs, and holding the right
    /// Command key in another app.
    InputMonitoring,
    /// Reading another app's focused field, and putting text in it, which dictating into other apps needs.
    Accessibility,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    Allowed,
    /// The system hasn't asked the person yet, and asks once the app does.
    NotAsked,
    /// It's not allowed, which only System Settings changes: refused, or one the system never asks for, such as Full
    /// Disk Access.
    Off,
    /// The system won't say, as it won't of notifications to a build run from a checkout, which shows none.
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Badges {
    Granted,
    /// Nothing more to ask: they show already, the person turned them off, or the app isn't run from its bundle, so
    /// it shows no notifications at all.
    Settled,
    NotYet,
}

impl Permission {
    pub(crate) const ALL: [Permission; 7] = [
        Permission::Background,
        Permission::Notifications,
        Permission::FullDiskAccess,
        Permission::ScreenRecording,
        Permission::Microphone,
        Permission::InputMonitoring,
        Permission::Accessibility,
    ];

    pub(crate) fn name(self) -> &'static str {
        match self {
            Permission::Background => "Run in the background",
            Permission::Notifications => "Notifications",
            Permission::FullDiskAccess => "Full Disk Access",
            Permission::ScreenRecording => "Screen Recording",
            Permission::Microphone => "Microphone",
            Permission::InputMonitoring => "Input Monitoring",
            Permission::Accessibility => "Accessibility",
        }
    }

    pub(crate) fn does(self, can_stop_hub: bool) -> &'static str {
        match self {
            Permission::Background if can_stop_hub => {
                "Lets agents on this Mac keep working when you quit or update. \
                 You can always stop the hub and quit from the menu bar."
            }
            Permission::Background => "Lets agents on this Mac keep working when you quit or update.",
            Permission::Notifications => {
                "Tells you when an agent needs you, and counts the workspaces that do on the Dock's icon."
            }
            Permission::FullDiskAccess => {
                "Lets agents open any folder on this Mac without a dialog for each, such as Desktop, Documents and \
                 Downloads."
            }
            Permission::ScreenRecording => "Lets agents take screenshots, such as to check what they've built.",
            Permission::Microphone => "Hears what you dictate, on this Mac.",
            Permission::InputMonitoring => {
                "Keeps dictating while you hold Space, even if something else comes in front for a moment, and hears \
                 the right Command key held to dictate in other apps."
            }
            Permission::Accessibility => "Puts what you dictate in other apps into the field you're typing in.",
        }
    }

    /// An ID for tests and a screen reader to find its row's parts by.
    pub(crate) fn id(self) -> &'static str {
        match self {
            Permission::Background => "background",
            Permission::Notifications => "notifications",
            Permission::FullDiskAccess => "full-disk-access",
            Permission::ScreenRecording => "screen-recording",
            Permission::Microphone => "microphone",
            Permission::InputMonitoring => "input-monitoring",
            Permission::Accessibility => "accessibility",
        }
    }
}
