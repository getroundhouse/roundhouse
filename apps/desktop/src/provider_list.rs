//! Visible readers share the hub's subscription. Each stops listening when its view leaves the window.
use client_core::records::Snapshot;
use client_core::{ClientError, Hub, Published};
use gpui_kit::{App, EntityId, Window};
use protocol::client::providers::Configurations;

pub(crate) fn read(
    hub: &Hub,
    owner: EntityId,
    records: &Snapshot,
    window: &mut Window,
    cx: &mut App,
) -> Result<Published<Configurations>, String> {
    let watch = window.use_keyed_state(format!("provider-list-{owner}"), cx, |_, cx| {
        let watch = hub.watch_providers();
        let changed = watch.changed().clone();
        let refresh = cx.spawn(async move |this, cx| {
            while changed.recv_async().await.is_ok() {
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        });
        (watch, refresh)
    });
    watch
        .read(cx)
        .0
        .configurations(records)
        .map_err(|error| ClientError::from(error).to_string())?
        .ok_or_else(|| "Waiting for the hub…".into())
}
