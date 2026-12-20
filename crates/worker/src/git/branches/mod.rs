#[cfg(test)]
use std::path::PathBuf;

#[cfg(test)]
use protocol::model::Branches;

#[cfg(test)]
pub(crate) mod tests;

mod watching;

#[cfg(test)]
use watching::left;
pub(crate) use watching::{Places, Read, checked_out, matters, places, read, read_now, watched};
