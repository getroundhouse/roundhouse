use client_core::{Data, refusals};
use client_ui::{QueryHandle, use_query};
use gpui_kit::{App, Window};
use protocol::client::machines::{MachineInfo, MachinesClient};

use super::Within;

pub(super) struct Machine {
    pub query: QueryHandle<MachineInfo>,
    pub api: MachinesClient,
}

impl Within {
    /// Each hub has its own Settings selection. A reconnect needs a new snapshot even on the same page.
    pub(super) fn machine_info(&self, page: &str, window: &mut Window, cx: &mut App) -> Machine {
        let key = format!("machine-{page}-{}", self.chosen.entity_id());
        let query = use_query(key, self.machines.info(), window, cx);
        Machine { query, api: self.machines.clone() }
    }
}

impl Machine {
    pub(super) fn error(&self, cx: &App) -> Option<String> {
        match self.query.read(cx) {
            Data::Waiting | Data::Ready(_) | Data::Failed(rrpc::Error::Unsupported | rrpc::Error::Disconnected) => None,
            Data::Failed(error) => Some(refusals::couldnt("read the hub’s machine information", &(*error).into())),
        }
    }
}
