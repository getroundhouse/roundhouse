#[cfg(test)]
use super::{AgentKind, ModelName};

#[cfg(test)]
mod tests;

mod description;
mod refusal;
pub use description::{AgentDescription, LoginDescription, NotOffered, RunCapabilities};
pub use refusal::Refusal;
