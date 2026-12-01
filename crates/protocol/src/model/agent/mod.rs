#[cfg(test)]
use super::{AgentKind, ModelName};

#[cfg(test)]
mod tests;

mod description;
pub use description::{AgentDescription, LoginDescription, NotOffered, RunCapabilities};
