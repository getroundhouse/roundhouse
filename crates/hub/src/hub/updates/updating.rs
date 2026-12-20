use std::sync::Arc;

use protocol::client::ApiError;
use protocol::client::updates::UpdateOutcome;
use protocol::paths::SERVICE_UPDATE_DIR;
use tracing::info;
use update_feed::Archive;

use super::looking::{Source, Starting};
use super::placing::place;
use super::reading::fetch_archive;
use crate::hub::Hub;

/// Who started an update, which its log says.
#[derive(Clone, Copy, Debug)]
pub(super) enum StartedBy {
    Client,
    /// The hub, once no client of it was in use.
    Itself,
}

impl Hub {
    pub(crate) fn update_now(
        self: &Arc<Self>,
        authorize: impl FnOnce() -> Result<(), ApiError>,
    ) -> Result<UpdateOutcome, ApiError> {
        self.updates.change(|found| {
            authorize()?;
            Ok(self.start_updating(found, StartedBy::Client))
        })
    }

    pub(super) fn start_updating(self: &Arc<Self>, found: &mut super::looking::Found, by: StartedBy) -> UpdateOutcome {
        let Some(source) = self.updates.source() else {
            return UpdateOutcome::Unavailable { reason: "this hub doesn't read the update feed".into() };
        };
        let (version, archive) = match found.latest() {
            Starting::Answer(outcome) => return outcome,
            Starting::Starts { version, archive } => (version, archive),
        };
        info!(name: "update.started", from = source.running, to = %version, ?by, "Updating the hub");
        tokio::spawn(Arc::clone(self).update(source.clone(), version.clone(), archive));
        UpdateOutcome::Updating { to: version }
    }

    /// What it downloaded goes either way, and what an update cut short left goes as the next hub starts.
    async fn update(self: Arc<Self>, source: Source, version: String, archive: Archive) {
        let downloads = source.service_builds.join(SERVICE_UPDATE_DIR);
        let placed = tokio::task::spawn_blocking(move || {
            let _ = std::fs::remove_dir_all(&downloads);
            let fetched = fetch_archive(&source.feed, &archive, &downloads).map_err(|e| e.to_string());
            let placed = fetched
                .and_then(|fetched| place(&fetched, &version, &downloads.join(&version)).map_err(|e| e.to_string()));
            let _ = std::fs::remove_dir_all(&downloads);
            placed
        })
        .await
        .unwrap_or_else(|e| Err(format!("the update stopped: {e}")));
        match placed {
            Ok(()) => self.request_restart(0),
            Err(why) => self.updates.change(|found| found.failed(why)),
        }
    }
}
