use std::time::Instant;

use protocol::client::ApiError;
use protocol::model::{Record, Title};

use super::{Retitled, TitleTarget};
use crate::store::{Store, StoreError};

impl Store {
    pub(crate) fn rename_title(
        &self,
        deadline: Instant,
        target: &TitleTarget,
        title: &Title,
        authorize: impl FnOnce() -> Result<(), ApiError>,
    ) -> Result<Option<Retitled<Record>>, ApiError> {
        let Some(mut writer) = self.writer_until(Some(deadline)) else { return Ok(None) };
        let tx = writer.transaction().map_err(StoreError::from)?;
        authorize()?;
        let result = target.by_hand(&tx, title)?;
        tx.commit().map_err(StoreError::from)?;
        Ok(Some(result))
    }
}
