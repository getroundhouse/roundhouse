//! A build from before a migration can't open what the migration leaves, so a copy from before it is the way back.

#[cfg(test)]
use std::fs;
#[cfg(test)]
use std::path::Path;

#[cfg(test)]
use rusqlite::Connection;

#[cfg(test)]
use super::error::BackupError;

#[cfg(test)]
mod tests;

mod copies;
pub(crate) use copies::back_up;
#[cfg(any(test, feature = "testing"))]
pub use copies::copy;
#[cfg(test)]
pub(crate) use copies::files_in;
#[cfg(test)]
use copies::{KEPT, Name, UNFINISHED};
