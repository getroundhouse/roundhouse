//! Runs a workspace's setup script, which goes on whatever becomes of the connection that asked for it.

mod runs;
mod script;
#[cfg(test)]
mod tests;

pub(in crate::serve) use runs::SetupRuns;
