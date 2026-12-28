#[cfg(test)]
use protocol::model::Seq;

#[cfg(test)]
use super::Store;

#[cfg(test)]
mod tests;

mod approval_rows;
#[cfg(test)]
pub(in crate::store) use approval_rows::REQUEST;
pub(super) use approval_rows::{asked_by_on, asked_for_on, note_approvals, open_on, request_on, was_decided};
