//! `docs/reference/claude-cli.md` has how the CLI sends each request for approval, and how it takes what the person
//! decided.

mod answer;
mod request;

pub(super) use answer::{Waiting, denied_in_its_own_words, response};
pub(super) use request::request;
