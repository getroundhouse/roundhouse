//! Files waiting to go with a prompt, checked as they come so nothing that would be refused gets as far as sending.

mod from_the_hub;
mod reading;

pub(crate) use from_the_hub::read_back;
pub(crate) use reading::{Reading, from_paths, pasted, pick, read_into};

mod attachments;
pub(crate) use attachments::{Attached, Attachments, joined, takes_drops};
