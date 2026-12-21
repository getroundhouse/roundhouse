//! Visible readers share the hub's subscription. Each stops listening when its view leaves the window.
use std::sync::Arc;

use client_core::records::Snapshot;
use client_core::{ClientError, Hub, ListWatch, Published, Round};
use gpui_kit::{App, Context, Entity, EntityId, Task, Window};
use protocol::client::account_limits::Heard;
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

pub(crate) fn catalog(
    hub: &Hub,
    owner: EntityId,
    window: &mut Window,
    cx: &mut App,
) -> Result<Option<Arc<protocol::client::agent_catalog::Catalog>>, String> {
    let watch = listen(format!("model-catalog-{owner}"), || hub.watch_catalog(), window, cx);
    let published = watch.read(cx).0.current().map_err(|e| ClientError::from(e).to_string())?;
    Ok(published.filter(|list| list.fresh).map(|list| list.value))
}

pub(crate) fn switches(
    hub: &Hub,
    owner: EntityId,
    window: &mut Window,
    cx: &mut App,
) -> Option<(Option<Round>, Switches)> {
    let watch = listen(format!("hub-switches-{owner}"), || hub.watch_switches(), window, cx);
    hub.switches(&watch.read(cx).0)
}

pub(crate) fn limits(hub: &Hub, owner: EntityId, window: &mut Window, cx: &mut App) -> Arc<Heard> {
    listen(format!("account-limits-{owner}"), || hub.watch_limits(), window, cx).read(cx).0.heard()
}

fn listen<S: 'static>(
    key: String,
    open: impl FnOnce() -> ListWatch<S>,
    window: &mut Window,
    cx: &mut App,
) -> Entity<Followed<S>> {
    window.use_keyed_state(key, cx, |_, cx| followed(open(), cx))
}

pub(crate) type Followed<S> = (ListWatch<S>, Task<()>);

/// Draws `view` again at each change, for as long as the pair is held. A view that reads the list outside its drawing
/// holds it, where there's no window to keep it in.
pub(crate) fn followed<S: 'static, V: 'static>(watch: ListWatch<S>, cx: &mut Context<V>) -> Followed<S> {
    let changed = watch.changed().clone();
    let refresh = cx.spawn(async move |this, cx| {
        while changed.recv_async().await.is_ok() {
            if this.update(cx, |_, cx| cx.notify()).is_err() {
                break;
            }
        }
    });
    (watch, refresh)
}
