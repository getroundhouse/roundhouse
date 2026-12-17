//! The window holds a reader only while a page needs the provider list.
use std::sync::Arc;

use client_core::ClientError;
use client_core::records::Snapshot;
use gpui_kit::{App, Window};
use protocol::client::providers::Configurations;

use super::Within;

impl Within {
    pub(super) fn configurations(
        &self,
        records: &Snapshot,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<(Arc<Configurations>, bool), String> {
        let key = format!("provider-list-{}", self.chosen.entity_id());
        let watch = window.use_keyed_state(key, cx, |_, cx| {
            let watch = self.linked.watch_providers();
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
        match watch.read(cx).0.current().map_err(ClientError::from) {
            Ok(Some(list)) => Ok((list.value, list.fresh)),
            Ok(None) => Err("Waiting for the hub…".into()),
            // Goes at client protocol 7. Older hubs may only supply these rows through records.
            Err(error) if error.is_unsupported() => Ok((Arc::new(records.provider_configurations()), true)),
            Err(error) => Err(error.to_string()),
        }
    }
}
