use super::{Catalog, Change};
use crate::client_to_hub::RPC_TIMEOUT;
use crate::model::ModelListKey;

#[must_use]
#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RefreshOutcome {
    /// A lookup started; the result arrives on `current`.
    #[n(1)]
    Started,
    /// A lookup for this key is already in progress.
    #[n(2)]
    AlreadyRefreshing,
    /// The hub cannot refresh this key right now (for example, a removed provider, disconnected account, or busy pool).
    #[n(3)]
    Unavailable {
        #[n(1)]
        reason: String,
    },
}

#[rrpc::service]
pub trait AgentCatalog {
    /// Ask the hub to refresh a dynamic catalog now. The result arrives on `current`.
    #[rpc(timeout = RPC_TIMEOUT)]
    fn refresh(key: ModelListKey) -> Command<RefreshOutcome>;

    /// Replace the personal settings only if their revision still matches.
    #[rpc(timeout = RPC_TIMEOUT)]
    fn save_preferences(
        preferences: crate::model_scale::ModelPreferences,
    ) -> Command<crate::model_scale::ModelPreferences>;

    /// Every agent the hub supports, its dynamic model lists, and its default login selections.
    #[subscription]
    fn current() -> State<Catalog, Change>;
}
