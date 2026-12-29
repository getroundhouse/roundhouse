//! What a hub's system lets its agents do, which the hub finds and any app connected to it shows. Only a Mac has any to
//! show so far. A hub on another system, and one from before it could say, has no page.

use client_core::Published;
use client_ui::use_subscription;
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::{App, EntityId, Window};
use protocol::client::hub::HubClient;
use protocol::client::system_permissions::{
    LastSystemPermissions, MacOsHubStart, MacOsPermission, MacOsPermissions, SystemPermissions,
};

use super::permission_row::ForAgents;
use super::{Body, Control, Page, PageId, Setting, permissions};
use crate::permissions::{AgentPermission, Permission, Standing};

/// What the page depends on beside the hub's permissions.
pub(super) struct OnHub<'a> {
    /// The Mac it's on, or `None` for this one.
    pub(super) another_mac: Option<&'a str>,
    pub(super) can_stop: bool,
    pub(super) computer_use: bool,
}

/// The connection already follows them, so they're here from the first frame Settings draws.
pub(super) fn follow(
    hub: &HubClient,
    settings: EntityId,
    window: &mut Window,
    cx: &mut App,
) -> Option<SystemPermissions> {
    let last = use_subscription(format!("hub-permissions-{settings}"), hub.system_permissions(), window, cx);
    let Published { value, .. } = last.current().ok()??;
    let LastSystemPermissions { permissions, .. } = *value;
    permissions
}

pub(super) fn of_a_mac(said: MacOsPermissions, hub: &OnHub<'_>) -> Page {
    let settings = hub.background(said.started).into_iter().chain(
        AgentPermission::ALL
            .into_iter()
            .filter(|permission| *permission != AgentPermission::ControlOtherApps || hub.computer_use)
            .map(|permission| hub.row(permission, said)),
    );
    let about = hub.another_mac.map_or_else(
        || "What macOS lets agents do on this Mac.".to_owned(),
        |mac| {
            format!(
                "What macOS lets agents do on {mac}. Change these on that Mac, in person or through screen sharing."
            )
        },
    );
    let body = Body::Settings { about: Some(about.into()), settings: settings.collect() };
    Page { id: PageId::HubPermissions, name: "Permissions".into(), icon: Lucide::ShieldCheck, body }
}

impl OnHub<'_> {
    /// Only a hub the app starts stops with it.
    fn background(&self, started: MacOsHubStart) -> Option<Setting> {
        let by_the_app = matches!(started, MacOsHubStart::Launcher | MacOsHubStart::App);
        (self.another_mac.is_none() && by_the_app).then(|| permissions::setting(Permission::Background, self.can_stop))
    }

    fn row(&self, permission: AgentPermission, said: MacOsPermissions) -> Setting {
        let standing = match permission {
            AgentPermission::FullDiskAccess => Some(said.full_disk_access),
            AgentPermission::ScreenRecording => Some(said.screen_recording),
            AgentPermission::ControlOtherApps => Some(said.control_other_apps),
            AgentPermission::LocalNetwork => None,
        };
        let row = ForAgents {
            permission,
            standing: standing.map(|standing| match standing {
                MacOsPermission::Allowed => Standing::Allowed,
                MacOsPermission::Off => Standing::Off,
                MacOsPermission::Unknown => Standing::Unknown,
            }),
            where_to_go: permission.where_to_go(said.started, self.another_mac),
            // This app can open System Settings only on its own Mac.
            opens: permission.listed_app(said.started).filter(|_| self.another_mac.is_none()),
        };
        Setting {
            name: permission.name(),
            does: permission.does(),
            control: Control::AgentPermission(row),
            status_box: None,
        }
    }
}
