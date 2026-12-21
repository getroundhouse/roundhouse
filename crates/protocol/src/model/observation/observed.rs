use serde::{Deserialize, Serialize};

/// A client that holds no copy of an observation reads it as `NotKnown`.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "freshness", rename_all = "snake_case")]
pub enum Observed<T> {
    /// Never read, or emptied since.
    #[n(1)]
    NotKnown,
    /// Kept up to date now.
    #[n(2)]
    Current {
        #[n(1)]
        value: T,
    },
    /// The value as it was last read, at `as_of_ms` by the hub's clock, since nothing keeps it up to date now.
    #[n(3)]
    AsOf {
        #[n(1)]
        value: T,
        #[n(2)]
        as_of_ms: i64,
    },
    /// A view draws it as it draws `NotKnown`.
    #[serde(other)]
    #[n(4)]
    Unknown,
}
