use protocol::client::{ApiError, ErrorCode};
use protocol::model::{Record, Rev, Title, TitleError};
use serde::{Deserialize, Serialize};

use super::TitleTarget;
use crate::store::operations::{Edit, Saved};
use crate::store::{Store, StoreError};

/// The fingerprint binds the exact input. Reapply the same typing rule on replay so a deleted chat
/// leaves no copy of its title in the receipts. Keep that rule stable through the retry window.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum SavedTitle {
    Renamed(Rev),
    Missing,
    Empty,
    TooLong(u32),
}

impl Store {
    pub(crate) fn rename_title(
        &self,
        edit: &Edit<'_>,
        target: &TitleTarget,
        title: Result<&Title, TitleError>,
        publish: impl FnOnce(Record),
    ) -> Result<Option<SavedTitle>, ApiError> {
        self.edit(
            edit,
            Saved::Title,
            |tx, saved| {
                let Saved::Title(result) = saved else {
                    return Err(crate::error::internal("the receipt belongs to another operation"));
                };
                if matches!(result, SavedTitle::Renamed(_)) && !target.exists(tx)? {
                    return Err(ApiError::new(ErrorCode::Unauthorized, "The title is no longer accessible."));
                }
                Ok(result)
            },
            |tx| {
                let title = match title {
                    Err(TitleError::Empty) => return Ok((SavedTitle::Empty, None)),
                    Err(TitleError::TooLong { most }) => {
                        let maximum =
                            u32::try_from(most).map_err(|_| crate::error::internal("title limit overflow"))?;
                        return Ok((SavedTitle::TooLong(maximum), None));
                    }
                    Ok(title) => title,
                };
                match target.by_hand(tx, title) {
                    Ok(edit) => Ok((SavedTitle::Renamed(edit.record.rev()), edit.changed.then_some(edit.record))),
                    Err(StoreError::NotFound { .. }) => Ok((SavedTitle::Missing, None)),
                    Err(e) => Err(e.into()),
                }
            },
            publish,
        )
    }
}
