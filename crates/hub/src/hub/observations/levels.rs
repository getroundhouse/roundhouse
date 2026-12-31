use protocol::client::ApiError;
use protocol::client::related_records::{Reading, Snapshot};
use protocol::model::{ChatId, Level, Observation, Rev};

use super::kept::Table;
use super::kinds::{ChatKey, Kind};
use super::tables::AnyTable;
use crate::hub::Hub;
use crate::store::{RelatedSince, Store};

impl Hub {
    /// Hold the observation lock across the database read so the revision covers exactly the readings we return.
    pub(crate) async fn related_records(&self, id: ChatId) -> Result<Snapshot, ApiError> {
        let _changing = self.observations.lock_changing().await;
        let chat = id.clone();
        let (workspace_id, mut records) = self.blocking(move |store| store.related_in_workspace(&chat)).await?;
        records.observations = self.chat_readings(&ChatKey { workspace_id, chat_id: id })?;
        Ok(records)
    }

    /// As [`Self::related_records`], for a reader that has them as of `after`.
    pub(crate) async fn related_since(&self, id: ChatId, after: Rev) -> Result<RelatedSince, ApiError> {
        let _changing = self.observations.lock_changing().await;
        let chat = id.clone();
        let (workspace_id, mut since) = self.blocking(move |store| store.related_since(&chat, after)).await?;
        since.observations = self.chat_readings(&ChatKey { workspace_id, chat_id: id })?;
        Ok(since)
    }

    fn chat_readings(&self, key: &ChatKey) -> Result<Vec<Reading>, ApiError> {
        let tables = self.observations.tables.lock();
        [
            tables.chat_context.at(key),
            tables.chat_goal.at(key),
            tables.chat_todos.at(key),
            tables.chat_tool_servers.at(key),
            tables.chat_cache.at(key),
        ]
        .into_iter()
        .flatten()
        .chain(tables.wait_read.listed(&Level::Chat { id: key.chat_id.clone() }))
        .map(|v| Reading::try_from(v).map_err(|_| crate::error::internal("Expected a chat observation")))
        .collect()
    }

    pub(crate) async fn observations_at(&self, level: &Level) -> Result<(Vec<Observation>, Rev), ApiError> {
        self.observations.listed_at(level, self.blocking(Store::current_rev)).await
    }
}

impl<K: Kind> Table<K> {
    pub(super) fn at(&self, key: &K::Of) -> Option<Observation> {
        let kept = self.kept.get(key)?;
        K::observation(key, kept.said.observed(), kept.rev)
    }
}
