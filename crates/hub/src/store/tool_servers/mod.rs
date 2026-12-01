//! The secret a tool server knows the person by is never in the database, as `crate::tool_servers` says.

#[cfg(test)]
mod tests;

mod rows;
pub(super) use rows::tool_servers;
pub(crate) use rows::{AddingToolServer, EditingToolServer, KnownBy};
