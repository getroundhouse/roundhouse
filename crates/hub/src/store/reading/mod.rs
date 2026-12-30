//! How far each chat has been read, which says whether its newest reply is unread.

#[cfg(test)]
use protocol::model::Seq;

#[cfg(test)]
use super::{Store, StoreError};

#[cfg(test)]
mod tests;

mod read_marks;
