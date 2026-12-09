use std::time::Duration;

use protocol::client::{ApiError, HubNotice};
use protocol::model::{NewWorkspaceDraft, NewWorkspaceDraftToKeep};
use tracing::warn;

use super::super::Hub;
use crate::attachment_files::FileFor;
use crate::store::{Store, now_ms};

/// A client adds a file just before keeping the draft that names it, so one nothing names after this never will be.
const UNNAMED_FOR: Duration = Duration::from_hours(24);

impl Hub {
    pub(crate) async fn new_workspace_draft_keep(
        &self,
        draft: NewWorkspaceDraftToKeep,
    ) -> Result<NewWorkspaceDraft, ApiError> {
        let (kept, changed) = self.blocking(move |store| store.set_new_workspace_draft(&draft)).await?;
        if changed {
            self.notify(HubNotice::NewWorkspaceDraft(kept.clone()));
            self.let_go_of_unnamed_draft_files().await;
        }
        Ok(kept)
    }

    pub(super) async fn let_go_of_unnamed_draft_files(&self) {
        let before = now_ms().saturating_sub(i64::try_from(UNNAMED_FOR.as_millis()).unwrap_or(i64::MAX));
        let unnamed = self.blocking(move |store| store.let_go_of_unnamed_new_workspace_draft_files(before)).await;
        let unnamed = unnamed.unwrap_or_else(|e| {
            warn!(
                name: "new_workspace.files_not_let_go",
                error = %e,
                "Couldn't let go of the new-workspace dialog's files nothing names"
            );
            Vec::new()
        });
        self.let_go_of_bytes(&FileFor::NewWorkspace, &unnamed).await;
    }

    pub(crate) async fn tidy_draft_files(&self) {
        self.let_go_of_unnamed_draft_files().await;
        let tidied = match self.blocking(Store::new_workspace_draft_file_ids).await {
            Ok(kept) => self.attachment_files.remove_draft_files_except(kept).await,
            Err(e) => Err(e),
        };
        if let Err(e) = tidied {
            warn!(name: "new_workspace.files_untidied", error = %e, "Couldn't tidy the new-workspace dialog's files");
        }
    }
}
