use protocol::client::HubNotice;
use protocol::model::HubSettings;

use super::Notices;
use crate::hub::Hub;

impl Hub {
    pub(crate) fn committed_chat(&self, chat: &crate::hub::ChatKey) {
        self.store.chat_list_changed(&chat.chat_id, &chat.workspace_id);
    }

    pub(crate) fn subscribe_feed(&self) -> Notices {
        Notices(self.feed.subscribe())
    }

    /// Settings go as a client sees them, as [`Hub::as_clients_see`] says.
    pub(crate) fn notify(&self, notice: HubNotice) {
        let notice = if let HubNotice::HubSettings(settings) = notice {
            HubNotice::HubSettings(self.as_clients_see(settings))
        } else {
            notice
        };
        if let HubNotice::Workspace(workspace) = &notice {
            self.store.workspace_row_changed(&workspace.id);
        }
        self.feed.send(notice);
    }

    /// Tells every client, and gives what they see, for the reply to whoever changed them.
    pub(crate) fn tell_settings(&self, settings: HubSettings) -> HubSettings {
        let seen = self.as_clients_see(settings);
        self.feed.send(HubNotice::HubSettings(seen.clone()));
        seen
    }
}
