//! A permission a Mac doesn't ask for with a dialog lists the app in System Settings only once the app has tried what
//! it guards, so the app tries it before opening the place there. Full Disk Access lists it only once the person adds
//! it.

use std::collections::HashMap;
use std::path::Path;
use std::process::{Command, Stdio};

use gpui_kit::{App, AppContext as _, Task};
use macos_permissions::CHECKS_PERMISSIONS;
use objc2_core_graphics::CGRequestScreenCaptureAccess;
use protocol::paths::DaemonFiles;
use sound::Permission as Said;

use super::super::{AgentPermission, Badges, ListedApp, Permission, Standing};
use super::notifications;

const PRIVACY: &str = "x-apple.systempreferences:com.apple.preference.security?";
const ACCESSIBILITY: &str = "Privacy_Accessibility";

pub(in crate::permissions) fn read(cx: &mut App) -> Task<HashMap<Permission, Standing>> {
    cx.background_spawn(async move {
        let notifications = notifications::standing().await;
        Permission::ALL
            .into_iter()
            .map(|permission| {
                let standing = match permission {
                    Permission::Background => background(),
                    Permission::Notifications => notifications,
                    Permission::Microphone => from(sound::microphone_permission()),
                    Permission::InputMonitoring => from(dictation_ui::input_monitoring()),
                    Permission::ControlOtherApps => allowed_or_off(dictation_ui::accessibility()),
                };
                (permission, standing)
            })
            .collect()
    })
}

fn background() -> Standing {
    local_hub::background_allowed().map_or(Standing::Unknown, allowed_or_off)
}

pub(in crate::permissions) const BACKGROUND_OFF: Option<fn(&mut App) -> Task<bool>> =
    Some(|cx| cx.background_spawn(async { background() == Standing::Off }));

pub(in crate::permissions) fn ask(permission: Permission, cx: &mut App) -> Task<()> {
    match permission {
        Permission::Notifications => cx.background_spawn(async {
            notifications::ask().await;
        }),
        Permission::Microphone => {
            let (send, answered) = flume::bounded(1);
            sound::ask_for_microphone(move |_| {
                let _ = send.try_send(());
            });
            cx.background_spawn(async move {
                let _ = answered.recv_async().await;
            })
        }
        // The answer comes from System Settings, where the app is now listed, and is read as the window comes in
        // front again.
        Permission::InputMonitoring => {
            dictation_ui::ask_to_monitor_input();
            Task::ready(())
        }
        // The same, though a Mac never says it hasn't asked, so only turning on dictating into other apps asks. Since
        // macOS 27.3 it shows nothing, and only lists the app.
        Permission::ControlOtherApps => {
            dictation_ui::ask_for_accessibility();
            Task::ready(())
        }
        // Never not asked, as far as a Mac says, so it's only ever opened in System Settings.
        Permission::Background => {
            open_settings(permission, cx);
            Task::ready(())
        }
    }
}

pub(in crate::permissions) fn open_settings(permission: Permission, cx: &mut App) {
    let page = match permission {
        Permission::Background => return local_hub::open_login_items(),
        Permission::Notifications => notifications::settings_page(),
        Permission::Microphone => Some(format!("{PRIVACY}Privacy_Microphone")),
        Permission::InputMonitoring => Some(format!("{PRIVACY}Privacy_ListenEvent")),
        Permission::ControlOtherApps => {
            // Before macOS 27.3, the first time has the system ask too, which offers the same place.
            dictation_ui::ask_for_accessibility();
            return open_once_listed(cx);
        }
    };
    if let Some(page) = page {
        cx.open_url(&page);
    }
}

pub(in crate::permissions) fn ask_for_badges(cx: &mut App) -> Task<Badges> {
    cx.background_spawn(notifications::ask_for_badges())
}

pub(in crate::permissions) fn open_for_agents(permission: AgentPermission, app: ListedApp, cx: &mut App) {
    let page = match permission {
        // No link goes further than the top of Privacy & Security for either.
        AgentPermission::FullDiskAccess | AgentPermission::LocalNetwork => "Privacy_AllFiles",
        AgentPermission::ScreenRecording => {
            if app == ListedApp::Roundhouse {
                // Lists the app, and the first time has the system ask too, which offers the same place.
                let _ = CGRequestScreenCaptureAccess();
            }
            "Privacy_ScreenCapture"
        }
        // The hub listed its app as it last checked.
        AgentPermission::ControlOtherApps => ACCESSIBILITY,
    };
    cx.open_url(&format!("{PRIVACY}{page}"));
}

/// macOS lists the app under Recently Requested only as a new process of the app's checks, and for a few hours. The app
/// can have been open for days, so the worker program that ships with it checks.
fn open_once_listed(cx: &mut App) {
    let checked = cx.background_spawn(async {
        let app = std::env::current_exe().and_then(|app| app.canonicalize())?;
        let mut check = Command::new(DaemonFiles::beside(&app, Path::is_file).worker());
        check.arg(CHECKS_PERMISSIONS).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status()
    });
    cx.spawn(async move |cx| {
        if let Err(error) = checked.await {
            tracing::warn!(name: "permissions.unlisted", %error, "Couldn't list the app in System Settings");
        }
        cx.update(|cx| cx.open_url(&format!("{PRIVACY}{ACCESSIBILITY}")));
    })
    .detach();
}

/// A Mac says only whether these are allowed, so one never asked reads as off.
fn allowed_or_off(allowed: bool) -> Standing {
    if allowed { Standing::Allowed } else { Standing::Off }
}

fn from(said: Said) -> Standing {
    match said {
        Said::Allowed => Standing::Allowed,
        Said::NotAsked => Standing::NotAsked,
        Said::Denied => Standing::Off,
    }
}
