//! A worker on the hub's machine reads each repository's address for the hub, since the hub runs no git.

#[cfg(test)]
mod tests;

mod reading;
#[cfg(test)]
use reading::READ_WITHIN;
