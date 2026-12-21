//! The tables and signals this build can describe. Newer clients can send signals missing here.

#[cfg(test)]
mod against_database;
mod model;
mod search;
mod signals;
mod tables;
#[cfg(test)]
mod tests;

pub(crate) use search::catalog;
