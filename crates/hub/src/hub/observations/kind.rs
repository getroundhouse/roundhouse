use protocol::model::{Observation, ObservationKey, Observed, Rev};
use serde::Serialize;
use serde::de::DeserializeOwned;

use super::keepers::Unkept;
use super::kept::Table;
use super::subjects::{GoesWith, Subject};
use super::tables::Tables;

/// A kind of observation. A new kind gets a type in `super::kinds` and a table in [`Tables`], whose `each` the
/// compiler stops at. One the records feed says is added to [`Observation`] and [`ObservationKey`] in `protocol`.
pub(crate) trait Kind: Sized + 'static {
    type Of: Subject;
    type Value: Clone + PartialEq + Serialize + DeserializeOwned + Send + Sync;
    /// Its table in the cache file, and that table's version. Raise the version with any change to the serde form of
    /// [`Kind::Of`] or [`Kind::Value`], and a hub of the build that does empties only this kind, rather than
    /// migrating it.
    const FORM: Form;
    /// For a kind that doesn't outlast the hub, with no table in the cache file. Its [`Kind::FORM`] then only names it
    /// in the log.
    const IN_MEMORY_ALONE: bool = false;
    /// A kind nothing keeps is as of its last read all the same.
    const UNKEPT: Unkept;

    /// `None` for a kind the records feed doesn't say: one the hub keeps for itself, or one a list says by following
    /// its table.
    fn observation(of: &Self::Of, said: Observed<Self::Value>, rev: Rev) -> Option<Observation>;

    fn key(of: &Self::Of) -> Option<ObservationKey>;

    fn table(tables: &mut Tables) -> &mut Table<Self>;

    /// Overridden by a kind that goes with less than what it's of, as a workspace's lines go with its worktree.
    fn goes_with(of: &Self::Of) -> Option<GoesWith<'_>> {
        of.goes_with()
    }

    /// Overridden by a kind that holds what clients aren't told of a change to, such as when each of an account's
    /// limits was heard.
    fn says_the_same(held: &Self::Value, read: &Self::Value) -> bool {
        held == read
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Form {
    pub(crate) table: &'static str,
    pub(crate) version: i64,
}
