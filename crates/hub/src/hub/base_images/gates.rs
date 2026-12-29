use std::collections::HashMap;
use std::sync::Arc;

use parking_lot::Mutex;
use protocol::model::{ProjectId, ProviderName};
use tokio::sync::{Mutex as AsyncMutex, OwnedMutexGuard};

type Key = (ProjectId, ProviderName);

/// Held while a base image is built. What it holds is when the last build of another image, in place of one the
/// project had, failed, by the hub's clock, and `None` once one is built.
pub(super) type Gate = Arc<AsyncMutex<Option<i64>>>;
pub(in super::super) type Building = OwnedMutexGuard<Option<i64>>;

/// One for each project on a provider, so only one image is built there at a time, and workspaces made together
/// before the project has one wait for the one image.
#[derive(Default)]
pub(in super::super) struct Gates(Mutex<HashMap<Key, Gate>>);

impl Gates {
    pub(in crate::hub) fn busy(&self, provider: &ProviderName) -> bool {
        self.0.lock().iter().any(|((_, name), gate)| name == provider && gate.try_lock().is_err())
    }

    pub(super) fn of(&self, project: &ProjectId, provider: &ProviderName) -> Gate {
        self.0.lock().entry((project.clone(), provider.clone())).or_default().clone()
    }
}
