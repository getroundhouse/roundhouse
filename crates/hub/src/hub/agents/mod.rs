#[cfg(test)]
mod tests;

mod catalog;
mod choices;
mod discovery;
mod ephemeral;
mod lookup;
mod model_lists;
mod proactive;
mod selection;

pub use catalog::{AgentOffer, ModelSource};
pub(crate) use discovery::ModelContext;
#[cfg(any(test, feature = "testing"))]
pub use discovery::{PreflightAnswer, PreflightStandIn};
pub(crate) use model_lists::ModelLists;
pub(super) use selection::{ChosenStart, StartModel};
