#[cfg(test)]
use protocol::model::{Branches, Head, Upstream};

#[cfg(test)]
mod tests;

mod branch_records;

#[cfg(test)]
use branch_records::{Moved, moved};
