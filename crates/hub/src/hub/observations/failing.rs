use protocol::client::ApiError;
use tracing::warn;

use super::kept::Change;
use super::kinds::Kind;

/// The store has logged a failure, so a caller that only wants it kept drops this. Not a `Result`, which can't be
/// dropped without ceremony, and no `?` takes it, so a caller that passed the failure on doesn't drop it by accident.
#[derive(Debug)]
pub(crate) struct Keeping(Result<(), ApiError>);

impl Keeping {
    pub(crate) fn result(self) -> Result<(), ApiError> {
        self.0
    }
}

impl From<Result<(), ApiError>> for Keeping {
    fn from(kept: Result<(), ApiError>) -> Self {
        Self(kept)
    }
}

impl<V> Change<V> {
    pub(super) fn doing(&self) -> &'static str {
        match self {
            Change::Read { .. } => "keeping a read",
            Change::WorkedOut { .. } => "keeping what it worked out",
            Change::Merged { .. } => "merging what it heard",
            Change::KeptBy { .. } => "keeping what keeps it",
            Change::NoLongerKeptBy { .. } => "letting go of what kept it",
            Change::NoLongerKeptWithItsKind { .. } => "letting go of its kind",
            Change::Unreadable => "clearing a failed read",
            Change::Gone => "forgetting it",
        }
    }
}

pub(super) fn logged<K: Kind>(of: &K::Of, doing: &'static str, error: &ApiError) {
    let of = serde_json::to_string(of).unwrap_or_default();
    warn!(
        name: "observation.unrevised",
        table = K::FORM.table,
        of,
        doing,
        error = error.message,
        "Couldn't change an observation, with no revision for it"
    );
}
