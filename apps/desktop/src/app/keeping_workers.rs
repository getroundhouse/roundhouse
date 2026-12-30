//! Only the local hub's workers constrain the updates this computer can install.

use client_core::{Hub, ListWatch};
use gpui_kit::{Context, Task};
use protocol::client::HubStatus;
use protocol::client::hub::HubClient;

use super::{AppView, hub_source};

impl AppView {
    pub(super) fn keep_workers_of(status: &HubStatus, cx: &mut Context<Self>) {
        let heard =
            crate::updates::Heard { workers: hub_source::workers_to_keep(status), hub: status.hub_version.clone() };
        crate::updates::keep(heard, cx);
    }

    pub(super) fn follow_workers(hub: &Hub, cx: &mut Context<Self>) -> Task<()> {
        let status = ListWatch::new(hub.client::<HubClient>().status());
        client_ui::follow_list(status, cx, |_, status, cx| {
            if let Ok(Some(current)) = status {
                Self::keep_workers_of(&current.reading, cx);
            }
        })
    }
}
