use client_core::Published;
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
    ) -> Result<Published<Configurations>, String> {
        crate::provider_list::read(&self.linked, self.chosen.entity_id(), records, window, cx)
    }
}
