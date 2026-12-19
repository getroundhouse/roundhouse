use github::{Leaving, RepositoryAnswer, RepositoryAsk, RepositoryFound};
use protocol::client::{ApiError, ErrorCode};

use crate::hub::{Hub, off_thread};

impl Hub {
    /// `NotFound` when no account can see it, and `Unavailable` with no account to ask as, or when GitHub failed for
    /// one and none found it.
    pub(in crate::hub) async fn found_as_any(&self, ask: &RepositoryAsk) -> Result<RepositoryFound, ApiError> {
        let (logins, clock) = (std::sync::Arc::clone(&self.github_logins), self.clock().clone());
        let readers = off_thread(move || logins.readers(clock.now_ms())).await?;
        if readers.is_empty() {
            let message = "no GitHub account is connected to find the repository as; connect one in Settings first";
            return Err(ApiError::new(ErrorCode::Unavailable, message));
        }
        let mut failed = None;
        for (_, token) in &readers {
            let read = self.github.read_repositories(token, std::slice::from_ref(ask), Leaving::Nothing).await;
            match read.answers.into_iter().next() {
                Some(Ok(RepositoryAnswer::Found(found))) => return Ok(found),
                Some(Ok(RepositoryAnswer::NotFound { .. })) => {}
                Some(Err(e)) => failed = Some(e),
                None => failed = Some(ApiError::new(ErrorCode::Unavailable, "GitHub said nothing of the repository")),
            }
        }
        Err(match failed {
            Some(e) => ApiError::new(ErrorCode::Unavailable, e.message),
            None => {
                ApiError::new(ErrorCode::NotFound, "GitHub has no such repository that any connected account can see")
            }
        })
    }
}
