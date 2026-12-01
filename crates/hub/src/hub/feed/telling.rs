use protocol::client::HubNotice;

use super::Notices;
use crate::hub::Hub;

impl Hub {
    pub(crate) fn subscribe_feed(&self) -> Notices {
        Notices(self.feed.subscribe())
    }

    pub(crate) fn notify(&self, notice: HubNotice) {
        self.feed.send(notice);
    }
}
