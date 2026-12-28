#[cfg(test)]
mod tests;

mod catalog;
mod choices;
mod discovery;
mod ephemeral;
mod lookup;
mod model_lists;
mod preparing;
mod proactive;
mod selection;

pub use catalog::{AgentOffer, ModelSource};
pub(crate) use discovery::ModelContext;
pub use discovery::PreflightAnswer;
#[cfg(any(test, feature = "testing"))]
pub use discovery::PreflightStandIn;
pub(crate) use model_lists::ModelLists;
pub(crate) use preparing::ToPrepare;
pub(super) use selection::{ChosenStart, StartModel};
