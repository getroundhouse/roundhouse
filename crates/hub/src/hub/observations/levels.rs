use protocol::client::ApiError;
use protocol::client::related_records::{Reading, Snapshot};
use protocol::model::{ChatId, Level, Observation, Rev};

use super::kept::Table;
use super::kinds::{ChatKey, Kind};
use super::tables::AnyTable;
use crate::hub::Hub;
use crate::store::Store;

impl Hub {
    /// Hold the observation lock across the database read so the revision covers exactly the readings we return.
    pub(crate) async fn related_records(&self, id: ChatId) -> Result<Snapshot, ApiError> {
        let _changing = self.observations.lock_changing().await;
        let (workspace_id, mut records) = self.blocking(move |store| store.related_in_workspace(&id)).await?;
        let key = ChatKey { workspace_id, chat_id: records.chat_id.clone() };
        let tables = self.observations.tables.lock();
        let observations = [
            tables.chat_context.at(&key),
            tables.chat_goal.at(&key),
            tables.chat_todos.at(&key),
            tables.chat_tool_servers.at(&key),
            tables.chat_cache.at(&key),
        ]
        .into_iter()
        .flatten()
        .chain(tables.wait_read.listed(&Level::Chat { id: key.chat_id }));
        for observation in observations {
            records.observations.push(
                Reading::try_from(observation).map_err(|_| crate::error::internal("Expected a chat observation"))?,
            );
        }
        Ok(records)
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
