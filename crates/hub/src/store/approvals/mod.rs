#[cfg(test)]
use protocol::model::Seq;

#[cfg(test)]
use super::Store;

#[cfg(test)]
mod tests;

mod approval_rows;
#[cfg(test)]
pub(in crate::store) use approval_rows::REQUEST;
pub(super) use approval_rows::{note_approvals, request_on, was_decided};
