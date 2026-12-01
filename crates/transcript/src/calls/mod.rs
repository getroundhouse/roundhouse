//! The calls that ask the person something are drawn from their approvals instead, a question by `rows::asked` and a
//! plan by `rows::plan_card`, and `client_core::calls::Recorded::asks_the_person` says which they are.

pub(crate) mod diff;
pub(crate) mod lines;

pub(crate) use client_core::calls::{count, first_line};
