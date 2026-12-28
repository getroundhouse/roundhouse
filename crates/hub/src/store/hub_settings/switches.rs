use std::time::Instant;

use protocol::client::switches::Switch;
use protocol::client::updates::Channel;
#[cfg(test)]
use protocol::model::HubSettings;
use rusqlite::Connection;

use super::settings_row::{Preferences, preferences};
use crate::store::{Store, StoreError, text_of};

#[derive(Clone, Copy)]
pub(crate) enum Preference {
    Switch(Switch, bool),
    UpdateChannel(Channel),
}

impl Store {
    pub(crate) fn set_preference(
        &self,
        deadline: Instant,
        authorize: impl FnOnce() -> rrpc::Result<()>,
        change: Preference,
    ) -> Result<rrpc::Result<Preferences>, StoreError> {
        self.with_writer_until(deadline, authorize, |writer| update(writer, change))
    }

    #[cfg(test)]
    pub(crate) fn seed_switch(&self, setting: Switch, on: bool) -> Result<HubSettings, StoreError> {
        Ok(update(&mut crate::store::lock(&self.writer), Preference::Switch(setting, on))?.settings)
    }
}

fn update(writer: &mut Connection, change: Preference) -> Result<Preferences, StoreError> {
    let tx = writer.transaction()?;
    match change {
        Preference::Switch(setting, on) => {
            let column = match setting {
                Switch::KeepAwake => "keep_awake",
                Switch::AllowAskedInFullAccess => "allow_asked_in_full_access",
                Switch::Browser => "browser_on",
                Switch::Computer => "computer_on",
                Switch::CodexApps => "codex_apps_on",
                Switch::AutomaticUpdates => "auto_update",
                Switch::LocalProjectGithub => "local_project_github",
                Switch::UsageCreditModels => "usage_credit_models",
            };
            tx.execute(&format!("UPDATE hub_settings SET {column} = ?1 WHERE {column} != ?1"), [on])?;
        }
        Preference::UpdateChannel(channel) => {
            tx.execute("UPDATE hub_settings SET update_channel = ?1 WHERE update_channel != ?1", [text_of(&channel)])?;
        }
    }
    let saved = preferences(&tx)?;
    tx.commit()?;
    Ok(saved)
}
