use protocol::client::ApiError;
use protocol::model::{HubSettings, HubSettingsChange, Rev};
use rusqlite::{Transaction, params};
use serde::{Deserialize, Serialize};

use super::hub_settings;
use crate::store::operations::{Edit, Saved};
use crate::store::{Store, StoreError, lock};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum SavedSwitch {
    Saved(Rev),
    Unchanged(Rev),
    Unavailable,
}

impl Store {
    pub(crate) fn set_switch(
        &self,
        edit: &Edit<'_>,
        available: Option<&HubSettingsChange>,
        publish: impl FnOnce(HubSettings),
    ) -> Result<Option<SavedSwitch>, ApiError> {
        self.edit(
            edit,
            Saved::Switch,
            |_, saved| {
                let Saved::Switch(result) = saved else {
                    return Err(crate::error::internal("the receipt belongs to another operation"));
                };
                Ok(result)
            },
            |tx| {
                let Some(change) = available else { return Ok((SavedSwitch::Unavailable, None)) };
                let (settings, changed) = update(tx, change)?;
                let saved =
                    if changed { SavedSwitch::Saved(settings.rev) } else { SavedSwitch::Unchanged(settings.rev) };
                Ok((saved, Some(settings)))
            },
            publish,
        )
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
            codex_apps_on = coalesce(?5, codex_apps_on),
            auto_update = coalesce(?6, auto_update),
            local_project_github = coalesce(?7, local_project_github)
        WHERE keep_awake != ?1 OR allow_asked_in_full_access != ?2 OR browser_on != ?3
           OR computer_on != ?4 OR codex_apps_on != ?5 OR auto_update != ?6 OR local_project_github != ?7",
        params![
            change.keep_awake,
            change.allow_asked_in_full_access,
            change.browser_on,
            change.computer_on,
            change.codex_apps_on,
            change.auto_update,
            change.local_project_github
        ],
    )?;
    Ok((hub_settings(tx)?, changed != 0))
}
