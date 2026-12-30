use std::sync::Arc;
use std::time::Instant;

use protocol::client::{ApiError, HubNotice};
use protocol::model::Title;

use crate::hub::{Counted, Hub, off_thread};
use crate::incoming::ClientAccess;
use crate::store::{Renamed, Retitled, TitleTarget};

impl Hub {
    pub(super) fn publish_title<T: Clone>(&self, edit: Retitled<T>, notice: fn(T) -> HubNotice) -> T {
        if edit.changed {
            self.notify(notice(edit.record.clone()));
        }
        edit.record
    }

    pub(crate) async fn rename_title(
        self: &Arc<Self>,
        access: ClientAccess,
        deadline: Instant,
        target: TitleTarget,
        title: Title,
    ) -> Result<Option<()>, ApiError> {
        let count = Counted::request(self);
        let hub = self.clone();
        off_thread(move || {
            let _count = count;
            let edit = hub.store.rename_title(deadline, &target, &title, || access.registered_json())?;
            let Some(edit) = edit else { return Ok(None) };
            if edit.changed
                && let Renamed::Workspace(workspace) = edit.record
            {
                hub.notify(HubNotice::Workspace(*workspace));
            }
            access.authorize_json()?;
            Ok::<_, ApiError>(Some(()))
        })
        .await
    }
}
