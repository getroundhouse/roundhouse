use std::sync::Arc;

use protocol::client::{ApiError, ErrorCode};
use protocol::paths::SERVICE_UPDATE_DIR;
use tracing::info;
use update_feed::Archive;

use super::looking::{Source, Starting};
use super::placing::place;
use super::reading::fetch_archive;
use crate::hub::Hub;
use crate::hub::observations::ReleaseOffered;

/// Who started an update, which its log says.
#[derive(Clone, Copy, Debug)]
pub(super) enum StartedBy {
    Client,
    /// The hub, once no client of it was in use.
    Itself,
}

impl Hub {
    /// Answers once the update has started. It goes on after, and the hub's record says how it's going.
    pub(crate) async fn update_to(self: &Arc<Self>, version: String) -> Result<(), ApiError> {
        self.start_updating(version, StartedBy::Client).await
    }

    pub(super) async fn start_updating(self: &Arc<Self>, version: String, by: StartedBy) -> Result<(), ApiError> {
        let Some(source) = self.updates.source().cloned() else {
            let why = "this hub doesn't read the update feed, so it isn't updated from here. Only a release of a hub \
                installed as a service is";
            return Err(ApiError::new(ErrorCode::InvalidRequest, why));
        };
        let offered = self.observations.value_of::<ReleaseOffered>(&());
        let Starting::Starts { version, archive } =
            self.change_update(|found| found.start_updating(&version, offered.as_ref())).await?
        else {
            return Ok(());
        };
        info!(name: "update.started", from = source.running, to = %version, ?by, "Updating the hub");
        tokio::spawn(Arc::clone(self).update(source, version, archive));
        Ok(())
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
        // The request for this update has ended by now: its reply went as it started.
        match placed {
            Ok(()) => self.request_restart(0),
            Err(why) => {
                // Only the store failing to give a revision stops this, which leaves the record saying it's updating.
                let _ = self
                    .change_update(|found| {
                        found.failed(why);
                        Ok(())
                    })
                    .await;
            }
        }
    }
}
