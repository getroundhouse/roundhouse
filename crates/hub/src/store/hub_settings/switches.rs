use std::time::Instant;

use protocol::client::{ApiError, ErrorCode};
use protocol::model::{HubSettings, HubSettingsChange, Rev};
use rusqlite::{Transaction, params};
use serde::{Deserialize, Serialize};

use super::hub_settings;
use crate::store::operations::{Operation, Previous, Saved};
use crate::store::{Store, StoreError, lock};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum SavedSwitch {
    Saved(Rev),
    Unchanged(Rev),
    Unavailable,
}

pub(crate) enum SwitchEdit {
    TimedOut,
    Applied(SavedSwitch, Box<HubSettings>),
    Recorded(SavedSwitch),
}

impl Store {
    pub(crate) fn set_switch(
        &self,
        operation: Operation,
        deadline: Instant,
        authorize: impl FnOnce() -> Result<(), ApiError>,
        available: Option<&HubSettingsChange>,
    ) -> Result<SwitchEdit, ApiError> {
        let Some(mut writer) = self.writer_until(Some(deadline)) else { return Ok(SwitchEdit::TimedOut) };
        let tx = writer.transaction().map_err(StoreError::from)?;
        authorize()?;
        match self.previous_on(&tx, operation)? {
            Previous::Same(Saved::Switch(result)) => return Ok(SwitchEdit::Recorded(result)),
            Previous::Same(_) => return Err(crate::error::internal("the receipt belongs to another operation")),
            Previous::Conflict => return Err(ApiError::new(ErrorCode::Conflict, "That switch ID is already in use.")),
            Previous::New => self.check_expiry(operation)?,
        }
        let Some(change) = available else {
            self.commit_operation(tx, Some(operation), || Saved::Switch(SavedSwitch::Unavailable))?;
            return Ok(SwitchEdit::Recorded(SavedSwitch::Unavailable));
        };
        let (settings, changed) = update(&tx, change)?;
        let saved = if changed { SavedSwitch::Saved(settings.rev) } else { SavedSwitch::Unchanged(settings.rev) };
        self.commit_operation(tx, Some(operation), || Saved::Switch(saved))?;
        Ok(SwitchEdit::Applied(saved, Box::new(settings)))
    }

    // Goes at client protocol 8. A Client 6 request can change several preferences atomically.
    pub(crate) fn configure(
        &self,
        change: &HubSettingsChange,
        authorize: impl FnOnce() -> Result<(), ApiError>,
    ) -> Result<HubSettings, ApiError> {
        let mut writer = lock(&self.writer);
        let tx = writer.transaction().map_err(StoreError::from)?;
        authorize()?;
        let (settings, _) = update(&tx, change)?;
        tx.commit().map_err(StoreError::from)?;
        Ok(settings)
    }

    #[cfg(test)]
    pub(crate) fn change_hub_settings(&self, change: &HubSettingsChange) -> Result<HubSettings, ApiError> {
        self.configure(change, || Ok(()))
    }
}

fn update(tx: &Transaction<'_>, change: &HubSettingsChange) -> Result<(HubSettings, bool), StoreError> {
    let changed = tx.execute(
        "UPDATE hub_settings SET
            keep_awake = coalesce(?1, keep_awake),
            allow_asked_in_full_access = coalesce(?2, allow_asked_in_full_access),
            browser_on = coalesce(?3, browser_on),
            computer_on = coalesce(?4, computer_on),
            auto_update = coalesce(?5, auto_update)
        WHERE keep_awake != ?1 OR allow_asked_in_full_access != ?2 OR browser_on != ?3
           OR computer_on != ?4 OR auto_update != ?5",
        params![
            change.keep_awake,
            change.allow_asked_in_full_access,
            change.browser_on,
            change.computer_on,
            change.auto_update
        ],
    )?;
    Ok((hub_settings(tx)?, changed != 0))
}
