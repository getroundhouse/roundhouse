//! Visible readers share the hub's subscription. Each stops listening when its view leaves the window.
use client_core::records::Snapshot;
use client_core::{ClientError, Hub, ListWatch, Published, Round};
use gpui_kit::{App, Entity, EntityId, Task, Window};
use protocol::client::providers::Configurations;
use protocol::client::switches::Switches;

pub(crate) fn providers(
    hub: &Hub,
    owner: EntityId,
    records: &Snapshot,
    window: &mut Window,
    cx: &mut App,
) -> Result<Published<Configurations>, String> {
    let watch = listen(format!("provider-list-{owner}"), || hub.watch_providers(), window, cx);
    watch
        .read(cx)
        .0
        .configurations(records)
        .map_err(|error| ClientError::from(error).to_string())?
        .ok_or_else(|| "Waiting for the hub…".into())
}

pub(crate) fn switches(
    hub: &Hub,
    owner: EntityId,
    records: &Snapshot,
    window: &mut Window,
    cx: &mut App,
) -> Option<(Option<Round>, Switches)> {
    let watch = listen(format!("hub-switches-{owner}"), || hub.watch_switches(), window, cx);
    hub.switches(&watch.read(cx).0, records)
}

fn listen<S: 'static>(
    key: String,
    open: impl FnOnce() -> ListWatch<S>,
    window: &mut Window,
    cx: &mut App,
) -> Entity<(ListWatch<S>, Task<()>)> {
    window.use_keyed_state(key, cx, |_, cx| {
        let watch = open();
        let changed = watch.changed().clone();
        let refresh = cx.spawn(async move |this, cx| {
            while changed.recv_async().await.is_ok() {
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        });
        (watch, refresh)
    })
}
