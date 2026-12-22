//! What Settings follows of the hub's lists, for as long as it shows.

use client_core::records::Snapshot;
use client_core::{ClientError, Hub, Published, Round};
use client_ui::use_subscription;
use gpui_kit::{App, EntityId, Window};
use protocol::client::providers::{Configurations, ProvidersClient};
use protocol::client::switches::{HubSwitchesClient, Switches};

use super::Within;

pub(super) fn switches(
    hub: &Hub,
    settings: EntityId,
    window: &mut Window,
    cx: &mut App,
) -> Option<(Option<Round>, Switches)> {
    hub.switches(&use_subscription(
        format!("hub-switches-{settings}"),
        hub,
        |api: HubSwitchesClient| api.current(),
        window,
        cx,
    ))
}

impl Within {
    pub(super) fn configurations(
        &self,
        records: &Snapshot,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Published<Configurations>, String> {
        let key = format!("provider-list-{}", self.chosen.entity_id());
        use_subscription(key, &self.linked, |api: ProvidersClient| api.configurations(), window, cx)
            .configurations(records)
            .map_err(|error| ClientError::from(error).to_string())?
            .ok_or_else(|| "Waiting for the hub…".into())
    }
}
