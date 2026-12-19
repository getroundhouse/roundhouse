use std::sync::Arc;
use std::time::Instant;

use protocol::client::sessions::SessionRename;
use protocol::client::workspaces::WorkspaceRename;
use protocol::client::{ApiError, HubNotice};
use protocol::model::{Rev, Session, Title, Workspace};

use crate::hub::{Counted, Hub, off_thread};
use crate::incoming::ClientAccess;
use crate::store::operations::on_writer;
use crate::store::{Retitled, Store, TitleTarget};

impl Hub {
    /// Goes at client protocol 8. JSON callers receive the full record.
    pub(crate) async fn rename_workspace_on(
        self: &Arc<Self>,
        access: ClientAccess,
        request: WorkspaceRename,
    ) -> Result<Workspace, ApiError> {
        let title = Title::typed(&request.title)?;
        self.rename_on(access, HubNotice::Workspace, move |store, authorize| {
            store.rename_workspace(request.id, &title, authorize)
        })
        .await
    }

    /// Goes at client protocol 8 with the JSON chat rename.
    pub(crate) async fn rename_chat_on(
        self: &Arc<Self>,
        access: ClientAccess,
        request: SessionRename,
    ) -> Result<Session, ApiError> {
        let title = Title::typed(&request.title)?;
        self.rename_on(access, HubNotice::Session, move |store, authorize| {
            store.rename_chat(request.id, &title, authorize)
        })
        .await
    }

    // Goes at client protocol 8. The JSON dispatch task counts the edit through publication.
    async fn rename_on<T: Clone + Send + 'static>(
        self: &Arc<Self>,
        access: ClientAccess,
        notice: fn(T) -> HubNotice,
        edit: impl FnOnce(&Store, &dyn Fn() -> Result<(), ApiError>) -> Result<Retitled<T>, ApiError> + Send + 'static,
    ) -> Result<T, ApiError> {
        let hub = self.clone();
        off_thread(on_writer(move || {
            let saved = edit(&hub.store, &|| access.authorize_registered())?;
            let row = hub.publish_title(saved, notice);
            access.authorize()?;
            Ok::<_, ApiError>(row)
        }))
        .await
    }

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
    ) -> Result<Option<Rev>, ApiError> {
        let count = Counted::request(self);
        let hub = self.clone();
        off_thread(move || {
            let _count = count;
            let edit = hub.store.rename_title(deadline, &target, &title, || access.authorize_registered())?;
            let Some(edit) = edit else { return Ok(None) };
            let rev = edit.record.rev();
            if edit.changed {
                hub.notify(edit.record.into());
            }
            access.authorize()?;
            Ok::<_, ApiError>(Some(rev))
        })
        .await
    }
}
