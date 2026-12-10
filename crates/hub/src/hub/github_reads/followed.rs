use std::sync::Arc;
use std::time::Instant;

use protocol::model::{GithubRepositoryName, IssueNumber, ReferenceAsk, WorkspaceId};

use super::super::Hub;
use super::references::FRESH_FOR;

impl Hub {
    /// Reads each followed reference again once what the cache has of it is [`FRESH_FOR`] old, so one on screen says
    /// it's merged within a minute or two.
    #[expect(clippy::disallowed_methods, reason = "the pace what clients follow is looked at")]
    pub(crate) async fn watch_followed_references(self: Arc<Self>) {
        let pace = self.timers.read_pace;
        let mut looked_for_forgotten = Instant::now();
        loop {
            tokio::time::sleep(pace).await;
            let followed = self.followers.references();
            if !followed.is_empty() {
                self.read_summaries(&followed, FRESH_FOR).await;
            }
            if looked_for_forgotten.elapsed() >= self.timers.read_forgotten_again {
                looked_for_forgotten = Instant::now();
                self.read_forgotten_followed().await;
            }
        }
    }

    pub(crate) fn read_newly_followed(self: &Arc<Self>, references: Vec<ReferenceAsk>, workspaces: Vec<WorkspaceId>) {
        if self.github_offline {
            return;
        }
        if !references.is_empty() {
            let hub = self.clone();
            tokio::spawn(async move {
                let asks: Vec<(GithubRepositoryName, IssueNumber)> =
                    references.into_iter().map(|ask| (ask.repository, ask.number)).collect();
                hub.read_summaries(&asks, FRESH_FOR).await;
            });
        }
        for workspace in workspaces {
            let hub = self.clone();
            tokio::spawn(async move {
                if let Err(error) = hub.workspace_pull_request(workspace.clone()).await {
                    tracing::debug!(
                        name: "github.followed_unread",
                        workspace_id = %workspace,
                        %error,
                        "Couldn't read a pull request followed"
                    );
                }
            });
        }
    }
}
