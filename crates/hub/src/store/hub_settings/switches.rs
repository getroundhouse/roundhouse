use std::time::Instant;

use protocol::client::ApiError;
use protocol::model::{HubSettings, HubSettingsChange};
use rusqlite::{Transaction, params};

use super::hub_settings;
use crate::store::{Store, StoreError, text_of};

pub(crate) enum SwitchEdit {
    TimedOut,
    Applied(Box<HubSettings>),
    Unavailable,
}

impl Store {
    pub(crate) fn set_preference(
        &self,
        deadline: Instant,
        authorize: impl FnOnce() -> Result<(), ApiError>,
        available: Option<&HubSettingsChange>,
    ) -> Result<SwitchEdit, ApiError> {
        let Some(mut writer) = self.writer_until(Some(deadline)) else { return Ok(SwitchEdit::TimedOut) };
        let tx = writer.transaction().map_err(StoreError::from)?;
        authorize()?;
        let Some(change) = available else { return Ok(SwitchEdit::Unavailable) };
        let settings = update(&tx, change)?;
        tx.commit().map_err(StoreError::from)?;
        Ok(SwitchEdit::Applied(Box::new(settings)))
    }

    #[cfg(test)]
    pub(crate) fn change_hub_settings(&self, change: &HubSettingsChange) -> Result<HubSettings, ApiError> {
        let mut writer = crate::store::lock(&self.writer);
        let tx = writer.transaction().map_err(StoreError::from)?;
        let settings = update(&tx, change)?;
        tx.commit().map_err(StoreError::from)?;
        Ok(settings)
    }
}

fn update(tx: &Transaction<'_>, change: &HubSettingsChange) -> Result<HubSettings, StoreError> {
    tx.execute(
        "UPDATE hub_settings SET
            keep_awake = coalesce(?1, keep_awake),
            allow_asked_in_full_access = coalesce(?2, allow_asked_in_full_access),
            browser_on = coalesce(?3, browser_on),
            computer_on = coalesce(?4, computer_on),
            codex_apps_on = coalesce(?5, codex_apps_on),
            auto_update = coalesce(?6, auto_update),
            local_project_github = coalesce(?7, local_project_github),
            update_channel = coalesce(?8, update_channel)
        WHERE keep_awake != ?1 OR allow_asked_in_full_access != ?2 OR browser_on != ?3
           OR computer_on != ?4 OR codex_apps_on != ?5 OR auto_update != ?6 OR local_project_github != ?7
           OR update_channel != ?8",
        params![
            change.keep_awake,
            change.allow_asked_in_full_access,
            change.browser_on,
            change.computer_on,
            change.codex_apps_on,
            change.auto_update,
            change.local_project_github,
            change.update_channel.as_ref().map(text_of),
        ],
    )?;
    Ok(hub_settings(tx)?)
}
