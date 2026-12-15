use std::time::Duration;

use protocol::client::{ApiError, ErrorCode};
use protocol::model::{GithubRepositoryName, IssueNumber, ReferenceAsk, ReferenceRead, WorkspaceId};

use super::super::Hub;
use crate::github_cache::Item;

/// The most one ask can name, which is more than a window shows, so a client that asks for more is wrong.
pub(crate) const MOST_ASKED: usize = 200;

/// How old what the hub found of one can be when a client asks for it, so one on screen in a client that asks every
/// minute says it's merged within a minute or two of it merging. A read that failed is tried again no sooner, so a
/// GitHub that's down or slow is asked no more often than one that answers. *Unconfirmed.*
pub(super) const FRESH_FOR: Duration = Duration::from_secs(60);

impl Hub {
    pub(crate) async fn references_read(
        &self,
        id: &WorkspaceId,
        asks: Vec<ReferenceAsk>,
    ) -> Result<Vec<ReferenceRead>, ApiError> {
        if asks.len() > MOST_ASKED {
            let message = format!("{} issues and pull requests asked for at once, over {MOST_ASKED}", asks.len());
            return Err(ApiError::new(ErrorCode::InvalidRequest, message));
        }
        let workspace = self.workspace(id).await?;
        let wanted: Vec<(GithubRepositoryName, IssueNumber)> =
            asks.into_iter().map(|ask| (ask.repository, ask.number)).collect();
        let reads_as = match self.read_summaries(Some(&workspace.project_id), &wanted, FRESH_FOR).await {
            Ok(reads_as) => reads_as,
            Err(error) => return Ok(vec![ReferenceRead::Unread { message: error.message }; wanted.len()]),
        };
        Ok(wanted
            .iter()
            .map(|(repository, number)| {
                self.github_cache
                    .summary_for(&Item::new(repository, *number), &reads_as.0)
                    .unwrap_or_else(|| ReferenceRead::Unread { message: "GitHub didn't say".to_string() })
            })
            .collect())
    }
}
