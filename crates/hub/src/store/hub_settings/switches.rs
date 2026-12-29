use std::time::Instant;

use protocol::client::switches::Switch;
use protocol::client::updates::Channel;
#[cfg(test)]
use protocol::model::HubSettings;
use rusqlite::Transaction;

use super::settings_row::{Preferences, preferences};
use crate::store::{Store, StoreError, text_of};

#[derive(Clone, Copy)]
pub(crate) enum Preference {
    Switch(Switch, bool),
    UpdateChannel(Channel),
}

impl Store {
    /// It outlasts a power cut, which mustn't bring back what someone has turned off, such as the public address.
    pub(crate) fn set_preference(
        &self,
        deadline: Instant,
        authorize: impl FnOnce() -> rrpc::Result<()>,
        change: Preference,
    ) -> Result<rrpc::Result<Preferences>, StoreError> {
        self.transaction_until(deadline, authorize, |tx| Ok(update(tx, change)?.1))
    }

    /// `None` if it's that way already.
    pub(crate) fn turn(&self, setting: Switch, on: bool) -> Result<Option<Preferences>, StoreError> {
        let (changed, saved) = self.transaction(|tx| update(tx, Preference::Switch(setting, on)))?;
        Ok(changed.then_some(saved))
    }

    #[cfg(test)]
    pub(crate) fn seed_switch(&self, setting: Switch, on: bool) -> Result<HubSettings, StoreError> {
        Ok(self.transaction(|tx| update(tx, Preference::Switch(setting, on)))?.1.settings)
    }
}

/// Whether that changed anything, and what's saved now.
fn update(tx: &Transaction<'_>, change: Preference) -> Result<(bool, Preferences), StoreError> {
    let changed = match change {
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
                Switch::PublicAddress => "public_address_on",
                Switch::KeepTitlesUpToDate => "keep_titles_up_to_date",
                Switch::LocalProjectAws => "local_project_aws",
            };
            tx.execute(&format!("UPDATE hub_settings SET {column} = ?1 WHERE {column} != ?1"), [on])?
        }
        Preference::UpdateChannel(channel) => {
            tx.execute("UPDATE hub_settings SET update_channel = ?1 WHERE update_channel != ?1", [text_of(&channel)])?
        }
    };
    Ok((changed > 0, preferences(tx)?))
}
