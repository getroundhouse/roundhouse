//! A file for each login's secret, named by its row, in a directory that holds only its kind's logins. A file and its
//! row are written in an order that leaves a file no row names or a row naming a file that's gone, which
//! [`Locked::tidy`] mends as the hub starts.

#[cfg(test)]
mod tests;

mod locked;
mod login_file;
mod memory;
mod secret;

pub(crate) use locked::{Locked, LoginFiles};
pub(crate) use login_file::LoginFile;
pub use memory::SecretsInMemory;
pub(crate) use secret::{LoginSecret, Stored};
