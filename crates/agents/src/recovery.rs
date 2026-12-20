use std::fmt;
use std::pin::Pin;
use std::sync::Arc;

use parking_lot::Mutex;
use protocol::capability::conversation::HistoryItem;
use protocol::client::{ApiError, ErrorCode};
use protocol::event::{EventBody, NoticeLevel};
use protocol::worker::RecentHistory;

use crate::{AgentError, AgentOptions};

type Request = Pin<Box<dyn Future<Output = Result<RecentHistory, ApiError>> + Send>>;

/// A resume can try to recover once. A successful resume drops the request without polling it.
#[derive(Clone)]
pub struct HistoryRequest(Arc<Mutex<Option<Request>>>);

impl fmt::Debug for HistoryRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("HistoryRequest")
    }
}

impl HistoryRequest {
    pub fn new(request: impl Future<Output = Result<RecentHistory, ApiError>> + Send + 'static) -> Self {
        Self(Arc::new(Mutex::new(Some(Box::pin(request)))))
    }
}

impl AgentOptions {
    pub(crate) async fn recover(&self, agent: &str) -> Result<(Vec<HistoryItem>, EventBody), AgentError> {
        let request = self.history.as_ref().and_then(|request| request.0.lock().take());
        let items = match request {
            Some(request) => match request.await {
                Ok(history) => history.items,
                // An older hub doesn't know the request. Keep its previous fallback.
                Err(error) if error.code == ErrorCode::Unsupported => Vec::new(),
                Err(error) => return Err(AgentError::Failed(format!("Couldn't recover chat history. {error}"))),
            },
            None => Vec::new(),
        };
        let context = if items.is_empty() { "without its previous context" } else { "with recent chat history" };
        let message = format!("{agent} could not find the saved conversation. Starting a new one {context}.");
        Ok((items, EventBody::Notice { level: NoticeLevel::Warning, message, subagent: None }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn an_older_hub_allows_an_empty_start_but_a_temporary_read_error_keeps_recovery_for_a_retry() {
        let refused = |code| {
            let history = HistoryRequest::new(async move { Err(ApiError::new(code, "cannot serve history")) });
            AgentOptions { history: Some(history), ..Default::default() }
        };
        let (history, notice) = refused(ErrorCode::Unsupported).recover("Codex").await.unwrap();
        assert!(history.is_empty());
        assert!(matches!(notice, EventBody::Notice { level: NoticeLevel::Warning, message, .. }
            if message.contains("without its previous context")));

        let unavailable = refused(ErrorCode::Unavailable).recover("Codex").await;
        assert!(matches!(unavailable, Err(AgentError::Failed(_))));
    }
}
