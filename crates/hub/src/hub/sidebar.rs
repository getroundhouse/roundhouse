use std::sync::Arc;
use std::time::Instant;

use protocol::client::ApiError;
use protocol::client::sidebar::{Edit, EditOutcome};
use tokio::sync::watch;

use super::{Counted, Hub, off_thread};
use crate::incoming::ClientAccess;

impl Hub {
    pub(crate) fn sidebar_changes(&self) -> watch::Receiver<()> {
        self.store.sidebar_changes()
    }

    pub(crate) async fn edit_sidebar(
        self: &Arc<Self>,
        edit: Edit,
        access: ClientAccess,
        deadline: Instant,
    ) -> Result<Option<EditOutcome>, ApiError> {
        access.authorize_registered()?;
        let store = self.store.clone();
        let count = Counted::request(self);
        off_thread(move || {
            let _count = count;
            let result = store.edit_sidebar_until(&edit, deadline, || access.authorize_registered())?;
            access.authorize()?;
            Ok::<_, ApiError>(result)
        })
        .await
    }
}
