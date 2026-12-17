use protocol::client::ApiError;
use protocol::client::agent_catalog::{Catalog, Choices, Entry};
use protocol::model::ModelLookup;
use tokio::sync::watch;

use super::super::{Hub, observations};
use crate::store::Scan;

impl Hub {
    pub(crate) fn catalog_changes(&self) -> watch::Receiver<()> {
        self.model_lists.changes.subscribe()
    }

    pub(crate) async fn model_choices(&self, scan: Scan) -> Result<(Catalog, Option<i64>), ApiError> {
        // As in records_list, both locks precede the read of the revision and account eligibility.
        let _observations = self.holding_observations().await;
        let lists = &self.model_lists;
        let _changing = lists.changing.lock().await;
        let (through, accounts) = self.blocking(move |store| store.catalog_accounts(&scan)).await?;
        let now = self.now_ms();
        let mut expires = None;
        let entries = lists
            .held
            .lock()
            .iter()
            .filter_map(|(key, held)| {
                if let Some(id) = key.account() {
                    let account = accounts.iter().find(|row| row.id == *id && row.works_for(key.agent(), now))?;
                    expires = expires.into_iter().chain(account.held_login?.ends_at_ms).min();
                }
                let previous = self.observation_value::<observations::ModelCatalog>(key);
                let choices = match &held.list.borrow().lookup {
                    ModelLookup::Asking => Choices::Refreshing { previous },
                    ModelLookup::Failed { message } => Choices::Failed { previous, message: message.clone() },
                    ModelLookup::Answered | ModelLookup::Unknown => match previous {
                        Some(catalog) => Choices::Ready(catalog),
                        None => Choices::Failed { previous: None, message: "Models unavailable".into() },
                    },
                };
                Some(Entry { key: key.clone(), since: held.since, choices })
            })
            .collect();
        Ok((Catalog { through, entries }, expires))
    }
}
