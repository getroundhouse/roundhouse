use std::collections::HashMap;
use std::sync::Arc;

use parking_lot::Mutex;
use protocol::model::{ProviderName, RepoId};
use tokio::sync::Mutex as AsyncMutex;

type Key = (RepoId, ProviderName);

/// One for each project on a provider, held while its base image there is looked for and, where there's none, built.
/// So workspaces made together wait for the one image.
#[derive(Default)]
pub(in super::super) struct Gates(Mutex<HashMap<Key, Arc<AsyncMutex<()>>>>);

impl Gates {
    pub(super) fn of(&self, project: &RepoId, provider: &ProviderName) -> Arc<AsyncMutex<()>> {
        self.0.lock().entry((project.clone(), provider.clone())).or_default().clone()
    }
}
