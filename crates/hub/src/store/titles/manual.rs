use std::time::Instant;

use protocol::client::ApiError;
use protocol::model::Title;

use super::{Renamed, Retitled, TitleTarget};
use crate::store::{Fact, Store, StoreError, WorkspaceFact};

impl Store {
    pub(crate) fn rename_title(
        &self,
        deadline: Instant,
        target: &TitleTarget,
        title: &Title,
        authorize: impl FnOnce() -> Result<(), ApiError>,
    ) -> Result<Option<Retitled<Renamed>>, ApiError> {
        let Some(mut writer) = self.writer_until(Some(deadline)) else { return Ok(None) };
        let tx = writer.transaction().map_err(StoreError::from)?;
        authorize()?;
        let result = target.by_hand(&tx, title)?;
        tx.commit().map_err(StoreError::from)?;
        if result.changed {
            match &result.record {
                Renamed::Chat(chat) => self.chat_changed(&chat.id, &chat.workspace_id, &[Fact::Title]),
                Renamed::Workspace(workspace) => self.workspace_changed(&workspace.id, &[WorkspaceFact::Label]),
            }
        }
        Ok(Some(result))
    }
}
