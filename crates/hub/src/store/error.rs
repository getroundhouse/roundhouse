use std::io;
use std::path::PathBuf;

use hub_scheduling::Refusal;
use protocol::client::{ApiError, ErrorCode, error_chain};
use rrpc::Error;
use tracing::error;

use crate::error::JsonProblem;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("The transcript search exceeded its time or memory limit.")]
    SearchLimit,
    #[error("The transcript outline read was cancelled or timed out.")]
    OutlineLimit,
    #[error("The list read expired or was cancelled.")]
    ListExpired,
    #[error("The chat is gone.")]
    ChatGone,
    #[error("The workspace is gone.")]
    WorkspaceGone,
    #[error("The prompt changed or left the queue.")]
    QueuedRevisionGone,
    #[error("The chosen provider is no longer available to this project.")]
    ProviderUnavailable,
    #[error("another workspace has this ID")]
    WorkspaceIdTaken,
    #[error("another chat has this ID")]
    ChatIdTaken,
    #[error("no {kind} {id}")]
    NotFound { kind: &'static str, id: String },
    #[error("the database was written by a newer version ({found} migrations, this build has {known})")]
    TooNew { found: usize, known: usize },
    /// Nothing was migrated, so `release` can still migrate it.
    #[error(
        "the database is older than {release}, the oldest release this build updates from ({found} migrations, where \
         {release} has {migrations}). Install {release} and run it once, then update"
    )]
    TooOld { found: usize, release: &'static str, migrations: usize },
    /// Nothing was migrated, so the database is as the last build left it.
    #[error("couldn't back up the database into {} before migrating it", dir.display())]
    Backup { dir: PathBuf, source: BackupError },
    #[error("the database failed")]
    Database(#[from] rusqlite::Error),
    #[error("a stored value couldn't be read or written")]
    Encoding(#[source] JsonProblem),
    #[error("that request ID was used with different arguments")]
    RequestConflict,
    #[error("The level changed. Choose a model again.")]
    LevelChanged,
    #[error("the chat's draft was changed after this was typed, and that change is kept")]
    TypedEarlier,
    #[error("this question already has an answer")]
    QuestionAnswered,
    #[error(transparent)]
    Refused(#[from] Refusal),
    /// The run that asked isn't the chat's any more, or can't hear an answer.
    #[error("{}", protocol::worker::ASK_PARENT)]
    NotAsking,
    #[error("{0}")]
    Answer(#[from] protocol::model::AnswerProblem),
    #[error("{0}")]
    Question(#[from] protocol::model::QuestionProblem),
    #[error("{0}")]
    ArchiveBlocked(&'static str),
    #[error("Closing this chat would interrupt its work, or its agent can't be reached to check.")]
    WorkAtRisk,
}

impl From<serde_json::Error> for StoreError {
    fn from(error: serde_json::Error) -> Self {
        Self::Encoding(error.into())
    }
}

#[derive(Debug, thiserror::Error)]
pub enum BackupError {
    /// What it was doing, and what went wrong.
    #[error("{what}")]
    Io { what: String, source: io::Error },
    #[error("opening the database to copy it")]
    Open(#[source] rusqlite::Error),
    #[error("copying the database with VACUUM INTO")]
    Vacuum(#[source] rusqlite::Error),
    #[error("moving what's in the WAL into the database before copying it")]
    Checkpoint(#[source] rusqlite::Error),
}

impl BackupError {
    pub(crate) fn io(what: impl Into<String>, source: io::Error) -> Self {
        Self::Io { what: what.into(), source }
    }
}

impl From<StoreError> for ApiError {
    fn from(failure: StoreError) -> Self {
        if let StoreError::Answer(problem) = failure {
            return problem.into();
        }
        let message = error_chain(&failure);
        let code = match failure.rpc_code() {
            None => ErrorCode::NotFound,
            Some(Error::Unavailable) => ErrorCode::Unavailable,
            Some(Error::Malformed) => ErrorCode::InvalidRequest,
            Some(Error::Conflict) if matches!(failure, StoreError::WorkAtRisk) => ErrorCode::NeedsForce,
            Some(Error::Conflict) => ErrorCode::Conflict,
            Some(_) => {
                log_database_failure(&message);
                ErrorCode::Internal
            }
        };
        ApiError::new(code, message)
    }
}

impl StoreError {
    pub(crate) fn rpc_failure(self) -> Error {
        let code = self.rpc_code();
        if code == Some(Error::Internal) {
            log_database_failure(&error_chain(&self));
        }
        code.unwrap_or(Error::Internal)
    }

    /// A read can report a missing record in its application outcome.
    fn rpc_code(&self) -> Option<Error> {
        Some(match self {
            Self::NotFound { .. } | Self::Refused(Refusal::Missing | Refusal::MissingFile) => return None,
            Self::Refused(Refusal::Empty | Refusal::IdTooLong) | Self::Question(_) => Error::Malformed,
            Self::Refused(
                Refusal::Stopping
                | Refusal::UnfinishedGoal
                | Refusal::AgentBusy
                | Refusal::AlreadySent
                | Refusal::EditConflict
                | Refusal::NothingToCompact
                | Refusal::ChatClosed
                | Refusal::WorkspaceNotOpen
                | Refusal::ConversationOff
                | Refusal::ConversationElsewhere,
            )
            | Self::Answer(_)
            | Self::NotAsking
            | Self::QuestionAnswered
            | Self::RequestConflict
            | Self::LevelChanged
            | Self::TypedEarlier
            | Self::ArchiveBlocked(_)
            | Self::WorkAtRisk
            | Self::ProviderUnavailable
            | Self::ChatIdTaken
            | Self::WorkspaceIdTaken => Error::Conflict,
            Self::ChatGone | Self::WorkspaceGone | Self::QueuedRevisionGone => Error::Expired,
            Self::SearchLimit | Self::OutlineLimit | Self::ListExpired => Error::Unavailable,
            Self::TooNew { .. } | Self::TooOld { .. } | Self::Backup { .. } | Self::Database(_) | Self::Encoding(_) => {
                Error::Internal
            }
        })
    }
}

fn log_database_failure(message: &str) {
    error!(name: "database.failed", error = message, "The database failed");
}

#[cfg(test)]
mod tests {
    use telemetry_sdk::testing::Logs;

    use super::*;
    use crate::store::columns::OneValue;
    use crate::store::database::json_from;

    fn convert(failure: StoreError) -> (ApiError, String) {
        let logs = Logs::capture();

        let api_error = ApiError::from(failure);

        (api_error, logs.text())
    }

    #[test]
    fn something_missing_stays_not_found_and_isnt_logged() {
        let missing = || StoreError::NotFound { kind: "chat", id: "s1".into() };
        let (api_error, logged) = convert(missing());

        assert_eq!(api_error.code, ErrorCode::NotFound);
        assert_eq!(logged, "");

        let logs = Logs::capture();
        assert_eq!(missing().rpc_failure(), Error::Internal);
        assert!(logs.text().is_empty());
    }

    #[test]
    fn a_draft_typed_earlier_is_a_conflict_and_isnt_logged() {
        let (api_error, logged) = convert(StoreError::TypedEarlier);

        assert_eq!(api_error.code, ErrorCode::Conflict, "a client takes the hub's draft in place of the one it has");
        assert_eq!(logged, "");
    }

    /// Read as a column's JSON, and as JSON read some other way.
    #[test]
    fn what_a_stored_value_holds_isnt_logged() {
        let held = r#""a prompt someone wrote""#;
        let in_a_column = json_from::<u32>(OneValue, held).unwrap_err();
        let elsewhere = serde_json::from_str::<u32>(held).unwrap_err();

        for failure in [StoreError::from(in_a_column), StoreError::from(elsewhere)] {
            let (api_error, logged) = convert(failure);

            assert_eq!(api_error.code, ErrorCode::Internal);
            assert!(logged.contains("Data error at line 1, column 24"), "got {logged}");
            assert!(!logged.contains("someone wrote"), "got {logged}");
        }
    }

    #[test]
    fn a_database_failure_is_internal_and_logged_with_its_cause() {
        let (api_error, logged) = convert(StoreError::Database(rusqlite::Error::InvalidQuery));
        assert_eq!(api_error.code, ErrorCode::Internal);
        let cause = rusqlite::Error::InvalidQuery.to_string();
        assert!(api_error.message.contains(&cause), "got {}", api_error.message);
        assert!(logged.contains(&cause), "got {logged}");

        let logs = Logs::capture();
        assert_eq!(StoreError::Database(rusqlite::Error::InvalidQuery).rpc_failure(), rrpc::Error::Internal);
        assert!(logs.text().contains(&cause));
    }
}
