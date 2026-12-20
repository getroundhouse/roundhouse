//! Each workspace's changes, kept as two observations: its lines at the hub's level, so every client has them for every
//! workspace, and its files at the workspace's.

mod kept;
mod reading;
#[cfg(test)]
pub(super) mod tests;
