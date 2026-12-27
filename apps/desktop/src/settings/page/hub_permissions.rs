//! What macOS lets a hub's agents do on its Mac, which the hub finds and any app connected to it shows. A hub on
//! another system, and one from before it could say, has no page.

use client_core::Data;
use client_ui::{QueryHandle, use_query};
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::{App, EntityId, Window};
use protocol::client::machines::{MacHubStart, MacPermission, MacPermissions, MachinesClient};

use super::permission_row::ForAgents;
use super::{Body, Control, Page, PageId, Setting, permissions};
use crate::permissions::{AgentPermission, Permission, Standing};

type Answer = Option<MacPermissions>;

/// What the page depends on beside the hub's answer.
pub(super) struct OnHub<'a> {
    /// The Mac it's on, or `None` for this one.
    pub(super) another_mac: Option<&'a str>,
    pub(super) can_stop: bool,
    pub(super) computer_use: bool,
    /// Whether its page is the one chosen.
    pub(super) chosen: bool,
}

/// Asked as Settings opens, since only the answer says whether the hub has the page, and as the window comes in front,
/// such as from System Settings.
pub(super) fn read(
    machines: &MachinesClient,
    settings: EntityId,
    window: &mut Window,
    cx: &mut App,
) -> QueryHandle<Answer> {
    let key = format!("hub-permissions-{settings}");
    let query = use_query(key.clone(), machines.permissions(), window, cx);
    let in_front = query.clone();
    window.use_keyed_state(format!("{key}-in-front"), cx, |window, cx| {
        cx.observe_window_activation(window, move |_, window, cx| {
            if window.is_window_active() {
                in_front.refresh(cx);
            }
        })
    });
    query
}

/// `None` leaves the hub without the page.
pub(super) fn page(answer: &Data<Answer>, hub: &OnHub<'_>) -> Option<Page> {
    let said = match answer {
        Data::Ready(said) => Some((*said)?),
        // The page someone's on stays while its hub is asked again, as after a reconnect.
        Data::Waiting | Data::Failed(rrpc::Error::Disconnected) if hub.chosen => None,
        Data::Waiting | Data::Failed(_) => return None,
    };
    let started = said.map(|said| said.started);
    let settings = hub.background(started).into_iter().chain(
        AgentPermission::ALL
            .into_iter()
            .filter(|permission| *permission != AgentPermission::ControlOtherApps || hub.computer_use)
            .map(|permission| hub.row(permission, said.as_ref())),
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
    Some(Page { id: PageId::HubPermissions, name: "Permissions".into(), icon: Lucide::ShieldCheck, body })
}

impl OnHub<'_> {
    /// Only a hub the app starts stops with it.
    fn background(&self, started: Option<MacHubStart>) -> Option<Setting> {
        let by_the_app = matches!(started?, MacHubStart::Launcher | MacHubStart::App);
        (self.another_mac.is_none() && by_the_app).then(|| permissions::setting(Permission::Background, self.can_stop))
    }

    fn row(&self, permission: AgentPermission, said: Option<&MacPermissions>) -> Setting {
        let standing = said.and_then(|said| {
            Some(match permission {
                AgentPermission::FullDiskAccess => said.full_disk_access,
                AgentPermission::ScreenRecording => said.screen_recording,
                AgentPermission::ControlOtherApps => said.control_other_apps,
                AgentPermission::LocalNetwork => return None,
            })
        });
        let row = ForAgents {
            permission,
            standing: standing.map(|standing| match standing {
                MacPermission::Allowed => Standing::Allowed,
                MacPermission::Off => Standing::Off,
                MacPermission::Unknown => Standing::Unknown,
            }),
            where_to_go: said.and_then(|said| permission.where_to_go(said.started, self.another_mac)),
            // This app can open System Settings only on its own Mac.
            opens: said.filter(|_| self.another_mac.is_none()).and_then(|said| permission.listed_app(said.started)),
        };
        Setting {
            name: permission.name(),
            does: permission.does(),
            control: Control::AgentPermission(row),
            status_box: None,
        }
    }
}
