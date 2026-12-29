//! How to allow each permission in System Settings, in the words the latest macOS uses there.

use protocol::client::system_permissions::MacOsHubStart;
use protocol::paths::MAC_SERVICE_LAUNCHER;

use super::{AgentPermission, ListedApp, Permission};

const PRIVACY: &str = "System Settings → Privacy & Security";
const SCREEN_RECORDING: &str = "System Settings → Privacy & Security → Screen & System Audio Recording";

pub(crate) struct WhereToGo {
    pub(crate) says: String,
    /// A path to enter there, which is apart from the rest so it can be copied.
    pub(crate) enter: Option<&'static str>,
}

/// The service's launcher isn't in Applications, where macOS opens to choose an app.
fn add(started: MacOsHubStart, name: &str) -> String {
    match started {
        MacOsHubStart::Service => "Click +, press ⌘⇧G and enter this path".into(),
        MacOsHubStart::Launcher | MacOsHubStart::App | MacOsHubStart::Unknown => format!("Click +, choose {name}"),
    }
}

/// macOS lists an app here only as it checks, and never asks the person by itself.
fn control_other_apps(app: ListedApp) -> String {
    format!(
        "{PRIVACY} → System & App Protection Override. Click +, choose {} under Recently Requested, then Override \
         System Protections.",
        app.name()
    )
}

impl Permission {
    /// On this Mac, for the app itself.
    pub(crate) fn where_to_go(self) -> String {
        let place = match self {
            Permission::Background => {
                "System Settings → General → Login Items & Extensions and turn on Roundhouse under Background App \
                 Activity."
                    .into()
            }
            Permission::Notifications => {
                "System Settings → Notifications → Roundhouse and turn on Allow notifications.".into()
            }
            Permission::Microphone => format!("{PRIVACY} → Microphone and turn on Roundhouse."),
            Permission::InputMonitoring => format!("{PRIVACY} → Input Monitoring and turn on Roundhouse."),
            Permission::ControlOtherApps => control_other_apps(ListedApp::Roundhouse),
        };
        format!("Go to {place}")
    }
}

impl AgentPermission {
    /// `on` names another Mac than this one. `None` for a way of starting a hub that this app doesn't know.
    pub(crate) fn where_to_go(self, started: MacOsHubStart, on: Option<&str>) -> Option<WhereToGo> {
        let app = self.listed_app(started)?;
        let name = app.name();
        let place = match self {
            Self::FullDiskAccess if started == MacOsHubStart::Service => {
                format!("{PRIVACY} → Full Disk Access. {}, then choose Bypass System Protections.", add(started, name))
            }
            Self::FullDiskAccess => {
                format!("{PRIVACY} → Full Disk Access. {}, then Bypass System Protections.", add(started, name))
            }
            // The button beside it has macOS list Roundhouse.
            Self::ScreenRecording if app == ListedApp::Roundhouse && on.is_none() => {
                format!("{SCREEN_RECORDING} and turn on {name}. Then start a new chat.")
            }
            Self::ScreenRecording => format!("{SCREEN_RECORDING}. {}. Then start a new chat.", add(started, name)),
            Self::ControlOtherApps => format!("{} Then start a new chat.", control_other_apps(app)),
            Self::LocalNetwork => format!("{PRIVACY} → Local Network and look for {name}."),
        };
        let says = on.map_or_else(|| format!("Go to {place}"), |mac| format!("On {mac}, go to {place}"));
        let by_path = started == MacOsHubStart::Service && matches!(self, Self::FullDiskAccess | Self::ScreenRecording);
        Some(WhereToGo { says, enter: by_path.then_some(MAC_SERVICE_LAUNCHER) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_row_names_the_app_that_macos_holds_it_for() {
        let named = |started| {
            AgentPermission::ALL.map(|permission| {
                let WhereToGo { says, enter } = permission.where_to_go(started, None).unwrap();
                if says.contains("Roundhouse Hub") || enter == Some(MAC_SERVICE_LAUNCHER) {
                    ListedApp::RoundhouseHub
                } else {
                    ListedApp::Roundhouse
                }
            })
        };
        let (app, hub) = (ListedApp::Roundhouse, ListedApp::RoundhouseHub);

        assert_eq!(named(MacOsHubStart::Launcher), [app, app, hub, hub]);
        assert_eq!(named(MacOsHubStart::App), [app; 4], "the app starts the hub itself");
        assert_eq!(named(MacOsHubStart::Service), [hub; 4]);
        assert!(AgentPermission::FullDiskAccess.where_to_go(MacOsHubStart::Unknown, None).is_none());
    }

    #[test]
    fn screen_recording_says_to_add_an_app_that_no_button_lists() {
        let said = |started, on| AgentPermission::ScreenRecording.where_to_go(started, on).unwrap().says;

        assert!(said(MacOsHubStart::Launcher, None).contains("and turn on Roundhouse."));
        assert!(said(MacOsHubStart::Launcher, Some("Mac Studio")).contains("Click +, choose Roundhouse."));
        let service = "Click +, press ⌘⇧G and enter this path. Then start";
        assert!(said(MacOsHubStart::Service, None).contains(service));
    }

    #[test]
    fn a_services_full_disk_access_gives_the_launchers_path_on_the_mac_its_on() {
        let service = MacOsHubStart::Service;
        let WhereToGo { says, enter } =
            AgentPermission::FullDiskAccess.where_to_go(service, Some("Mac Studio")).unwrap();

        assert_eq!(
            says,
            "On Mac Studio, go to System Settings → Privacy & Security → Full Disk Access. Click +, press ⌘⇧G and \
             enter this path, then choose Bypass System Protections."
        );
        assert_eq!(enter, Some("/usr/local/lib/roundhouse/Roundhouse Hub.app"));
    }
}
